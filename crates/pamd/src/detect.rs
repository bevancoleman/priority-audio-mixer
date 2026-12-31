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
    /// Every installed program's launcher, read once, to find a program's icon.
    pub launchers: Vec<Launcher>,
}

impl Sources {
    /// The folders that exist on this machine.
    #[must_use]
    pub fn find() -> Self {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
            return Self::default();
        };
        let existing = |paths: &[PathBuf]| paths.iter().filter(|p| p.is_dir()).cloned().collect();
        let steam: Vec<PathBuf> = existing(&[
            home.join(".local/share/Steam/steamapps"),
            home.join(".steam/steam/steamapps"),
            home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps"),
        ]);
        Self {
            steam: with_libraries(&steam),
            desktop: existing(&[
                PathBuf::from("/var/lib/flatpak/exports/share/applications"),
                home.join(".local/share/flatpak/exports/share/applications"),
            ]),
            launchers: load_launchers(&existing(&[
                PathBuf::from("/usr/share/applications"),
                PathBuf::from("/usr/local/share/applications"),
                home.join(".local/share/applications"),
                PathBuf::from("/var/lib/flatpak/exports/share/applications"),
                home.join(".local/share/flatpak/exports/share/applications"),
            ])),
        }
    }
}

/// The library folders Steam's `libraryfolders.vdf` lists, each as its `steamapps` folder. Games
/// installed on another drive are there, and only there.
fn library_folders(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| {
            // `"path"		"/mnt/games/SteamLibrary"`
            let mut quoted = line.split('"').skip(1).step_by(2);
            (quoted.next()? == "path")
                .then(|| quoted.next().map(|p| PathBuf::from(p).join("steamapps")))
                .flatten()
        })
        .collect()
}

/// `base` and every other library the ones in it list, that exists, each once.
fn with_libraries(base: &[PathBuf]) -> Vec<PathBuf> {
    let mut all = base.to_owned();
    for dir in base {
        let Ok(text) = fs::read_to_string(dir.join("libraryfolders.vdf")) else {
            continue;
        };
        for library in library_folders(&text) {
            let same = |a: &PathBuf, b: &PathBuf| {
                a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
            };
            if library.is_dir() && !all.iter().any(|known| same(known, &library)) {
                all.push(library);
            }
        }
    }
    all
}

/// An installed program's `.desktop` file, as far as finding its icon needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Launcher {
    /// The file name without `.desktop`, lowercase.
    pub stem: String,
    /// `Name=`, lowercase.
    pub name: String,
    /// `Icon=`.
    pub icon: String,
    /// The program `Exec=` runs, lowercase, without its folder.
    pub program: String,
    /// `StartupWMClass=`, lowercase.
    pub window_class: String,
}

fn parse_launcher(stem: &str, text: &str) -> Option<Launcher> {
    let mut l = Launcher {
        stem: stem.to_lowercase(),
        ..Launcher::default()
    };
    let mut in_main_group = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_main_group = line == "[Desktop Entry]";
        } else if in_main_group && let Some((key, value)) = line.split_once('=') {
            match key {
                "Name" => l.name = value.to_lowercase(),
                "Icon" => value.clone_into(&mut l.icon),
                "StartupWMClass" => l.window_class = value.to_lowercase(),
                "Exec" => {
                    // `env X=1 /usr/bin/discord %U`: the first word that is not `env` or a setting.
                    l.program = value
                        .split_whitespace()
                        .find(|w| *w != "env" && !w.contains('='))
                        .and_then(|w| Path::new(w).file_name())
                        .map(|f| f.to_string_lossy().to_lowercase())
                        .unwrap_or_default();
                }
                _ => {}
            }
        }
    }
    (!l.icon.is_empty()).then_some(l)
}

fn load_launchers(dirs: &[PathBuf]) -> Vec<Launcher> {
    let mut found = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "desktop") {
                continue;
            }
            let (Some(stem), Ok(text)) = (
                path.file_stem().map(|s| s.to_string_lossy().into_owned()),
                fs::read_to_string(&path),
            ) else {
                continue;
            };
            found.extend(parse_launcher(&stem, &text));
        }
    }
    found
}

/// The words in a match pattern that could be a program's name: `^(discord|vesktop)$` gives
/// `discord` and `vesktop`.
fn names_in(pattern: &str) -> Vec<String> {
    pattern
        .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_' || c == '.'))
        .filter(|w| w.len() > 2)
        .map(str::to_lowercase)
        .collect()
}

/// A match pattern that is just one name, without its `^` and `$`: `^Star Citizen$` gives
/// `star citizen`. `None` for a pattern that could match several things.
fn plain_name(pattern: &str) -> Option<String> {
    let inner = pattern.strip_prefix('^').unwrap_or(pattern);
    let inner = inner.strip_suffix('$').unwrap_or(inner);
    let mut name = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            // An escaped character stands for itself, unless it is a class such as `\d`.
            '\\' => name.push(chars.next().filter(|c| !c.is_alphanumeric())?),
            '.' | '*' | '+' | '?' | '|' | '(' | ')' | '[' | ']' | '{' | '}' | '^' | '$' => {
                return None;
            }
            c => name.push(c),
        }
    }
    (!name.is_empty()).then(|| name.to_lowercase())
}

/// The icon of the installed program an app is, found from what the app is matched by: its
/// launcher is named for it, runs it, or has its window class. A game's stream name, such as
/// `Star Citizen`, finds the launcher with that whole name. Otherwise nothing is found, rather
/// than something wrong.
#[must_use]
pub fn launcher_icon(app: &pam_config::AppConfig, launchers: &[Launcher]) -> Option<String> {
    let whole: Vec<String> = app
        .matches
        .iter()
        .flat_map(|m| [&m.binary, &m.name])
        .flatten()
        .filter_map(|p| plain_name(p))
        .collect();
    let wanted: Vec<String> = app
        .matches
        .iter()
        .flat_map(|m| [&m.binary, &m.name])
        .flatten()
        .flat_map(|p| names_in(p))
        .collect();
    let exact = |w: &str, l: &Launcher| {
        l.stem == w
            || l.stem.ends_with(&format!(".{w}"))
            || l.program == w
            || l.window_class == w
            || l.name == w
    };
    // The whole name first: it says more than any one word of it.
    whole
        .iter()
        .find_map(|w| launchers.iter().find(|l| l.name == *w))
        .or_else(|| {
            wanted
                .iter()
                .find_map(|w| launchers.iter().find(|l| exact(w, l)))
        })
        // `vivaldi` runs `vivaldi-stable`.
        .or_else(|| {
            wanted.iter().find_map(|w| {
                launchers
                    .iter()
                    .find(|l| l.program.starts_with(&format!("{w}-")))
            })
        })
        .map(|l| l.icon.clone())
}

/// Environment variables Steam sets for a game, and Proton for a Windows one.
const STEAM_VARIABLES: &[&str] = &["SteamAppId", "SteamGameId", "STEAM_COMPAT_APP_ID"];

/// Steam apps that are tools or runtimes, not games, by Steam app id. Steam sets the same
/// variables for them, so without this a call app or a wallpaper engine would be suggested as a
/// game. The name is only for people reading this list. A tool missing here is still just a
/// suggestion, which can be ignored or filed under another role.
const NOT_GAMES: &[(&str, &str)] = &[
    ("2375780", "Beem"),
    ("431960", "Wallpaper Engine"),
    ("629520", "Soundpad"),
    ("1905180", "OBS Studio"),
    ("365670", "Blender"),
    ("353380", "Steam Link"),
    ("250820", "SteamVR"),
    ("228980", "Steamworks Common Redistributables"),
    ("1070560", "Steam Linux Runtime 1.0 (scout)"),
    ("1391110", "Steam Linux Runtime 2.0 (soldier)"),
    ("1628350", "Steam Linux Runtime 3.0 (sniper)"),
    ("1493710", "Proton Experimental"),
    ("2180100", "Proton Hotfix"),
];

/// Whether the Steam app `app_id` is a known tool rather than a game.
fn is_steam_tool(app_id: &str) -> bool {
    NOT_GAMES.iter().any(|(id, _)| *id == app_id)
}

/// What a program that plays sound has told us about itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct Program<'a> {
    /// Its process id, which is not a host process if it is sandboxed.
    pub pid: Option<u32>,
    /// The program its stream names.
    pub binary: Option<&'a str>,
    /// Its Flatpak app id, if it is sandboxed.
    pub flatpak: Option<&'a str>,
    /// What it says its sound is (`media.role`).
    pub role: Option<&'a str>,
}

/// Look at a program that plays sound, with `proc` as the process folder (normally `/proc`).
///
/// Anything the sources know is returned, such as a name and icon, even for a program that is
/// not a game.
#[must_use]
pub fn detect(proc: &Path, program: &Program<'_>, sources: &Sources) -> Option<Detected> {
    let Program {
        pid,
        binary,
        flatpak,
        role,
    } = *program;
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
        // Its name and icon are worth having either way; a tool just is not suggested as a game,
        // whatever else it says about itself.
        found.label = steam_name(&sources.steam, &app_id).or(found.label);
        // Steam installs a game's icon into the icon theme under this name.
        found.icon = Some(format!("steam_icon_{app_id}"));
        if !is_steam_tool(&app_id) {
            found.role = Some("game");
            found.reason = Some("launched by Steam".to_owned());
        }
    } else if desktop.as_ref().is_some_and(|d| d.game) {
        found.role = Some("game");
        found.reason = Some("a Flatpak app listed as a game".to_owned());
    } else if let Some(reason) = flatpak
        .is_none()
        .then(|| pid.and_then(|pid| game_runner(proc, pid)))
        .flatten()
    {
        found.role = Some("game");
        found.reason = Some(reason.to_owned());
    } else if role == Some("game") {
        found.role = Some("game");
        found.reason = Some("the program says its sound is a game".to_owned());
    } else if is_windows_program(binary) {
        found.role = Some("game");
        found.reason = Some("a Windows program running under Wine or Proton".to_owned());
    }
    (found != Detected::default()).then_some(found)
}

/// How many parents up to look for gamescope. A game is a child or grandchild of it, or one more
/// wrapper away; this is far more than any real launcher chain.
const ANCESTOR_LIMIT: usize = 32;

/// Whether the program is run by a game tool, and which. Feral's `GameMode` (`gamemoderun`, or a
/// game that links `libgamemode`) and Valve's gamescope are used for games and for nothing else.
fn game_runner(proc: &Path, pid: u32) -> Option<&'static str> {
    if uses_gamemode(proc, pid) {
        Some("running under GameMode")
    } else if under_gamescope(proc, pid) {
        Some("running inside gamescope")
    } else {
        None
    }
}

/// Whether `libgamemode` (or `libgamemodeauto`, which `gamemoderun` preloads) is loaded.
fn uses_gamemode(proc: &Path, pid: u32) -> bool {
    fs::read_to_string(proc.join(pid.to_string()).join("maps"))
        .is_ok_and(|maps| maps.contains("libgamemode"))
}

/// A process's name and its parent, from `/proc/<pid>/stat`: `1234 (name with spaces) S 99 ...`.
fn name_and_parent(proc: &Path, pid: u32) -> Option<(String, u32)> {
    let text = fs::read_to_string(proc.join(pid.to_string()).join("stat")).ok()?;
    let (open, close) = (text.find('(')?, text.rfind(')')?);
    let name = text.get(open + 1..close)?.to_owned();
    let parent = text
        .get(close + 1..)?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()?;
    Some((name, parent))
}

/// Whether gamescope is the program, or one of its ancestors.
fn under_gamescope(proc: &Path, pid: u32) -> bool {
    let mut at = pid;
    for _ in 0..ANCESTOR_LIMIT {
        let Some((name, parent)) = name_and_parent(proc, at) else {
            return false;
        };
        if name.starts_with("gamescope") {
            return true;
        }
        if parent <= 1 {
            return false;
        }
        at = parent;
    }
    false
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
                launchers: Vec::new(),
            },
        }
    }

    impl Rig {
        /// A process that has `maps` and is the child of `parent`, as `/proc` shows it.
        fn child(&self, pid: u32, name: &str, parent: u32, maps: &str) {
            let dir = self.proc.join(pid.to_string());
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("stat"),
                format!("{pid} ({name}) S {parent} 1 1 0 -1 4194560\n"),
            )
            .unwrap();
            fs::write(dir.join("maps"), maps).unwrap();
        }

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
            self.detect_as(Program {
                pid,
                binary,
                flatpak,
                role: None,
            })
        }

        fn detect_as(&self, program: Program<'_>) -> Option<Detected> {
            detect(&self.proc, &program, &self.sources)
        }
    }

    #[test]
    fn a_program_with_gamemode_loaded_is_a_game() {
        let r = rig("gamemode");
        r.child(
            400,
            "mygame",
            1,
            "7f00-7f01 r-xp 0 08:01 99 /usr/lib/libgamemodeauto.so.0\n",
        );
        let found = r.detect(Some(400), Some("mygame"), None).unwrap();
        assert_eq!(found.role, Some("game"));
        assert_eq!(found.reason.as_deref(), Some("running under GameMode"));
    }

    /// Run `command`, wait until its program `target` shows up as a child, look at it with the
    /// real `/proc`, then stop everything started. `None` if the tool is not installed.
    fn live(command: &[&str], target: &str) -> Result<Option<Detected>, String> {
        use std::process::{Command, Stdio};
        use std::time::{Duration, Instant};

        let mut child = Command::new(command[0])
            .args(&command[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{} is not installed: {e}", command[0]))?;
        let proc = Path::new("/proc");
        let find = || -> Option<u32> {
            fs::read_dir(proc).ok()?.flatten().find_map(|e| {
                let pid: u32 = e.file_name().to_str()?.parse().ok()?;
                // The program's own command line, ending in this run's unique argument.
                let cmdline = fs::read(e.path().join("cmdline")).ok()?;
                let wanted = format!("{target}\0{}\0", command.last()?);
                cmdline
                    .windows(wanted.len())
                    .any(|w| w == wanted.as_bytes())
                    .then_some(pid)
            })
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut pid = None;
        while pid.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            pid = find();
        }
        // Give the preload a moment to be mapped.
        std::thread::sleep(Duration::from_millis(300));
        let found = pid.and_then(|pid| {
            detect(
                proc,
                &Program {
                    pid: Some(pid),
                    binary: Some(target),
                    flatpak: None,
                    role: None,
                },
                &Sources::default(),
            )
        });
        let _ = child.kill();
        let _ = child.wait();
        // gamescope leaves its reaper and the game running briefly; ask them to stop too.
        let _ = Command::new("pkill")
            .args([
                "-f",
                &format!("sleep {}", command.last().copied().unwrap_or_default()),
            ])
            .status();
        assert!(pid.is_some(), "{target} never appeared");
        Ok(found)
    }

    /// Needs `GameMode` installed. Run with `cargo test -p pamd -- --ignored live_`.
    #[test]
    #[ignore = "needs gamemoderun, which CI does not have"]
    fn live_a_program_started_with_gamemoderun_is_recognised() {
        let found = match live(&["gamemoderun", "sleep", "31"], "sleep") {
            Ok(found) => found,
            Err(why) => return eprintln!("skipped: {why}"),
        };
        let found = found.expect("detected");
        assert_eq!(found.role, Some("game"));
        assert_eq!(found.reason.as_deref(), Some("running under GameMode"));
    }

    /// Needs gamescope installed. It runs headless, so no window opens.
    #[test]
    #[ignore = "needs gamescope, which CI does not have"]
    fn live_a_program_run_by_gamescope_is_recognised() {
        let found = match live(
            &[
                "gamescope",
                "--backend",
                "headless",
                "-W",
                "320",
                "-H",
                "200",
                "--",
                "sleep",
                "32",
            ],
            "sleep",
        ) {
            Ok(found) => found,
            Err(why) => return eprintln!("skipped: {why}"),
        };
        let found = found.expect("detected");
        assert_eq!(found.role, Some("game"));
        assert_eq!(found.reason.as_deref(), Some("running inside gamescope"));
    }

    /// A plain program is not mistaken for a game by the same reading of the real `/proc`.
    #[test]
    #[ignore = "starts a real process"]
    fn live_a_plain_program_is_not_a_game() {
        let found = live(&["sleep", "33"], "sleep").expect("sleep exists");
        assert_eq!(found, None);
    }

    #[test]
    fn a_program_that_only_looks_like_it_is_not() {
        let r = rig("gamemode-lookalike");
        r.child(
            401,
            "browser",
            1,
            "7f00-7f01 r-xp 0 08:01 99 /usr/lib/libc.so.6\n",
        );
        assert_eq!(r.detect(Some(401), Some("browser"), None), None);
    }

    #[test]
    fn a_program_run_by_gamescope_is_a_game_however_far_down() {
        let r = rig("gamescope");
        r.child(500, "gamescope-wl", 1, "");
        r.child(501, "steam-launch", 500, "");
        r.child(502, "wine-preloader-x", 501, "");
        r.child(503, "mygame", 502, "");
        for pid in [500, 503] {
            let found = r.detect(Some(pid), Some("mygame"), None).unwrap();
            assert_eq!(found.role, Some("game"), "{pid}");
            assert_eq!(found.reason.as_deref(), Some("running inside gamescope"));
        }
        // The same chain without gamescope at the top is nothing special.
        r.child(600, "bash", 1, "");
        r.child(601, "mygame", 600, "");
        assert_eq!(r.detect(Some(601), Some("mygame"), None), None);
    }

    #[test]
    fn a_parent_loop_or_a_missing_process_does_not_hang_the_search() {
        let r = rig("gamescope-loop");
        r.child(700, "a", 701, "");
        r.child(701, "b", 700, "");
        assert_eq!(r.detect(Some(700), Some("a"), None), None);
        assert_eq!(r.detect(Some(9999), Some("a"), None), None);
    }

    #[test]
    fn steam_is_still_preferred_and_a_sandbox_pid_is_not_trusted() {
        let r = rig("gamemode-order");
        r.process(800, "SteamGameId=553850");
        r.child(800, "game", 1, "/usr/lib/libgamemode.so.0");
        let found = r.detect(Some(800), Some("game"), None).unwrap();
        assert_eq!(found.reason.as_deref(), Some("launched by Steam"));

        r.child(801, "game", 1, "/usr/lib/libgamemode.so.0");
        assert_eq!(
            r.detect(Some(801), Some("game"), Some("org.example.App")),
            None
        );
    }

    #[test]
    fn libraries_on_other_drives_are_read_from_libraryfolders_and_found_once() {
        let root = std::env::temp_dir().join(format!("pam-libs-{}", std::process::id()));
        let (main, other) = (
            root.join("home/steamapps"),
            root.join("mnt/games/steamapps"),
        );
        fs::create_dir_all(&main).unwrap();
        fs::create_dir_all(&other).unwrap();
        let vdf = format!(
            "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"2\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n",
            root.join("home").display(),
            root.join("mnt/games").display(),
            root.join("gone").display(),
        );
        fs::write(main.join("libraryfolders.vdf"), vdf).unwrap();

        let found = with_libraries(std::slice::from_ref(&main));
        assert_eq!(
            found,
            [main, other],
            "the main one once, the other drive, and not the one that is gone"
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_game_on_another_drive_is_named_from_its_manifest_there() {
        let root = std::env::temp_dir().join(format!("pam-libs2-{}", std::process::id()));
        let other = root.join("games/steamapps");
        fs::create_dir_all(&other).unwrap();
        fs::write(
            other.join("appmanifest_553850.acf"),
            "\"AppState\"\n{\n\t\"name\"\t\t\"Helldivers 2\"\n}\n",
        )
        .unwrap();
        assert_eq!(
            steam_name(&[other], "553850").as_deref(),
            Some("Helldivers 2")
        );
        fs::remove_dir_all(&root).unwrap();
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
    fn a_steam_tool_is_named_but_not_suggested_as_a_game() {
        let r = rig("tools");
        // Beem is on Steam and sets the same variables as a game.
        r.process(500, "SteamAppId=2375780");
        let found = r.detect(Some(500), Some("beem"), None);
        let found = found.expect("its name and icon are still known");
        assert_eq!(found.role, None);
        assert_eq!(found.reason, None);
        assert_eq!(found.icon.as_deref(), Some("steam_icon_2375780"));
        // Nothing else about it turns it into a game either: not Proton, not what it says.
        let wine = r.detect(Some(500), Some("wine64-preloader"), None).unwrap();
        assert_eq!(wine.role, None);
        let says = r.detect_as(Program {
            pid: Some(500),
            binary: Some("beem"),
            role: Some("game"),
            ..Program::default()
        });
        assert_eq!(says.unwrap().role, None);
        // A game next to it is unaffected.
        r.process(501, "SteamAppId=553850");
        assert_eq!(
            r.detect(Some(501), Some("x"), None).unwrap().role,
            Some("game")
        );
    }

    #[test]
    fn the_list_of_steam_tools_has_no_duplicates_and_only_numbers() {
        let mut ids: Vec<&str> = NOT_GAMES.iter().map(|(id, _)| *id).collect();
        assert!(ids.iter().all(|id| id.bytes().all(|b| b.is_ascii_digit())));
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), NOT_GAMES.len());
    }

    #[test]
    fn steam_itself_and_lookalikes_are_not_games() {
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
    fn a_program_that_says_its_sound_is_a_game_is_suggested_below_better_evidence() {
        let r = rig("role");
        let said = |binary| Program {
            binary,
            role: Some("game"),
            ..Program::default()
        };
        let found = r.detect_as(said(None)).unwrap();
        assert_eq!(found.role, Some("game"));
        assert!(found.reason.unwrap().contains("says"));
        // Steam knows more: it names the game.
        r.process(7, "SteamAppId=42");
        let steam = Program {
            pid: Some(7),
            ..said(None)
        };
        assert_eq!(
            r.detect_as(steam).unwrap().reason.as_deref(),
            Some("launched by Steam")
        );
        // And a program that says it is music is not a game.
        let music = Program {
            role: Some("music"),
            ..Program::default()
        };
        assert_eq!(r.detect_as(music), None);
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

    fn app(matches: &[(&str, &str)], label: &str) -> pam_config::AppConfig {
        let list = matches
            .iter()
            .map(|(field, pattern)| format!("{{ {field} = '{pattern}' }}"))
            .collect::<Vec<_>>()
            .join(", ");
        let toml =
            format!("[[apps]]\nid = 'x'\nlabel = '{label}'\nrole = 'chat'\nmatch = [{list}]\n");
        toml::from_str::<Doc>(&toml).unwrap().apps.remove(0)
    }

    #[derive(serde::Deserialize)]
    struct Doc {
        apps: Vec<pam_config::AppConfig>,
    }

    fn launcher(stem: &str, name: &str, exec: &str, icon: &str) -> Launcher {
        parse_launcher(
            stem,
            &format!("[Desktop Entry]\nName={name}\nExec={exec}\nIcon={icon}\n[Desktop Action a]\nIcon=wrong\n"),
        )
        .unwrap()
    }

    #[test]
    fn an_app_finds_its_icon_from_the_installed_launcher_of_the_program_it_matches() {
        let launchers = vec![
            launcher("org.mumble.Mumble", "Mumble", "mumble %u", "mumble"),
            launcher(
                "discord",
                "Discord",
                "env X=1 /usr/bin/discord %U",
                "discord",
            ),
            launcher(
                "vivaldi-stable",
                "Vivaldi",
                "/usr/bin/vivaldi-stable %U",
                "vivaldi",
            ),
            launcher("org.gnome.Music", "Music", "gnome-music", "gnome-music"),
            // As Wine writes it for a game that is not from Steam.
            launcher("starcitizen.exe", "Star Citizen", "", "starcitizen"),
        ];
        let icon = |a| launcher_icon(&a, &launchers);
        assert_eq!(
            icon(app(&[("name", "^mumble$")], "Mumble")).as_deref(),
            Some("mumble")
        );
        assert_eq!(
            icon(app(&[("binary", "discord|vesktop")], "Discord")).as_deref(),
            Some("discord")
        );
        assert_eq!(
            icon(app(
                &[("binary", "vivaldi"), ("name", "vivaldi|chromium")],
                "Background music"
            ))
            .as_deref(),
            Some("vivaldi"),
            "`vivaldi` runs `vivaldi-stable`"
        );
        // A label or id that happens to be a word is not enough: only what it matches counts.
        assert_eq!(icon(app(&[("binary", "your-game-binary")], "Music")), None);
        assert_eq!(
            icon(app(&[("name", "^Subnautica 2$")], "Subnautica 2")),
            None
        );
        assert_eq!(
            icon(app(&[("name", "^Star Citizen$")], "Star Citizen")).as_deref(),
            Some("starcitizen")
        );
        // Part of a name, or a pattern for several, is not that game.
        assert_eq!(icon(app(&[("name", "^Star$")], "Star")), None);
        assert_eq!(icon(app(&[("name", "^Star C.*$")], "Star")), None);
    }
}
