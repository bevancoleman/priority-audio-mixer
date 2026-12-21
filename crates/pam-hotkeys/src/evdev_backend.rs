//! evdev backend: reads key events from `/dev/input` without grabbing them, so other apps (such
//! as Mumble's own shout key) still see the key (spike M0.5). Needs the `input` group.
//!
//! One thread per keyboard, plus one that looks for newly plugged keyboards every few seconds.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use evdev::{Device, EventSummary, KeyCode};
use tokio::sync::mpsc::UnboundedSender;

use crate::chord::{Chord, ChordTracker, KeyEvent};

const RESCAN: Duration = Duration::from_secs(3);

/// How many keyboards could be read, for the setup check (S7).
#[must_use]
pub fn readable_keyboards() -> usize {
    evdev::enumerate().filter(|(_, d)| is_keyboard(d)).count()
}

fn is_keyboard(d: &Device) -> bool {
    d.supported_keys()
        .is_some_and(|k| k.contains(KeyCode::KEY_A) && k.contains(KeyCode::KEY_F9))
}

/// Start watching. Threads run until the receiving end of `tx` is dropped, or `stop` is set. A
/// thread that is waiting on a keyboard notices `stop` at that keyboard's next key.
pub fn spawn(bindings: Vec<(String, Chord)>, tx: UnboundedSender<KeyEvent>, stop: Arc<AtomicBool>) {
    if bindings.is_empty() {
        return;
    }
    let tracker = Arc::new(Mutex::new(ChordTracker::new(bindings)));
    thread::spawn(move || {
        let mut active: HashSet<PathBuf> = HashSet::new();
        let (gone_tx, gone_rx) = std::sync::mpsc::channel::<PathBuf>();
        loop {
            while let Ok(p) = gone_rx.try_recv() {
                active.remove(&p);
            }
            if tx.is_closed() || stop.load(Ordering::SeqCst) {
                return;
            }
            for (path, dev) in evdev::enumerate() {
                if !is_keyboard(&dev) || active.contains(&path) {
                    continue;
                }
                tracing::info!("hotkeys: watching {} ({:?})", path.display(), dev.name());
                active.insert(path.clone());
                read(
                    dev,
                    path,
                    Arc::clone(&tracker),
                    tx.clone(),
                    gone_tx.clone(),
                    Arc::clone(&stop),
                );
            }
            thread::sleep(RESCAN);
        }
    });
}

fn read(
    mut dev: Device,
    path: PathBuf,
    tracker: Arc<Mutex<ChordTracker>>,
    tx: UnboundedSender<KeyEvent>,
    gone: std::sync::mpsc::Sender<PathBuf>,
    stop: Arc<AtomicBool>,
) {
    thread::spawn(move || {
        loop {
            match dev.fetch_events() {
                Ok(_) if stop.load(Ordering::SeqCst) => return,
                Ok(events) => {
                    for ev in events {
                        if let EventSummary::Key(_, code, value) = ev.destructure() {
                            let out = tracker
                                .lock()
                                .unwrap_or_else(PoisonError::into_inner)
                                .event(code, value);
                            for e in out {
                                if tx.send(e).is_err() {
                                    return;
                                }
                            }
                        }
                    }
                }
                Err(e) => {
                    // Unplugged. Anything held on it is let go, so no hotkey sticks (B1).
                    tracing::info!("hotkeys: {} went away: {e}", path.display());
                    let out = tracker
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .release_all();
                    for e in out {
                        let _ = tx.send(e);
                    }
                    let _ = gone.send(path);
                    return;
                }
            }
        }
    });
}
