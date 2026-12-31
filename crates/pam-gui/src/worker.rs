//! The thread that talks to the daemon. It polls the status, listens for levels, runs the
//! commands QML sends, and reconnects when the daemon goes away and comes back.

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use cxx_qt_lib::QString;
use futures_util::StreamExt;
use pam_runtime::ipc::{BUS_NAME, INTERFACE, OBJECT_PATH};
use tokio::{
    select,
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::interval,
};
use zbus::{Connection, Proxy};

use crate::backend::qobject::Backend;

type Ui = cxx_qt::CxxQtThread<Backend>;

/// What QML can ask for.
#[derive(Debug)]
pub enum Command {
    SetProfile(String),
    SetPaused(bool),
    SetField(String, String, String),
    RunChecks,
    WatchLevels(bool),
    SetPriority(String, Vec<String>),
    SetDefaultTarget(String, String),
    /// A profile leaves an app alone, or stops: profile, app, whether to leave it alone.
    LeaveAlone(String, String, bool),
    SetVolume(String, f64),
    /// The beep's setting (`enabled` or `volume`) and the new value.
    SetCues(String, String),
    /// Change a hotkey: its id and its fields as JSON.
    EditHotkey(String, String),
    /// Add a hotkey from its fields as JSON.
    AddHotkey(String),
    /// Remove a hotkey by id.
    RemoveHotkey(String),
    /// Stop listing a program (true) or list it again (false): its key.
    Ignore(String, bool),
    WatchLog(bool),
    /// Label, role, binary, stream name and Flatpak id (each may be empty).
    AddApp(String, String, String, String, String),
    /// A new profile, then switch to it.
    AddProfile(String),
    /// A copy of a profile (id) under a new name, then switch to it.
    CloneProfile(String, String),
    RenameProfile(String, String),
    DeleteProfile(String),
    RemoveApp(String),
    /// Unmute a chat's microphone, whoever muted it (the chat's id).
    UnmuteMicrophone(String),
    /// App id, then label, role, binary, stream name and Flatpak id. An empty label or role stays
    /// as it is, and so does how the app is recognised when the last three are all empty.
    EditApp(String, String, String, String, String, String),
}

/// How many log lines the window keeps, like the daemon.
const LOG_LINES: usize = 1000;

/// Start the worker. Dropping the returned sender stops it.
pub fn spawn(ui: Ui) -> UnboundedSender<Command> {
    let (tx, rx) = unbounded_channel();
    std::thread::spawn(move || {
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        runtime.block_on(run(ui, rx));
    });
    tx
}

/// What the worker tells the window. A trait so a test can collect it instead of drawing it.
trait View {
    fn show(&self, change: Change);
}

/// One thing the window should now show.
#[derive(Debug, Clone, PartialEq)]
enum Change {
    /// The daemon's state, as JSON. Also means the daemon is there.
    Status(String),
    /// The setup checks, as JSON.
    Findings(String),
    /// The chats' levels, as JSON.
    Levels(String),
    /// The microphone's level in thousandths, or `None` when there is no reading.
    Mic(Option<i32>),
    /// The log as the window keeps it, as JSON.
    Log(String),
    /// The daemon refused something.
    Refused(String),
    /// The daemon is gone, and why. Everything it said is forgotten.
    Lost(String),
}

impl View for Ui {
    fn show(&self, change: Change) {
        let _ = self.queue(move |mut b| match change {
            Change::Status(text) => {
                b.as_mut().set_connected(true);
                b.as_mut().set_status_json(QString::from(&text));
            }
            Change::Findings(text) => b.as_mut().set_findings_json(QString::from(&text)),
            Change::Levels(text) => {
                b.as_mut().set_levels_json(QString::from(&text));
                let next = b.levels_seq().wrapping_add(1);
                b.as_mut().set_levels_seq(next);
            }
            Change::Mic(Some(permille)) => {
                b.as_mut().set_mic_permille(permille);
                b.as_mut().set_mic_live(true);
            }
            Change::Mic(None) => b.as_mut().set_mic_live(false),
            Change::Log(text) => b.as_mut().set_log_json(QString::from(&text)),
            Change::Refused(why) => b.as_mut().set_last_error(QString::from(&why)),
            Change::Lost(why) => {
                b.as_mut().set_connected(false);
                b.as_mut().set_status_json(QString::default());
                b.as_mut().set_findings_json(QString::default());
                b.as_mut().set_last_error(QString::from(&why));
            }
        });
    }
}

async fn run(ui: Ui, mut commands: UnboundedReceiver<Command>) {
    loop {
        let result = match Connection::session().await {
            Ok(conn) => session(&ui, &mut commands, &conn).await,
            Err(e) => Err(format!("no session bus: {e}")),
        };
        if let Err(why) = result {
            if std::env::var_os("PAM_GUI_DEBUG").is_some() {
                eprintln!("pam-gui: {why}");
            }
            // Gone, or not started yet. Show it, forget what we knew, try again.
            ui.show(Change::Lost(why));
        }
        if commands.is_closed() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// One connection to the daemon, until it fails.
/// The daemon stops sending the microphone level when there is no microphone to read, so a
/// level that has gone quiet means "no reading", not "silence".
fn forget_stale_mic(view: &impl View, mic_at: &mut Option<Instant>) {
    if mic_at.is_some_and(|t| t.elapsed() > MIC_STALE) {
        *mic_at = None;
        view.show(Change::Mic(None));
    }
}

/// How long the microphone level can be quiet before it counts as "no reading".
const MIC_STALE: Duration = Duration::from_secs(1);

/// The chats' levels in a `Levels` signal, as JSON. `None` if it could not be read.
fn levels_text(message: &zbus::Message) -> Option<String> {
    let (peaks,) = message.body().deserialize::<(Vec<(String, f64)>,)>().ok()?;
    let map: BTreeMap<String, f64> = peaks.into_iter().collect();
    Some(serde_json::to_string(&map).unwrap_or_default())
}

/// The microphone's level in a `MicLevel` signal, in thousandths and clamped. `None` if it could
/// not be read.
fn mic_permille(message: &zbus::Message) -> Option<i32> {
    let (peak,) = message.body().deserialize::<(f64,)>().ok()?;
    // Thousandths, clamped, so the cast cannot overflow or go negative.
    #[allow(clippy::cast_possible_truncation)]
    Some((peak.clamp(0.0, 1.0) * 1000.0).round() as i32)
}

async fn session(
    ui: &impl View,
    commands: &mut UnboundedReceiver<Command>,
    conn: &Connection,
) -> Result<(), String> {
    let proxy = Proxy::new(conn, BUS_NAME, OBJECT_PATH, INTERFACE)
        .await
        .map_err(|e| e.to_string())?;
    let mut levels = proxy
        .receive_signal("Levels")
        .await
        .map_err(|e| e.to_string())?;
    let mut mic_levels = proxy
        .receive_signal("MicLevel")
        .await
        .map_err(|e| e.to_string())?;
    // When the microphone level last arrived. The daemon stops sending it when there is no
    // microphone, so a quiet signal means "no reading", not "silence".
    let mut mic_at: Option<Instant> = None;
    let mut log_lines = proxy
        .receive_signal("LogLines")
        .await
        .map_err(|e| e.to_string())?;
    // The log as the window shows it, and whether the Log page is open.
    let mut log: Vec<serde_json::Value> = Vec::new();
    let mut log_on = false;
    let mut log_renew = interval(Duration::from_secs(20));
    let mut state = interval(Duration::from_millis(250));
    let mut findings = interval(Duration::from_secs(2));
    loop {
        select! {
            _ = state.tick() => {
                let text: String = proxy.call("GetState", &()).await.map_err(|e| daemon_gone(&e))?;
                ui.show(Change::Status(text));
            }
            _ = findings.tick() => {
                forget_stale_mic(ui, &mut mic_at);
                let text: String = proxy.call("GetFindings", &()).await.map_err(|e| daemon_gone(&e))?;
                ui.show(Change::Findings(text));
            }
            Some(message) = levels.next() => {
                if let Some(text) = levels_text(&message) {
                    ui.show(Change::Levels(text));
                }
            }
            Some(message) = mic_levels.next() => {
                if let Some(permille) = mic_permille(&message) {
                    ui.show(Change::Mic(Some(permille)));
                    mic_at = Some(Instant::now());
                }
            }
            Some(message) = log_lines.next() => {
                if let Ok((text,)) = message.body().deserialize::<(String,)>() {
                    merge_log(&mut log, &text);
                    publish_log(ui, &log);
                }
            }
            _ = log_renew.tick(), if log_on => {
                proxy.call::<_, _, ()>("WatchLog", &(true,)).await.map_err(|e| daemon_gone(&e))?;
            }
            command = commands.recv() => {
                let Some(command) = command else { return Ok(()) };
                if let Command::WatchLog(on) = command {
                    log_on = on;
                    let result = proxy.call::<_, _, ()>("WatchLog", &(on,)).await;
                    if on && result.is_ok() {
                        // Everything that came before, then the signal brings the rest.
                        let text: String = proxy
                            .call("GetLog", &(0_u64, "debug"))
                            .await
                            .map_err(|e| daemon_gone(&e))?;
                        log.clear();
                        merge_log(&mut log, &text);
                        publish_log(ui, &log);
                    }
                    continue;
                }
                if let Err(e) = execute(&proxy, command).await {
                    ui.show(Change::Refused(e));
                }
            }
        }
    }
}

/// Add the lines of `text` (a JSON array) that are newer than what `log` holds.
fn merge_log(log: &mut Vec<serde_json::Value>, text: &str) {
    let Ok(new) = serde_json::from_str::<Vec<serde_json::Value>>(text) else {
        return;
    };
    let newest = log.last().and_then(|l| l["seq"].as_u64()).unwrap_or(0);
    log.extend(
        new.into_iter()
            .filter(|l| l["seq"].as_u64().unwrap_or(0) > newest),
    );
    if log.len() > LOG_LINES {
        log.drain(..log.len() - LOG_LINES);
    }
}

fn publish_log(ui: &impl View, log: &[serde_json::Value]) {
    ui.show(Change::Log(serde_json::to_string(log).unwrap_or_default()));
}

/// Run one command. A refusal from the daemon (a bad value, say) is returned as text to show;
/// a lost daemon is noticed by the next poll.
// One arm per thing the window can ask for: a flat table, clearer whole than split up.
#[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
async fn execute(proxy: &Proxy<'_>, command: Command) -> Result<(), String> {
    match command {
        Command::SetProfile(name) => proxy.call("SetProfile", &(name.as_str(),)).await,
        Command::SetPaused(paused) => proxy.call("SetPaused", &(paused,)).await,
        Command::SetField(profile, key, value) => {
            proxy
                .call(
                    "SetProfileField",
                    &(profile.as_str(), key.as_str(), value.as_str()),
                )
                .await
        }
        Command::RunChecks => proxy.call("RunChecks", &()).await,
        Command::WatchLevels(on) => proxy.call("WatchLevels", &(on,)).await,
        Command::SetPriority(profile, order) => {
            proxy.call("SetPriority", &(profile.as_str(), order)).await
        }
        Command::Ignore(key, ignore) => proxy.call("IgnoreProgram", &(key.as_str(), ignore)).await,
        Command::EditHotkey(id, form) => {
            proxy
                .call("EditHotkey", &(id.as_str(), form.as_str()))
                .await
        }
        Command::AddHotkey(form) => {
            let _: String = proxy
                .call("AddHotkey", &(form.as_str(),))
                .await
                .map_err(|e| refusal(&e))?;
            Ok(())
        }
        Command::RemoveHotkey(id) => proxy.call("RemoveHotkey", &(id.as_str(),)).await,
        Command::SetCues(key, value) => {
            proxy.call("SetCues", &(key.as_str(), value.as_str())).await
        }
        Command::LeaveAlone(profile, app, leave) => {
            proxy
                .call("LeaveAlone", &(profile.as_str(), app.as_str(), leave))
                .await
        }
        Command::SetVolume(app, volume) => proxy.call("SetVolume", &(app.as_str(), volume)).await,
        Command::SetDefaultTarget(profile, chat) => {
            proxy
                .call("SetDefaultTarget", &(profile.as_str(), chat.as_str()))
                .await
        }
        Command::AddProfile(name) => {
            let id: String = proxy
                .call("AddProfile", &(name.as_str(),))
                .await
                .map_err(|e| refusal(&e))?;
            proxy.call("SetProfile", &(id.as_str(),)).await
        }
        Command::CloneProfile(source, name) => {
            let id: String = proxy
                .call("CloneProfile", &(source.as_str(), name.as_str()))
                .await
                .map_err(|e| refusal(&e))?;
            proxy.call("SetProfile", &(id.as_str(),)).await
        }
        Command::RenameProfile(profile, name) => {
            proxy
                .call("RenameProfile", &(profile.as_str(), name.as_str()))
                .await
        }
        Command::DeleteProfile(profile) => proxy.call("DeleteProfile", &(profile.as_str(),)).await,
        Command::RemoveApp(app) => proxy.call("RemoveApp", &(app.as_str(),)).await,
        Command::UnmuteMicrophone(chat) => proxy
            .call::<_, _, u32>("UnmuteMicrophone", &(chat.as_str(),))
            .await
            .map(|_| ()),
        Command::EditApp(app, label, role, binary, name, flatpak) => {
            proxy
                .call(
                    "EditApp",
                    &(
                        app.as_str(),
                        label.as_str(),
                        role.as_str(),
                        binary.as_str(),
                        name.as_str(),
                        flatpak.as_str(),
                    ),
                )
                .await
        }
        Command::AddApp(label, role, binary, name, flatpak) => {
            proxy
                .call(
                    "AddApp",
                    &(
                        label.as_str(),
                        role.as_str(),
                        binary.as_str(),
                        name.as_str(),
                        flatpak.as_str(),
                    ),
                )
                .await
        }
        Command::WatchLog(_) => Ok(()),
    }
    .map_err(|e| refusal(&e))
}

/// The reason a daemon gave for refusing, without the D-Bus error name in front.
fn refusal(e: &zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(reason), _) => reason.clone(),
        // The daemon refuses with `InvalidArgs` (a value it will not take), which zbus hands back
        // as one of its own known errors rather than as a bare method error.
        zbus::Error::FDO(known) => match &**known {
            zbus::fdo::Error::InvalidArgs(reason) | zbus::fdo::Error::Failed(reason) => {
                reason.clone()
            }
            other => other.to_string(),
        },
        _ => e.to_string(),
    }
}

fn daemon_gone(e: &zbus::Error) -> String {
    let text = e.to_string();
    if text.contains("ServiceUnknown") || text.contains("was not provided") {
        "pamd is not running".to_owned()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seqs(log: &[serde_json::Value]) -> Vec<u64> {
        log.iter().map(|l| l["seq"].as_u64().unwrap()).collect()
    }

    #[test]
    fn lines_already_held_are_not_added_twice() {
        let mut log = Vec::new();
        merge_log(&mut log, r#"[{"seq":1,"text":"a"},{"seq":2,"text":"b"}]"#);
        // The backlog and the signal can overlap.
        merge_log(&mut log, r#"[{"seq":2,"text":"b"},{"seq":3,"text":"c"}]"#);
        assert_eq!(seqs(&log), [1, 2, 3]);
    }

    #[test]
    fn only_the_newest_lines_are_kept_and_garbage_is_ignored() {
        let mut log = Vec::new();
        let many: Vec<String> = (1..=LOG_LINES + 10)
            .map(|n| format!(r#"{{"seq":{n},"text":"x"}}"#))
            .collect();
        merge_log(&mut log, &format!("[{}]", many.join(",")));
        assert_eq!(log.len(), LOG_LINES);
        assert_eq!(seqs(&log)[0], 11);
        merge_log(&mut log, "not json");
        assert_eq!(log.len(), LOG_LINES);
    }

    // ---- Against a stand-in daemon on a private bus ---------------------------------------

    use std::{
        io::{BufRead, BufReader},
        process::{Child, Command as Process, Stdio},
        sync::{Arc, Mutex},
    };

    use tokio::task::JoinHandle;
    use zbus::{connection, fdo};

    /// A session bus of its own that dies with the test, so nothing touches the user's bus.
    struct PrivateBus {
        child: Child,
        address: String,
    }

    impl PrivateBus {
        fn start() -> Option<Self> {
            let mut child = Process::new("dbus-daemon")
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

    /// The daemon as the worker sees it: it answers the calls the window makes and writes down
    /// what it was asked, as `Name(arg, arg)`.
    struct Fake {
        calls: Arc<Mutex<Vec<String>>>,
        state: Arc<Mutex<String>>,
    }

    impl Fake {
        fn note(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }
    }

    // One method for each the worker calls. Only the names and arguments matter here.
    // D-Bus hands every argument over by value, and a stand-in has no use for `self` in some.
    #[allow(clippy::needless_pass_by_value, clippy::unused_self)]
    #[zbus::interface(name = "io.github.bevancoleman.PriorityAudioMixer1.Control")]
    impl Fake {
        fn get_state(&self) -> String {
            self.state.lock().unwrap().clone()
        }
        fn get_findings(&self) -> String {
            "[]".into()
        }
        fn get_log(&self, after: u64, level: String) -> String {
            self.note(format!("GetLog({after}, {level})"));
            r#"[{"seq":1,"time_ms":1,"level":"INFO","text":"one"},{"seq":2,"time_ms":2,"level":"INFO","text":"two"}]"#.into()
        }
        fn watch_log(&self, on: bool) {
            self.note(format!("WatchLog({on})"));
        }
        fn watch_levels(&self, on: bool) {
            self.note(format!("WatchLevels({on})"));
        }
        fn run_checks(&self) {
            self.note("RunChecks()".into());
        }
        fn set_profile(&self, name: String) {
            self.note(format!("SetProfile({name})"));
        }
        fn set_paused(&self, paused: bool) {
            self.note(format!("SetPaused({paused})"));
        }
        fn set_profile_field(&self, p: String, k: String, v: String) -> fdo::Result<()> {
            self.note(format!("SetProfileField({p}, {k}, {v})"));
            if v == "bad" {
                return Err(fdo::Error::InvalidArgs("that is not a number".into()));
            }
            Ok(())
        }
        fn set_priority(&self, profile: String, order: Vec<String>) {
            self.note(format!("SetPriority({profile}, {})", order.join(",")));
        }
        fn set_default_target(&self, profile: String, chat: String) {
            self.note(format!("SetDefaultTarget({profile}, {chat})"));
        }
        fn set_volume(&self, app: String, volume: f64) {
            self.note(format!("SetVolume({app}, {volume})"));
        }
        fn leave_alone(&self, profile: String, app: String, leave: bool) {
            self.note(format!("LeaveAlone({profile}, {app}, {leave})"));
        }
        fn set_cues(&self, key: String, value: String) {
            self.note(format!("SetCues({key}, {value})"));
        }
        fn edit_hotkey(&self, id: String, form: String) {
            self.note(format!("EditHotkey({id}, {form})"));
        }
        fn add_hotkey(&self, form: String) -> fdo::Result<String> {
            self.note(format!("AddHotkey({form})"));
            if form.contains("refuse") {
                return Err(fdo::Error::InvalidArgs("a hotkey needs a name".into()));
            }
            Ok("hk1".into())
        }
        fn remove_hotkey(&self, id: String) {
            self.note(format!("RemoveHotkey({id})"));
        }
        fn ignore_program(&self, key: String, ignore: bool) {
            self.note(format!("IgnoreProgram({key}, {ignore})"));
        }
        fn add_app(&self, label: String, role: String, bin: String, name: String, fp: String) {
            self.note(format!("AddApp({label}, {role}, {bin}, {name}, {fp})"));
        }
        fn edit_app(
            &self,
            app: String,
            label: String,
            role: String,
            bin: String,
            name: String,
            fp: String,
        ) {
            self.note(format!(
                "EditApp({app}, {label}, {role}, {bin}, {name}, {fp})"
            ));
        }
        fn remove_app(&self, app: String) {
            self.note(format!("RemoveApp({app})"));
        }
        fn add_profile(&self, name: String) -> String {
            self.note(format!("AddProfile({name})"));
            "night".into()
        }
        fn clone_profile(&self, source: String, name: String) -> String {
            self.note(format!("CloneProfile({source}, {name})"));
            "copy".into()
        }
        fn rename_profile(&self, profile: String, name: String) {
            self.note(format!("RenameProfile({profile}, {name})"));
        }
        fn delete_profile(&self, profile: String) {
            self.note(format!("DeleteProfile({profile})"));
        }
        fn unmute_microphone(&self, chat: String) -> u32 {
            self.note(format!("UnmuteMicrophone({chat})"));
            1
        }
    }

    /// What the worker told the window.
    #[derive(Clone, Default)]
    struct Recorder(Arc<Mutex<Vec<Change>>>);

    impl View for Recorder {
        fn show(&self, change: Change) {
            self.0.lock().unwrap().push(change);
        }
    }

    impl Recorder {
        fn all(&self) -> Vec<Change> {
            self.0.lock().unwrap().clone()
        }
        fn has(&self, wanted: &Change) -> bool {
            self.0.lock().unwrap().contains(wanted)
        }
    }

    /// A stand-in daemon, a worker session talking to it, and the ways to poke both.
    struct Rig {
        _bus: PrivateBus,
        daemon: Option<zbus::Connection>,
        calls: Arc<Mutex<Vec<String>>>,
        state: Arc<Mutex<String>>,
        seen: Recorder,
        commands: Option<UnboundedSender<Command>>,
        session: Option<JoinHandle<Result<(), String>>>,
    }

    impl Rig {
        /// `None` where `dbus-daemon` is not installed.
        async fn start() -> Option<Self> {
            let bus = PrivateBus::start()?;
            let calls = Arc::new(Mutex::new(Vec::new()));
            let state = Arc::new(Mutex::new(r#"{"profile":"ops"}"#.to_owned()));
            let daemon = bus
                .builder()
                .name(BUS_NAME)
                .serve_at(
                    OBJECT_PATH,
                    Fake {
                        calls: Arc::clone(&calls),
                        state: Arc::clone(&state),
                    },
                )
                .build()
                .await
                .expect("the stand-in daemon starts");
            let client = bus.builder().build().await.unwrap();
            let seen = Recorder::default();
            let (tx, mut rx) = unbounded_channel();
            let view = seen.clone();
            let session = tokio::spawn(async move { session(&view, &mut rx, &client).await });
            Some(Self {
                _bus: bus,
                daemon: Some(daemon),
                calls,
                state,
                seen,
                commands: Some(tx),
                session: Some(session),
            })
        }

        fn send(&self, command: Command) {
            self.commands.as_ref().unwrap().send(command).unwrap();
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        /// Wait until the daemon has been called `n` times (not counting polls), then say how.
        async fn calls_after(&self, n: usize) -> Vec<String> {
            for _ in 0..200 {
                if self.calls().len() >= n {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            self.calls()
        }

        /// Wait until the window has been told something that satisfies `wanted`.
        async fn until(&self, wanted: impl Fn(&[Change]) -> bool) -> Vec<Change> {
            for _ in 0..200 {
                if wanted(&self.seen.all()) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            self.seen.all()
        }

        /// Send a signal as the daemon.
        async fn signal<B>(&self, name: &str, body: &B)
        where
            B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType,
        {
            self.daemon
                .as_ref()
                .unwrap()
                .emit_signal(None::<&str>, OBJECT_PATH, INTERFACE, name, body)
                .await
                .unwrap();
        }
    }

    macro_rules! rig {
        () => {
            match Rig::start().await {
                Some(rig) => rig,
                None => {
                    eprintln!("skipped: dbus-daemon is not installed");
                    return;
                }
            }
        };
    }

    #[tokio::test]
    async fn the_state_and_the_findings_are_polled_and_shown() {
        let rig = rig!();
        let seen = rig
            .until(|s| {
                s.contains(&Change::Status(r#"{"profile":"ops"}"#.into()))
                    && s.contains(&Change::Findings("[]".into()))
            })
            .await;
        assert!(
            seen.contains(&Change::Status(r#"{"profile":"ops"}"#.into())),
            "{seen:?}"
        );
        assert!(seen.contains(&Change::Findings("[]".into())), "{seen:?}");
        // A change on the daemon shows up on the next poll.
        *rig.state.lock().unwrap() = r#"{"profile":"casual"}"#.into();
        let seen = rig
            .until(|s| s.contains(&Change::Status(r#"{"profile":"casual"}"#.into())))
            .await;
        assert!(
            seen.contains(&Change::Status(r#"{"profile":"casual"}"#.into())),
            "{seen:?}"
        );
    }

    #[tokio::test]
    async fn every_command_reaches_the_daemon_with_its_arguments() {
        let rig = rig!();
        let s = |x: &str| x.to_owned();
        rig.send(Command::SetProfile(s("casual")));
        rig.send(Command::SetPaused(true));
        rig.send(Command::SetField(s("ops"), s("duck.game"), s("0.25")));
        rig.send(Command::RunChecks);
        rig.send(Command::WatchLevels(true));
        rig.send(Command::SetPriority(
            s("ops"),
            vec![s("discord"), s("mumble")],
        ));
        rig.send(Command::SetDefaultTarget(s("ops"), s("discord")));
        rig.send(Command::LeaveAlone(s("ops"), s("music"), true));
        rig.send(Command::SetCues(s("volume"), s("0.5")));
        rig.send(Command::EditHotkey(s("hk"), s("{form}")));
        rig.send(Command::RemoveHotkey(s("hk")));
        rig.send(Command::Ignore(s("espeak"), true));
        rig.send(Command::AddApp(s("TS"), s("chat"), s("ts3"), s(""), s("")));
        rig.send(Command::EditApp(
            s("ts"),
            s("TS3"),
            s(""),
            s(""),
            s(""),
            s(""),
        ));
        rig.send(Command::RemoveApp(s("ts")));
        rig.send(Command::RenameProfile(s("ops"), s("Operations")));
        rig.send(Command::DeleteProfile(s("casual")));
        rig.send(Command::UnmuteMicrophone(s("mumble")));
        rig.send(Command::SetVolume(s("music"), 0.5));
        let calls = rig.calls_after(19).await;
        // Commands run in the order they were sent.
        assert_eq!(
            calls,
            [
                "SetProfile(casual)",
                "SetPaused(true)",
                "SetProfileField(ops, duck.game, 0.25)",
                "RunChecks()",
                "WatchLevels(true)",
                "SetPriority(ops, discord,mumble)",
                "SetDefaultTarget(ops, discord)",
                "LeaveAlone(ops, music, true)",
                "SetCues(volume, 0.5)",
                "EditHotkey(hk, {form})",
                "RemoveHotkey(hk)",
                "IgnoreProgram(espeak, true)",
                "AddApp(TS, chat, ts3, , )",
                "EditApp(ts, TS3, , , , )",
                "RemoveApp(ts)",
                "RenameProfile(ops, Operations)",
                "DeleteProfile(casual)",
                "UnmuteMicrophone(mumble)",
                "SetVolume(music, 0.5)",
            ]
        );
        let errors = rig
            .seen
            .all()
            .into_iter()
            .filter(|c| matches!(c, Change::Refused(_)))
            .count();
        assert_eq!(errors, 0, "nothing was refused");
    }

    #[tokio::test]
    async fn a_new_or_copied_profile_is_switched_to_once_it_exists() {
        let rig = rig!();
        rig.send(Command::AddProfile("Night".into()));
        rig.send(Command::CloneProfile("ops".into(), "Ops copy".into()));
        let calls = rig.calls_after(4).await;
        assert_eq!(
            calls,
            [
                "AddProfile(Night)",
                "SetProfile(night)",
                "CloneProfile(ops, Ops copy)",
                "SetProfile(copy)",
            ],
            "the id the daemon made up is the one switched to"
        );
    }

    #[tokio::test]
    async fn a_refusal_is_shown_in_the_daemons_own_words() {
        let rig = rig!();
        rig.send(Command::SetField(
            "ops".into(),
            "attack_ms".into(),
            "bad".into(),
        ));
        let seen = rig
            .until(|s| s.iter().any(|c| matches!(c, Change::Refused(_))))
            .await;
        assert!(
            seen.contains(&Change::Refused("that is not a number".into())),
            "without the D-Bus error name in front: {seen:?}"
        );
        rig.send(Command::AddHotkey("refuse".into()));
        let seen = rig
            .until(|s| s.contains(&Change::Refused("a hotkey needs a name".into())))
            .await;
        assert!(
            seen.contains(&Change::Refused("a hotkey needs a name".into())),
            "{seen:?}"
        );
        rig.send(Command::AddHotkey("fine".into()));
        let calls = rig.calls_after(3).await;
        assert_eq!(calls.last().unwrap(), "AddHotkey(fine)");
    }

    #[tokio::test]
    async fn levels_and_the_microphone_arrive_as_signals_and_are_cleaned_up() {
        let rig = rig!();
        // Let the session subscribe before the daemon speaks.
        rig.until(|s| s.iter().any(|c| matches!(c, Change::Status(_))))
            .await;
        rig.signal(
            "Levels",
            &(vec![
                ("mumble".to_owned(), 0.25_f64),
                ("discord".to_owned(), 0.0),
            ],),
        )
        .await;
        let seen = rig
            .until(|s| s.iter().any(|c| matches!(c, Change::Levels(_))))
            .await;
        assert!(
            seen.contains(&Change::Levels(r#"{"discord":0.0,"mumble":0.25}"#.into())),
            "sorted by chat: {seen:?}"
        );
        for (peak, permille) in [(0.1234_f64, 123), (1.7, 1000), (-3.0, 0)] {
            rig.signal("MicLevel", &(peak,)).await;
            let want = Change::Mic(Some(permille));
            rig.until(|s| s.contains(&want)).await;
            assert!(
                rig.seen.has(&want),
                "{peak} should show as {permille}: {:?}",
                rig.seen.all()
            );
        }
    }

    #[test]
    fn a_microphone_level_gone_quiet_means_no_reading_not_silence() {
        let seen = Recorder::default();
        let mut never = None;
        forget_stale_mic(&seen, &mut never);
        let mut fresh = Some(Instant::now());
        forget_stale_mic(&seen, &mut fresh);
        assert!(fresh.is_some(), "a recent level is kept");
        assert_eq!(seen.all(), []);
        let mut old = Instant::now().checked_sub(MIC_STALE * 2);
        assert!(old.is_some());
        forget_stale_mic(&seen, &mut old);
        assert_eq!(old, None);
        assert_eq!(seen.all(), [Change::Mic(None)]);
    }

    #[tokio::test]
    async fn watching_the_log_fetches_the_backlog_then_adds_only_newer_lines() {
        let rig = rig!();
        rig.send(Command::WatchLog(true));
        let seen = rig
            .until(|s| s.iter().any(|c| matches!(c, Change::Log(_))))
            .await;
        assert!(rig.calls().contains(&"WatchLog(true)".to_owned()));
        assert!(rig.calls().contains(&"GetLog(0, debug)".to_owned()));
        let Some(Change::Log(text)) = seen.iter().rev().find(|c| matches!(c, Change::Log(_)))
        else {
            panic!("no log shown: {seen:?}");
        };
        assert_eq!(
            seqs(&serde_json::from_str::<Vec<serde_json::Value>>(text).unwrap()),
            [1, 2]
        );
        // A signal with an old line and a new one: only the new one is added.
        rig.signal(
            "LogLines",
            &(r#"[{"seq":2,"time_ms":2,"level":"INFO","text":"two"},{"seq":3,"time_ms":3,"level":"WARN","text":"three"}]"#,),
        )
        .await;
        let seen = rig
            .until(|s| {
                s.iter()
                    .any(|c| matches!(c, Change::Log(t) if t.contains("three")))
            })
            .await;
        let Some(Change::Log(text)) = seen.iter().rev().find(|c| matches!(c, Change::Log(_)))
        else {
            panic!("no log shown: {seen:?}");
        };
        assert_eq!(
            seqs(&serde_json::from_str::<Vec<serde_json::Value>>(text).unwrap()),
            [1, 2, 3]
        );
        rig.send(Command::WatchLog(false));
        let calls = rig.calls_after(4).await;
        assert_eq!(calls.last().unwrap(), "WatchLog(false)");
    }

    #[tokio::test]
    async fn the_session_ends_cleanly_when_the_window_closes() {
        let mut rig = rig!();
        rig.until(|s| !s.is_empty()).await;
        drop(rig.commands.take());
        let result = tokio::time::timeout(Duration::from_secs(5), rig.session.take().unwrap())
            .await
            .expect("it stops")
            .unwrap();
        assert_eq!(result, Ok(()));
    }

    #[tokio::test]
    async fn the_session_fails_with_a_reason_when_the_daemon_goes_away() {
        let mut rig = rig!();
        rig.until(|s| !s.is_empty()).await;
        drop(rig.daemon.take());
        let result = tokio::time::timeout(Duration::from_secs(5), rig.session.take().unwrap())
            .await
            .expect("it notices")
            .unwrap();
        let why = result.expect_err("a lost daemon is an error, so the worker reconnects");
        assert_ne!(why, "", "it says why");
    }

    #[test]
    fn a_missing_daemon_is_told_in_plain_words_and_other_errors_pass_through() {
        assert_eq!(
            daemon_gone(&zbus::Error::Failure(
                "org.freedesktop.DBus.Error.ServiceUnknown".into()
            )),
            "pamd is not running"
        );
        assert_eq!(
            daemon_gone(&zbus::Error::Failure("something else".into())),
            zbus::Error::Failure("something else".into()).to_string()
        );
        let refused = zbus::Error::MethodError(
            "org.freedesktop.DBus.Error.InvalidArgs".try_into().unwrap(),
            Some("no such profile".into()),
            zbus::message::Message::method_call("/", "X")
                .build(&())
                .unwrap(),
        );
        assert_eq!(refusal(&refused), "no such profile");
        let invalid = zbus::Error::FDO(Box::new(fdo::Error::InvalidArgs("no such app".into())));
        assert_eq!(refusal(&invalid), "no such app");
        let failed = zbus::Error::FDO(Box::new(fdo::Error::Failed("it broke".into())));
        assert_eq!(refusal(&failed), "it broke");
        let other = zbus::Error::FDO(Box::new(fdo::Error::NoMemory("x".into())));
        assert!(
            refusal(&other).contains("NoMemory"),
            "other errors are shown as they are"
        );
    }
}
