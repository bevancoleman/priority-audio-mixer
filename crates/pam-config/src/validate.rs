//! Validation rules (design check S12): ranges, duplicate keys, one default chat, unique ranks,
//! unknown ids in hotkeys.

use std::collections::HashSet;

use regex::RegexBuilder;

use crate::{Action, AppConfig, CONFIG_VERSION, Config, ProfileConfig, Role};

/// One problem found in a config. The text is meant to be shown to the user.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ValidationError {
    /// The file declares a version this build does not understand.
    #[error("config version {found} is not supported (expected {CONFIG_VERSION})")]
    UnsupportedVersion {
        /// Version found in the file.
        found: u32,
    },
    /// Two items of one kind share an id.
    #[error("duplicate {kind} id `{id}`")]
    DuplicateId {
        /// `app`, `profile` or `hotkey`.
        kind: &'static str,
        /// The repeated id.
        id: String,
    },
    /// `active_profile` names no profile.
    #[error("active profile `{0}` does not exist")]
    UnknownActiveProfile(String),
    /// A profile's `default_target` is not a chat app.
    #[error("profile `{profile}`: default target `{target}` is not a chat app")]
    BadDefaultTarget {
        /// Profile id.
        profile: String,
        /// The offending target.
        target: String,
    },
    /// A profile's priority list names something that is not a chat app.
    #[error("profile `{profile}`: priority entry `{entry}` is not a chat app")]
    PriorityNotChat {
        /// Profile id.
        profile: String,
        /// The offending entry.
        entry: String,
    },
    /// A profile's `leave_alone` list names an app that does not exist.
    #[error("profile `{profile}`: leave_alone entry `{entry}` is not an app")]
    LeaveAloneUnknown {
        /// Profile id.
        profile: String,
        /// The offending entry.
        entry: String,
    },
    /// A chat appears twice in a priority list. Equal ranks are not supported.
    #[error("profile `{profile}`: `{entry}` appears more than once in the priority list")]
    PriorityDuplicate {
        /// Profile id.
        profile: String,
        /// The repeated entry.
        entry: String,
    },
    /// A chat app is missing from a priority list.
    #[error("profile `{profile}`: chat `{chat}` has no place in the priority list")]
    PriorityMissing {
        /// Profile id.
        profile: String,
        /// The missing chat.
        chat: String,
    },
    /// The cue volume is outside `(0, 1]`.
    #[error("cues: volume is {0}, it must be above 0 and at most 1")]
    CueVolume(f32),
    /// A duck level is outside `(0, 1]`. Ducking never mutes, so zero is not allowed.
    #[error(
        "profile `{profile}`: duck level `{field}` is {value}, it must be above 0 and at most 1"
    )]
    DuckOutOfRange {
        /// Profile id.
        profile: String,
        /// `chat`, `game` or `media`.
        field: &'static str,
        /// The value.
        value: f32,
    },
    /// A fade time is zero.
    #[error(
        "profile `{profile}`: speech levels must satisfy 0 < speech_keep <= speech_start <= 1 \
         (got keep {keep}, start {start})"
    )]
    SpeechLevels {
        profile: String,
        start: f32,
        keep: f32,
    },
    #[error("profile `{profile}`: `{field}` must be greater than 0")]
    FadeNotPositive {
        /// Profile id.
        profile: String,
        /// Field name.
        field: &'static str,
    },
    /// A match entry has no fields and would match every stream.
    #[error("app `{app}`: match entry {index} lists no fields")]
    EmptyMatchEntry {
        /// App id.
        app: String,
        /// Zero-based index.
        index: usize,
    },
    /// A match field is not a valid regular expression.
    #[error("app `{app}`: match `{field}` is not a valid pattern: {message}")]
    BadPattern {
        /// App id.
        app: String,
        /// `binary`, `name`, `media` or `flatpak`.
        field: &'static str,
        /// The regex error.
        message: String,
    },
    /// A hotkey refers to an app that does not exist or is not a chat.
    #[error("hotkey `{hotkey}`: `{chat}` is not a chat app")]
    HotkeyUnknownChat {
        /// Hotkey id.
        hotkey: String,
        /// The offending id.
        chat: String,
    },
    /// A hotkey refers to a profile that does not exist.
    #[error("hotkey `{hotkey}`: profile `{profile}` does not exist")]
    HotkeyUnknownProfile {
        /// Hotkey id.
        hotkey: String,
        /// The offending id.
        profile: String,
    },
}

fn duplicates<'a>(
    ids: impl Iterator<Item = &'a str>,
    kind: &'static str,
    out: &mut Vec<ValidationError>,
) {
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(id) {
            out.push(ValidationError::DuplicateId {
                kind,
                id: id.to_owned(),
            });
        }
    }
}

impl Config {
    /// Check the config. An empty list means it is valid.
    #[must_use]
    pub fn validate(&self) -> Vec<ValidationError> {
        let mut errs = Vec::new();
        if self.version != CONFIG_VERSION {
            errs.push(ValidationError::UnsupportedVersion {
                found: self.version,
            });
        }
        duplicates(self.apps.iter().map(|a| a.id.as_str()), "app", &mut errs);
        duplicates(
            self.profiles.iter().map(|p| p.id.as_str()),
            "profile",
            &mut errs,
        );
        duplicates(
            self.hotkeys.iter().map(|h| h.id.as_str()),
            "hotkey",
            &mut errs,
        );
        if !self.profiles.iter().any(|p| p.id == self.active_profile) {
            errs.push(ValidationError::UnknownActiveProfile(
                self.active_profile.clone(),
            ));
        }

        let chats: Vec<&str> = self
            .apps
            .iter()
            .filter(|a| a.role == Role::Chat)
            .map(|a| a.id.as_str())
            .collect();
        for app in &self.apps {
            validate_matches(app, &mut errs);
        }
        let all_apps: Vec<&str> = self.apps.iter().map(|a| a.id.as_str()).collect();
        for profile in &self.profiles {
            validate_profile(profile, &chats, &all_apps, &mut errs);
        }
        self.validate_hotkeys(&chats, &mut errs);
        if !(self.cues.volume > 0.0 && self.cues.volume <= 1.0) {
            errs.push(ValidationError::CueVolume(self.cues.volume));
        }
        errs
    }

    fn validate_hotkeys(&self, chats: &[&str], errs: &mut Vec<ValidationError>) {
        for h in &self.hotkeys {
            match &h.action {
                Action::TalkTo { chat, .. } if !chats.contains(&chat.as_str()) => {
                    errs.push(ValidationError::HotkeyUnknownChat {
                        hotkey: h.id.clone(),
                        chat: chat.clone(),
                    });
                }
                Action::Profile { profile } if !self.profiles.iter().any(|p| &p.id == profile) => {
                    errs.push(ValidationError::HotkeyUnknownProfile {
                        hotkey: h.id.clone(),
                        profile: profile.clone(),
                    });
                }
                _ => {}
            }
        }
    }
}

fn validate_matches(app: &AppConfig, errs: &mut Vec<ValidationError>) {
    for (index, entry) in app.matches.iter().enumerate() {
        let fields = [
            ("binary", &entry.binary),
            ("name", &entry.name),
            ("media", &entry.media),
            ("flatpak", &entry.flatpak),
        ];
        if fields.iter().all(|(_, v)| v.is_none()) {
            errs.push(ValidationError::EmptyMatchEntry {
                app: app.id.clone(),
                index,
            });
        }
        for (field, value) in fields {
            let Some(pattern) = value else { continue };
            if let Err(e) = RegexBuilder::new(pattern).case_insensitive(true).build() {
                errs.push(ValidationError::BadPattern {
                    app: app.id.clone(),
                    field,
                    message: e.to_string(),
                });
            }
        }
    }
}

fn validate_profile(
    p: &ProfileConfig,
    chats: &[&str],
    apps: &[&str],
    errs: &mut Vec<ValidationError>,
) {
    let profile = &p.id;
    for entry in &p.leave_alone {
        if !apps.contains(&entry.as_str()) {
            errs.push(ValidationError::LeaveAloneUnknown {
                profile: profile.clone(),
                entry: entry.clone(),
            });
        }
    }
    if !chats.contains(&p.default_target.as_str()) {
        errs.push(ValidationError::BadDefaultTarget {
            profile: profile.clone(),
            target: p.default_target.clone(),
        });
    }
    let mut seen = HashSet::new();
    for entry in &p.priority {
        if !chats.contains(&entry.as_str()) {
            errs.push(ValidationError::PriorityNotChat {
                profile: profile.clone(),
                entry: entry.clone(),
            });
        } else if !seen.insert(entry.as_str()) {
            errs.push(ValidationError::PriorityDuplicate {
                profile: profile.clone(),
                entry: entry.clone(),
            });
        }
    }
    for chat in chats {
        if !p.priority.iter().any(|e| e == chat) {
            errs.push(ValidationError::PriorityMissing {
                profile: profile.clone(),
                chat: (*chat).to_owned(),
            });
        }
    }
    for (field, value) in [
        ("chat", p.duck.chat),
        ("game", p.duck.game),
        ("media", p.duck.media),
    ] {
        if !(value > 0.0 && value <= 1.0) {
            errs.push(ValidationError::DuckOutOfRange {
                profile: profile.clone(),
                field,
                value,
            });
        }
    }
    if !(p.speech_keep > 0.0 && p.speech_keep <= p.speech_start && p.speech_start <= 1.0) {
        errs.push(ValidationError::SpeechLevels {
            profile: profile.clone(),
            start: p.speech_start,
            keep: p.speech_keep,
        });
    }
    for (field, value) in [
        ("attack_ms", p.attack_ms),
        ("hold_ms", p.hold_ms),
        ("release_ms", p.release_ms),
        ("speech_min_ms", p.speech_min_ms),
    ] {
        if value == 0 {
            errs.push(ValidationError::FadeNotPositive {
                profile: profile.clone(),
                field,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, HotkeyMode};

    /// The example from `docs/design.md`.
    const EXAMPLE: &str = r#"
version = 1
active_profile = "ops"

[[apps]]
id = "discord"
label = "Discord"
role = "chat"
talk_control = ["capture-mute"]
match = [{ binary = "discord|vesktop" }, { name = "webrtc voiceengine" }]

[[apps]]
id = "mumble"
label = "Mumble"
role = "chat"
talk_control = ["capture-mute", "mumble-rpc"]
match = [{ binary = "mumble" }]

[[apps]]
id = "game"
label = "Game"
role = "game"
match = [{ binary = "your-game-binary" }]

[[apps]]
id = "music"
label = "Background music"
role = "media"
match = [{ binary = "spotify|vlc" }]

[[profiles]]
id = "ops"
label = "Command and control"
default_target = "discord"
priority = ["mumble", "discord"]
duck_while_talking = true
duck = { chat = 0.35, game = 0.30, media = 0.20 }

[[profiles]]
id = "casual"
label = "Casual"
default_target = "discord"
priority = ["discord", "mumble"]
duck = { chat = 0.50, game = 0.50, media = 0.35 }

[[hotkeys]]
id = "talk-mumble"
label = "Talk to Mumble"
mode = "hold"
trigger = "F9"
action = { kind = "talk-to", chat = "mumble", rpc = true }

[[hotkeys]]
id = "whisper-mumble"
label = "Mumble whisper/shout"
mode = "hold"
trigger = "F10"
action = { kind = "talk-to", chat = "mumble", rpc = false }

[[hotkeys]]
id = "casual-mode"
label = "Casual mode"
mode = "toggle"
trigger = ""
action = { kind = "profile", profile = "casual" }
"#;

    fn example() -> Config {
        Config::from_toml(EXAMPLE).expect("design example parses")
    }

    #[test]
    fn design_example_parses_and_is_valid() {
        let c = example();
        assert_eq!(c.validate(), vec![]);
        assert_eq!(c.apps.len(), 4);
        assert_eq!(
            c.hotkeys[1].action,
            Action::TalkTo {
                chat: "mumble".into(),
                rpc: false
            }
        );
        assert_eq!(c.hotkeys[2].mode, HotkeyMode::Toggle);
        assert_eq!(c.profiles[0].hold_ms, 500, "fade defaults apply");
        assert!((c.profiles[0].speech_start - 0.12).abs() < f32::EPSILON);
        assert_eq!(c.profiles[0].speech_min_ms, 250);
    }

    #[test]
    fn round_trips_through_toml() {
        let c = example();
        let text = toml::to_string(&c).unwrap();
        assert_eq!(Config::from_toml(&text).unwrap(), c);
    }

    #[test]
    fn converts_to_engine_profile() {
        let p = example().profiles[0].engine_profile();
        assert_eq!(p.priority, ["mumble", "discord"]);
        assert!((p.duck.game - 0.30).abs() < f32::EPSILON);
    }

    #[test]
    fn c8_invalid_toml_reports_a_line_number() {
        let err = Config::from_toml("version = 1\nactive_profile = \n").unwrap_err();
        assert!(err.to_string().contains("line 2"), "{err}");
    }

    #[test]
    fn unknown_field_is_rejected() {
        assert!(
            Config::from_toml(
                &EXAMPLE.replace("label = \"Casual\"", "label = \"Casual\"\ncolour = \"red\"")
            )
            .is_err()
        );
    }

    fn with(edit: impl FnOnce(&mut Config)) -> Vec<ValidationError> {
        let mut c = example();
        edit(&mut c);
        c.validate()
    }

    #[test]
    fn leave_alone_must_name_real_apps() {
        let errs = with(|c| c.profiles[0].leave_alone = vec!["discord".into(), "ghost".into()]);
        assert_eq!(
            errs,
            vec![ValidationError::LeaveAloneUnknown {
                profile: "ops".into(),
                entry: "ghost".into()
            }]
        );
    }

    #[test]
    fn s12_duplicate_app_id() {
        let errs = with(|c| c.apps[1].id = "discord".into());
        assert!(errs.contains(&ValidationError::DuplicateId {
            kind: "app",
            id: "discord".into()
        }));
    }

    #[test]
    fn s12_unknown_active_profile() {
        let errs = with(|c| c.active_profile = "nope".into());
        assert!(errs.contains(&ValidationError::UnknownActiveProfile("nope".into())));
    }

    #[test]
    fn s12_default_target_must_be_a_chat() {
        let errs = with(|c| c.profiles[0].default_target = "game".into());
        assert!(matches!(
            errs[..],
            [ValidationError::BadDefaultTarget { .. }]
        ));
    }

    #[test]
    fn s12_unique_ranks() {
        let errs = with(|c| c.profiles[0].priority = vec!["mumble".into(), "mumble".into()]);
        assert!(
            errs.iter()
                .any(|e| matches!(e, ValidationError::PriorityDuplicate { .. }))
        );
        assert!(errs.iter().any(
            |e| matches!(e, ValidationError::PriorityMissing { chat, .. } if chat == "discord")
        ));
    }

    #[test]
    fn s12_duck_range_never_allows_mute() {
        let errs = with(|c| {
            c.profiles[0].duck.game = 0.0;
            c.profiles[1].duck.media = 1.5;
        });
        assert_eq!(
            errs.iter()
                .filter(|e| matches!(e, ValidationError::DuckOutOfRange { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn s12_cue_volume_is_above_zero_and_at_most_one() {
        for bad in [0.0, 1.5, -0.1] {
            let errs = with(|c| c.cues.volume = bad);
            assert!(
                errs.iter()
                    .any(|e| matches!(e, ValidationError::CueVolume(v) if (*v - bad).abs() < f32::EPSILON)),
                "{bad}: {errs:?}"
            );
        }
        assert_eq!(with(|c| c.cues.volume = 1.0), Vec::new());
    }

    #[test]
    fn s12_bad_regex_and_empty_match() {
        let errs = with(|c| {
            c.apps[0].matches[0].binary = Some("(".into());
            c.apps[1].matches.push(crate::MatchEntry::default());
        });
        assert!(errs.iter().any(|e| matches!(
            e,
            ValidationError::BadPattern {
                field: "binary",
                ..
            }
        )));
        assert!(
            errs.iter()
                .any(|e| matches!(e, ValidationError::EmptyMatchEntry { index: 1, .. }))
        );
    }

    #[test]
    fn s12_unknown_ids_in_hotkeys() {
        let errs = with(|c| {
            c.hotkeys[0].action = Action::TalkTo {
                chat: "teamspeak".into(),
                rpc: true,
            };
            c.hotkeys[2].action = Action::Profile {
                profile: "gone".into(),
            };
        });
        assert!(
            errs.iter()
                .any(|e| matches!(e, ValidationError::HotkeyUnknownChat { .. }))
        );
        assert!(
            errs.iter()
                .any(|e| matches!(e, ValidationError::HotkeyUnknownProfile { .. }))
        );
    }

    #[test]
    fn unsupported_version() {
        assert_eq!(
            with(|c| c.version = 2),
            vec![ValidationError::UnsupportedVersion { found: 2 }]
        );
    }

    #[test]
    fn speech_levels_must_be_ordered_and_in_range() {
        let errs = with(|c| {
            c.profiles[0].speech_keep = 0.2;
            c.profiles[0].speech_start = 0.1;
        });
        assert!(
            errs.iter()
                .any(|e| matches!(e, ValidationError::SpeechLevels { .. }))
        );
        let errs = with(|c| c.profiles[0].speech_start = 1.5);
        assert!(
            errs.iter()
                .any(|e| matches!(e, ValidationError::SpeechLevels { .. }))
        );
        let errs = with(|c| c.profiles[0].speech_min_ms = 0);
        assert!(
            errs.iter()
                .any(|e| matches!(e, ValidationError::FadeNotPositive { .. }))
        );
    }
}
