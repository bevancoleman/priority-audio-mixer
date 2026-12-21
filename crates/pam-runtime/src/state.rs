//! The state file: what a crashed daemon leaves for its successor (design, ducking rule 8,
//! scenarios A1, C4, C10). Plain data. Reading and writing the file is the daemon's job.

use pam_engine::AppVolume;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct StoredVolume {
    app: String,
    base: f32,
    last_applied: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Stored {
    version: u32,
    #[serde(default)]
    lowered: Vec<StoredVolume>,
    #[serde(default)]
    muted_apps: Vec<String>,
}

/// What is lowered and what is muted by the engine right now.
#[derive(Debug, Clone, PartialEq)]
pub struct State {
    /// Format version.
    pub version: u32,
    /// Apps below their base volume.
    pub lowered: Vec<AppVolume>,
    /// Apps whose capture stream the engine has muted.
    pub muted_apps: Vec<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            version: Self::VERSION,
            lowered: Vec::new(),
            muted_apps: Vec::new(),
        }
    }
}

/// The state file could not be used. The daemon starts clean instead, which is safe: it only
/// loses the chance to repair a crashed run.
#[derive(Debug, thiserror::Error)]
pub enum StateError {
    /// Not valid JSON for this format.
    #[error("state file is unreadable: {0}")]
    Parse(#[from] serde_json::Error),
    /// Written by a newer version.
    #[error("state file version {0} is newer than this program understands")]
    Version(u32),
}

impl State {
    /// Current format version.
    pub const VERSION: u32 = 1;

    /// Whether there is nothing to recover.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.lowered.is_empty() && self.muted_apps.is_empty()
    }

    /// Serialize for the state file.
    ///
    /// # Panics
    /// Never: the data is plain numbers and strings.
    #[must_use]
    pub fn to_json(&self) -> String {
        let stored = Stored {
            version: self.version,
            lowered: self
                .lowered
                .iter()
                .map(|v| StoredVolume {
                    app: v.app.clone(),
                    base: v.base,
                    last_applied: v.last_applied,
                })
                .collect(),
            muted_apps: self.muted_apps.clone(),
        };
        serde_json::to_string_pretty(&stored).expect("plain data serializes")
    }

    /// Read a state file.
    ///
    /// # Errors
    /// [`StateError`] if the text is not a state file this version understands.
    pub fn from_json(text: &str) -> Result<Self, StateError> {
        let stored: Stored = serde_json::from_str(text)?;
        if stored.version > Self::VERSION {
            return Err(StateError::Version(stored.version));
        }
        Ok(Self {
            version: stored.version,
            lowered: stored
                .lowered
                .into_iter()
                .map(|v| AppVolume {
                    app: v.app,
                    base: v.base,
                    last_applied: v.last_applied,
                })
                .collect(),
            muted_apps: stored.muted_apps,
        })
    }
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)] // `is_empty()` reads better than comparing to an empty list
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let s = State {
            version: 1,
            lowered: vec![AppVolume {
                app: "discord".into(),
                base: 1.0,
                last_applied: 0.35,
            }],
            muted_apps: vec!["discord".into()],
        };
        assert_eq!(State::from_json(&s.to_json()).unwrap(), s);
    }

    #[test]
    fn garbage_and_future_versions_are_errors_not_panics() {
        assert!(State::from_json("not json").is_err());
        assert!(matches!(
            State::from_json(r#"{"version": 99}"#),
            Err(StateError::Version(99))
        ));
    }

    #[test]
    fn missing_lists_default_to_empty() {
        assert!(State::from_json(r#"{"version": 1}"#).unwrap().is_empty());
    }
}
