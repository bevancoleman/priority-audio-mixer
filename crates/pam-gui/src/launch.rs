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
    let unit = Command::new("systemctl")
        .args(["--user", "--no-block", "start", "pamd.service"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if unit.is_ok_and(|s| s.success()) {
        return Ok(());
    }
    let program = std::env::current_exe()
        .ok()
        .and_then(|exe| sibling(&exe))
        .unwrap_or_else(|| PathBuf::from("pamd"));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pamd_beside_the_program_is_preferred_and_a_missing_one_is_not_invented() {
        let dir = std::env::temp_dir().join(format!("pam-launch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("pam-gui");
        assert_eq!(sibling(&exe), None);
        std::fs::write(dir.join("pamd"), b"").unwrap();
        assert_eq!(sibling(&exe), Some(dir.join("pamd")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
