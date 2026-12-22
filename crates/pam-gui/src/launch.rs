//! Starting the daemon from the window, for the banner shown when it is not running.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where a `pamd` that was built or installed beside this program would be.
fn sibling(exe: &Path) -> Option<PathBuf> {
    let candidate = exe.parent()?.join("pamd");
    candidate.is_file().then_some(candidate)
}

/// Start the daemon: through the systemd user unit if one is installed (so it is supervised and
/// stops with the session), otherwise by running `pamd` directly, from beside this program if it
/// is there, else from the path.
///
/// # Errors
/// What went wrong, in words, if nothing worked.
pub fn start_daemon() -> Result<(), String> {
    let exe = std::env::current_exe().ok();
    start_daemon_with("systemctl", exe.as_deref(), "pamd")
}

/// [`start_daemon`] with the programs named, so a test can give it stand-ins.
fn start_daemon_with(systemctl: &str, exe: Option<&Path>, pamd: &str) -> Result<(), String> {
    let unit = Command::new(systemctl)
        .args(["--user", "--no-block", "start", "pamd.service"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if unit.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    let program = exe.and_then(sibling).unwrap_or_else(|| PathBuf::from(pamd));
    Command::new(&program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| {
            format!(
                "Could not start pamd ({}): {e}. Install it, or start it in a terminal.",
                program.display()
            )
        })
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
    use std::{os::unix::fs::PermissionsExt, time::Duration};

    use super::*;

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

    #[test]
    fn a_pamd_beside_the_program_is_preferred_and_a_missing_one_is_not_invented() {
        let dir = dir("sibling");
        let exe = dir.join("pam-gui");
        assert_eq!(sibling(&exe), None);
        std::fs::write(dir.join("pamd"), b"").unwrap();
        assert_eq!(sibling(&exe), Some(dir.join("pamd")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_systemd_unit_that_starts_is_all_that_is_needed() {
        let dir = dir("unit");
        let mark = dir.join("pamd-ran");
        script(&dir.join("systemctl"), "exit 0");
        script(&dir.join("pamd"), &format!("touch {}", mark.display()));
        let result = start_daemon_with(
            dir.join("systemctl").to_str().unwrap(),
            Some(&dir.join("pam-gui")),
            "pamd",
        );
        assert_eq!(result, Ok(()));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!mark.exists(), "pamd was not also started by hand");
    }

    #[test]
    fn without_a_unit_the_pamd_beside_the_program_is_run() {
        let dir = dir("beside");
        let mark = dir.join("pamd-ran");
        script(&dir.join("systemctl"), "exit 1");
        script(&dir.join("pamd"), &format!("touch {}", mark.display()));
        let result = start_daemon_with(
            dir.join("systemctl").to_str().unwrap(),
            Some(&dir.join("pam-gui")),
            "pamd-not-on-the-path",
        );
        assert_eq!(result, Ok(()));
        assert!(appears(&mark), "the sibling pamd ran");
    }

    #[test]
    fn with_no_systemctl_at_all_it_still_falls_back_to_pamd() {
        let dir = dir("nosystemctl");
        let mark = dir.join("pamd-ran");
        script(&dir.join("pamd"), &format!("touch {}", mark.display()));
        let result = start_daemon_with(
            "/nonexistent/systemctl",
            Some(&dir.join("pam-gui")),
            "pamd-not-on-the-path",
        );
        assert_eq!(result, Ok(()));
        assert!(appears(&mark));
    }

    #[test]
    fn when_nothing_can_start_the_reason_names_the_program_and_what_to_do() {
        let dir = dir("nothing");
        let err = start_daemon_with(
            "/nonexistent/systemctl",
            Some(&dir.join("pam-gui")),
            "/nonexistent/pamd",
        )
        .unwrap_err();
        assert!(
            err.starts_with("Could not start pamd (/nonexistent/pamd)"),
            "{err}"
        );
        assert!(
            err.contains("Install it, or start it in a terminal"),
            "{err}"
        );
    }

    #[test]
    fn the_shortcut_settings_use_the_first_program_that_starts() {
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
        let err = open_first(&[("/nonexistent/a", &[]), ("/nonexistent/b", &[])]).unwrap_err();
        assert!(
            err.contains("System Settings → Keyboard → Shortcuts"),
            "{err}"
        );
        assert!(open_first(&[]).is_err());
    }
}
