//! `pamd`: the Priority Audio Mixer daemon.

mod cue;
mod daemon;
mod dbus;
mod detect;
mod files;
mod logbuf;
mod osd;
mod runner;
mod system;
mod watch;

use std::{path::PathBuf, time::Duration};

use clap::Parser;
use pam_graph::Graph;
use pam_pulse::PulseGraph;
use tokio::{
    signal::unix::{SignalKind, signal},
    time::{Instant, MissedTickBehavior, interval},
};

use daemon::Daemon;

/// Ducks games and media under your voice chats, and routes your microphone to one chat.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    /// Config file. Defaults to `~/.config/priority-audio-mixer/config.toml`, and to the
    /// built-in config when that does not exist.
    #[arg(long)]
    config: Option<PathBuf>,
    /// State file used to repair a crashed run. Defaults to
    /// `~/.local/state/priority-audio-mixer/state.json`.
    #[arg(long)]
    state: Option<PathBuf>,
    /// Check the config and exit.
    #[arg(long)]
    check: bool,
}

/// Seconds to tick at: 20 Hz is plenty for speech detection and 80 ms fades.
const TICK: Duration = Duration::from_millis(50);

/// How long a config file must stay quiet before it is read again.
const RELOAD_SETTLE: Duration = Duration::from_millis(300);

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    // `RUST_LOG=debug pamd` for more detail. The default shows what the daemon decides.
    // The same lines also go into a buffer that clients can read over D-Bus.
    let log = logbuf::LogBuffer::default();
    {
        use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};
        tracing_subscriber::registry()
            .with(
                tracing_subscriber::EnvFilter::try_from_default_env()
                    .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
            )
            .with(tracing_subscriber::fmt::layer().with_target(false))
            .with(log.clone())
            .init();
    }
    let args = Args::parse();

    let config_path = args.config.or_else(files::default_config_path);
    let (config, source) = match files::load_config(config_path.as_deref()) {
        Ok(ok) => ok,
        Err(e) => {
            tracing::error!("config is not usable:\n{e}");
            return std::process::ExitCode::FAILURE;
        }
    };
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        ?source,
        "pamd starting"
    );
    if args.check {
        println!("config ok ({source:?})");
        return std::process::ExitCode::SUCCESS;
    }

    // Without an audio server the daemon waits for one rather than exiting (C2).
    let graph = PulseGraph::connect("Priority Audio Mixer").unwrap_or_else(|e| {
        tracing::warn!("{e}; waiting for the audio server");
        PulseGraph::disconnected("Priority Audio Mixer")
    });
    let state_path = args.state.or_else(files::default_state_path);
    // Hotkeys register in the background: the portal may wait for the user to confirm a dialog,
    // and ducking must not wait with it.
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let registration = daemon::Registration::default();
    let binder = Binder::new(tx, std::sync::Arc::clone(&registration));
    binder.register(pam_hotkeys::plan(&config));
    // Edits to the config file apply while running. A path that does not exist yet is not
    // watched, so creating the first config needs one restart.
    let (reload_tx, reload_rx) = tokio::sync::mpsc::unbounded_channel();
    let watcher = config_path
        .as_deref()
        .filter(|p| p.exists())
        .and_then(|p| watch::watch(p, reload_tx));
    let reload = config_path.clone().filter(|_| watcher.is_some());
    // Take the name before touching any audio, so a second daemon stops here instead of
    // fighting the first over every volume.
    let (request_tx, request_rx) = tokio::sync::mpsc::unbounded_channel();
    let bus = dbus::serve(zbus::connection::Builder::session(), request_tx).await;
    let (_bus, publisher) = match bus {
        Ok((conn, publisher)) => (Some(conn), publisher),
        Err(dbus::ServeError::AlreadyRunning) => {
            tracing::error!("pamd is already running ({})", dbus::NAME);
            return std::process::ExitCode::FAILURE;
        }
        Err(dbus::ServeError::Unavailable(why)) => {
            tracing::warn!("no D-Bus control ({why}); ducking works, pamctl and the GUI do not");
            (None, dbus::Publisher::none())
        }
    };
    run(
        Daemon::new(graph, config, state_path)
            .with_config_path(config_path.clone())
            .with_registration(registration)
            .with_log(log),
        Channels {
            hotkeys: rx,
            saved: reload_rx,
            requests: request_rx,
        },
        reload,
        publisher,
        binder,
    )
    .await;
    std::process::ExitCode::SUCCESS
}

/// Registers hotkeys, and registers them again when they change.
struct Binder {
    tx: tokio::sync::mpsc::UnboundedSender<pam_hotkeys::KeyEvent>,
    shared: daemon::Registration,
    /// Counts registrations, so a slow one (the portal may wait for the user) that was overtaken
    /// lets go of what it registered instead of replacing the newer one.
    generation: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Binder {
    fn new(
        tx: tokio::sync::mpsc::UnboundedSender<pam_hotkeys::KeyEvent>,
        shared: daemon::Registration,
    ) -> Self {
        Self {
            tx,
            shared,
            generation: std::sync::Arc::default(),
        }
    }

    /// Let go of the hotkeys registered so far, and register `plan` in the background: the
    /// portal may wait for the user to confirm a dialog, and ducking must not wait with it.
    fn register(&self, plan: pam_hotkeys::Plan) {
        use std::sync::{PoisonError, atomic::Ordering};
        for (id, why) in &plan.invalid {
            tracing::warn!("hotkey `{id}` ignored: {why}");
        }
        let mine = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(mut old) = self
            .shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            old.stop();
        }
        let (tx, shared, generation) = (
            self.tx.clone(),
            std::sync::Arc::clone(&self.shared),
            std::sync::Arc::clone(&self.generation),
        );
        tokio::spawn(async move {
            let mut started = pam_hotkeys::start(&plan, tx).await;
            if generation.load(Ordering::SeqCst) != mine {
                started.stop();
                return;
            }
            tracing::info!(
                portal = ?started.portal,
                evdev = ?started.evdev,
                keyboards = pam_hotkeys::evdev_backend::readable_keyboards(),
                "hotkeys registered"
            );
            if !started.evdev.is_empty() && pam_hotkeys::evdev_backend::readable_keyboards() == 0 {
                tracing::warn!(
                    "evdev hotkeys need read access to /dev/input: add yourself to the `input` group"
                );
            }
            *shared.lock().unwrap_or_else(PoisonError::into_inner) = Some(started);
        });
    }
}

/// Everything that wakes the loop besides the clock.
struct Channels {
    hotkeys: tokio::sync::mpsc::UnboundedReceiver<pam_hotkeys::KeyEvent>,
    saved: tokio::sync::mpsc::UnboundedReceiver<()>,
    requests: tokio::sync::mpsc::UnboundedReceiver<dbus::Request>,
}

/// Play the beep that names a new microphone target, and the buzz that says nobody hears you.
fn play_cues<G: Graph>(daemon: &mut Daemon<G>) {
    if let Some((rank, volume)) = daemon.take_cue() {
        cue::play(rank, volume);
    }
    if let Some(text) = daemon.take_osd() {
        osd::show(&text);
    }
    if let Some(volume) = daemon.take_warning() {
        cue::warn(volume);
    }
}

async fn run<G: Graph>(
    mut daemon: Daemon<G>,
    mut ch: Channels,
    config_path: Option<PathBuf>,
    publisher: dbus::Publisher,
    binder: Binder,
) {
    let (Ok(mut term), Ok(mut int)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) else {
        tracing::error!("cannot listen for signals");
        return;
    };
    let start = Instant::now();
    let mut ticker = interval(TICK);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // Saving a file often raises several events. Wait for them to settle, without pausing the
    // ticker.
    let mut reload_at: Option<Instant> = None;
    let mut ticks = 0_u64;
    let mut recheck = false;
    loop {
        tokio::select! {
            Some(()) = ch.saved.recv() => {
                reload_at = Some(Instant::now() + RELOAD_SETTLE);
            }
            () = async { tokio::time::sleep_until(reload_at.unwrap_or_else(Instant::now)).await },
                if reload_at.is_some() =>
            {
                reload_at = None;
                if let Some(path) = &config_path {
                    let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
                    daemon.reload(path, ms);
                    recheck = true;
                }
            }
            _ = ticker.tick() => {
                let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
                daemon.step(ms);
                play_cues(&mut daemon);
                // Every second tick: 10 a second is smooth enough for a meter.
                ticks += 1;
                // The checks also run on their own every 30 seconds (600 ticks), so a problem
                // that appears without any event, like WirePlumber dying, is still found.
                if ticks == 40 || ticks.is_multiple_of(600) || daemon.take_checks_due() {
                    recheck = true;
                }
                if ticks.is_multiple_of(2)
                    && let Some(peaks) = daemon.levels_to_send(ms)
                {
                    publisher.levels(peaks).await;
                    if let Some(peak) = daemon.mic_level_to_send(ms) {
                        publisher.mic_level(peak).await;
                    }
                }
                if ticks.is_multiple_of(2)
                    && let Some(lines) = daemon.log_to_send(ms)
                {
                    publisher.log_lines(&lines).await;
                }
            }
            Some(request) = ch.requests.recv() => {
                let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
                recheck |= request.affects_checks();
                daemon.request(request, ms);
            }
            Some(event) = ch.hotkeys.recv() => {
                let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
                daemon.hotkey(&event, ms);
                recheck = true;
            }
            _ = term.recv() => break,
            _ = int.recv() => break,
        }
        // Clients cache properties, so tell them when one changed, whatever the cause.
        let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        if let Some(plan) = daemon.take_hotkey_plan() {
            binder.register(plan);
            recheck = true;
        }
        if std::mem::take(&mut recheck)
            && let Some(findings) = daemon.refresh_findings()
        {
            publisher.findings(&findings).await;
        }
        publisher
            .publish(dbus::Summary {
                worst: daemon.worst_severity(),
                ..dbus::Summary::from(&daemon.status(ms))
            })
            .await;
    }
    tracing::info!("stopping, restoring volumes and microphones");
    daemon.shutdown();
}
