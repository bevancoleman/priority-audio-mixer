//! The D-Bus face of the daemon (`docs/design.md`, "Daemon D-Bus interface").
//!
//! The interface object owns nothing. Each call becomes a [`Request`] sent to the daemon loop,
//! which is the only owner of the runtime, so a client can never race the audio logic.

use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{mpsc::UnboundedSender, oneshot};
use zbus::{
    connection, fdo, interface,
    object_server::{InterfaceRef, SignalEmitter},
};

pub use pam_runtime::ipc::BUS_NAME as NAME;
use pam_runtime::ipc::OBJECT_PATH as PATH;

/// A call from a client, for the daemon loop to answer.
#[derive(Debug)]
pub enum Request {
    /// The status snapshot, as JSON.
    GetState(oneshot::Sender<String>),
    /// The config in force, as TOML.
    GetConfig(oneshot::Sender<String>),
    /// Switch the active profile, and save the choice. Replies whether such a profile exists.
    SetProfile(String, oneshot::Sender<bool>),
    /// Change one setting of a profile and save it: profile, key, value.
    SetProfileField(String, String, String, oneshot::Sender<Result<(), String>>),
    /// Add a profile with ordinary settings, from a name. Replies with its id.
    AddProfile(String, oneshot::Sender<Result<String, String>>),
    /// Copy a profile (id) under a new name. Replies with the new id.
    CloneProfile(String, String, oneshot::Sender<Result<String, String>>),
    /// Change a profile's display name: id, name.
    RenameProfile(String, String, oneshot::Sender<Result<(), String>>),
    /// Delete a profile (id).
    DeleteProfile(String, oneshot::Sender<Result<(), String>>),
    RemoveApp(String, oneshot::Sender<Result<(), String>>),
    /// Unmute a chat's microphone streams, whoever muted them (the chat's id). Replies with how
    /// many there were.
    UnmuteMicrophone(String, oneshot::Sender<Result<u32, String>>),
    /// Put a profile's chats in this order, highest first: profile, chat ids.
    SetPriority(String, Vec<String>, oneshot::Sender<Result<(), String>>),
    /// Change a hotkey: its id and its fields as JSON (see `HotkeyForm`).
    EditHotkey(String, String, oneshot::Sender<Result<(), String>>),
    /// Add a hotkey from its fields as JSON. Replies with its id.
    AddHotkey(String, oneshot::Sender<Result<String, String>>),
    /// Remove a hotkey by id.
    RemoveHotkey(String, oneshot::Sender<Result<(), String>>),
    /// Stop listing a program as an "other app" (or list it again): its key, and whether to ignore.
    Ignore(String, bool, oneshot::Sender<Result<(), String>>),
    /// Change the microphone cue: `enabled` or `volume`, and the new value as text.
    SetCues(String, String, oneshot::Sender<Result<(), String>>),
    /// Set the chat a profile talks to by default: profile, chat id.
    SetDefaultTarget(String, String, oneshot::Sender<Result<(), String>>),
    /// Have a profile leave an app alone, or stop: profile, app id, whether to leave it alone.
    LeaveAlone(String, String, bool, oneshot::Sender<Result<(), String>>),
    /// Set an app's own volume (1.0 is 100%): its id and the volume.
    SetVolume(String, f64, oneshot::Sender<Result<(), String>>),
    /// Add an app: label, role (`chat`, `game` or `media`), program binary, stream name and
    /// Flatpak app id (each may be empty). Replies with its id.
    AddApp(
        String,
        String,
        String,
        String,
        String,
        oneshot::Sender<Result<String, String>>,
    ),
    /// Change an app: id, then label, role, program binary, stream name and Flatpak app id. An
    /// empty label or role stays as it is, and so does the way it is recognised when all three of
    /// binary, name and Flatpak id are empty.
    EditApp(
        String,
        String,
        String,
        String,
        String,
        String,
        oneshot::Sender<Result<(), String>>,
    ),
    /// Pause or resume ducking.
    SetPaused(bool, oneshot::Sender<()>),
    /// The findings of the setup checks, as JSON.
    GetFindings(oneshot::Sender<String>),
    /// Run the setup checks now.
    RunChecks(oneshot::Sender<()>),
    /// Start (or renew) or stop the `Levels` signal.
    WatchLevels(bool, oneshot::Sender<()>),
    /// The log lines newer than a sequence number, at least as serious as a level, as JSON.
    GetLog(u64, String, oneshot::Sender<String>),
    /// Start (or renew) or stop the `LogLines` signal.
    WatchLog(bool, oneshot::Sender<()>),
}

impl Request {
    /// Whether the setup checks could come out differently after this request, so they should be
    /// run again. Not for reading, watching or moving a volume: the checks open every input
    /// device, which holds the daemon up for a couple of hundred milliseconds, and the window
    /// asks for the status four times a second and sends a volume for every step of a drag.
    #[must_use]
    pub const fn affects_checks(&self) -> bool {
        !matches!(
            self,
            Self::GetState(..)
                | Self::GetConfig(..)
                | Self::GetFindings(..)
                | Self::GetLog(..)
                | Self::WatchLevels(..)
                | Self::WatchLog(..)
                | Self::SetVolume(..)
        )
    }
}

/// The few values that are D-Bus properties. Clients cache properties and learn of changes from
/// `PropertiesChanged`, so the daemon publishes them as they change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    /// The profile in effect.
    pub profile: String,
    /// The chat that has the microphone.
    pub talk_target: String,
    /// Ducking is paused.
    pub paused: bool,
    /// The most severe setup finding: `ok`, `info`, `warn` or `error`.
    pub worst: String,
}

impl From<&pam_runtime::Status> for Summary {
    fn from(s: &pam_runtime::Status) -> Self {
        Self {
            profile: s.profile.clone(),
            talk_target: s.talk_target.clone(),
            paused: s.paused,
            worst: String::new(),
        }
    }
}

/// The object served at [`PATH`].
pub struct Control {
    tx: UnboundedSender<Request>,
    summary: Arc<Mutex<Summary>>,
}

/// Keeps the properties current and tells clients when one changes.
#[derive(Clone)]
pub struct Publisher {
    summary: Arc<Mutex<Summary>>,
    iface: Option<InterfaceRef<Control>>,
}

impl Publisher {
    /// A publisher with nobody to tell, for when there is no bus.
    #[must_use]
    pub fn none() -> Self {
        Self {
            summary: Arc::default(),
            iface: None,
        }
    }

    /// Send the `FindingsChanged` signal.
    pub async fn findings(&self, findings: &[pam_checks::Finding]) {
        if let Some(iface) = &self.iface {
            let json = serde_json::to_string(findings).unwrap_or_default();
            let _ = Control::findings_changed(iface.signal_emitter(), json).await;
        }
    }

    /// Send the `LogLines` signal.
    pub async fn log_lines(&self, lines: &[crate::logbuf::LogLine]) {
        if let Some(iface) = &self.iface {
            let json = serde_json::to_string(lines).unwrap_or_default();
            let _ = Control::log_lines(iface.signal_emitter(), json).await;
        }
    }

    /// Send the `MicLevel` signal.
    pub async fn mic_level(&self, peak: f64) {
        if let Some(iface) = &self.iface {
            let _ = Control::mic_level(iface.signal_emitter(), peak).await;
        }
    }

    /// Send the `Levels` signal.
    pub async fn levels(&self, peaks: Vec<(String, f64)>) {
        if let Some(iface) = &self.iface {
            let _ = Control::levels(iface.signal_emitter(), peaks).await;
        }
    }

    /// Record `now`, and announce whatever differs from before.
    pub async fn publish(&self, now: Summary) {
        let before = {
            let mut cell = self.summary.lock().unwrap_or_else(PoisonError::into_inner);
            if *cell == now {
                return;
            }
            std::mem::replace(&mut *cell, now.clone())
        };
        let Some(iface) = &self.iface else { return };
        let (control, emitter) = (iface.get().await, iface.signal_emitter());
        if before.profile != now.profile {
            let _ = control.active_profile_changed(emitter).await;
        }
        if before.talk_target != now.talk_target {
            let _ = control.talk_target_changed(emitter).await;
        }
        if before.paused != now.paused {
            let _ = control.paused_changed(emitter).await;
        }
        if before.worst != now.worst {
            let _ = control.worst_severity_changed(emitter).await;
        }
    }
}

impl Control {
    async fn ask<T>(&self, make: impl FnOnce(oneshot::Sender<T>) -> Request) -> fdo::Result<T> {
        let (reply, answer) = oneshot::channel();
        self.tx
            .send(make(reply))
            .map_err(|_| fdo::Error::Failed("the daemon is shutting down".into()))?;
        answer
            .await
            .map_err(|_| fdo::Error::Failed("the daemon is shutting down".into()))
    }

    fn summary(&self) -> Summary {
        self.summary
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[interface(name = "io.github.bevancoleman.PriorityAudioMixer1.Control")] // = ipc::INTERFACE
impl Control {
    /// The full status as JSON text (`pam_runtime::Status`).
    async fn get_state(&self) -> fdo::Result<String> {
        self.ask(Request::GetState).await
    }

    /// The config in force, as TOML.
    async fn get_config(&self) -> fdo::Result<String> {
        self.ask(Request::GetConfig).await
    }

    /// Switch the active profile.
    async fn set_profile(&self, name: String) -> fdo::Result<()> {
        let known = self.ask(|r| Request::SetProfile(name.clone(), r)).await?;
        if known {
            Ok(())
        } else {
            Err(fdo::Error::InvalidArgs(format!("no profile `{name}`")))
        }
    }

    /// Change a setting of a profile (for example `speech_start`, `hold_ms`, `duck.media`) and
    /// save it to the config file. Takes effect at once.
    async fn set_profile_field(
        &self,
        profile: String,
        key: String,
        value: String,
    ) -> fdo::Result<()> {
        self.ask(|r| Request::SetProfileField(profile, key, value, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Add a profile with ordinary settings and return its id. Switch to it with `SetProfile`.
    async fn add_profile(&self, name: String) -> fdo::Result<String> {
        self.ask(|r| Request::AddProfile(name, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Copy a profile under a new name and return the new id.
    async fn clone_profile(&self, source: String, name: String) -> fdo::Result<String> {
        self.ask(|r| Request::CloneProfile(source, name, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Change a profile's display name. Its id stays the same.
    async fn rename_profile(&self, profile: String, name: String) -> fdo::Result<()> {
        self.ask(|r| Request::RenameProfile(profile, name, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Delete a profile. Refused for the last one and while a hotkey switches to it. If it
    /// was the active one another becomes active.
    async fn delete_profile(&self, profile: String) -> fdo::Result<()> {
        self.ask(|r| Request::DeleteProfile(profile, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Remove an app from the config. Refused while a profile sends the microphone to it by
    /// default or a hotkey talks to it. A chat also leaves every priority list.
    async fn remove_app(&self, app: String) -> fdo::Result<()> {
        self.ask(|r| Request::RemoveApp(app, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Unmute the microphone streams of a chat, whoever muted them. Returns how many it unmuted.
    /// For the "muted by something else" warning, whose button calls this.
    async fn unmute_microphone(&self, chat: String) -> fdo::Result<u32> {
        self.ask(|r| Request::UnmuteMicrophone(chat, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Put the chats of a profile in this order, highest priority first. The list must name
    /// every chat once.
    async fn set_priority(&self, profile: String, order: Vec<String>) -> fdo::Result<()> {
        self.ask(|r| Request::SetPriority(profile, order, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Change a hotkey. `form_json` is `{"label", "mode", "trigger", "kind", "target", "rpc"}`:
    /// mode is `hold` or `toggle`, kind is `talk-to`, `mute-all` or `profile`, and target is a
    /// chat id or a profile id. The change takes effect at once, including re-registering keys.
    async fn edit_hotkey(&self, id: String, form_json: String) -> fdo::Result<()> {
        self.ask(|r| Request::EditHotkey(id, form_json, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Add a hotkey, with the same fields as `EditHotkey`. Returns its id.
    async fn add_hotkey(&self, form_json: String) -> fdo::Result<String> {
        self.ask(|r| Request::AddHotkey(form_json, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Remove a hotkey.
    async fn remove_hotkey(&self, id: String) -> fdo::Result<()> {
        self.ask(|r| Request::RemoveHotkey(id, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Stop listing a program among the other apps playing sound (`ignore` true), or list it
    /// again. `key` is the one the daemon lists it under.
    async fn ignore_program(&self, key: String, ignore: bool) -> fdo::Result<()> {
        self.ask(|r| Request::Ignore(key, ignore, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Change a setting of the beep that says where the microphone went: `enabled` or `volume`.
    async fn set_cues(&self, key: String, value: String) -> fdo::Result<()> {
        self.ask(|r| Request::SetCues(key, value, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Have a profile leave an app alone (never turn it down), or stop doing so.
    async fn leave_alone(&self, profile: String, app: String, leave: bool) -> fdo::Result<()> {
        self.ask(|r| Request::LeaveAlone(profile, app, leave, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Set an app's own volume, from 0 to 1, as a volume mixer would.
    async fn set_volume(&self, app: String, volume: f64) -> fdo::Result<()> {
        self.ask(|r| Request::SetVolume(app, volume, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Set the chat the microphone goes to by default in a profile.
    async fn set_default_target(&self, profile: String, chat: String) -> fdo::Result<()> {
        self.ask(|r| Request::SetDefaultTarget(profile, chat, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Add an app that no rule claims yet, recognised by its exact program `binary` or, if that
    /// is empty, its stream `name`; a sandboxed program is recognised by its Flatpak app id first.
    /// `role` is `chat`, `game` or `media`. A chat joins the end of
    /// every profile's priority list. Returns the new app's id.
    async fn add_app(
        &self,
        label: String,
        role: String,
        binary: String,
        name: String,
        flatpak: String,
    ) -> fdo::Result<String> {
        self.ask(|r| Request::AddApp(label, role, binary, name, flatpak, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// Change an app. An empty `label` or `role` leaves it as it is. To recognise it another way,
    /// give a Flatpak app id, a program `binary` or a stream `name` (the first one given wins);
    /// with all three empty the way it is recognised stays. Moving a chat to another role is
    /// refused while a profile sends the microphone to it by default or a hotkey talks to it.
    async fn edit_app(
        &self,
        app: String,
        label: String,
        role: String,
        binary: String,
        name: String,
        flatpak: String,
    ) -> fdo::Result<()> {
        self.ask(|r| Request::EditApp(app, label, role, binary, name, flatpak, r))
            .await?
            .map_err(fdo::Error::InvalidArgs)
    }

    /// The results of the setup checks, as JSON (`pam_checks::Finding`).
    async fn get_findings(&self) -> fdo::Result<String> {
        self.ask(Request::GetFindings).await
    }

    /// Run the setup checks now. `FindingsChanged` follows if anything is different.
    async fn run_checks(&self) -> fdo::Result<()> {
        self.ask(Request::RunChecks).await
    }

    /// The findings changed: all of them, as JSON.
    #[zbus(signal)]
    async fn findings_changed(emitter: &SignalEmitter<'_>, findings: String) -> zbus::Result<()>;

    /// Ask for the `Levels` signal, about ten times a second. It stops 30 seconds after the last
    /// call with `true`, so a client that vanishes does not leave it running: renew it while
    /// the meter is on screen. `false` stops it now.
    async fn watch_levels(&self, on: bool) -> fdo::Result<()> {
        self.ask(|r| Request::WatchLevels(on, r)).await
    }

    /// The daemon's recent log lines newer than `after` (a `seq`, 0 for all that are kept, at
    /// most 1000), at least as serious as `min_level` (`error`, `warn`, `info` or `debug`), as a
    /// JSON array of `{seq, time_ms, level, text}`. `time_ms` is UTC.
    async fn get_log(&self, after: u64, min_level: String) -> fdo::Result<String> {
        self.ask(|r| Request::GetLog(after, min_level, r)).await
    }

    /// Ask for the `LogLines` signal. Like `WatchLevels`: it stops 30 seconds after the last
    /// call with `true`, so renew it while the log is on screen.
    async fn watch_log(&self, on: bool) -> fdo::Result<()> {
        self.ask(|r| Request::WatchLog(on, r)).await
    }

    /// New log lines, as a JSON array like the one `GetLog` returns. Only while watched.
    #[zbus(signal)]
    async fn log_lines(emitter: &SignalEmitter<'_>, lines: String) -> zbus::Result<()>;

    /// The peak level of each chat, as the speech detector sees it (0 to 1).
    #[zbus(signal)]
    async fn levels(emitter: &SignalEmitter<'_>, peaks: Vec<(String, f64)>) -> zbus::Result<()>;

    /// The peak level of the microphone (0 to 1), sent with `Levels` while someone is watching.
    /// It is your own voice, where `Levels` is what the chats play to you.
    #[zbus(signal)]
    async fn mic_level(emitter: &SignalEmitter<'_>, peak: f64) -> zbus::Result<()>;

    /// Pause ducking (and put volumes back) or resume it.
    async fn set_paused(&self, paused: bool) -> fdo::Result<()> {
        self.ask(|r| Request::SetPaused(paused, r)).await
    }

    #[zbus(property)]
    #[allow(clippy::unused_self)] // the interface macro needs a method
    fn version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_owned()
    }

    #[zbus(property)]
    fn active_profile(&self) -> String {
        self.summary().profile
    }

    #[zbus(property)]
    fn talk_target(&self) -> String {
        self.summary().talk_target
    }

    #[zbus(property)]
    fn paused(&self) -> bool {
        self.summary().paused
    }

    #[zbus(property)]
    fn worst_severity(&self) -> String {
        self.summary().worst
    }
}

/// Why the daemon could not take its place on the bus.
#[derive(Debug)]
pub enum ServeError {
    /// Another `pamd` already owns the name.
    AlreadyRunning,
    /// No session bus, or it refused us. The daemon can still duck without it.
    Unavailable(String),
}

/// Take [`NAME`] on `builder`'s bus and serve the control object. Keep the result alive.
///
/// # Errors
/// [`ServeError::AlreadyRunning`] if another daemon has the name.
pub async fn serve(
    builder: connection::Builder<'_>,
    tx: UnboundedSender<Request>,
) -> Result<(zbus::Connection, Publisher), ServeError> {
    let summary = Arc::new(Mutex::new(Summary::default()));
    let runner = crate::runner::Runner { tx: tx.clone() };
    let control = Control {
        tx,
        summary: Arc::clone(&summary),
    };
    let unavailable = |e: zbus::Error| match e {
        zbus::Error::NameTaken => ServeError::AlreadyRunning,
        other => ServeError::Unavailable(other.to_string()),
    };
    // By default zbus lets a newcomer take the name over. Two daemons would fight over every
    // volume, so the second must be refused instead.
    let conn = builder
        .allow_name_replacements(false)
        .replace_existing_names(false)
        .name(NAME)
        .serve_at(PATH, control)
        .serve_at(crate::runner::PATH, runner)
        .build()
        .await
        .map_err(unavailable)?;
    let iface = conn
        .object_server()
        .interface::<_, Control>(PATH)
        .await
        .map_err(unavailable)?;
    Ok((
        conn,
        Publisher {
            summary,
            iface: Some(iface),
        },
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn reading_and_moving_a_volume_do_not_run_the_checks_again() {
        use super::*;
        let text = || oneshot::channel().0;
        assert!(!Request::GetState(text()).affects_checks());
        let volume = Request::SetVolume("game".into(), 0.5, oneshot::channel().0);
        assert!(!volume.affects_checks());
        assert!(Request::RunChecks(oneshot::channel().0).affects_checks());
    }

    use std::{
        io::{BufRead, BufReader},
        process::{Child, Command, Stdio},
    };

    use futures_util::StreamExt;
    use pam_graph::fake::FakeGraph;
    use zbus::Proxy;

    use super::*;
    use crate::{daemon::Daemon, files};

    /// What `Match` returns.
    type Found = Vec<(
        String,
        String,
        String,
        i32,
        f64,
        std::collections::HashMap<String, zbus::OwnedVariant>,
    )>;

    /// A private session bus that dies with the test, so nothing touches the user's own bus.
    struct PrivateBus {
        child: Child,
        address: String,
    }

    impl PrivateBus {
        fn start() -> Option<Self> {
            let mut child = Command::new("dbus-daemon")
                .args(["--session", "--nofork", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .ok()?;
            let mut address = String::new();
            BufReader::new(child.stdout.take()?)
                .read_line(&mut address)
                .ok()?;
            Some(Self {
                child,
                address: address.trim().to_owned(),
            })
        }

        fn builder(&self) -> connection::Builder<'static> {
            connection::Builder::address(self.address.as_str())
        }
    }

    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[tokio::test]
    async fn a_client_can_read_the_state_switch_profile_and_pause() {
        let Some(bus) = PrivateBus::start() else {
            eprintln!("skipped: dbus-daemon is not installed");
            return;
        };
        let config = files::parse_config(pam_config::DEFAULT_TOML).unwrap();
        let mut daemon = Daemon::new(FakeGraph::new(), config, None);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (_server, publisher) = serve(bus.builder(), tx).await.expect("the name is free");
        let publisher_for_signals = publisher.clone();
        tokio::spawn(async move {
            publisher.publish(Summary::from(&daemon.status(0))).await;
            while let Some(request) = rx.recv().await {
                daemon.request(request, 0);
                publisher.publish(Summary::from(&daemon.status(0))).await;
            }
        });
        // Let the first publish land before the client reads.
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        let client = bus.builder().build().await.unwrap();
        let proxy = Proxy::new(&client, NAME, PATH, pam_runtime::ipc::INTERFACE)
            .await
            .unwrap();

        let state: String = proxy.call("GetState", &()).await.unwrap();
        let state: pam_runtime::Status = serde_json::from_str(&state).unwrap();
        assert_eq!(state.profile, "ops");
        assert!(!state.paused);
        assert!(state.apps.iter().any(|a| a.id == "mumble"));

        let config: String = proxy.call("GetConfig", &()).await.unwrap();
        assert!(config.contains("active_profile"));

        proxy
            .call::<_, _, ()>("SetProfile", &("casual",))
            .await
            .unwrap();
        let profile: String = proxy.get_property("ActiveProfile").await.unwrap();
        assert_eq!(profile, "casual");
        let bad = proxy.call::<_, _, ()>("SetProfile", &("nope",)).await;
        assert!(
            bad.is_err(),
            "an unknown profile is an error, not a silent no-op"
        );

        proxy.call::<_, _, ()>("SetPaused", &(true,)).await.unwrap();
        assert!(proxy.get_property::<bool>("Paused").await.unwrap());
        let version: String = proxy.get_property("Version").await.unwrap();
        assert_eq!(version, env!("CARGO_PKG_VERSION"));
        let target: String = proxy.get_property("TalkTarget").await.unwrap();
        assert_eq!(target, "discord");

        let findings: String = proxy.call("GetFindings", &()).await.unwrap();
        let findings: Vec<pam_checks::Finding> = serde_json::from_str(&findings).unwrap();
        assert!(findings.iter().any(|f| f.id == "S1"), "{findings:?}");
        proxy.call::<_, _, ()>("RunChecks", &()).await.unwrap();
        let worst: String = proxy.get_property("WorstSeverity").await.unwrap();
        assert!(["", "ok", "info", "warn", "error"].contains(&worst.as_str()));

        // Levels arrive as a signal once the daemon publishes them.
        let mut signals = proxy.receive_signal("Levels").await.unwrap();
        proxy
            .call::<_, _, ()>("WatchLevels", &(true,))
            .await
            .unwrap();
        publisher_for_signals
            .levels(vec![("mumble".into(), 0.19)])
            .await;
        let message = tokio::time::timeout(std::time::Duration::from_secs(3), signals.next())
            .await
            .expect("a Levels signal")
            .unwrap();
        let (peaks,): (Vec<(String, f64)>,) = message.body().deserialize().unwrap();
        assert_eq!(peaks, vec![("mumble".to_owned(), 0.19)]);

        // A second daemon on the same bus is refused rather than fighting over the volumes.
        let (tx2, _rx2) = tokio::sync::mpsc::unbounded_channel();
        let second = serve(bus.builder(), tx2).await.err();
        assert!(
            matches!(second, Some(ServeError::AlreadyRunning)),
            "got {second:?}"
        );
    }

    /// A daemon with a config file to save to, served on a private bus, and a client for it.
    /// `None` where `dbus-daemon` is not installed.
    async fn serve_saved(name: &str) -> Option<(PrivateBus, zbus::Connection, std::path::PathBuf)> {
        let bus = PrivateBus::start()?;
        let dir = std::env::temp_dir().join(format!("pamd-dbus-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        std::fs::write(&file, pam_config::DEFAULT_TOML).unwrap();
        let config = files::parse_config(pam_config::DEFAULT_TOML).unwrap();
        let mut daemon =
            Daemon::new(FakeGraph::new(), config, None).with_config_path(Some(file.clone()));
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (server, publisher) = serve(bus.builder(), tx).await.expect("the name is free");
        tokio::spawn(async move {
            let _server = server;
            publisher.publish(Summary::from(&daemon.status(0))).await;
            let mut ms = 0;
            while let Some(request) = rx.recv().await {
                ms += 100;
                daemon.request(request, ms);
                publisher.publish(Summary::from(&daemon.status(ms))).await;
            }
        });
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let client = bus.builder().build().await.unwrap();
        Some((bus, client, file))
    }

    /// A served daemon and a client for it, with the way to read its state and config back.
    struct Rig {
        _bus: PrivateBus,
        proxy: Proxy<'static>,
        file: std::path::PathBuf,
    }

    impl Rig {
        async fn new(name: &str) -> Option<Self> {
            let Some((bus, client, file)) = serve_saved(name).await else {
                eprintln!("skipped: dbus-daemon is not installed");
                return None;
            };
            let proxy = Proxy::new(&client, NAME, PATH, pam_runtime::ipc::INTERFACE)
                .await
                .unwrap();
            Some(Self {
                _bus: bus,
                proxy,
                file,
            })
        }

        async fn state(&self) -> pam_runtime::Status {
            let text: String = self.proxy.call("GetState", &()).await.unwrap();
            serde_json::from_str(&text).unwrap()
        }

        async fn config(&self) -> String {
            self.proxy.call("GetConfig", &()).await.unwrap()
        }
    }

    #[tokio::test]
    async fn settings_and_profiles_are_saved_and_bad_ones_refused() {
        let Some(rig) = Rig::new("settings_and").await else {
            return;
        };
        let proxy = &rig.proxy;
        // A setting, saved to the file, and a bad one refused.
        proxy
            .call::<_, _, ()>("SetProfileField", &("ops", "hold_ms", "700"))
            .await
            .unwrap();
        assert!(rig.config().await.contains("hold_ms = 700"));
        assert!(
            std::fs::read_to_string(&rig.file)
                .unwrap()
                .contains("hold_ms = 700")
        );
        assert!(
            proxy
                .call::<_, _, ()>("SetProfileField", &("ops", "no_such_setting", "1"))
                .await
                .is_err()
        );

        // Profiles: add, clone, rename, delete.
        let night: String = proxy.call("AddProfile", &("Night",)).await.unwrap();
        let copy: String = proxy
            .call("CloneProfile", &("ops", "Night copy"))
            .await
            .unwrap();
        assert_ne!(night, copy);
        proxy
            .call::<_, _, ()>("RenameProfile", &(night.as_str(), "Late"))
            .await
            .unwrap();
        assert!(rig.config().await.contains("Late"));
        proxy
            .call::<_, _, ()>("DeleteProfile", &(copy.as_str(),))
            .await
            .unwrap();
        assert!(
            proxy
                .call::<_, _, ()>("DeleteProfile", &("no-such-profile",))
                .await
                .is_err()
        );
        assert!(
            proxy
                .call::<_, _, String>("CloneProfile", &("no-such-profile", "x"))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn priority_target_and_leave_alone_are_checked_against_the_config() {
        let Some(rig) = Rig::new("priority_tar").await else {
            return;
        };
        let proxy = &rig.proxy;
        // The priority order, the microphone's default target, and leaving an app alone.
        let order = vec!["discord".to_owned(), "mumble".to_owned()];
        proxy
            .call::<_, _, ()>("SetPriority", &("ops", order.clone()))
            .await
            .unwrap();
        assert_eq!(rig.state().await.priority, order);
        assert!(
            proxy
                .call::<_, _, ()>("SetPriority", &("ops", vec!["nobody".to_owned()]))
                .await
                .is_err()
        );
        proxy
            .call::<_, _, ()>("SetDefaultTarget", &("ops", "mumble"))
            .await
            .unwrap();
        assert_eq!(
            proxy.get_property::<String>("TalkTarget").await.unwrap(),
            "mumble"
        );
        assert!(
            proxy
                .call::<_, _, ()>("SetDefaultTarget", &("ops", "no-such-chat"))
                .await
                .is_err()
        );
        proxy
            .call::<_, _, ()>("LeaveAlone", &("ops", "music", true))
            .await
            .unwrap();
        assert_eq!(rig.state().await.leave_alone, ["music"]);
        proxy
            .call::<_, _, ()>("LeaveAlone", &("ops", "music", false))
            .await
            .unwrap();
        assert_eq!(rig.state().await.leave_alone, Vec::<String>::new());
        assert!(
            proxy
                .call::<_, _, ()>("LeaveAlone", &("ops", "no-such-app", true))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn apps_can_be_added_changed_and_removed() {
        let Some(rig) = Rig::new("apps_can_be_").await else {
            return;
        };
        let proxy = &rig.proxy;
        // Apps: add, change, remove.
        let ts: String = proxy
            .call("AddApp", &("TeamSpeak", "chat", "teamspeak", "", ""))
            .await
            .unwrap();
        assert!(rig.state().await.apps.iter().any(|a| a.id == ts));
        proxy
            .call::<_, _, ()>("EditApp", &(ts.as_str(), "TeamSpeak 3", "", "", "", ""))
            .await
            .unwrap();
        assert!(
            rig.state()
                .await
                .apps
                .iter()
                .any(|a| a.label == "TeamSpeak 3")
        );
        assert!(
            proxy
                .call::<_, _, ()>("EditApp", &("no-such-app", "x", "", "", "", ""))
                .await
                .is_err()
        );
        assert!(
            proxy
                .call::<_, _, String>("AddApp", &("Bad", "not-a-role", "bad", "", ""))
                .await
                .is_err()
        );
        proxy
            .call::<_, _, ()>("RemoveApp", &(ts.as_str(),))
            .await
            .unwrap();
        assert!(!rig.state().await.apps.iter().any(|a| a.id == ts));
        assert!(
            proxy
                .call::<_, _, ()>("RemoveApp", &("no-such-app",))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn hotkeys_can_be_added_changed_and_removed() {
        let Some(rig) = Rig::new("hotkeys_can_").await else {
            return;
        };
        let proxy = &rig.proxy;
        // Hotkeys: add, change, remove, and a form that is not JSON.
        let form = |label: &str, trigger: &str| {
            serde_json::json!({
                "label": label, "mode": "hold", "trigger": trigger,
                "kind": "talk-to", "target": "mumble", "rpc": false,
            })
            .to_string()
        };
        let key: String = proxy
            .call("AddHotkey", &(form("Shout", "Ctrl+F5"),))
            .await
            .unwrap();
        assert!(rig.config().await.contains("Shout"));
        proxy
            .call::<_, _, ()>(
                "EditHotkey",
                &(key.as_str(), form("Shout loudly", "Ctrl+F6")),
            )
            .await
            .unwrap();
        assert!(rig.config().await.contains("Shout loudly"));
        assert!(
            proxy
                .call::<_, _, String>("AddHotkey", &("this is not json",))
                .await
                .is_err()
        );
        proxy
            .call::<_, _, ()>("RemoveHotkey", &(key.as_str(),))
            .await
            .unwrap();
        assert!(!rig.config().await.contains("Shout loudly"));
        assert!(
            proxy
                .call::<_, _, ()>("RemoveHotkey", &("no-such-key",))
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn sounds_ignored_programs_and_the_log_are_reachable() {
        let Some(rig) = Rig::new("sounds").await else {
            return;
        };
        let proxy = &rig.proxy;
        // The sounds, and programs the user asked not to hear about.
        proxy
            .call::<_, _, ()>("SetCues", &("volume", "0.5"))
            .await
            .unwrap();
        assert!(rig.config().await.contains("volume = 0.5"));
        assert!(
            proxy
                .call::<_, _, ()>("SetCues", &("volume", "loud"))
                .await
                .is_err()
        );
        proxy
            .call::<_, _, ()>("IgnoreProgram", &("some-program", true))
            .await
            .unwrap();
        assert!(rig.config().await.contains("some-program"));
        proxy
            .call::<_, _, ()>("IgnoreProgram", &("some-program", false))
            .await
            .unwrap();
        assert!(!rig.config().await.contains("some-program"));

        // A microphone nobody muted: nothing to undo. And the log, and watching it.
        let n: u32 = proxy.call("UnmuteMicrophone", &("discord",)).await.unwrap();
        assert_eq!(n, 0);
        let log: String = proxy.call("GetLog", &(0_u64, "info")).await.unwrap();
        assert!(
            serde_json::from_str::<serde_json::Value>(&log).is_ok(),
            "{log}"
        );
        proxy.call::<_, _, ()>("WatchLog", &(true,)).await.unwrap();
        proxy.call::<_, _, ()>("WatchLog", &(false,)).await.unwrap();
        proxy
            .call::<_, _, ()>("WatchLevels", &(false,))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn krunner_can_search_and_run_pause_and_profile_switches() {
        let Some(bus) = PrivateBus::start() else {
            eprintln!("skipped: dbus-daemon is not installed");
            return;
        };
        let config = files::parse_config(pam_config::DEFAULT_TOML).unwrap();
        let mut daemon = Daemon::new(FakeGraph::new(), config, None);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let (_server, publisher) = serve(bus.builder(), tx).await.expect("the name is free");
        tokio::spawn(async move {
            while let Some(request) = rx.recv().await {
                daemon.request(request, 0);
                publisher.publish(Summary::from(&daemon.status(0))).await;
            }
        });
        let client = bus.builder().build().await.unwrap();
        let runner = Proxy::new(&client, NAME, crate::runner::PATH, "org.kde.krunner1")
            .await
            .unwrap();

        let found: Found = runner.call("Match", &("pause",)).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].0, "pause");
        assert_eq!(found[0].1, "Pause the mixer");
        let none: Found = runner.call("Match", &("firefox",)).await.unwrap();
        assert_eq!(none.len(), 0);

        let () = runner.call("Run", &("pause", "")).await.unwrap();
        let control = Proxy::new(&client, NAME, PATH, pam_runtime::ipc::INTERFACE)
            .await
            .unwrap();
        let state: String = control.call("GetState", &()).await.unwrap();
        let state: pam_runtime::Status = serde_json::from_str(&state).unwrap();
        assert!(state.paused, "Run pause paused the mixer");
        let found: Found = runner.call("Match", &("resume",)).await.unwrap();
        assert_eq!(found[0].0, "resume");

        let () = runner.call("Run", &("resume", "")).await.unwrap();
        let () = runner.call("Run", &("profile:casual", "")).await.unwrap();
        let state: String = control.call("GetState", &()).await.unwrap();
        let state: pam_runtime::Status = serde_json::from_str(&state).unwrap();
        assert!(!state.paused);
        assert_eq!(state.profile, "casual");
        assert!(
            runner
                .call::<_, _, ()>("Run", &("profile:nope", ""))
                .await
                .is_err()
        );
        assert!(
            runner
                .call::<_, _, ()>("Run", &("bogus", ""))
                .await
                .is_err()
        );
    }
}
