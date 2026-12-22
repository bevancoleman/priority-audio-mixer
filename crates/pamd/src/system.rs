//! Looking at the machine outside the audio graph: which programs are running.

use std::{collections::HashSet, fs, path::Path};

/// Names of the running programs, lowercase (`/proc/*/comm`, which the kernel cuts at 15
/// characters).
pub fn running_programs() -> HashSet<String> {
    programs_in(Path::new("/proc"))
}

fn programs_in(proc: &Path) -> HashSet<String> {
    let Ok(entries) = fs::read_dir(proc) else {
        return HashSet::new();
    };
    entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
        })
        .filter_map(|e| fs::read_to_string(e.path().join("comm")).ok())
        .map(|name| name.trim().to_lowercase())
        .collect()
}

/// Other tools that change volumes (S14): program name, then the name to show.
const OTHER_TOOLS: &[(&str, &str)] = &[("easyeffects", "EasyEffects"), ("pipeduck", "PipeDuck")];

/// The display names of the other volume-changing tools among `programs`.
pub fn other_tools(programs: &HashSet<String>) -> Vec<String> {
    OTHER_TOOLS
        .iter()
        .filter(|(program, _)| programs.contains(*program))
        .map(|(_, shown)| (*shown).to_owned())
        .collect()
}

/// One shortcut that another app holds in Plasma.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlasmaBinding {
    /// The app's name as Plasma shows it.
    pub app: String,
    /// What the shortcut does, in the app's words.
    pub action: String,
    /// The keys it is on, as Plasma writes them (`F9`, `Ctrl+Shift+F10`).
    pub keys: Vec<String>,
}

/// Plasma's list of global shortcuts, `kglobalshortcutsrc`, or nothing if it cannot be read.
pub fn plasma_bindings(own_hotkeys: &HashSet<String>) -> Vec<PlasmaBinding> {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".config")));
    dir.and_then(|d| fs::read_to_string(d.join("kglobalshortcutsrc")).ok())
        .map(|text| parse_plasma_bindings(&text, own_hotkeys))
        .unwrap_or_default()
}

/// Read the shortcuts in `text` that are on a key. A section that holds one of
/// `own_hotkeys` is this app's own (Plasma files a shortcut under whichever program
/// asked for it), so it is left out, together with anything else filed under it.
///
/// A line reads `action=current keys,default keys,description`, with several keys
/// separated by a written `\t`. Only the current keys matter: they are the ones in force.
fn parse_plasma_bindings(text: &str, own_hotkeys: &HashSet<String>) -> Vec<PlasmaBinding> {
    let mut found = Vec::new();
    for section in text.split("\n[").map(|s| s.trim_start_matches('[')) {
        let mut lines = section.lines();
        let name = lines.next().unwrap_or_default().trim_end_matches(']');
        let mut friendly = None;
        let mut entries = Vec::new();
        for line in lines {
            let Some((action, value)) = line.split_once('=') else {
                continue;
            };
            if action == "_k_friendly_name" {
                friendly = Some(value.trim().to_owned());
                continue;
            }
            let mut fields = value.splitn(3, ',');
            let current = fields.next().unwrap_or_default();
            let _default = fields.next();
            let description = fields.next().unwrap_or(action).trim().to_owned();
            let keys: Vec<String> = current
                .split("\\t")
                .map(str::trim)
                .filter(|k| !k.is_empty() && *k != "none")
                .map(str::to_owned)
                .collect();
            entries.push((action, description, keys));
        }
        if entries.iter().any(|(a, _, _)| own_hotkeys.contains(*a)) {
            continue;
        }
        let app = friendly.unwrap_or_else(|| name.to_owned());
        found.extend(
            entries
                .into_iter()
                .filter(|(_, _, keys)| !keys.is_empty())
                .map(|(_, action, keys)| PlasmaBinding {
                    app: app.clone(),
                    action,
                    keys,
                }),
        );
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_read_from_numbered_directories_only() {
        let root = std::env::temp_dir().join(format!("pamd-proc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (dir, comm) in [
            ("101", "WirePlumber\n"),
            ("202", "mumble\n"),
            ("self", "ignored\n"),
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("comm"), comm).unwrap();
        }
        fs::create_dir_all(root.join("303")).unwrap(); // a process with no readable name
        let found = programs_in(&root);
        assert_eq!(
            found,
            ["wireplumber", "mumble"]
                .map(String::from)
                .into_iter()
                .collect()
        );
    }

    #[test]
    fn the_real_proc_lists_this_test() {
        let me = std::env::current_exe().unwrap();
        let name: String = me
            .file_name()
            .unwrap()
            .to_string_lossy()
            .chars()
            .take(15)
            .collect();
        assert!(running_programs().contains(&name.to_lowercase()));
    }

    #[test]
    fn other_tools_are_named_for_people() {
        let running: HashSet<String> = ["easyeffects", "firefox"]
            .map(String::from)
            .into_iter()
            .collect();
        assert_eq!(other_tools(&running), ["EasyEffects"]);
        assert_eq!(other_tools(&HashSet::new()), Vec::<String>::new());
    }

    const PLASMA: &str = "[ActivityManager]
_k_friendly_name=Activity Manager
switch=none,none,Switch to activity

[discord]
_k_friendly_name=Discord
discord-toggle-mute=F9,none,Toggle Mute, with a comma
unbound=none,none,Nothing

[kwin]
Expose=Ctrl+F9\\tMeta+F9,Ctrl+F9\\tMeta+F9,Toggle Present Windows

[org.kde.konsole]
_k_friendly_name=Konsole
talk-mumble=F9,F9,Talk to Mumble
m01-f9=F9,F9,Spike F9 (hold)
";

    #[test]
    fn bindings_on_a_key_are_read_with_the_app_and_what_they_do() {
        let own: HashSet<String> = ["talk-mumble".to_owned()].into();
        let found = parse_plasma_bindings(PLASMA, &own);
        let apps: Vec<_> = found.iter().map(|b| b.app.as_str()).collect();
        assert_eq!(apps, ["Discord", "kwin"], "unbound shortcuts are left out");
        assert_eq!(found[0].action, "Toggle Mute, with a comma");
        assert_eq!(found[0].keys, ["F9"]);
        assert_eq!(found[1].keys, ["Ctrl+F9", "Meta+F9"]);
    }

    #[test]
    fn the_section_holding_this_apps_own_hotkeys_is_left_out_whole() {
        let own: HashSet<String> = ["talk-mumble".to_owned()].into();
        let found = parse_plasma_bindings(PLASMA, &own);
        assert!(found.iter().all(|b| b.app != "Konsole"));
        // With no hotkeys of ours, the same section counts as someone else's.
        let found = parse_plasma_bindings(PLASMA, &HashSet::new());
        assert!(found.iter().any(|b| b.app == "Konsole"));
    }

    #[test]
    fn a_missing_or_empty_list_is_no_bindings() {
        let none = HashSet::new();
        assert_eq!(parse_plasma_bindings("", &none).len(), 0);
        assert_eq!(parse_plasma_bindings("not an ini file", &none).len(), 0);
    }
}
