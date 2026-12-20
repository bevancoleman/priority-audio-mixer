//! Change one setting in the text of a config file and keep everything else as the user wrote
//! it: comments, order, spacing. The daemon uses this so a setting changed from `pamctl` or the
//! GUI is saved without rewriting the user's file.

use toml_edit::{DocumentMut, Item, Value, value};

use crate::Config;

/// The settings that can be changed this way, per profile.
pub const PROFILE_KEYS: &[&str] = &[
    "speech_start",
    "speech_keep",
    "speech_min_ms",
    "attack_ms",
    "hold_ms",
    "release_ms",
    "duck.chat",
    "duck.game",
    "duck.media",
];

/// Why a change was refused. The file is untouched.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    /// The text is not TOML.
    #[error("the config is not valid TOML: {0}")]
    NotToml(String),
    /// No profile has this id.
    #[error("no profile `{0}`")]
    NoProfile(String),
    /// Not one of [`PROFILE_KEYS`].
    #[error("`{0}` is not a setting you can change")]
    UnknownKey(String),
    /// The value is not a number of the right kind.
    #[error("`{value}` is not a valid value for `{key}`")]
    BadValue {
        /// The setting.
        key: String,
        /// What was given.
        value: String,
    },
    /// The change would make the config invalid, for example a keep level above the start
    /// level.
    #[error("that would make the config invalid: {0}")]
    Invalid(String),
}

fn is_count(key: &str) -> bool {
    key.ends_with("_ms")
}

fn number(key: &str, text: &str) -> Result<Item, EditError> {
    let bad = || EditError::BadValue {
        key: key.to_owned(),
        value: text.to_owned(),
    };
    if is_count(key) {
        let n: u32 = text.trim().parse().map_err(|_| bad())?;
        Ok(value(i64::from(n)))
    } else {
        let x: f64 = text.trim().parse().map_err(|_| bad())?;
        if !x.is_finite() {
            return Err(bad());
        }
        Ok(value(x))
    }
}

/// Set `key` of profile `profile` to `new` in `text`, returning the new text.
///
/// The result is parsed and validated before it is returned, so a change that would break the
/// config is refused here and the caller never writes a file the daemon would then reject.
///
/// # Errors
/// See [`EditError`].
pub fn set_profile_field(
    text: &str,
    profile: &str,
    key: &str,
    new: &str,
) -> Result<String, EditError> {
    if !PROFILE_KEYS.contains(&key) {
        return Err(EditError::UnknownKey(key.to_owned()));
    }
    let item = number(key, new)?;
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| EditError::NotToml(e.to_string()))?;
    let table = doc
        .get_mut("profiles")
        .and_then(Item::as_array_of_tables_mut)
        .and_then(|profiles| {
            profiles
                .iter_mut()
                .find(|t| t.get("id").and_then(Item::as_str) == Some(profile))
        })
        .ok_or_else(|| EditError::NoProfile(profile.to_owned()))?;
    if let Some(level) = key.strip_prefix("duck.") {
        let Some(duck) = table.get_mut("duck") else {
            return Err(EditError::Invalid(
                "the profile has no `duck` settings".into(),
            ));
        };
        let new_value = item
            .into_value()
            .map_err(|_| EditError::Invalid("not a value".into()))?;
        match duck {
            Item::Value(Value::InlineTable(t)) => {
                t.insert(level, new_value);
            }
            Item::Table(t) => {
                t.insert(level, Item::Value(new_value));
            }
            _ => return Err(EditError::Invalid("`duck` is not a table".into())),
        }
    } else {
        table.insert(key, item);
    }
    check(doc.to_string())
}

/// Make `profile` the active one in `text`.
///
/// # Errors
/// [`EditError::NoProfile`] if there is no such profile, or as for [`set_profile_field`].
pub fn set_active_profile(text: &str, profile: &str) -> Result<String, EditError> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| EditError::NotToml(e.to_string()))?;
    doc["active_profile"] = value(profile);
    check(doc.to_string()).map_err(|e| match e {
        EditError::Invalid(_) => EditError::NoProfile(profile.to_owned()),
        other => other,
    })
}

fn check(text: String) -> Result<String, EditError> {
    let config = Config::from_toml(&text).map_err(|e| EditError::Invalid(e.to_string()))?;
    let problems = config.validate();
    if problems.is_empty() {
        Ok(text)
    } else {
        Err(EditError::Invalid(
            problems
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; "),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DEFAULT_TOML;

    fn profile<'a>(c: &'a Config, id: &str) -> &'a crate::ProfileConfig {
        c.profiles.iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn a_number_changes_and_every_comment_survives() {
        let out = set_profile_field(DEFAULT_TOML, "ops", "speech_start", "0.2").unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert!((profile(&c, "ops").speech_start - 0.2).abs() < f32::EPSILON);
        for line in DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(out.contains(line), "lost: {line}");
        }
        assert!(
            (profile(&c, "casual").speech_start - 0.12).abs() < f32::EPSILON,
            "other profiles are untouched"
        );
    }

    #[test]
    fn counts_and_duck_levels_are_set_too() {
        let out = set_profile_field(DEFAULT_TOML, "ops", "speech_min_ms", "400").unwrap();
        let out = set_profile_field(&out, "ops", "duck.media", "0.15").unwrap();
        let c = Config::from_toml(&out).unwrap();
        assert_eq!(profile(&c, "ops").speech_min_ms, 400);
        assert!((profile(&c, "ops").duck.media - 0.15).abs() < f32::EPSILON);
        assert!((profile(&c, "ops").duck.chat - 0.35).abs() < f32::EPSILON);
    }

    #[test]
    fn refused_changes_say_why() {
        let set = |p: &str, k: &str, v: &str| set_profile_field(DEFAULT_TOML, p, k, v).unwrap_err();
        assert_eq!(
            set("nope", "speech_start", "0.1"),
            EditError::NoProfile("nope".into())
        );
        assert!(matches!(
            set("ops", "colour", "1"),
            EditError::UnknownKey(_)
        ));
        assert!(matches!(
            set("ops", "speech_start", "loud"),
            EditError::BadValue { .. }
        ));
        assert!(matches!(
            set("ops", "speech_min_ms", "-5"),
            EditError::BadValue { .. }
        ));
        assert!(matches!(
            set("ops", "speech_min_ms", "0"),
            EditError::Invalid(_)
        ));
        assert!(
            matches!(set("ops", "duck.media", "0"), EditError::Invalid(_)),
            "never mutes"
        );
        assert!(
            matches!(set("ops", "speech_keep", "0.9"), EditError::Invalid(_)),
            "keep above start"
        );
        assert!(matches!(
            set("ops", "speech_start", "nan"),
            EditError::BadValue { .. }
        ));
    }

    #[test]
    fn the_active_profile_changes_and_a_missing_one_is_refused() {
        let out = set_active_profile(DEFAULT_TOML, "casual").unwrap();
        assert_eq!(Config::from_toml(&out).unwrap().active_profile, "casual");
        assert_eq!(
            set_active_profile(DEFAULT_TOML, "nope").unwrap_err(),
            EditError::NoProfile("nope".into())
        );
    }
}
