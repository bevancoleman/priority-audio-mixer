//! The message on Plasma's on-screen display (the box that pops up when you change the volume)
//! that says who has the microphone.
//!
//! It is one call to `org.kde.osdService` on the session bus, made with `busctl` (part of systemd,
//! which this app needs anyway) on a throwaway thread, so a slow or missing Plasma can never hold
//! up ducking. Outside Plasma the call fails and only a debug line says so.

use std::process::{Command, Stdio};

const ICON: &str = "audio-input-microphone";

/// The arguments for `busctl` that show `text`.
#[must_use]
pub fn busctl_args(text: &str) -> Vec<String> {
    [
        "--user",
        "call",
        "org.kde.plasmashell",
        "/org/kde/osdService",
        "org.kde.osdService",
        "showText",
        "ss",
        ICON,
        text,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Show `text` on the on-screen display, without waiting for it.
pub fn show(text: &str) {
    let args = busctl_args(text);
    std::thread::spawn(move || run("busctl", &args));
}

/// Run `program` with `args` and wait. A failure is only worth a debug line: this is a nicety.
fn run(program: &str, args: &[String]) {
    let status = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match status {
        Ok(s) if s.success() => {}
        Ok(s) => tracing::debug!("no on-screen message (Plasma not running?): {s}"),
        Err(e) => tracing::debug!("no on-screen message (is `{program}` installed?): {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_goes_to_the_osd_service_as_one_argument() {
        let args = busctl_args("Microphone: Mumble & \"co\"");
        assert_eq!(&args[..2], ["--user", "call"]);
        assert_eq!(args[2], "org.kde.plasmashell");
        assert_eq!(args[3], "/org/kde/osdService");
        assert_eq!(args[5], "showText");
        assert_eq!(args[6], "ss", "icon and text");
        assert_eq!(args[7], "audio-input-microphone");
        assert_eq!(
            args[8], "Microphone: Mumble & \"co\"",
            "untouched, one argument"
        );
        assert_eq!(args.len(), 9);
    }

    #[test]
    fn a_missing_program_is_not_an_error() {
        run("pamd-no-such-program", &busctl_args("x"));
    }
}
