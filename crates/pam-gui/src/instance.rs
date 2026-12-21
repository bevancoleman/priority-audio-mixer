//! One window at a time. The first window claims a name on the session bus and offers `Raise`;
//! a second launch finds the name taken, asks the first window to show itself, and exits. With
//! the window living in the tray, "start it again" has to mean "show the one that is there".

use std::sync::{Arc, Mutex};

use zbus::interface;

/// The window's own bus name (the daemon's is different, so the two never clash).
pub const WINDOW_NAME: &str = "io.github.bevancoleman.PriorityAudioMixer.Window";
const WINDOW_PATH: &str = "/io/github/bevancoleman/PriorityAudioMixer/Window";
const WINDOW_INTERFACE: &str = "io.github.bevancoleman.PriorityAudioMixer.Window";

/// What the first window does when asked to show itself. It is set once the window exists;
/// a request that arrives sooner is remembered and delivered then.
#[derive(Default)]
struct Raiser {
    callback: Option<Arc<dyn Fn() + Send + Sync>>,
    pending: bool,
}

static RAISER: Mutex<Raiser> = Mutex::new(Raiser {
    callback: None,
    pending: false,
});

/// Say what to do when a second launch asks the window to show itself.
pub fn on_raise(callback: impl Fn() + Send + Sync + 'static) {
    let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(callback);
    let pending = {
        let Ok(mut raiser) = RAISER.lock() else {
            return;
        };
        raiser.callback = Some(Arc::clone(&callback));
        std::mem::take(&mut raiser.pending)
    };
    if pending {
        callback();
    }
}

fn raise() {
    let callback = {
        let Ok(mut raiser) = RAISER.lock() else {
            return;
        };
        if raiser.callback.is_none() {
            raiser.pending = true;
        }
        raiser.callback.clone()
    };
    if let Some(callback) = callback {
        callback();
    }
}

struct Window;

#[interface(name = "io.github.bevancoleman.PriorityAudioMixer.Window")]
impl Window {
    /// Show the window and bring it to the front.
    #[allow(clippy::unused_self)] // a D-Bus method takes `self`
    fn raise(&self) {
        raise();
    }
}

/// What starting up found.
pub enum Outcome {
    /// This is the only window. The name is held by a thread that lives as long as the process.
    First,
    /// Another window is open and has been asked to show itself. Exit.
    AlreadyOpen,
    /// The bus could not be used, so there is no way to know. Open the window anyway.
    Unknown,
}

/// Claim the window's name, or ask the window that holds it to show itself.
///
/// The bus connection lives on its own thread with its own runtime, because the window's Qt
/// event loop is not one zbus can use. For the first window that thread never returns.
pub fn claim() -> Outcome {
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("pam-gui-instance".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                let _ = tx.send(Outcome::Unknown);
                return;
            };
            runtime.block_on(async move {
                match hold_name().await {
                    Ok(connection) => {
                        let _ = tx.send(Outcome::First);
                        // Dropping the connection would give the name up.
                        let _keep = connection;
                        std::future::pending::<()>().await;
                    }
                    Err(Taken::Yes) => {
                        let outcome = if ask_to_raise().await {
                            Outcome::AlreadyOpen
                        } else {
                            // Something holds the name but does not answer (hung, or not
                            // ours): do not leave the person with nothing.
                            Outcome::Unknown
                        };
                        let _ = tx.send(outcome);
                    }
                    Err(Taken::No) => {
                        let _ = tx.send(Outcome::Unknown);
                    }
                }
            });
        });
    if spawned.is_err() {
        return Outcome::Unknown;
    }
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap_or(Outcome::Unknown)
}

enum Taken {
    Yes,
    No,
}

async fn hold_name() -> Result<zbus::Connection, Taken> {
    zbus::connection::Builder::session()
        .serve_at(WINDOW_PATH, Window)
        .name(WINDOW_NAME)
        // zbus asks to take a name over from its owner unless told not to, which would make
        // every new window steal the name from the open one.
        .allow_name_replacements(false)
        .replace_existing_names(false)
        .build()
        .await
        .map_err(|e| {
            if std::env::var_os("PAM_GUI_DEBUG").is_some() {
                eprintln!("pam-gui: could not take the window name: {e:?}");
            }
            match e {
                zbus::Error::NameTaken => Taken::Yes,
                _ => Taken::No,
            }
        })
}

async fn ask_to_raise() -> bool {
    let Ok(connection) = zbus::Connection::session().await else {
        return false;
    };
    connection
        .call_method(
            Some(WINDOW_NAME),
            WINDOW_PATH,
            Some(WINDOW_INTERFACE),
            "Raise",
            &(),
        )
        .await
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_before_the_window_exists_is_delivered_when_it_does() {
        // One test owns the static, so it runs the whole story.
        raise();
        let seen = Arc::new(Mutex::new(0));
        let counter = Arc::clone(&seen);
        on_raise(move || *counter.lock().unwrap() += 1);
        assert_eq!(*seen.lock().unwrap(), 1, "the early request arrives");
        raise();
        assert_eq!(*seen.lock().unwrap(), 2, "and later ones as they come");
    }
}
