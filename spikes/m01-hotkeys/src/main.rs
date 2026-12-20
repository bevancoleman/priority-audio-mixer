//! Spike M0.1 / M0.5: do portal hold shortcuts deliver press and release reliably, and can an
//! evdev reader see the same keys without grabbing them (so Mumble's own binding still works)?
//!
//! Hold F9 and F10 repeatedly. Stop with Ctrl-C (or it stops after 100 F9 cycles).
//! Prints a summary: counts and the release latency of the portal against evdev.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use ashpd::desktop::global_shortcuts::{
    BindShortcutsOptions, GlobalShortcuts, NewShortcut,
};
use ashpd::desktop::CreateSessionOptions;
use evdev::{EventSummary, KeyCode};
use futures_util::StreamExt;

#[derive(Default)]
struct Log {
    // (key, is_down, time)
    portal: Vec<(String, bool, Instant)>,
    evdev: Vec<(String, bool, Instant)>,
}

fn main() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(run());
}

async fn run() {
    let log = Arc::new(Mutex::new(Log::default()));
    let t0 = Instant::now();

    // evdev: passive readers, no grab.
    let mut readers = 0;
    for (path, dev) in evdev::enumerate() {
        let keys = dev.supported_keys();
        if keys.is_some_and(|k| k.contains(KeyCode::KEY_F9) && k.contains(KeyCode::KEY_F10)) {
            println!("evdev: watching {} ({:?})", path.display(), dev.name());
            let log = log.clone();
            let mut stream = dev.into_event_stream().unwrap();
            tokio::spawn(async move {
                while let Ok(ev) = stream.next_event().await {
                    if let EventSummary::Key(_, code, value) = ev.destructure() {
                        let name = match code {
                            KeyCode::KEY_F9 => "F9",
                            KeyCode::KEY_F10 => "F10",
                            _ => continue,
                        };
                        if value == 2 {
                            continue;
                        }
                        let down = value == 1;
                        println!("{:>8} ms  evdev  {name} {}", t0.elapsed().as_millis(), if down { "down" } else { "up" });
                        log.lock().unwrap().evdev.push((name.into(), down, Instant::now()));
                    }
                }
            });
            readers += 1;
        }
    }
    if readers == 0 {
        println!("evdev: no readable keyboard (input group? log out and in)");
    }

    // `PAM_NO_PORTAL=1` runs the evdev reader alone, to test that it leaves other apps' keys alone.
    if std::env::var_os("PAM_NO_PORTAL").is_some() {
        println!("\nportal skipped. Press Ctrl-C to finish.\n");
        tokio::signal::ctrl_c().await.unwrap();
        summary(&log.lock().unwrap());
        return;
    }

    // portal
    let gs = GlobalShortcuts::new().await.expect("portal GlobalShortcuts");
    let session = gs.create_session(CreateSessionOptions::default()).await.expect("session");
    let shortcuts = [
        NewShortcut::new("m01-f9", "Spike F9 (hold)").preferred_trigger("F9"),
        NewShortcut::new("m01-f10", "Spike F10 (hold)").preferred_trigger("F10"),
    ];
    let bound = gs
        .bind_shortcuts(&session, &shortcuts, None, BindShortcutsOptions::default())
        .await
        .expect("bind")
        .response()
        .expect("bind response (a dialog may need confirming)");
    for s in bound.shortcuts() {
        println!("portal: bound {} -> {:?}", s.id(), s.trigger_description());
    }

    let mut act = gs.receive_activated().await.unwrap();
    let mut deact = gs.receive_deactivated().await.unwrap();
    println!("\nReady. Hold and release F9 and F10, many times. Ctrl-C to finish.\n");

    let l = log.clone();
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);
    loop {
        tokio::select! {
            Some(a) = act.next() => {
                let k = if a.shortcut_id() == "m01-f9" { "F9" } else { "F10" };
                println!("{:>8} ms  portal {k} down", t0.elapsed().as_millis());
                l.lock().unwrap().portal.push((k.into(), true, Instant::now()));
            }
            Some(d) = deact.next() => {
                let k = if d.shortcut_id() == "m01-f9" { "F9" } else { "F10" };
                println!("{:>8} ms  portal {k} up", t0.elapsed().as_millis());
                l.lock().unwrap().portal.push((k.into(), false, Instant::now()));
            }
            _ = &mut ctrl_c => break,
        }
        let done = l.lock().unwrap().portal.iter().filter(|e| e.0 == "F9" && !e.1).count() >= 100;
        if done {
            break;
        }
    }
    summary(&log.lock().unwrap());
    tokio::time::sleep(Duration::from_millis(50)).await;
}

fn summary(log: &Log) {
    println!("\n=== summary ===");
    for key in ["F9", "F10"] {
        let count = |v: &[(String, bool, Instant)], down| v.iter().filter(|e| e.0 == key && e.1 == down).count();
        println!(
            "{key}: portal down {} up {} | evdev down {} up {}",
            count(&log.portal, true),
            count(&log.portal, false),
            count(&log.evdev, true),
            count(&log.evdev, false),
        );
        let ups = |v: &[(String, bool, Instant)]| -> Vec<Instant> {
            v.iter().filter(|e| e.0 == key && !e.1).map(|e| e.2).collect()
        };
        let (p, e) = (ups(&log.portal), ups(&log.evdev));
        let mut diffs: Vec<i128> = p
            .iter()
            .zip(e.iter())
            .map(|(p, e)| p.duration_since(*e).as_micros() as i128 - e.duration_since(*p).as_micros() as i128)
            .map(|us| us / 1000)
            .collect();
        diffs.sort_unstable();
        if !diffs.is_empty() {
            println!(
                "{key}: portal release minus evdev release (ms): median {} max {}",
                diffs[diffs.len() / 2],
                diffs[diffs.len() - 1]
            );
        }
    }
}
