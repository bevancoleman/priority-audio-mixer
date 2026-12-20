//! One step of the daemon: tick the runtime, run its commands, keep the state file current.
//! Generic over the graph so it runs against `FakeGraph` in tests.

use std::{
    path::{Path, PathBuf},
    process::Command as Process,
};

use pam_config::{Config, TalkControl};
use pam_graph::Graph;
use pam_hotkeys::KeyEvent;
use pam_runtime::{Command, Finding, Runtime};

use crate::{dbus::Request, files};

pub struct Daemon<G: Graph> {
    runtime: Runtime<G>,
    config: Config,
    state_path: Option<PathBuf>,
}

impl<G: Graph> Daemon<G> {
    /// Start, repairing whatever a crashed run left in the state file (A1, C4).
    pub fn new(graph: G, config: Config, state_path: Option<PathBuf>) -> Self {
        let saved = state_path
            .as_deref()
            .map(files::load_state)
            .unwrap_or_default();
        if !saved.is_empty() {
            tracing::warn!("a previous run left volumes lowered or microphones muted, repairing");
        }
        let runtime = Runtime::with_state(graph, &config, &saved);
        Self {
            runtime,
            config,
            state_path,
        }
    }

    /// Process events and time. Call about 20 times a second.
    pub fn step(&mut self, now_ms: u64) {
        for finding in self.runtime.tick(now_ms) {
            log_finding(&finding);
        }
        for command in self.runtime.take_commands() {
            self.run(&command);
        }
        self.save();
    }

    /// The config file changed: load it and switch to it (C8). A file that is broken, or gone,
    /// leaves the running config alone and says why.
    pub fn reload(&mut self, path: &Path, now_ms: u64) {
        let config = match files::load_config(Some(path)) {
            Ok((config, files::Source::File(_))) => config,
            Ok(_) => {
                tracing::warn!("config file is gone, keeping the current config");
                return;
            }
            Err(e) => {
                tracing::error!("config not reloaded, still using the old one:\n{e}");
                return;
            }
        };
        if config == self.config {
            return;
        }
        if config.hotkeys != self.config.hotkeys {
            tracing::warn!("hotkey changes take effect after a restart");
        }
        self.runtime.set_config(&config, now_ms);
        self.config = config;
        self.save();
        tracing::info!("config reloaded");
    }

    /// What a client sees right now.
    pub fn status(&self, now_ms: u64) -> pam_runtime::Status {
        self.runtime.status(now_ms)
    }

    /// Answer a client's call.
    pub fn request(&mut self, request: Request, now_ms: u64) {
        match request {
            Request::GetState(reply) => {
                let text = serde_json::to_string(&self.runtime.status(now_ms)).unwrap_or_default();
                let _ = reply.send(text);
            }
            Request::GetConfig(reply) => {
                let _ = reply.send(toml::to_string(self.runtime.config()).unwrap_or_default());
            }
            Request::SetProfile(name, reply) => {
                let known = self.runtime.set_profile(&name);
                if known {
                    tracing::info!("profile is now `{name}`");
                }
                let _ = reply.send(known);
            }
            Request::SetPaused(paused, reply) => {
                if self.runtime.is_paused() != paused {
                    tracing::info!("ducking {}", if paused { "paused" } else { "resumed" });
                }
                self.runtime.set_paused(paused);
                let _ = reply.send(());
            }
        }
    }

    /// A hotkey went down or up.
    pub fn hotkey(&mut self, event: &KeyEvent, now_ms: u64) {
        match event {
            KeyEvent::Pressed(id) => self.runtime.hotkey_pressed(id, now_ms),
            KeyEvent::Released(id) => self.runtime.hotkey_released(id),
        }
        // Mutes and rpc commands follow the hotkey at once, not on the next tick.
        for command in self.runtime.take_commands() {
            self.run(&command);
        }
        self.save();
    }

    /// Restore every volume and microphone, then leave an empty state file (C3, C10).
    pub fn shutdown(&mut self) {
        self.runtime.shutdown();
        self.save();
    }

    #[cfg(test)]
    pub fn runtime(&mut self) -> &mut Runtime<G> {
        &mut self.runtime
    }

    fn save(&mut self) {
        let Some(path) = &self.state_path else { return };
        if let Some(state) = self.runtime.take_state_change()
            && let Err(e) = files::save_state(path, &state)
        {
            tracing::warn!("could not write {}: {e}", path.display());
        }
    }

    /// Run `mumble rpc starttalking` and its pair for chats that have that control (D1). The
    /// process is started and left to finish on its own thread, so a slow call never delays
    /// ducking.
    fn run(&self, command: &Command) {
        let (chat, verb) = match command {
            Command::StartTalking(c) => (c, "starttalking"),
            Command::StopTalking(c) => (c, "stoptalking"),
        };
        let has_rpc = self
            .config
            .apps
            .iter()
            .any(|a| &a.id == chat && a.talk_control.contains(&TalkControl::MumbleRpc));
        if !has_rpc {
            return;
        }
        std::thread::spawn(
            move || match Process::new("mumble").args(["rpc", verb]).status() {
                Ok(s) if s.success() => {}
                Ok(s) => tracing::warn!("mumble rpc {verb} exited with {s}"),
                Err(e) => tracing::warn!("mumble rpc {verb} could not run: {e}"),
            },
        );
    }
}

fn log_finding(f: &Finding) {
    match f {
        Finding::AmbiguousMatch { winner, also } => {
            tracing::warn!("a stream matches several apps, using `{winner}` (also: {also:?})");
        }
        Finding::CannotControl { app, gave_up } => {
            if *gave_up {
                tracing::warn!("`{app}` keeps changing its own volume, no longer fighting it");
            } else {
                tracing::warn!("could not control `{app}`'s volume");
            }
        }
        Finding::TargetNotRunning { chat } => tracing::warn!("`{chat}` is not running"),
    }
}

/// What the state file would hold, for tests.
#[cfg(test)]
pub fn snapshot<G: Graph>(d: &Daemon<G>) -> pam_runtime::State {
    d.runtime.snapshot()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pam_engine::{Direction, StreamProps};
    use pam_graph::fake::FakeGraph;
    use pam_runtime::State;

    fn props(binary: &str) -> StreamProps {
        StreamProps {
            binary: Some(binary.into()),
            ..StreamProps::default()
        }
    }

    fn temp_state(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pamd-daemon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("state.json")
    }

    fn config() -> Config {
        files::parse_config(pam_config::DEFAULT_TOML).unwrap()
    }

    #[test]
    fn ducking_writes_a_state_file_and_shutdown_empties_it() {
        let path = temp_state("duck");
        let mut graph = FakeGraph::new();
        let mumble = graph.add_stream(
            Direction::Playback,
            StreamProps {
                name: Some("Mumble".into()),
                ..StreamProps::default()
            },
            1.0,
            false,
        );
        let music = graph.add_stream(Direction::Playback, props("spotify"), 1.0, false);
        let mut d = Daemon::new(graph, config(), Some(path.clone()));
        d.step(50);
        d.runtime().graph().level(mumble, 0.5);
        for n in 2..40 {
            d.step(n * 50);
        }
        assert!(d.runtime().graph().stream(music).unwrap().volume < 0.3);
        let on_disk = files::load_state(&path);
        assert_eq!(on_disk.lowered.len(), 1, "music is lowered and recorded");
        assert_eq!(on_disk.lowered[0].app, "music");

        d.shutdown();
        assert!((d.runtime().graph().stream(music).unwrap().volume - 1.0).abs() < 0.01);
        assert!(files::load_state(&path).is_empty(), "C10");
    }

    #[test]
    fn a_hotkey_event_mutes_the_other_chat_at_once_and_release_restores_it() {
        let mut graph = FakeGraph::new();
        let named = |n: &str| StreamProps {
            name: Some(n.into()),
            ..StreamProps::default()
        };
        let discord = graph.add_stream(Direction::Capture, props("discord"), 1.0, false);
        let mumble = graph.add_stream(Direction::Capture, named("Mumble"), 1.0, false);
        let mut d = Daemon::new(graph, config(), None);
        d.step(50);
        // Default target is discord, so mumble's microphone starts muted.
        assert!(d.runtime().graph().stream(mumble).unwrap().muted);
        assert!(!d.runtime().graph().stream(discord).unwrap().muted);

        d.hotkey(&KeyEvent::Pressed("talk-mumble".into()), 100);
        assert!(
            d.runtime().graph().stream(discord).unwrap().muted,
            "no tick needed"
        );
        assert!(!d.runtime().graph().stream(mumble).unwrap().muted);

        d.hotkey(&KeyEvent::Released("talk-mumble".into()), 200);
        assert!(!d.runtime().graph().stream(discord).unwrap().muted);
        assert!(d.runtime().graph().stream(mumble).unwrap().muted);
    }

    #[test]
    fn a_state_file_from_a_crashed_run_is_repaired_at_start() {
        let path = temp_state("repair");
        // The dead run left music lowered to 0.2 from 1.0.
        let mut crashed = State::default();
        crashed.lowered.push(pam_engine::AppVolume {
            app: "music".into(),
            base: 1.0,
            last_applied: 0.2,
        });
        files::save_state(&path, &crashed).unwrap();

        let mut graph = FakeGraph::new();
        let music = graph.add_stream(Direction::Playback, props("spotify"), 0.2, false);
        let mut d = Daemon::new(graph, config(), Some(path.clone()));
        for n in 1..10 {
            d.step(n * 50);
        }
        assert!((d.runtime().graph().stream(music).unwrap().volume - 1.0).abs() < 0.01);
        assert!(files::load_state(&path).is_empty(), "A1: file cleared");
        assert!(snapshot(&d).is_empty());
    }

    /// Duck music with a rule that matches `binary`, then reload with rules for `other`.
    fn reload_rig(name: &str) -> (Daemon<FakeGraph>, PathBuf, pam_engine::StreamId) {
        let dir = std::env::temp_dir().join(format!("pamd-reload-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        std::fs::write(&file, pam_config::DEFAULT_TOML).unwrap();
        let mut graph = FakeGraph::new();
        let player = graph.add_stream(Direction::Playback, props("someplayer"), 0.8, false);
        let d = Daemon::new(graph, config(), None);
        (d, file, player)
    }

    #[test]
    fn an_edited_config_file_takes_effect_without_a_restart() {
        let (mut d, file, player) = reload_rig("edit");
        let mumble = d.runtime().graph().add_stream(
            Direction::Playback,
            StreamProps {
                name: Some("Mumble".into()),
                ..StreamProps::default()
            },
            1.0,
            false,
        );
        d.runtime().graph().level(mumble, 0.5);
        let mut now = 0;
        let mut run = |d: &mut Daemon<FakeGraph>, ms: u64| {
            for _ in 0..ms / 50 {
                now += 50;
                d.step(now);
            }
            now
        };
        run(&mut d, 1000);
        let volume = |d: &mut Daemon<FakeGraph>| d.runtime().graph().stream(player).unwrap().volume;
        assert!(
            (volume(&mut d) - 0.8).abs() < 0.01,
            "no rule matches it yet"
        );

        let edited = pam_config::DEFAULT_TOML.replace("spotify|vlc", "someplayer");
        assert_ne!(
            edited,
            pam_config::DEFAULT_TOML,
            "the edit changed the music rule"
        );
        std::fs::write(&file, edited).unwrap();
        let at = run(&mut d, 0);
        d.reload(&file, at);
        run(&mut d, 1000);
        assert!(
            (volume(&mut d) - 0.8 * 0.20).abs() < 0.02,
            "the player is now music, ducked under Mumble"
        );
    }

    #[test]
    fn a_broken_edit_keeps_the_running_config() {
        let (mut d, file, _) = reload_rig("broken");
        let before = d.config.clone();
        std::fs::write(&file, "version = 1\nactive_profile = \n").unwrap();
        d.reload(&file, 100);
        assert_eq!(d.config, before);
    }

    #[test]
    fn a_deleted_config_file_keeps_the_running_config() {
        let (mut d, file, _) = reload_rig("deleted");
        let before = d.config.clone();
        std::fs::remove_file(&file).unwrap();
        d.reload(&file, 100);
        assert_eq!(d.config, before);
    }
}
