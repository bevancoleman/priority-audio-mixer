//! Runs the real `pamd` against the real audio server. Ignored by default:
//! `cargo test -p pamd -- --ignored --test-threads=1`
//!
//! Everything plays into a throw-away null sink, so nothing is audible, and the config matches
//! only the test streams, so no real app is touched.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use pam_engine::StreamId;
use pam_graph::{Graph, GraphEvent};
use pam_pulse::PulseGraph;

const CONFIG: &str = r#"
version = 1
active_profile = "e2e"

[[apps]]
id = "chat"
label = "Chat"
role = "chat"
match = [{ name = "pam-e2e-chat" }]

[[apps]]
id = "music"
label = "Music"
role = "media"
match = [{ name = "pam-e2e-music" }]

[[profiles]]
id = "e2e"
label = "E2E"
default_target = "chat"
priority = ["chat"]
duck = { chat = 0.35, game = 0.30, media = 0.20 }
"#;

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct NullSink(String);
impl NullSink {
    fn load() -> Self {
        let out = Command::new("pactl")
            .args(["load-module", "module-null-sink", "sink_name=pam_e2e_sink"])
            .output()
            .unwrap();
        assert!(out.status.success());
        Self(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }
}
impl Drop for NullSink {
    fn drop(&mut self) {
        let _ = Command::new("pactl")
            .args(["unload-module", &self.0])
            .status();
    }
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pamd-e2e-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn tone(dir: &Path) -> PathBuf {
    let path = dir.join("tone.raw");
    let mut bytes = Vec::new();
    for n in 0..48_000 * 20 {
        let v = (f64::from(n) * 440.0 * std::f64::consts::TAU / 48_000.0).sin() * 0.5;
        #[allow(clippy::cast_possible_truncation)]
        let s = (v * f64::from(i16::MAX)) as i16;
        bytes.extend_from_slice(&s.to_le_bytes());
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(&path, bytes).unwrap();
    path
}

fn play(app: &str, file: &str) -> Kill {
    Kill(
        Command::new("pw-cat")
            .args([
                "-p",
                "--raw",
                "--format",
                "s16",
                "--rate",
                "48000",
                "--channels",
                "2",
            ])
            .args(["--target", "pam_e2e_sink", "-P"])
            .arg(format!("{{ application.name = {app} }}"))
            .arg(file)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

/// Watch the server for a stream named `name` and read its volume.
struct Watch {
    g: PulseGraph,
    id: Option<StreamId>,
    name: &'static str,
}

impl Watch {
    fn new(name: &'static str) -> Self {
        Self {
            g: PulseGraph::connect("pam-e2e-watch").unwrap(),
            id: None,
            name,
        }
    }

    fn volume(&mut self) -> Option<f32> {
        for e in self.g.poll_events() {
            match e {
                GraphEvent::Added(i) if i.props.name.as_deref() == Some(self.name) => {
                    self.id = Some(i.id);
                }
                GraphEvent::Removed(i) if Some(i) == self.id => self.id = None,
                _ => {}
            }
        }
        self.id.and_then(|id| self.g.read_volume(id).ok())
    }

    /// Put the stream at a known volume. `WirePlumber` remembers an app's last volume by name
    /// and restores it, so a stream can start at whatever an earlier run left behind.
    fn set(&mut self, volume: f32) {
        self.volume();
        if let Some(id) = self.id {
            self.g.set_volume(id, volume).unwrap();
        }
    }

    fn wait_for(&mut self, what: &str, secs: u64, ok: impl Fn(f32) -> bool) {
        let end = Instant::now() + Duration::from_secs(secs);
        let mut last = None;
        while Instant::now() < end {
            last = self.volume();
            if last.is_some_and(&ok) {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("{what}: last volume seen {last:?}");
    }
}

fn pamd(dir: &Path) -> Kill {
    std::fs::write(dir.join("config.toml"), CONFIG).unwrap();
    Kill(
        Command::new(env!("CARGO_BIN_EXE_pamd"))
            .arg("--config")
            .arg(dir.join("config.toml"))
            .arg("--state")
            .arg(dir.join("state.json"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    )
}

#[test]
#[ignore = "needs a running PipeWire with pipewire-pulse"]
fn speech_ducks_music_then_releases_and_sigterm_restores() {
    let dir = scratch("duck");
    let _sink = NullSink::load();
    let mut music_watch = Watch::new("pam-e2e-music");
    let _music = play("pam-e2e-music", "/dev/zero");
    music_watch.wait_for("music appears", 5, |_| true);
    std::thread::sleep(Duration::from_millis(500)); // let the remembered volume land first
    music_watch.set(1.0);
    music_watch.wait_for("music is at full volume", 5, |v| v > 0.97);

    let mut daemon = pamd(&dir);
    std::thread::sleep(Duration::from_millis(800));

    // The chat starts talking: music must go down to 20%.
    let chat = play("pam-e2e-chat", tone(&dir).to_str().unwrap());
    music_watch.wait_for("music is ducked to about 0.2", 6, |v| {
        (v - 0.2).abs() < 0.03
    });

    // The chat stops: after hold and release, music is back at full volume.
    drop(chat);
    music_watch.wait_for("music returns to full volume", 6, |v| v > 0.97);

    // Talk again, then stop the daemon while music is ducked: SIGTERM must restore it.
    let _chat = play("pam-e2e-chat", tone(&dir).to_str().unwrap());
    music_watch.wait_for("music is ducked again", 6, |v| (v - 0.2).abs() < 0.03);
    assert!(
        std::fs::read_to_string(dir.join("state.json"))
            .unwrap()
            .contains("music"),
        "the state file records the lowered app"
    );
    let pid = daemon.0.id().to_string();
    assert!(
        Command::new("kill")
            .args(["-TERM", &pid])
            .status()
            .unwrap()
            .success()
    );
    daemon.0.wait().unwrap();
    music_watch.wait_for("SIGTERM restores music", 3, |v| v > 0.97);
    let state = std::fs::read_to_string(dir.join("state.json")).unwrap();
    assert!(
        !state.contains("music"),
        "state file is empty after a clean stop: {state}"
    );
}

#[test]
#[ignore = "needs a running PipeWire with pipewire-pulse"]
fn sigkill_leaves_music_lowered_and_the_next_run_repairs_it() {
    let dir = scratch("crash");
    let _sink = NullSink::load();
    let mut music_watch = Watch::new("pam-e2e-music");
    let _music = play("pam-e2e-music", "/dev/zero");
    music_watch.wait_for("music appears", 5, |_| true);
    std::thread::sleep(Duration::from_millis(500)); // let the remembered volume land first
    music_watch.set(1.0);
    music_watch.wait_for("music is at full volume", 5, |v| v > 0.97);

    let mut first = pamd(&dir);
    std::thread::sleep(Duration::from_millis(800));
    let chat = play("pam-e2e-chat", tone(&dir).to_str().unwrap());
    music_watch.wait_for("music is ducked", 6, |v| (v - 0.2).abs() < 0.03);

    // Crash: no chance to restore.
    first.0.kill().unwrap();
    first.0.wait().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let v = music_watch.volume().unwrap();
    assert!((v - 0.2).abs() < 0.03, "still lowered after the crash: {v}");

    // The chat has gone quiet by the time the successor starts.
    drop(chat);
    let _second = pamd(&dir);
    music_watch.wait_for("the successor restores music to its base", 6, |v| v > 0.97);
}
