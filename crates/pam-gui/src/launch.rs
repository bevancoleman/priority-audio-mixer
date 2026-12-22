//! Starting and stopping the daemon from the window, and opening Plasma's shortcut settings.
//!
//! The daemon is only ever started and stopped through its systemd user unit, `pamd.service`.
//! That keeps one copy of it, supervised, restarted after a crash and stopped with the session.
//! The window never runs a `pamd` of its own.

use std::io::ErrorKind;
use std::process::{Command, Stdio};

/// The daemon's systemd user unit.
const UNIT: &str = "pamd.service";

/// Start the daemon through its systemd user unit. It returns as soon as systemd has queued the
/// start, so the window does not wait: the window learns the daemon is up when it answers.
///
/// # Errors
/// What went wrong, in words, if systemd would not take the request.
pub fn start_daemon() -> Result<(), String> {
    systemctl_user("systemctl", "start", UNIT)
}

/// Stop the daemon through its systemd user unit. The daemon puts every volume and microphone
/// back as it goes, which can take a few seconds, so this too only queues the stop.
///
/// # Errors
/// What went wrong, in words, if systemd would not take the request.
pub fn stop_daemon() -> Result<(), String> {
    systemctl_user("systemctl", "stop", UNIT)
}

/// Why the daemon is not running, if it started and then stopped: `None` when it is running,
/// stopped on request, or was never started. `systemctl start` only queues the start, so a
/// daemon that exits at once (a config with a mistake, or another copy already running) is not
/// reported by it; the unit's state is.
#[must_use]
pub fn service_problem() -> Option<String> {
    service_problem_with("systemctl", UNIT)
}

fn service_problem_with(systemctl: &str, unit: &str) -> Option<String> {
    let output = Command::new(systemctl)
        .args([
            "--user",
            "show",
            unit,
            "-p",
            "ActiveState",
            "-p",
            "ExecMainStatus",
        ])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(str::trim)
    };
    if value("ActiveState") != Some("failed") {
        return None;
    }
    let status = value("ExecMainStatus").unwrap_or("?");
    let likely = if status == "1" {
        " Usually the config file has a mistake, or another copy of pamd is already running."
    } else {
        ""
    };
    Some(format!(
        "The daemon started and then stopped (it exited with status {status}).{likely} Details: journalctl --user -u {unit}"
    ))
}

/// `systemctl --user --no-block VERB UNIT`, with `systemctl` named so a test can give a
/// stand-in. A failure comes back as a sentence a person can act on.
fn systemctl_user(systemctl: &str, verb: &str, unit: &str) -> Result<(), String> {
    let output = Command::new(systemctl)
        .args(["--user", "--no-block", verb, unit])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            if e.kind() == ErrorKind::NotFound {
                format!("Could not {verb} the daemon: systemctl was not found, and the daemon is only started and stopped through systemd.")
            } else {
                format!("Could not {verb} the daemon: {e}.")
            }
        })?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let said = said.trim();
    if said.contains("not found") || said.contains("not-found") {
        Err(format!(
            "Could not {verb} the daemon: the {unit} service is not installed. Install the priority-audio-mixer package, or from a source build run scripts/dev-systemd-unit.sh."
        ))
    } else if said.is_empty() {
        Err(format!("Could not {verb} the daemon: systemctl failed."))
    } else {
        Err(format!("Could not {verb} the daemon: {said}"))
    }
}

/// The programs that open Plasma's keyboard shortcut settings, best first: Plasma 6's
/// `kcmshell6`, then System Settings itself.
const SHORTCUT_SETTINGS: [(&str, &[&str]); 2] = [
    ("kcmshell6", &["kcm_keys"]),
    ("systemsettings", &["kcm_keys"]),
];

/// Open Plasma's keyboard shortcut settings, where the key the desktop gave a hotkey is
/// changed.
///
/// # Errors
/// In words, if neither program could be started.
pub fn open_shortcut_settings() -> Result<(), String> {
    open_first(&SHORTCUT_SETTINGS)
}

/// Start the first of `programs` that can be started.
fn open_first(programs: &[(&str, &[&str])]) -> Result<(), String> {
    for (program, args) in programs {
        let started = Command::new(program)
            .args(*args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if started.is_ok() {
            return Ok(());
        }
    }
    Err("Could not open the shortcut settings. Open System Settings → Keyboard → Shortcuts yourself.".to_owned())
}

#[cfg(test)]
mod tests {
    use std::{
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        time::Duration,
    };

    use super::*;

    /// Tests that write a script and then run it take turns. Another test forking while a
    /// script is still open for writing hands the child that open file, and running the script
    /// then fails with "Text file busy".
    static TURNS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn take_turn() -> std::sync::MutexGuard<'static, ()> {
        TURNS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A directory of its own, emptied.
    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pam-launch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A shell script that is a stand-in program.
    fn script(path: &Path, body: &str) {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Wait for a program started in the background to leave its mark.
    fn appears(path: &Path) -> bool {
        for _ in 0..100 {
            if path.exists() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// A `systemctl` that writes its arguments to `log` and then runs `body`.
    fn systemctl(dir: &Path, log: &Path, body: &str) -> String {
        let path = dir.join("systemctl");
        script(&path, &format!("echo \"$@\" >> {}\n{body}", log.display()));
        path.to_str().unwrap().to_owned()
    }

    #[test]
    fn starting_asks_the_user_unit_to_start_without_waiting_and_runs_nothing_else() {
        let _turn = take_turn();
        let dir = dir("start");
        let log = dir.join("calls");
        let mark = dir.join("pamd-ran");
        // A `pamd` on the path or beside the program must never be run by hand.
        script(&dir.join("pamd"), &format!("touch {}", mark.display()));
        let ctl = systemctl(&dir, &log, "exit 0");
        assert_eq!(systemctl_user(&ctl, "start", UNIT), Ok(()));
        let calls = std::fs::read_to_string(&log).unwrap();
        assert_eq!(calls.trim(), "--user --no-block start pamd.service");
        std::thread::sleep(Duration::from_millis(300));
        assert!(!mark.exists(), "pamd was not started by hand");
    }

    #[test]
    fn stopping_asks_the_user_unit_to_stop_without_waiting() {
        let _turn = take_turn();
        let dir = dir("stop");
        let log = dir.join("calls");
        let ctl = systemctl(&dir, &log, "exit 0");
        assert_eq!(systemctl_user(&ctl, "stop", UNIT), Ok(()));
        let calls = std::fs::read_to_string(&log).unwrap();
        assert_eq!(calls.trim(), "--user --no-block stop pamd.service");
    }

    #[test]
    fn a_unit_that_is_not_installed_says_so_and_how_to_install_it() {
        let _turn = take_turn();
        let dir = dir("missing");
        let ctl = systemctl(
            &dir,
            &dir.join("calls"),
            "echo 'Failed to start pamd.service: Unit pamd.service not found.' >&2; exit 5",
        );
        let err = systemctl_user(&ctl, "start", UNIT).unwrap_err();
        assert!(err.starts_with("Could not start the daemon"), "{err}");
        assert!(
            err.contains("pamd.service service is not installed"),
            "{err}"
        );
        assert!(err.contains("scripts/dev-systemd-unit.sh"), "{err}");
        let err = systemctl_user(&ctl, "stop", UNIT).unwrap_err();
        assert!(err.starts_with("Could not stop the daemon"), "{err}");
    }

    #[test]
    fn any_other_failure_passes_on_what_systemctl_said() {
        let _turn = take_turn();
        let dir = dir("refused");
        let ctl = systemctl(
            &dir,
            &dir.join("calls"),
            "echo 'Failed to connect to user scope bus' >&2; exit 1",
        );
        assert_eq!(
            systemctl_user(&ctl, "stop", UNIT),
            Err("Could not stop the daemon: Failed to connect to user scope bus".to_owned())
        );
        let quiet = systemctl(&dir, &dir.join("calls"), "exit 1");
        assert_eq!(
            systemctl_user(&quiet, "start", UNIT),
            Err("Could not start the daemon: systemctl failed.".to_owned())
        );
    }

    #[test]
    fn with_no_systemctl_at_all_nothing_is_attempted_by_other_means() {
        let _turn = take_turn();
        let dir = dir("nosystemctl");
        let mark = dir.join("pamd-ran");
        script(&dir.join("pamd"), &format!("touch {}", mark.display()));
        let err = systemctl_user("/nonexistent/systemctl", "start", UNIT).unwrap_err();
        assert!(err.contains("systemctl was not found"), "{err}");
        assert!(
            err.contains("only started and stopped through systemd"),
            "{err}"
        );
        std::thread::sleep(Duration::from_millis(300));
        assert!(!mark.exists());
    }

    #[test]
    fn a_daemon_that_started_and_failed_is_explained() {
        let _turn = take_turn();
        let dir = dir("failed");
        let ctl = systemctl(
            &dir,
            &dir.join("calls"),
            "printf 'ActiveState=failed\\nExecMainStatus=1\\n'",
        );
        let said = service_problem_with(&ctl, UNIT).unwrap();
        assert!(said.contains("exited with status 1"), "{said}");
        assert!(said.contains("config file has a mistake"), "{said}");
        assert!(said.contains("journalctl --user -u pamd.service"), "{said}");
        let other = systemctl(
            &dir,
            &dir.join("calls"),
            "printf 'ActiveState=failed\\nExecMainStatus=139\\n'",
        );
        let said = service_problem_with(&other, UNIT).unwrap();
        assert!(
            said.contains("status 139") && !said.contains("config file"),
            "{said}"
        );
    }

    #[test]
    fn a_daemon_that_is_running_or_was_stopped_on_request_has_no_problem() {
        let _turn = take_turn();
        let dir = dir("fine");
        for state in ["active", "inactive", "activating"] {
            let ctl = systemctl(
                &dir,
                &dir.join("calls"),
                &format!("printf 'ActiveState={state}\\nExecMainStatus=0\\n'"),
            );
            assert_eq!(service_problem_with(&ctl, UNIT), None, "{state}");
        }
        assert_eq!(service_problem_with("/nonexistent/systemctl", UNIT), None);
    }

    /// `systemctl --user is-active pamd.service`, as the word it prints.
    fn unit_state() -> String {
        let out = Command::new("systemctl")
            .args(["--user", "is-active", UNIT])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// Wait up to `seconds` for the unit to be in `state`.
    fn becomes(state: &str, seconds: u64) -> bool {
        for _ in 0..seconds * 10 {
            if unit_state() == state {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    /// The real thing: needs the unit installed in the user's systemd (run
    /// `scripts/dev-systemd-unit.sh` first) and a session bus, so it is not part of a normal
    /// test run. `cargo test --locked -- --ignored the_real_user_unit`.
    ///
    /// It runs with no terminal and no password agent, which is how the window runs: if
    /// starting or stopping needed an administrator's password it would fail here.
    #[test]
    #[ignore = "needs the pamd user unit installed in the real systemd"]
    fn the_real_user_unit_starts_and_stops_without_asking_for_a_password() {
        stop_daemon().unwrap();
        assert!(becomes("inactive", 15), "stopped to begin with");
        start_daemon().unwrap();
        assert!(becomes("active", 10), "started: {}", unit_state());
        // Starting what is running is not an error.
        start_daemon().unwrap();
        stop_daemon().unwrap();
        assert!(becomes("inactive", 15), "stopped: {}", unit_state());
        // Nor is stopping what is stopped.
        stop_daemon().unwrap();
    }

    #[test]
    fn the_shortcut_settings_use_the_first_program_that_starts() {
        let _turn = take_turn();
        let dir = dir("shortcuts");
        let first = dir.join("first-ran");
        let second = dir.join("second-ran");
        script(&dir.join("one"), &format!("touch {}", first.display()));
        script(&dir.join("two"), &format!("touch {}", second.display()));
        let one = dir.join("one");
        let two = dir.join("two");
        let args: &[&str] = &["kcm_keys"];
        // The first is missing, so the second is used.
        let result = open_first(&[("/nonexistent/one", args), (two.to_str().unwrap(), args)]);
        assert_eq!(result, Ok(()));
        assert!(appears(&second));
        // Both present: only the first runs.
        let _ = std::fs::remove_file(&second);
        let result = open_first(&[(one.to_str().unwrap(), args), (two.to_str().unwrap(), args)]);
        assert_eq!(result, Ok(()));
        assert!(appears(&first));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!second.exists());
    }

    #[test]
    fn with_no_settings_program_the_person_is_told_where_to_go() {
        let _turn = take_turn();
        let err = open_first(&[("/nonexistent/a", &[]), ("/nonexistent/b", &[])]).unwrap_err();
        assert!(
            err.contains("System Settings → Keyboard → Shortcuts"),
            "{err}"
        );
        assert!(open_first(&[]).is_err());
    }
}
