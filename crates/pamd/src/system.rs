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
}
