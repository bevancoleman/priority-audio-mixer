//! Config and state files: where they live, loading them, saving state without tearing.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use pam_config::{Config, DEFAULT_TOML};
use pam_runtime::State;

const DIR: &str = "priority-audio-mixer";

fn home_dir(var: &str, fallback: &str) -> Option<PathBuf> {
    resolve_dir(std::env::var_os(var), std::env::var_os("HOME"), fallback)
}

/// The directory a setting names, else `fallback` under the home directory. An empty setting
/// counts as not set, as the XDG rules say.
fn resolve_dir(
    setting: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
    fallback: &str,
) -> Option<PathBuf> {
    match setting {
        Some(v) if !v.is_empty() => Some(PathBuf::from(v)),
        _ => home.map(|h| PathBuf::from(h).join(fallback)),
    }
}

/// `$XDG_CONFIG_HOME/priority-audio-mixer/config.toml`.
#[must_use]
pub fn default_config_path() -> Option<PathBuf> {
    home_dir("XDG_CONFIG_HOME", ".config").map(|d| d.join(DIR).join("config.toml"))
}

/// `$XDG_STATE_HOME/priority-audio-mixer/state.json`.
#[must_use]
pub fn default_state_path() -> Option<PathBuf> {
    home_dir("XDG_STATE_HOME", ".local/state").map(|d| d.join(DIR).join("state.json"))
}

/// Parse and validate config text. Every problem is returned at once, one per line.
///
/// # Errors
/// The text, ready to show the user, when the config cannot be used.
pub fn parse_config(text: &str) -> Result<Config, String> {
    let config = Config::from_toml(text).map_err(|e| e.to_string())?;
    let problems = config.validate();
    if problems.is_empty() {
        Ok(config)
    } else {
        Err(problems
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"))
    }
}

/// Where a config came from, for the log.
#[derive(Debug, PartialEq, Eq)]
pub enum Source {
    /// The user's file.
    File(PathBuf),
    /// The built-in default, because there is no file.
    Builtin,
}

/// Load the user's config, or the built-in one when there is no file.
///
/// # Errors
/// A message when the file exists but cannot be read or is invalid. The daemon does not start
/// on a broken config rather than silently running on another one.
pub fn load_config(path: Option<&Path>) -> Result<(Config, Source), String> {
    if let Some(p) = path {
        match fs::read_to_string(p) {
            Ok(text) => {
                return parse_config(&text)
                    .map(|c| (c, Source::File(p.to_owned())))
                    .map_err(|e| format!("{}: {e}", p.display()));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", p.display())),
        }
    }
    parse_config(DEFAULT_TOML)
        .map(|c| (c, Source::Builtin))
        .map_err(|e| format!("built-in config: {e}"))
}

/// Read the state a previous run left. A missing or unreadable file means a clean start, which
/// is safe: it only loses the chance to repair a crashed run.
#[must_use]
pub fn load_state(path: &Path) -> State {
    match fs::read_to_string(path) {
        Ok(text) => State::from_json(&text).unwrap_or_else(|e| {
            tracing::warn!("ignoring state file {}: {e}", path.display());
            State::default()
        }),
        Err(_) => State::default(),
    }
}

/// Write the state file whole or not at all: write beside it, then rename over it.
///
/// # Errors
/// The I/O error. The caller logs it and carries on, because ducking matters more than the file.
pub fn save_state(path: &Path, state: &State) -> io::Result<()> {
    write_atomic(path, state.to_json().as_bytes())
}

/// Write `bytes` so a reader sees either the old file or the new one, never half of it.
///
/// # Errors
/// Any I/O error. The old file is left as it was.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    let mut f = fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::*;

    #[allow(clippy::unnecessary_wraps)] // the shape `resolve_dir` takes
    fn os(s: &str) -> Option<OsString> {
        Some(OsString::from(s))
    }

    #[test]
    fn a_directory_setting_wins_then_home_then_nothing() {
        assert_eq!(
            resolve_dir(os("/x"), os("/home/me"), ".config"),
            Some(PathBuf::from("/x"))
        );
        assert_eq!(
            resolve_dir(None, os("/home/me"), ".config"),
            Some(PathBuf::from("/home/me/.config"))
        );
        assert_eq!(
            resolve_dir(os(""), os("/home/me"), ".local/state"),
            Some(PathBuf::from("/home/me/.local/state")),
            "an empty setting is no setting"
        );
        assert_eq!(resolve_dir(None, None, ".config"), None);
    }

    #[test]
    fn the_default_paths_end_in_the_apps_own_directory() {
        // Whatever the environment is, if there is a home at all the names are fixed.
        if let Some(p) = default_config_path() {
            assert!(p.ends_with("priority-audio-mixer/config.toml"), "{p:?}");
        }
        if let Some(p) = default_state_path() {
            assert!(p.ends_with("priority-audio-mixer/state.json"), "{p:?}");
        }
    }

    #[test]
    fn every_problem_in_a_config_is_returned_one_per_line() {
        let two = DEFAULT_TOML
            .replace(
                "default_target = \"discord\"",
                "default_target = \"nobody\"",
            )
            .replace("active_profile = \"ops\"", "active_profile = \"nope\"");
        let err = parse_config(&two).unwrap_err();
        assert!(err.lines().count() >= 2, "{err}");
        assert!(parse_config("not toml at all [").is_err());
    }

    #[test]
    fn a_config_that_cannot_be_read_is_an_error_naming_the_file() {
        // A directory where the file should be: it exists, but cannot be read as text.
        let d = dir("unreadable");
        let err = load_config(Some(&d)).unwrap_err();
        assert!(err.contains(&d.display().to_string()), "{err}");
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pamd-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn no_file_means_the_builtin_config() {
        let (_, source) = load_config(Some(&dir("none").join("config.toml"))).unwrap();
        assert_eq!(source, Source::Builtin);
    }

    #[test]
    fn a_broken_file_is_an_error_not_a_silent_fallback() {
        let d = dir("broken");
        let p = d.join("config.toml");
        fs::write(&p, "version = 1\nthis is not toml").unwrap();
        let err = load_config(Some(&p)).unwrap_err();
        assert!(err.contains("config.toml"), "{err}");
    }

    #[test]
    fn state_round_trips_through_the_file() {
        let d = dir("state");
        let p = d.join("sub").join("state.json");
        let mut s = State::default();
        s.muted_apps.push("discord".into());
        save_state(&p, &s).unwrap();
        assert_eq!(load_state(&p), s);
        assert!(!p.with_extension("json.tmp").exists(), "no temp file left");
    }

    #[test]
    fn a_garbage_state_file_is_a_clean_start() {
        let d = dir("garbage");
        let p = d.join("state.json");
        fs::write(&p, "{{{").unwrap();
        assert!(load_state(&p).is_empty());
    }
}
