//! The object QML talks to. Everything it shows arrives as JSON text in properties, which QML
//! parses, so the pages can change without touching Rust.

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    unsafe extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, status_json, cxx_name = "statusJson")]
        #[qproperty(QString, findings_json, cxx_name = "findingsJson")]
        #[qproperty(QString, levels_json, cxx_name = "levelsJson")]
        // Counts every levels update. The JSON above does not change while a level holds steady,
        // and Qt only announces a change, so something that samples over time listens to this.
        #[qproperty(i32, levels_seq, cxx_name = "levelsSeq")]
        // The microphone's own peak level in thousandths (0 to 1000), and whether the daemon is
        // sending one. It is your voice, where `levelsJson` is what each chat plays to you.
        // Whole numbers, because Qt compares the old and new value and floats cannot be.
        #[qproperty(i32, mic_permille, cxx_name = "micPermille")]
        #[qproperty(bool, mic_live, cxx_name = "micLive")]
        #[qproperty(QString, log_json, cxx_name = "logJson")]
        #[qproperty(QString, last_error, cxx_name = "lastError")]
        // Counts the times a second launch asked this window to show itself.
        #[qproperty(i32, raise_seq, cxx_name = "raiseSeq")]
        #[qproperty(bool, connected)]
        type Backend = super::BackendRust;

        /// Connect to the daemon and keep the properties current.
        #[qinvokable]
        fn start(self: Pin<&mut Backend>);

        #[qinvokable]
        #[cxx_name = "setProfile"]
        fn set_profile(self: &Backend, name: &QString);

        #[qinvokable]
        #[cxx_name = "setPaused"]
        fn set_paused(self: &Backend, paused: bool);

        /// Start the daemon through its systemd user unit. Returns what went wrong, or an
        /// empty string.
        #[qinvokable]
        #[cxx_name = "startDaemon"]
        fn start_daemon(self: &Backend) -> QString;

        /// Why the daemon started and then stopped, or an empty string.
        #[qinvokable]
        #[cxx_name = "serviceProblem"]
        fn service_problem(self: &Backend) -> QString;

        /// Stop the daemon through its systemd user unit. Returns what went wrong, or an empty
        /// string.
        #[qinvokable]
        #[cxx_name = "stopDaemon"]
        fn stop_daemon(self: &Backend) -> QString;

        #[qinvokable]
        #[cxx_name = "setField"]
        fn set_field(self: &Backend, profile: &QString, key: &QString, value: &QString);

        /// Put a profile's chats in this order. `order_json` is a JSON array of chat ids.
        #[qinvokable]
        #[cxx_name = "setPriority"]
        fn set_priority(self: &Backend, profile: &QString, order_json: &QString);

        /// Change a hotkey: its id, and its fields as a JSON object.
        #[qinvokable]
        #[cxx_name = "editHotkey"]
        fn edit_hotkey(self: &Backend, id: &QString, form_json: &QString);

        /// Add a hotkey from its fields as a JSON object.
        #[qinvokable]
        #[cxx_name = "addHotkey"]
        fn add_hotkey(self: &Backend, form_json: &QString);

        /// Remove a hotkey.
        #[qinvokable]
        #[cxx_name = "removeHotkey"]
        fn remove_hotkey(self: &Backend, id: &QString);

        /// Open Plasma's keyboard shortcut settings, where the key a hotkey really got is
        /// changed. Returns what went wrong, or an empty string.
        #[qinvokable]
        #[cxx_name = "openShortcutSettings"]
        fn open_shortcut_settings(self: &Backend) -> QString;

        /// Stop listing a program among the other apps playing sound, or list it again.
        #[qinvokable]
        #[cxx_name = "ignoreProgram"]
        fn ignore_program(self: &Backend, key: &QString, ignore: bool);

        /// Change the beep that says where the microphone went: `enabled` or `volume`.
        #[qinvokable]
        #[cxx_name = "setCues"]
        fn set_cues(self: &Backend, key: &QString, value: &QString);

        /// Have a profile leave an app alone (never turn it down), or stop.
        #[qinvokable]
        #[cxx_name = "leaveAlone"]
        fn leave_alone(self: &Backend, profile: &QString, app: &QString, leave: bool);

        /// Set an app's own volume, 0 to 1.
        #[qinvokable]
        #[cxx_name = "setVolume"]
        fn set_volume(self: &Backend, app: &QString, volume: f64);

        #[qinvokable]
        #[cxx_name = "setDefaultTarget"]
        fn set_default_target(self: &Backend, profile: &QString, chat: &QString);

        /// Add an app for a program the daemon found playing sound that no app claims.
        #[qinvokable]
        #[cxx_name = "addApp"]
        fn add_app(
            self: &Backend,
            label: &QString,
            role: &QString,
            binary: &QString,
            name: &QString,
            flatpak: &QString,
        );

        /// Make a new profile and switch to it.
        #[qinvokable]
        #[cxx_name = "addProfile"]
        fn add_profile(self: &Backend, name: &QString);

        /// Copy a profile under a new name and switch to the copy.
        #[qinvokable]
        #[cxx_name = "cloneProfile"]
        fn clone_profile(self: &Backend, source: &QString, name: &QString);

        #[qinvokable]
        #[cxx_name = "renameProfile"]
        fn rename_profile(self: &Backend, profile: &QString, name: &QString);

        #[qinvokable]
        #[cxx_name = "deleteProfile"]
        fn delete_profile(self: &Backend, profile: &QString);

        /// Remove an app from the config.
        #[qinvokable]
        #[cxx_name = "removeApp"]
        fn remove_app(self: &Backend, app: &QString);

        /// Unmute a chat's microphone, whoever muted it.
        #[qinvokable]
        #[cxx_name = "unmuteMicrophone"]
        fn unmute_microphone(self: &Backend, chat: &QString);

        /// Change an app. An empty label or role stays as it is, and so does how it is
        /// recognised when binary, name and flatpak are all empty.
        #[qinvokable]
        #[cxx_name = "editApp"]
        fn edit_app(
            self: &Backend,
            app: &QString,
            label: &QString,
            role: &QString,
            binary: &QString,
            name: &QString,
            flatpak: &QString,
        );

        /// Thresholds from two recordings of the levels, as JSON (see `tune.rs`).
        #[qinvokable]
        #[cxx_name = "suggestThresholds"]
        fn suggest_thresholds(self: &Backend, noise: &QString, voice: &QString) -> QString;

        /// Show or stop showing the daemon's log in `logJson`.
        #[qinvokable]
        #[cxx_name = "watchLog"]
        fn watch_log(self: &Backend, on: bool);

        /// Write `text` to the file at `path`. Returns whether it worked.
        #[qinvokable]
        #[cxx_name = "saveFile"]
        fn save_file(self: &Backend, path: &QString, text: &QString) -> bool;

        #[qinvokable]
        #[cxx_name = "runChecks"]
        fn run_checks(self: &Backend);

        #[qinvokable]
        #[cxx_name = "watchLevels"]
        fn watch_levels(self: &Backend, on: bool);
    }

    impl cxx_qt::Threading for Backend {}
}

use core::pin::Pin;

use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use tokio::sync::mpsc::UnboundedSender;

use crate::worker::{self, Command};

#[derive(Default)]
pub struct BackendRust {
    status_json: QString,
    findings_json: QString,
    levels_json: QString,
    levels_seq: i32,
    mic_permille: i32,
    mic_live: bool,
    raise_seq: i32,
    log_json: QString,
    last_error: QString,
    connected: bool,
    commands: Option<UnboundedSender<Command>>,
}

impl BackendRust {
    fn send(&self, command: Command) {
        if let Some(tx) = &self.commands {
            let _ = tx.send(command);
        }
    }
}

impl qobject::Backend {
    pub fn start(mut self: Pin<&mut Self>) {
        if self.rust().commands.is_some() {
            return;
        }
        let ui = self.qt_thread();
        crate::instance::on_raise(move || {
            let _ = ui.queue(|mut b| {
                let next = b.raise_seq().wrapping_add(1);
                b.as_mut().set_raise_seq(next);
            });
        });
        let tx = worker::spawn(self.qt_thread());
        self.as_mut().rust_mut().commands = Some(tx);
    }

    pub fn set_profile(&self, name: &QString) {
        self.rust().send(Command::SetProfile(name.to_string()));
    }

    pub fn set_paused(&self, paused: bool) {
        self.rust().send(Command::SetPaused(paused));
    }

    pub fn set_field(&self, profile: &QString, key: &QString, value: &QString) {
        self.rust().send(Command::SetField(
            profile.to_string(),
            key.to_string(),
            value.to_string(),
        ));
    }

    pub fn set_priority(&self, profile: &QString, order_json: &QString) {
        let order: Vec<String> = serde_json::from_str(&order_json.to_string()).unwrap_or_default();
        self.rust()
            .send(Command::SetPriority(profile.to_string(), order));
    }

    // An invokable has to take `self`, whether or not it needs it.
    #[allow(clippy::unused_self)]
    pub fn start_daemon(&self) -> QString {
        QString::from(crate::launch::start_daemon().err().unwrap_or_default())
    }

    // An invokable has to take `self`, whether or not it needs it.
    #[allow(clippy::unused_self)]
    pub fn stop_daemon(&self) -> QString {
        QString::from(crate::launch::stop_daemon().err().unwrap_or_default())
    }

    // An invokable has to take `self`, whether or not it needs it.
    #[allow(clippy::unused_self)]
    pub fn service_problem(&self) -> QString {
        QString::from(crate::launch::service_problem().unwrap_or_default())
    }

    pub fn edit_hotkey(&self, id: &QString, form_json: &QString) {
        self.rust()
            .send(Command::EditHotkey(id.to_string(), form_json.to_string()));
    }

    pub fn add_hotkey(&self, form_json: &QString) {
        self.rust().send(Command::AddHotkey(form_json.to_string()));
    }

    pub fn remove_hotkey(&self, id: &QString) {
        self.rust().send(Command::RemoveHotkey(id.to_string()));
    }

    // An invokable has to take `self`, whether or not it needs it.
    #[allow(clippy::unused_self)]
    pub fn open_shortcut_settings(&self) -> QString {
        QString::from(
            crate::launch::open_shortcut_settings()
                .err()
                .unwrap_or_default(),
        )
    }

    pub fn ignore_program(&self, key: &QString, ignore: bool) {
        self.rust().send(Command::Ignore(key.to_string(), ignore));
    }

    pub fn set_cues(&self, key: &QString, value: &QString) {
        self.rust()
            .send(Command::SetCues(key.to_string(), value.to_string()));
    }

    pub fn leave_alone(&self, profile: &QString, app: &QString, leave: bool) {
        self.rust().send(Command::LeaveAlone(
            profile.to_string(),
            app.to_string(),
            leave,
        ));
    }

    pub fn set_volume(&self, app: &QString, volume: f64) {
        self.rust()
            .send(Command::SetVolume(app.to_string(), volume));
    }

    pub fn set_default_target(&self, profile: &QString, chat: &QString) {
        self.rust().send(Command::SetDefaultTarget(
            profile.to_string(),
            chat.to_string(),
        ));
    }

    pub fn add_app(
        &self,
        label: &QString,
        role: &QString,
        binary: &QString,
        name: &QString,
        flatpak: &QString,
    ) {
        self.rust().send(Command::AddApp(
            label.to_string(),
            role.to_string(),
            binary.to_string(),
            name.to_string(),
            flatpak.to_string(),
        ));
    }

    pub fn add_profile(&self, name: &QString) {
        self.rust().send(Command::AddProfile(name.to_string()));
    }

    pub fn clone_profile(&self, source: &QString, name: &QString) {
        self.rust()
            .send(Command::CloneProfile(source.to_string(), name.to_string()));
    }

    pub fn rename_profile(&self, profile: &QString, name: &QString) {
        self.rust().send(Command::RenameProfile(
            profile.to_string(),
            name.to_string(),
        ));
    }

    pub fn delete_profile(&self, profile: &QString) {
        self.rust()
            .send(Command::DeleteProfile(profile.to_string()));
    }

    #[allow(clippy::unused_self)] // a Qt invokable always has one
    pub fn suggest_thresholds(&self, noise: &QString, voice: &QString) -> QString {
        QString::from(&crate::tune::suggestion_json(
            &noise.to_string(),
            &voice.to_string(),
        ))
    }

    pub fn edit_app(
        &self,
        app: &QString,
        label: &QString,
        role: &QString,
        binary: &QString,
        name: &QString,
        flatpak: &QString,
    ) {
        self.rust().send(Command::EditApp(
            app.to_string(),
            label.to_string(),
            role.to_string(),
            binary.to_string(),
            name.to_string(),
            flatpak.to_string(),
        ));
    }

    pub fn unmute_microphone(&self, chat: &QString) {
        self.rust()
            .send(Command::UnmuteMicrophone(chat.to_string()));
    }

    pub fn remove_app(&self, app: &QString) {
        self.rust().send(Command::RemoveApp(app.to_string()));
    }

    pub fn watch_log(&self, on: bool) {
        self.rust().send(Command::WatchLog(on));
    }

    #[allow(clippy::unused_self)] // an invokable has to belong to the object
    pub fn save_file(&self, path: &QString, text: &QString) -> bool {
        std::fs::write(path.to_string(), text.to_string()).is_ok()
    }

    pub fn run_checks(&self) {
        self.rust().send(Command::RunChecks);
    }

    pub fn watch_levels(&self, on: bool) {
        self.rust().send(Command::WatchLevels(on));
    }
}
