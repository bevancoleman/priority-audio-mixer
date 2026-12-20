//! Key chords like `F9` or `Ctrl+Shift+F10`, and a tracker that turns raw key events into
//! press and release of each binding. Pure, so it is tested without any keyboard.

use std::{collections::HashSet, str::FromStr};

use evdev::KeyCode;

/// A trigger that is not a key this program knows.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a key I recognise")]
pub struct BadChord(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Meta,
}

impl Modifier {
    const fn keys(self) -> [KeyCode; 2] {
        match self {
            Self::Ctrl => [KeyCode::KEY_LEFTCTRL, KeyCode::KEY_RIGHTCTRL],
            Self::Alt => [KeyCode::KEY_LEFTALT, KeyCode::KEY_RIGHTALT],
            Self::Shift => [KeyCode::KEY_LEFTSHIFT, KeyCode::KEY_RIGHTSHIFT],
            Self::Meta => [KeyCode::KEY_LEFTMETA, KeyCode::KEY_RIGHTMETA],
        }
    }

    fn of(key: KeyCode) -> Option<Self> {
        [Self::Ctrl, Self::Alt, Self::Shift, Self::Meta]
            .into_iter()
            .find(|m| m.keys().contains(&key))
    }
}

/// A parsed trigger: one key and the modifiers that must be held with it, and no others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chord {
    key: KeyCode,
    modifiers: HashSet<Modifier>,
}

fn key_for(name: &str) -> Option<KeyCode> {
    let n = name.trim().to_ascii_uppercase();
    let n = match n.as_str() {
        "ESC" => "ESC".to_owned(),
        "RETURN" | "ENTER" => "ENTER".to_owned(),
        "PGUP" | "PAGEUP" => "PAGEUP".to_owned(),
        "PGDN" | "PAGEDOWN" => "PAGEDOWN".to_owned(),
        "DEL" | "DELETE" => "DELETE".to_owned(),
        "INS" | "INSERT" => "INSERT".to_owned(),
        "SCROLL" | "SCROLLLOCK" => "SCROLLLOCK".to_owned(),
        "CAPS" | "CAPSLOCK" => "CAPSLOCK".to_owned(),
        other => other.to_owned(),
    };
    KeyCode::from_str(&format!("KEY_{n}")).ok()
}

impl Chord {
    /// Parse `F9`, `Ctrl+F9`, `Shift+Alt+A` and so on. Case does not matter.
    ///
    /// # Errors
    /// [`BadChord`] when a part is not a modifier or a key.
    pub fn parse(text: &str) -> Result<Self, BadChord> {
        let bad = || BadChord(text.to_owned());
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let last = parts.pop().filter(|p| !p.is_empty()).ok_or_else(bad)?;
        let mut modifiers = HashSet::new();
        for p in parts {
            modifiers.insert(match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => Modifier::Ctrl,
                "alt" => Modifier::Alt,
                "shift" => Modifier::Shift,
                "meta" | "super" | "win" => Modifier::Meta,
                _ => return Err(bad()),
            });
        }
        let key = key_for(last).ok_or_else(bad)?;
        if Modifier::of(key).is_some() {
            return Err(bad());
        }
        Ok(Self { key, modifiers })
    }
}

/// A change in whether a binding is held.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyEvent {
    /// The binding went down.
    Pressed(String),
    /// The binding came up.
    Released(String),
}

/// Follows raw key events and reports when each binding goes down and up. A device that
/// disappears mid-press is handled by [`ChordTracker::release_all`].
#[derive(Debug)]
pub struct ChordTracker {
    bindings: Vec<(String, Chord, bool)>,
    down: HashSet<KeyCode>,
}

impl ChordTracker {
    /// Track these bindings.
    #[must_use]
    pub fn new(bindings: Vec<(String, Chord)>) -> Self {
        Self {
            bindings: bindings.into_iter().map(|(i, c)| (i, c, false)).collect(),
            down: HashSet::new(),
        }
    }

    fn held_modifiers(&self) -> HashSet<Modifier> {
        self.down.iter().filter_map(|k| Modifier::of(*k)).collect()
    }

    /// One raw event: `value` is 1 for down, 0 for up. Auto-repeat (2) changes nothing.
    pub fn event(&mut self, key: KeyCode, value: i32) -> Vec<KeyEvent> {
        match value {
            1 => {
                self.down.insert(key);
            }
            0 => {
                self.down.remove(&key);
            }
            _ => return Vec::new(),
        }
        let mods = self.held_modifiers();
        let mut out = Vec::new();
        for (id, chord, active) in &mut self.bindings {
            let now = self.down.contains(&chord.key) && chord.modifiers == mods;
            if now != *active {
                *active = now;
                out.push(if now {
                    KeyEvent::Pressed(id.clone())
                } else {
                    KeyEvent::Released(id.clone())
                });
            }
        }
        out
    }

    /// Everything came up at once, for example because the keyboard was unplugged.
    pub fn release_all(&mut self) -> Vec<KeyEvent> {
        self.down.clear();
        self.bindings
            .iter_mut()
            .filter(|(_, _, active)| *active)
            .map(|(id, _, active)| {
                *active = false;
                KeyEvent::Released(id.clone())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracker(specs: &[(&str, &str)]) -> ChordTracker {
        ChordTracker::new(
            specs
                .iter()
                .map(|(id, c)| ((*id).to_owned(), Chord::parse(c).unwrap()))
                .collect(),
        )
    }

    #[test]
    fn parses_plain_modified_and_aliased_keys() {
        assert!(Chord::parse("F9").is_ok());
        assert!(Chord::parse("ctrl+shift+f10").is_ok());
        assert!(Chord::parse("Super + A").is_ok());
        assert!(Chord::parse("Return").is_ok());
        assert_eq!(Chord::parse("F9"), Chord::parse(" f9 "));
    }

    #[test]
    fn rejects_nonsense() {
        for bad in ["", "+", "Ctrl+", "Hyper+F9", "NotAKey", "Ctrl"] {
            assert!(Chord::parse(bad).is_err(), "{bad:?} should not parse");
        }
    }

    #[test]
    fn a_key_goes_down_and_up_once() {
        let mut t = tracker(&[("talk", "F9")]);
        assert_eq!(
            t.event(KeyCode::KEY_F9, 1),
            vec![KeyEvent::Pressed("talk".into())]
        );
        assert_eq!(
            t.event(KeyCode::KEY_F9, 2),
            vec![],
            "auto-repeat is ignored"
        );
        assert_eq!(
            t.event(KeyCode::KEY_F9, 0),
            vec![KeyEvent::Released("talk".into())]
        );
    }

    #[test]
    fn other_keys_do_nothing() {
        let mut t = tracker(&[("talk", "F9")]);
        assert_eq!(t.event(KeyCode::KEY_A, 1), vec![]);
        assert_eq!(t.event(KeyCode::KEY_A, 0), vec![]);
    }

    #[test]
    fn modifiers_must_match_exactly() {
        let mut t = tracker(&[("plain", "F9"), ("ctrl", "Ctrl+F9")]);
        // Ctrl+F9 fires only the chord with Ctrl, not the plain one.
        t.event(KeyCode::KEY_LEFTCTRL, 1);
        assert_eq!(
            t.event(KeyCode::KEY_F9, 1),
            vec![KeyEvent::Pressed("ctrl".into())]
        );
        assert_eq!(
            t.event(KeyCode::KEY_F9, 0),
            vec![KeyEvent::Released("ctrl".into())]
        );
        t.event(KeyCode::KEY_LEFTCTRL, 0);
        // Plain F9 fires only the plain one.
        assert_eq!(
            t.event(KeyCode::KEY_F9, 1),
            vec![KeyEvent::Pressed("plain".into())]
        );
    }

    #[test]
    fn releasing_a_modifier_first_releases_the_chord() {
        let mut t = tracker(&[("ctrl", "Ctrl+F9")]);
        t.event(KeyCode::KEY_RIGHTCTRL, 1);
        t.event(KeyCode::KEY_F9, 1);
        assert_eq!(
            t.event(KeyCode::KEY_RIGHTCTRL, 0),
            vec![KeyEvent::Released("ctrl".into())]
        );
        assert_eq!(t.event(KeyCode::KEY_F9, 0), vec![], "no second release");
    }

    #[test]
    fn two_bindings_on_different_keys_are_independent() {
        let mut t = tracker(&[("a", "F9"), ("b", "F10")]);
        t.event(KeyCode::KEY_F9, 1);
        assert_eq!(
            t.event(KeyCode::KEY_F10, 1),
            vec![KeyEvent::Pressed("b".into())]
        );
        assert_eq!(
            t.event(KeyCode::KEY_F9, 0),
            vec![KeyEvent::Released("a".into())]
        );
    }

    #[test]
    fn unplugging_releases_whatever_was_held() {
        let mut t = tracker(&[("a", "F9"), ("b", "F10")]);
        t.event(KeyCode::KEY_F9, 1);
        assert_eq!(t.release_all(), vec![KeyEvent::Released("a".into())]);
        assert_eq!(t.release_all(), vec![]);
    }
}
