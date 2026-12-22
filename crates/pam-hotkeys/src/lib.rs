//! Global hotkeys for Priority Audio Mixer.
//!
//! Two backends behind one stream of [`KeyEvent`]s: the XDG `GlobalShortcuts` portal, and evdev.
//! Which one a hotkey uses is decided by [`plan`], from what spikes M0.1 and M0.5 found:
//!
//! - The portal delivers press and release reliably, but takes a key exclusively. Another app's
//!   own binding on that key stops working.
//! - evdev reads keys without taking them, so a key the chat app handles itself (a `talk-to`
//!   with `rpc = false`, such as Mumble's shout key) must use it.

pub mod chord;
pub mod evdev_backend;
pub mod portal;

use pam_config::{Action, Config};
use tokio::sync::mpsc::UnboundedSender;

pub use chord::{BadChord, Chord, ChordTracker, KeyEvent};
pub use portal::{Bound, PortalError, PortalSession};

/// Which backend a hotkey should use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    /// The shortcuts portal.
    Portal,
    /// evdev, which does not take the key from other apps.
    Evdev,
}

/// One hotkey ready to register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    /// Hotkey id from the config.
    pub id: String,
    /// Display name.
    pub label: String,
    /// The trigger text.
    pub trigger: String,
    /// Backend to use.
    pub backend: Backend,
}

/// What to register, and what could not be.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Hotkeys to register.
    pub hotkeys: Vec<Planned>,
    /// Hotkeys with no trigger yet (unbound until the user picks a key).
    pub unbound: Vec<String>,
    /// Hotkeys whose trigger could not be understood, with the reason.
    pub invalid: Vec<(String, BadChord)>,
}

/// Decide a backend for every hotkey in `config`.
#[must_use]
pub fn plan(config: &Config) -> Plan {
    let mut plan = Plan::default();
    for h in &config.hotkeys {
        if h.trigger.trim().is_empty() {
            plan.unbound.push(h.id.clone());
            continue;
        }
        if let Err(e) = Chord::parse(&h.trigger) {
            plan.invalid.push((h.id.clone(), e));
            continue;
        }
        let pass_through = matches!(h.action, Action::TalkTo { rpc: false, .. });
        plan.hotkeys.push(Planned {
            id: h.id.clone(),
            label: h.label.clone(),
            trigger: h.trigger.clone(),
            backend: if pass_through {
                Backend::Evdev
            } else {
                Backend::Portal
            },
        });
    }
    plan
}

/// What [`start`] ended up doing.
#[derive(Debug, Default)]
pub struct Started {
    /// Hotkeys on the portal, with what the portal says it bound.
    pub portal: Vec<Bound>,
    /// Hotkeys on evdev.
    pub evdev: Vec<String>,
    /// Set to stop the evdev threads.
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The task that forwards the portal's events, which holds the portal session open.
    portal_task: Option<tokio::task::JoinHandle<()>>,
    /// Why the portal was not used, when its hotkeys fell back to evdev.
    pub portal_error: Option<PortalError>,
}

impl Started {
    /// Let go of every hotkey: the portal session is closed, and the evdev threads end.
    pub fn stop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(task) = self.portal_task.take() {
            task.abort();
        }
    }
}

/// Register the planned hotkeys and forward their events to `tx`. If the portal is not usable its
/// hotkeys move to evdev, which delivers release reliably, so hold mode still works.
pub async fn start(plan: &Plan, tx: UnboundedSender<KeyEvent>) -> Started {
    let mut started = Started::default();
    let mut evdev: Vec<(String, Chord)> = Vec::new();
    let mut for_portal = Vec::new();
    for p in &plan.hotkeys {
        match p.backend {
            Backend::Evdev => {
                if let Ok(c) = Chord::parse(&p.trigger) {
                    evdev.push((p.id.clone(), c));
                }
            }
            Backend::Portal => {
                for_portal.push((p.id.clone(), p.label.clone(), p.trigger.clone()));
            }
        }
    }
    if !for_portal.is_empty() {
        match PortalSession::connect(&for_portal).await {
            Ok(session) => {
                started.portal.clone_from(&session.bound);
                started.portal_task = Some(tokio::spawn(session.forward(tx.clone())));
            }
            Err(e) => {
                tracing::warn!("{e}; using evdev for every hotkey");
                started.portal_error = Some(e);
                for (id, _, trigger) in &for_portal {
                    if let Ok(c) = Chord::parse(trigger) {
                        evdev.push((id.clone(), c));
                    }
                }
            }
        }
    }
    started.evdev = evdev.iter().map(|(id, _)| id.clone()).collect();
    evdev_backend::spawn(evdev, tx, std::sync::Arc::clone(&started.stop));
    started
}

#[cfg(test)]
mod stop_tests {
    use super::*;

    #[tokio::test]
    async fn stopping_ends_the_portal_task_and_tells_the_evdev_threads() {
        let mut started = Started::default();
        let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
        started.portal_task = Some(tokio::spawn(async move {
            // Stands in for the portal session: alive until aborted, which drops `done_tx`.
            let _held = done_tx;
            std::future::pending::<()>().await;
        }));
        assert!(!started.stop.load(std::sync::atomic::Ordering::SeqCst));
        started.stop();
        assert!(started.stop.load(std::sync::atomic::Ordering::SeqCst));
        assert!(
            done_rx.await.is_err(),
            "the task was dropped, so the session is released"
        );
        started.stop(); // twice is fine
    }
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)] // `is_empty()` reads better than comparing to an empty list
mod tests {
    use super::*;

    fn config(extra: &str) -> Config {
        let text = format!(
            r#"
version = 1
active_profile = "p"
[[apps]]
id = "mumble"
label = "Mumble"
role = "chat"
[[profiles]]
id = "p"
label = "P"
default_target = "mumble"
priority = ["mumble"]
duck = {{ chat = 0.5, game = 0.5, media = 0.5 }}
{extra}"#
        );
        Config::from_toml(&text).unwrap()
    }

    #[test]
    fn pass_through_keys_use_evdev_and_the_rest_use_the_portal() {
        let c = config(
            r#"
[[hotkeys]]
id = "talk"
label = "Talk"
mode = "hold"
trigger = "F9"
action = { kind = "talk-to", chat = "mumble", rpc = true }
[[hotkeys]]
id = "shout"
label = "Shout"
mode = "hold"
trigger = "F10"
action = { kind = "talk-to", chat = "mumble", rpc = false }
"#,
        );
        let p = plan(&c);
        assert_eq!(p.hotkeys[0].backend, Backend::Portal);
        assert_eq!(p.hotkeys[1].backend, Backend::Evdev);
    }

    #[test]
    fn unbound_and_invalid_triggers_are_reported_not_registered() {
        let c = config(
            r#"
[[hotkeys]]
id = "none"
label = "None"
mode = "toggle"
trigger = ""
action = { kind = "mute-all" }
[[hotkeys]]
id = "bad"
label = "Bad"
mode = "hold"
trigger = "Hyper+Nope"
action = { kind = "mute-all" }
"#,
        );
        let p = plan(&c);
        assert!(p.hotkeys.is_empty());
        assert_eq!(p.unbound, vec!["none".to_owned()]);
        assert_eq!(p.invalid.len(), 1);
        assert_eq!(p.invalid[0].0, "bad");
    }

    #[test]
    fn the_shipped_default_config_plans_cleanly() {
        let c = Config::from_toml(pam_config::DEFAULT_TOML).unwrap();
        let p = plan(&c);
        assert_eq!(p.hotkeys.len(), 1, "only F9 is bound out of the box");
        assert_eq!(
            p.unbound,
            vec!["whisper-mumble".to_owned(), "casual-mode".to_owned()]
        );
        assert!(p.invalid.is_empty());
    }
}
