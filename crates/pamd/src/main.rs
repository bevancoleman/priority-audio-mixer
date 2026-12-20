//! `pamd`: the Priority Audio Mixer daemon.

mod daemon;
mod files;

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

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    // `RUST_LOG=debug pamd` for more detail. The default shows what the daemon decides.
    tracing_subscriber::fmt()
        .with_target(false)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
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
    let plan = pam_hotkeys::plan(&config);
    for (id, why) in &plan.invalid {
        tracing::warn!("hotkey `{id}` ignored: {why}");
    }
    tokio::spawn(async move {
        let started = pam_hotkeys::start(&plan, tx).await;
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
    });
    run(Daemon::new(graph, config, state_path), rx).await;
    std::process::ExitCode::SUCCESS
}

async fn run<G: Graph>(
    mut daemon: Daemon<G>,
    mut hotkeys: tokio::sync::mpsc::UnboundedReceiver<pam_hotkeys::KeyEvent>,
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
    loop {
        tokio::select! {
            _ = ticker.tick() => {
                let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
                daemon.step(ms);
            }
            Some(event) = hotkeys.recv() => {
                let ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
                daemon.hotkey(&event, ms);
            }
            _ = term.recv() => break,
            _ = int.recv() => break,
        }
    }
    tracing::info!("stopping, restoring volumes and microphones");
    daemon.shutdown();
}
