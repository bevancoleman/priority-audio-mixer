//! Finding out that a program playing sound is a game. Nothing in `PipeWire` says so, but the
//! process behind the stream gives it away: Steam puts the game's id in its environment, and
//! Windows games (under Wine or Proton) are `.exe` programs. The result is only ever a
//! suggestion shown to the user, never applied by itself.

use std::{
    fs,
    path::{Path, PathBuf},
};

/// What was found out about a program.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Detected {
    /// `game`, when the program looks like one.
    pub role: Option<&'static str>,
    /// Why, in words for the user.
    pub reason: Option<String>,
    /// A better name than the program's, when the source knows one.
    pub label: Option<String>,
    /// The icon the source names.
    pub icon: Option<String>,
}

/// Where to read names and categories from.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    /// Steam's `steamapps` folders, for a game's name.
    pub steam: Vec<PathBuf>,
    /// Folders of `.desktop` files, where Flatpak exports its apps.
    pub desktop: Vec<PathBuf>,
}

impl Sources {
    /// The folders that exist on this machine.
    #[must_use]
    pub fn find() -> Self {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return Self::default();
        };
        let existing = |paths: &[PathBuf]| paths.iter().filter(|p| p.is_dir()).cloned().collect();
        Self {
            steam: existing(&[
                home.join(".local/share/Steam/steamapps"),
                home.join(".steam/steam/steamapps"),
                home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps"),
            ]),
            desktop: existing(&[
                PathBuf::from("/var/lib/flatpak/exports/share/applications"),
                home.join(".local/share/flatpak/exports/share/applications"),
            ]),
        }
    }
}

/// Environment variables Steam sets for a game, and Proton for a Windows one.
const STEAM_VARIABLES: &[&str] = &["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID"];

/// Look at a program that plays sound. `pid` is its process under `proc` (normally `/proc`),
/// `binary` the program its stream names, and `flatpak` its Flatpak app id if it is sandboxed.
///
/// Anything the sources know is returned, such as a name and icon, even for a program that is
/// not a game.
#[must_use]
pub fn detect(
    proc: &Path,
    pid: Option<u32>,
    binary: Option<&str>,
    flatpak: Option<&str>,
    sources: &Sources,
) -> Option<Detected> {
    let desktop = flatpak.and_then(|id| desktop_entry(&sources.desktop, id));
    let mut found = Detected {
        label: desktop.as_ref().and_then(|d| d.name.clone()),
        icon: desktop.as_ref().and_then(|d| d.icon.clone()),
        ..Detected::default()
    };
    // The process id inside a Flatpak sandbox is not a process on the host, so a sandboxed
    // program is not looked up by it.
    let steam_id = flatpak
        .is_none()
        .then(|| pid.and_then(|pid| steam_app_id(proc, pid)))
        .flatten();
    if let Some(app_id) = steam_id {
        found.role = Some("game");
        found.reason = Some("launched by Steam".to_owned());
        found.label = steam_name(&sources.steam, &app_id).or(found.label);
        // Steam installs a game's icon into the icon theme under this name.
        found.icon = Some(format!("steam_icon_{app_id}"));
    } else if desktop.as_ref().is_some_and(|d| d.game) {
        found.role = Some("game");
        found.reason = Some("a Flatpak app listed as a game".to_owned());
    } else if is_windows_program(binary) {
        found.role = Some("game");
        found.reason = Some("a Windows program running under Wine or Proton".to_owned());
    }
    (found != Detected::default()).then_some(found)
}

fn is_windows_program(binary: Option<&str>) -> bool {
    let Some(binary) = binary.map(str::to_lowercase) else {
        return false;
    };
    Path::new(&binary)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        || (binary.contains("wine") && binary.contains("preloader"))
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

/// The parts of a `.desktop` file that matter here.
#[derive(Debug, Default)]
struct DesktopEntry {
    name: Option<String>,
    icon: Option<String>,
    game: bool,
}

/// `<app_id>.desktop` in the first of `dirs` that has it.
fn desktop_entry(dirs: &[PathBuf], app_id: &str) -> Option<DesktopEntry> {
    let text = dirs
        .iter()
        .find_map(|dir| fs::read_to_string(dir.join(format!("{app_id}.desktop"))).ok())?;
    let mut entry = DesktopEntry::default();
    let mut in_main_group = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main_group = line == "[Desktop Entry]";
        } else if in_main_group && let Some((key, value)) = line.split_once('=') {
            match key {
                "Name" => entry.name = Some(value.to_owned()),
                "Icon" => entry.icon = Some(value.to_owned()),
                "Categories" => entry.game = value.split(';').any(|c| c == "Game"),
                _ => {}
            }
        }
    }
    Some(entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rig {
        proc: PathBuf,
        sources: Sources,
    }

    fn rig(name: &str) -> Rig {
        let root = std::env::temp_dir().join(format!("pamd-detect-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (proc, steam, desktop) = (root.join("proc"), root.join("steamapps"), root.join("apps"));
        for dir in [&proc, &steam, &desktop] {
            fs::create_dir_all(dir).unwrap();
        }
        Rig {
            proc,
            sources: Sources {
                steam: vec![steam],
                desktop: vec![desktop],
            },
        }
    }

    impl Rig {
        fn process(&self, pid: u32, environ: &str) {
            let dir = self.proc.join(pid.to_string());
            fs::create_dir_all(&dir).unwrap();
            // The kernel separates entries with NUL.
            fs::write(dir.join("environ"), environ.replace(';', "\0")).unwrap();
        }

        fn detect(
            &self,
            pid: Option<u32>,
            binary: Option<&str>,
            flatpak: Option<&str>,
        ) -> Option<Detected> {
            detect(&self.proc, pid, binary, flatpak, &self.sources)
        }
    }

    #[test]
    fn a_steam_game_is_found_by_its_environment_and_named_from_its_manifest() {
        let r = rig("steam");
        r.process(100, "HOME=/home/x;SteamAppId=553850;PATH=/usr/bin");
        fs::write(
            r.sources.steam[0].join("appmanifest_553850.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\t\"553850\"\n\t\"name\"\t\t\"HELLDIVERS™ 2\"\n}\n",
        )
        .unwrap();
        let found = r.detect(Some(100), Some("helldivers2.exe"), None).unwrap();
        assert_eq!(found.role, Some("game"));
        assert_eq!(found.reason.as_deref(), Some("launched by Steam"));
        assert_eq!(found.label.as_deref(), Some("HELLDIVERS™ 2"));
    }

    #[test]
    fn proton_sets_its_own_variable_and_a_steam_game_without_a_manifest_still_counts() {
        let r = rig("proton");
        r.process(200, "STEAM_COMPAT_APP_ID=1234");
        let found = r.detect(Some(200), Some("java"), None).unwrap();
        assert_eq!(found.reason.as_deref(), Some("launched by Steam"));
        assert_eq!(found.label, None, "no manifest to name it from");
    }

    #[test]
    fn steam_itself_and_look_alikes_are_not_games() {
        let r = rig("notgames");
        // `0` is what Steam gives programs that are not games, and a value must be a number.
        r.process(300, "SteamAppId=0");
        r.process(301, "SteamAppId=abc;SteamGameId=");
        r.process(302, "HOME=/home/x");
        for pid in [300, 301, 302] {
            assert_eq!(
                r.detect(Some(pid), Some("steamwebhelper"), None),
                None,
                "{pid}"
            );
        }
        assert_eq!(
            r.detect(Some(999), Some("firefox"), None),
            None,
            "no such process"
        );
        assert_eq!(r.detect(None, None, None), None);
    }

    #[test]
    fn a_windows_program_is_a_game_even_without_steam() {
        let r = rig("wine");
        for binary in ["StarCitizen.exe", "wine64-preloader", "Wine-Preloader"] {
            let found = r.detect(None, Some(binary), None).expect(binary);
            assert_eq!(found.role, Some("game"));
            assert!(found.reason.unwrap().contains("Wine"), "{binary}");
        }
        assert_eq!(r.detect(None, Some("winamp"), None), None);
    }

    fn desktop_file(r: &Rig, id: &str, categories: &str) {
        fs::write(
            r.sources.desktop[0].join(format!("{id}.desktop")),
            format!(
                "[Desktop Entry]\nName=Minecraft Launcher\nName[de]=Minecraft-Starter\nIcon={id}\nCategories={categories}\n\n[Desktop Action x]\nName=Other\nIcon=nope\n"
            ),
        )
        .unwrap();
    }

    #[test]
    fn a_sandboxed_game_is_found_by_its_desktop_file_and_a_sandbox_pid_is_not_trusted() {
        let r = rig("flatpak");
        desktop_file(&r, "com.mojang.Minecraft", "Game;Application;");
        // 659 is a pid in the sandbox. On the host it could be anything, here a Steam process,
        // and it must not be believed.
        r.process(659, "SteamAppId=999");
        let found = r
            .detect(Some(659), Some("java"), Some("com.mojang.Minecraft"))
            .unwrap();
        assert_eq!(found.role, Some("game"));
        assert_eq!(
            found.reason.as_deref(),
            Some("a Flatpak app listed as a game")
        );
        assert_eq!(
            found.label.as_deref(),
            Some("Minecraft Launcher"),
            "not the translated or action name"
        );
        assert_eq!(found.icon.as_deref(), Some("com.mojang.Minecraft"));
    }

    #[test]
    fn a_sandboxed_program_that_is_not_a_game_still_gets_its_name_and_icon() {
        let r = rig("flatpak-app");
        desktop_file(&r, "org.mozilla.firefox", "Network;WebBrowser;");
        let found = r
            .detect(None, Some("firefox"), Some("org.mozilla.firefox"))
            .unwrap();
        assert_eq!(found.role, None, "nothing says it is a game");
        assert_eq!(found.label.as_deref(), Some("Minecraft Launcher"));
        assert_eq!(r.detect(None, Some("x"), Some("org.unknown.App")), None);
    }
}
