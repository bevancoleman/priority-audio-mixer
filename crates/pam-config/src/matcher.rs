//! Matches streams to apps (design, "Matching streams").

use pam_engine::StreamProps;
use regex::{Regex, RegexBuilder};

use crate::{Config, MatchEntry};

#[derive(Debug)]
struct Entry {
    binary: Option<Regex>,
    name: Option<Regex>,
    media: Option<Regex>,
}

fn compile(pattern: Option<&String>) -> Result<Option<Regex>, regex::Error> {
    pattern
        .map(|p| RegexBuilder::new(p).case_insensitive(true).build())
        .transpose()
}

impl Entry {
    /// `None` when a pattern does not compile. A validated config never has that.
    fn new(e: &MatchEntry) -> Option<Self> {
        Some(Self {
            binary: compile(e.binary.as_ref()).ok()?,
            name: compile(e.name.as_ref()).ok()?,
            media: compile(e.media.as_ref()).ok()?,
        })
    }

    /// Every listed field must match. A listed field the stream lacks does not match.
    fn matches(&self, props: &StreamProps) -> bool {
        let field = |re: &Option<Regex>, value: &Option<String>| match (re, value) {
            (None, _) => true,
            (Some(re), Some(v)) => re.is_match(v),
            (Some(_), None) => false,
        };
        let listed = self.binary.is_some() || self.name.is_some() || self.media.is_some();
        listed
            && field(&self.binary, &props.binary)
            && field(&self.name, &props.name)
            && field(&self.media, &props.media)
    }
}

/// Result of classifying one stream.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Classification {
    /// The app that owns the stream: the first match in config order.
    pub app: Option<String>,
    /// Later apps that also matched. Not empty means the setup check warns (A10).
    pub also_matched: Vec<String>,
}

/// Compiled match rules for every app, in config order.
#[derive(Debug)]
pub struct Matcher {
    apps: Vec<(String, Vec<Entry>)>,
}

impl Matcher {
    /// Compile the rules of `config`. Entries with a bad pattern never match.
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let apps = config
            .apps
            .iter()
            .map(|a| {
                (
                    a.id.clone(),
                    a.matches.iter().filter_map(Entry::new).collect(),
                )
            })
            .collect();
        Self { apps }
    }

    /// Find the owner of a stream. One stream belongs to at most one app, the first in the list.
    #[must_use]
    pub fn classify(&self, props: &StreamProps) -> Classification {
        let mut hits = self
            .apps
            .iter()
            .filter(|(_, entries)| entries.iter().any(|e| e.matches(props)))
            .map(|(id, _)| id.clone());
        Classification {
            app: hits.next(),
            also_matched: hits.collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config::from_toml(
            r#"
version = 1
active_profile = "p"
[[apps]]
id = "discord"
label = "Discord"
role = "chat"
match = [{ binary = "discord|vesktop" }, { name = "webrtc voiceengine" }]
[[apps]]
id = "mumble"
label = "Mumble"
role = "chat"
match = [{ binary = "mumble" }]
[[apps]]
id = "browser"
label = "Browser"
role = "media"
match = [{ binary = "firefox", media = "playback" }, { binary = "discord" }]
[[profiles]]
id = "p"
label = "P"
default_target = "discord"
priority = ["discord", "mumble"]
duck = { chat = 0.5, game = 0.5, media = 0.5 }
"#,
        )
        .unwrap()
    }

    fn props(binary: Option<&str>, name: Option<&str>, media: Option<&str>) -> StreamProps {
        StreamProps {
            binary: binary.map(Into::into),
            name: name.map(Into::into),
            media: media.map(Into::into),
        }
    }

    #[test]
    fn matches_are_case_insensitive_and_any_entry_may_match() {
        let m = Matcher::new(&config());
        assert_eq!(
            m.classify(&props(Some("Vesktop"), None, None))
                .app
                .as_deref(),
            Some("discord")
        );
        assert_eq!(
            m.classify(&props(None, Some("WEBRTC VoiceEngine"), None))
                .app
                .as_deref(),
            Some("discord")
        );
        assert_eq!(
            m.classify(&props(Some("mumble"), None, None))
                .app
                .as_deref(),
            Some("mumble")
        );
    }

    #[test]
    fn an_entry_needs_every_listed_field() {
        let m = Matcher::new(&config());
        assert_eq!(
            m.classify(&props(Some("firefox"), None, Some("Playback")))
                .app
                .as_deref(),
            Some("browser")
        );
        assert_eq!(
            m.classify(&props(Some("firefox"), None, Some("other"))).app,
            None
        );
        assert_eq!(
            m.classify(&props(Some("firefox"), None, None)).app,
            None,
            "missing field does not match"
        );
    }

    #[test]
    fn a9_unmatched_stream_is_unassigned() {
        assert_eq!(
            Matcher::new(&config()).classify(&props(Some("steam"), Some("Steam"), None)),
            Classification::default()
        );
    }

    #[test]
    fn a10_first_app_wins_and_the_clash_is_reported() {
        let c = Matcher::new(&config()).classify(&props(Some("discord"), None, None));
        assert_eq!(c.app.as_deref(), Some("discord"));
        assert_eq!(c.also_matched, ["browser"]);
    }
}
