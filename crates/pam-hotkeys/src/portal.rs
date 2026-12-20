//! XDG `GlobalShortcuts` portal backend. Plasma delivers press and release reliably for keys no
//! other app owns (spike M0.1). A key another app already owns is reported as bound but never
//! fires, so the caller judges a hotkey by the events it sees, not by this bind result.

use std::pin::Pin;

use ashpd::desktop::{
    CreateSessionOptions, Session,
    global_shortcuts::{
        Activated, BindShortcutsOptions, Deactivated, GlobalShortcuts, NewShortcut,
    },
};
use futures_util::{Stream, StreamExt};
use tokio::sync::mpsc::UnboundedSender;

use crate::chord::KeyEvent;

/// The portal could not be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the shortcuts portal is not usable: {0}")]
pub struct PortalError(pub String);

fn err(e: impl std::fmt::Display) -> PortalError {
    PortalError(e.to_string())
}

/// What the portal says it bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bound {
    /// Hotkey id.
    pub id: String,
    /// The trigger as the portal describes it, which may differ from the one asked for (D11).
    pub trigger: String,
}

/// A live portal session. Dropping it releases the shortcuts.
pub struct PortalSession {
    // Kept alive for the life of the session.
    _gs: GlobalShortcuts,
    _session: Session<GlobalShortcuts>,
    activated: Pin<Box<dyn Stream<Item = Activated> + Send>>,
    deactivated: Pin<Box<dyn Stream<Item = Deactivated> + Send>>,
    /// What got bound.
    pub bound: Vec<Bound>,
}

impl std::fmt::Debug for PortalSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PortalSession")
            .field("bound", &self.bound)
            .finish_non_exhaustive()
    }
}

impl PortalSession {
    /// Register `(id, label, preferred trigger)` triples. Plasma may show a dialog the first
    /// time.
    ///
    /// # Errors
    /// [`PortalError`] when there is no portal, it lacks `GlobalShortcuts`, or the user refuses.
    pub async fn connect(bindings: &[(String, String, String)]) -> Result<Self, PortalError> {
        let gs = GlobalShortcuts::new().await.map_err(err)?;
        let session = gs
            .create_session(CreateSessionOptions::default())
            .await
            .map_err(err)?;
        let shortcuts: Vec<NewShortcut> = bindings
            .iter()
            .map(|(id, label, trigger)| {
                NewShortcut::new(id.clone(), label.clone()).preferred_trigger(trigger.as_str())
            })
            .collect();
        let response = gs
            .bind_shortcuts(&session, &shortcuts, None, BindShortcutsOptions::default())
            .await
            .map_err(err)?
            .response()
            .map_err(err)?;
        let bound = response
            .shortcuts()
            .iter()
            .map(|s| Bound {
                id: s.id().to_owned(),
                trigger: s.trigger_description().to_owned(),
            })
            .collect();
        let activated = Box::pin(gs.receive_activated().await.map_err(err)?);
        let deactivated = Box::pin(gs.receive_deactivated().await.map_err(err)?);
        Ok(Self {
            _gs: gs,
            _session: session,
            activated,
            deactivated,
            bound,
        })
    }

    /// Forward presses and releases until the receiver is dropped or the portal goes away.
    pub async fn forward(mut self, tx: UnboundedSender<KeyEvent>) {
        loop {
            let event = tokio::select! {
                Some(a) = self.activated.next() => KeyEvent::Pressed(a.shortcut_id().to_owned()),
                Some(d) = self.deactivated.next() => KeyEvent::Released(d.shortcut_id().to_owned()),
                else => return,
            };
            if tx.send(event).is_err() {
                return;
            }
        }
    }
}
