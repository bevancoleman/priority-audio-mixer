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
struct Raiser {
    state: Mutex<RaiseState>,
}

#[derive(Default)]
struct RaiseState {
    callback: Option<Arc<dyn Fn() + Send + Sync>>,
    pending: bool,
}

impl Raiser {
    const fn new() -> Self {
        Self {
            state: Mutex::new(RaiseState {
                callback: None,
                pending: false,
            }),
        }
    }

    fn on_raise(&self, callback: impl Fn() + Send + Sync + 'static) {
        let callback: Arc<dyn Fn() + Send + Sync> = Arc::new(callback);
        let pending = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            state.callback = Some(Arc::clone(&callback));
            std::mem::take(&mut state.pending)
        };
        if pending {
            callback();
        }
    }

    fn raise(&self) {
        let callback = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            if state.callback.is_none() {
                state.pending = true;
            }
            state.callback.clone()
        };
        if let Some(callback) = callback {
            callback();
        }
    }
}

static RAISER: Raiser = Raiser::new();

/// Say what to do when a second launch asks the window to show itself.
pub fn on_raise(callback: impl Fn() + Send + Sync + 'static) {
    RAISER.on_raise(callback);
}

struct Window(&'static Raiser);

#[interface(name = "io.github.bevancoleman.PriorityAudioMixer.Window")]
impl Window {
    /// Show the window and bring it to the front.
    fn raise(&self) {
        self.0.raise();
    }
}

/// What starting up found.
#[derive(Debug, PartialEq, Eq)]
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
    claim_on(None, &RAISER)
}

/// [`claim`] on the bus at `address` (the session bus when `None`), with `raiser` to run when
/// asked to show the window. A test gives it a bus and a raiser of its own.
fn claim_on(address: Option<String>, raiser: &'static Raiser) -> Outcome {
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
                match hold_name(address.as_deref(), raiser).await {
                    Ok(connection) => {
                        let _ = tx.send(Outcome::First);
                        // Dropping the connection would give the name up.
                        let _keep = connection;
                        std::future::pending::<()>().await;
                    }
                    Err(Taken::Yes) => {
                        let outcome = if ask_to_raise(address.as_deref()).await {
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

/// A connection builder for the bus at `address`, or for the session bus.
fn bus(address: Option<&str>) -> zbus::connection::Builder<'_> {
    address.map_or_else(
        zbus::connection::Builder::session,
        zbus::connection::Builder::address,
    )
}

async fn hold_name(
    address: Option<&str>,
    raiser: &'static Raiser,
) -> Result<zbus::Connection, Taken> {
    bus(address)
        .serve_at(WINDOW_PATH, Window(raiser))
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

async fn ask_to_raise(address: Option<&str>) -> bool {
    let Ok(connection) = bus(address).build().await else {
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
    use std::{
        io::{BufRead, BufReader},
        process::{Child, Command, Stdio},
        sync::atomic::{AtomicUsize, Ordering},
    };

    use super::*;

    fn leak(raiser: Raiser) -> &'static Raiser {
        Box::leak(Box::new(raiser))
    }

    #[test]
    fn a_request_before_the_window_exists_is_delivered_when_it_does() {
        let raiser = Raiser::new();
        raiser.raise();
        let seen = Arc::new(Mutex::new(0));
        let counter = Arc::clone(&seen);
        raiser.on_raise(move || *counter.lock().unwrap() += 1);
        assert_eq!(*seen.lock().unwrap(), 1, "the early request arrives");
        raiser.raise();
        assert_eq!(*seen.lock().unwrap(), 2, "and later ones as they come");
    }

    #[test]
    fn an_early_request_is_delivered_once_not_on_every_later_registration() {
        let raiser = Raiser::new();
        raiser.raise();
        let count = Arc::new(AtomicUsize::new(0));
        let first = Arc::clone(&count);
        raiser.on_raise(move || {
            first.fetch_add(1, Ordering::SeqCst);
        });
        let second = Arc::clone(&count);
        raiser.on_raise(move || {
            second.fetch_add(10, Ordering::SeqCst);
        });
        assert_eq!(
            count.load(Ordering::SeqCst),
            1,
            "the second registration finds nothing waiting"
        );
    }

    /// A session bus of its own that dies with the test.
    struct PrivateBus {
        child: Child,
        address: String,
    }

    impl PrivateBus {
        fn start() -> Option<Self> {
            let mut child = Command::new("dbus-daemon")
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
    }

    impl Drop for PrivateBus {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    #[test]
    fn the_first_window_holds_the_name_and_a_second_launch_raises_it_and_exits() {
        let Some(bus) = PrivateBus::start() else {
            eprintln!("skipped: dbus-daemon is not installed");
            return;
        };
        let hits = Arc::new(AtomicUsize::new(0));
        let raiser = leak(Raiser::new());
        let counter = Arc::clone(&hits);
        raiser.on_raise(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(claim_on(Some(bus.address.clone()), raiser), Outcome::First);
        assert_eq!(hits.load(Ordering::SeqCst), 0, "claiming does not raise");
        // The second launch has a raiser of its own that must not be used.
        let other = leak(Raiser::new());
        assert_eq!(
            claim_on(Some(bus.address.clone()), other),
            Outcome::AlreadyOpen
        );
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "the open window was asked to show itself"
        );
        assert_eq!(
            claim_on(Some(bus.address.clone()), other),
            Outcome::AlreadyOpen
        );
        assert_eq!(hits.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_request_made_before_the_window_is_ready_waits_for_it() {
        let Some(bus) = PrivateBus::start() else {
            eprintln!("skipped: dbus-daemon is not installed");
            return;
        };
        let raiser = leak(Raiser::new());
        assert_eq!(claim_on(Some(bus.address.clone()), raiser), Outcome::First);
        assert_eq!(
            claim_on(Some(bus.address.clone()), leak(Raiser::new())),
            Outcome::AlreadyOpen
        );
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&hits);
        raiser.on_raise(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(
            hits.load(Ordering::SeqCst),
            1,
            "the window shows itself as soon as it can"
        );
    }

    #[test]
    fn a_name_held_by_something_that_does_not_answer_still_opens_a_window() {
        let Some(bus) = PrivateBus::start() else {
            eprintln!("skipped: dbus-daemon is not installed");
            return;
        };
        // Something else owns the name and has no `Raise` to call.
        let address = bus.address.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
        let squatter = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async move {
                let _held = zbus::connection::Builder::address(address.as_str())
                    .name(WINDOW_NAME)
                    .build()
                    .await
                    .unwrap();
                ready_tx.send(()).unwrap();
                // zbus runs the connection on its own threads, so waiting here is fine.
                let _ = done_rx.recv();
            });
        });
        ready_rx.recv().unwrap();
        assert_eq!(
            claim_on(Some(bus.address.clone()), leak(Raiser::new())),
            Outcome::Unknown,
            "do not leave the person with nothing"
        );
        done_tx.send(()).unwrap();
        squatter.join().unwrap();
    }

    #[test]
    fn with_no_bus_to_ask_a_window_opens_anyway() {
        assert_eq!(
            claim_on(
                Some("unix:path=/nonexistent/pam-test-bus".into()),
                leak(Raiser::new())
            ),
            Outcome::Unknown
        );
        assert_eq!(
            claim_on(Some("not an address".into()), leak(Raiser::new())),
            Outcome::Unknown
        );
    }
}
