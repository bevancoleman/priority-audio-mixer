//! Config model for Priority Audio Mixer: TOML parsing and validation (design check S12).
//!
//! Parsing and validation are separate. A file that parses but is invalid yields a list of
//! [`ValidationError`]s, so the daemon can keep the old config and show every problem at once.

pub mod edit;
mod matcher;
mod model;
mod validate;

pub use matcher::{Classification, Matcher};
pub use model::{
    Action, AppConfig, Config, DuckConfig, HotkeyConfig, HotkeyMode, MatchEntry, ProfileConfig,
    Role, TalkControl,
};
pub use validate::ValidationError;

/// The configuration the daemon runs on when the user has no config file.
pub const DEFAULT_TOML: &str = include_str!("../default.toml");

/// Highest config `version` this build understands.
pub const CONFIG_VERSION: u32 = 1;

/// A config file that could not be parsed. The message includes line and column.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ParseError(#[from] toml::de::Error);

impl Config {
    /// Parse config text. Does not validate, call [`Config::validate`] next.
    ///
    /// # Errors
    /// Returns [`ParseError`] with a line number when the text is not valid TOML or does not
    /// match the model.
    pub fn from_toml(text: &str) -> Result<Self, ParseError> {
        Ok(toml::from_str(text)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_default_config_parses_and_is_valid() {
        let config = Config::from_toml(DEFAULT_TOML).unwrap();
        assert_eq!(config.validate(), vec![]);
    }
}
