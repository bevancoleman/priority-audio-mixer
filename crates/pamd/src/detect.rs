//! Finding out that a program playing sound is a game. Nothing in `PipeWire` says so, but the
//! process behind the stream gives it away: Steam puts the game's id in its environment, and
//! Windows games (under Wine or Proton) are `.exe` programs. The result is only ever a
//! suggestion shown to the user, never applied by itself.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// What was found out about a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    /// `game`.
    pub role: &'static str,
    /// Why, in words for the user.
    pub reason: String,
    /// A better name than the program's, when the source knows one (Steam does).
    pub label: Option<String>,
}

/// Environment variables Steam sets for a game, and Proton for a Windows one.
const STEAM_VARIABLES: &[&str] = &["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID"];

/// Look at the process `pid` (under `proc`, normally `/proc`), whose stream says its binary is
/// `binary`. `steam_dirs` are the `steamapps` folders to read a game's name from.
#[must_use]
pub fn detect(
    proc: &Path,
    pid: Option<u32>,
    binary: Option<&str>,
    steam_dirs: &[PathBuf],
) -> Option<Detected> {
    if let Some(app_id) = pid.and_then(|pid| steam_app_id(proc, pid)) {
        return Some(Detected {
            role: "game",
            reason: "Steam game".to_owned(),
            label: steam_name(steam_dirs, &app_id),
        });
    }
    let binary = binary?.to_lowercase();
    let is_exe = Path::new(&binary)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
    if is_exe || (binary.contains("wine") && binary.contains("preloader")) {
        return Some(Detected {
            role: "game",
            reason: "Windows program running under Wine or Proton".to_owned(),
            label: None,
        });
    }
    None
}

/// The Steam app id in the environment of `pid`, if it has one. The id `0` is what Steam sets
/// for programs that are not games.
fn steam_app_id(proc: &Path, pid: u32) -> Option<String> {
    let environ = fs::read(proc.join(pid.to_string()).join("environ")).ok()?;
    environ
        .split(|b| *b == 0)
        .filter_map(|entry| std::str::from_utf8(entry).ok())
        .filter_map(|entry| entry.split_once('='))
        .find(|(name, value)| {
            STEAM_VARIABLES.contains(name)
                && !value.is_empty()
                && value.bytes().all(|b| b.is_ascii_digit())
                && !value.trim_start_matches('0').is_empty()
        })
        .map(|(_, value)| value.to_owned())
}

/// The game's name, from Steam's `appmanifest_<id>.acf` in any of `dirs`.
fn steam_name(dirs: &[PathBuf], app_id: &str) -> Option<String> {
    dirs.iter().find_map(|dir| {
        let text = fs::read_to_string(dir.join(format!("appmanifest_{app_id}.acf"))).ok()?;
        text.lines().find_map(|line| {
            // `"name"		"Helldivers 2"`
            let mut quoted = line.split('"').skip(1).step_by(2);
            (quoted.next()? == "name")
                .then(|| quoted.next().map(str::to_owned))
                .flatten()
        })
    })
}

/// The `steamapps` folders Steam keeps on this machine.
#[must_use]
pub fn steam_dirs() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    [
        ".local/share/Steam/steamapps",
        ".steam/steam/steamapps",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps",
    ]
    .iter()
    .map(|p| home.join(p))
    .filter(|p| p.is_dir())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rig(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("pamd-detect-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let proc = root.join("proc");
        let steam = root.join("steamapps");
        fs::create_dir_all(&proc).unwrap();
        fs::create_dir_all(&steam).unwrap();
        (proc, steam)
    }

    fn process(proc: &Path, pid: u32, environ: &str) {
        let dir = proc.join(pid.to_string());
        fs::create_dir_all(&dir).unwrap();
        // The kernel separates entries with NUL.
        fs::write(dir.join("environ"), environ.replace(';', "\0")).unwrap();
    }

    #[test]
    fn a_steam_game_is_found_by_its_environment_and_named_from_its_manifest() {
        let (proc, steam) = rig("steam");
        process(&proc, 100, "HOME=/home/x;SteamAppId=553850;PATH=/usr/bin");
        fs::write(
            steam.join("appmanifest_553850.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"553850\"\n\t\"name\"\t\t\"HELLDIVERS™ 2\"\n}\n",
        )
        .unwrap();
        let found = detect(&proc, Some(100), Some("helldivers2.exe"), &[steam]).unwrap();
        assert_eq!(found.role, "game");
        assert_eq!(found.reason, "Steam game");
        assert_eq!(found.label.as_deref(), Some("HELLDIVERS™ 2"));
    }

    #[test]
    fn proton_sets_its_own_variable_and_a_steam_game_without_a_manifest_still_counts() {
        let (proc, steam) = rig("proton");
        process(&proc, 200, "STEAM_COMPAT_APP_ID=1234");
        let found = detect(&proc, Some(200), Some("java"), &[steam]).unwrap();
        assert_eq!(found.reason, "Steam game");
        assert_eq!(found.label, None, "no manifest to name it from");
    }

    #[test]
    fn steam_itself_and_look_alikes_are_not_games() {
        let (proc, _) = rig("notgames");
        // `0` is what Steam gives programs that are not games, and a value must be a number.
        process(&proc, 300, "SteamAppId=0");
        process(&proc, 301, "SteamAppId=abc;SteamGameId=");
        process(&proc, 302, "HOME=/home/x");
        for pid in [300, 301, 302] {
            assert_eq!(
                detect(&proc, Some(pid), Some("steamwebhelper"), &[]),
                None,
                "{pid}"
            );
        }
        assert_eq!(
            detect(&proc, Some(999), Some("firefox"), &[]),
            None,
            "no such process"
        );
        assert_eq!(detect(&proc, None, None, &[]), None);
    }

    #[test]
    fn a_windows_program_is_a_game_even_without_steam() {
        let (proc, _) = rig("wine");
        for binary in ["StarCitizen.exe", "wine64-preloader", "Wine-Preloader"] {
            let found = detect(&proc, None, Some(binary), &[]).expect(binary);
            assert_eq!(found.role, "game");
            assert!(found.reason.contains("Wine"), "{binary}");
        }
        assert_eq!(detect(&proc, None, Some("winamp"), &[]), None);
    }
}
