//! The thread that talks to the daemon. It polls the status, listens for levels, runs the
//! commands QML sends, and reconnects when the daemon goes away and comes back.

use std::{
    collections::BTreeMap,
    pin::Pin,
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

fn show(ui: &Ui, change: impl FnOnce(Pin<&mut Backend>) + Send + 'static) {
    let _ = ui.queue(change);
}

async fn run(ui: Ui, mut commands: UnboundedReceiver<Command>) {
    loop {
        if let Err(why) = session(&ui, &mut commands).await {
            if std::env::var_os("PAM_GUI_DEBUG").is_some() {
                eprintln!("pam-gui: {why}");
            }
            // Gone, or not started yet. Show it, forget what we knew, try again.
            show(&ui, move |mut b| {
                b.as_mut().set_connected(false);
                b.as_mut().set_status_json(QString::default());
                b.as_mut().set_findings_json(QString::default());
                b.as_mut().set_last_error(QString::from(&why));
            });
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
fn forget_stale_mic(ui: &Ui, mic_at: &mut Option<Instant>) {
    if mic_at.is_some_and(|t| t.elapsed() > Duration::from_secs(1)) {
        *mic_at = None;
        show(ui, |mut b| b.as_mut().set_mic_live(false));
    }
}

/// Hand the chats' levels to the window.
fn show_levels(ui: &Ui, message: &zbus::Message) {
    if let Ok((peaks,)) = message.body().deserialize::<(Vec<(String, f64)>,)>() {
        let map: BTreeMap<String, f64> = peaks.into_iter().collect();
        let text = serde_json::to_string(&map).unwrap_or_default();
        show(ui, move |mut b| {
            b.as_mut().set_levels_json(QString::from(&text));
            let next = b.levels_seq().wrapping_add(1);
            b.as_mut().set_levels_seq(next);
        });
    }
}

/// Hand the microphone's level to the window. False if the message could not be read.
fn show_mic_level(ui: &Ui, message: &zbus::Message) -> bool {
    let Ok((peak,)) = message.body().deserialize::<(f64,)>() else {
        return false;
    };
    // Thousandths, clamped, so the cast cannot overflow or go negative.
    #[allow(clippy::cast_possible_truncation)]
    let permille = (peak.clamp(0.0, 1.0) * 1000.0).round() as i32;
    show(ui, move |mut b| {
        b.as_mut().set_mic_permille(permille);
        b.as_mut().set_mic_live(true);
    });
    true
}

async fn session(ui: &Ui, commands: &mut UnboundedReceiver<Command>) -> Result<(), String> {
    let conn = Connection::session()
        .await
        .map_err(|e| format!("no session bus: {e}"))?;
    let proxy = Proxy::new(&conn, BUS_NAME, OBJECT_PATH, INTERFACE)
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
                show(ui, move |mut b| {
                    b.as_mut().set_connected(true);
                    b.as_mut().set_status_json(QString::from(&text));
                });
            }
            _ = findings.tick() => {
                forget_stale_mic(ui, &mut mic_at);
                let text: String = proxy.call("GetFindings", &()).await.map_err(|e| daemon_gone(&e))?;
                show(ui, move |b| b.set_findings_json(QString::from(&text)));
            }
            Some(message) = levels.next() => show_levels(ui, &message),
            Some(message) = mic_levels.next() => {
                if show_mic_level(ui, &message) {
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
                    show(ui, move |b| b.set_last_error(QString::from(&e)));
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

fn publish_log(ui: &Ui, log: &[serde_json::Value]) {
    let text = serde_json::to_string(log).unwrap_or_default();
    show(ui, move |b| b.set_log_json(QString::from(&text)));
}

/// Run one command. A refusal from the daemon (a bad value, say) is returned as text to show;
/// a lost daemon is noticed by the next poll.
// One arm per thing the window can ask for: a flat table, clearer whole than split up.
#[allow(clippy::too_many_lines)]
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
}
