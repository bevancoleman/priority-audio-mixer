//! The thread that talks to the daemon. It polls the status, listens for levels, runs the
//! commands QML sends, and reconnects when the daemon goes away and comes back.

use std::{collections::BTreeMap, pin::Pin, time::Duration};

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
}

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
                let text: String = proxy.call("GetFindings", &()).await.map_err(|e| daemon_gone(&e))?;
                show(ui, move |b| b.set_findings_json(QString::from(&text)));
            }
            Some(message) = levels.next() => {
                if let Ok((peaks,)) = message.body().deserialize::<(Vec<(String, f64)>,)>() {
                    let map: BTreeMap<String, f64> = peaks.into_iter().collect();
                    let text = serde_json::to_string(&map).unwrap_or_default();
                    show(ui, move |b| b.set_levels_json(QString::from(&text)));
                }
            }
            command = commands.recv() => {
                let Some(command) = command else { return Ok(()) };
                if let Err(e) = execute(&proxy, command).await {
                    show(ui, move |b| b.set_last_error(QString::from(&e)));
                }
            }
        }
    }
}

/// Run one command. A refusal from the daemon (a bad value, say) is returned as text to show;
/// a lost daemon is noticed by the next poll.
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
