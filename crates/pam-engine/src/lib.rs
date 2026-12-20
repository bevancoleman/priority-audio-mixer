//! Pure logic for Priority Audio Mixer: ducking, talk target, hotkey stack.
//!
//! This crate performs no I/O. It has no `PipeWire`, D-Bus or portal types, so
//! every lifecycle scenario in `docs/design.md` can run as a plain unit test.
//!
//! Volumes are on the Plasma slider (Pulse) scale, `0.0..=1.0`. Backends convert.

pub mod calibrate;
mod ducking;
mod fade;
mod speech;
mod talk;
mod types;
mod volume;

pub use ducking::{App, DuckLevels, Profile, target_gain};
pub use fade::Fader;
pub use speech::{SpeechDetector, SpeechParams};
pub use talk::{Delta, Effect, Entry, HotkeyStack, Mode, MuteTracker, capture_muted};
pub use types::{Direction, StreamId, StreamProps};
pub use volume::{AppVolume, SetVolume, VolumeTracker};

/// Role an app plays in the mix. Ranking is chats, then game, then media.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// Voice chat. Has a priority and a talk control.
    Chat,
    /// The game. Ranks below every chat.
    Game,
    /// Background media. Ranks below the game.
    Media,
}

impl Role {
    /// Rank among roles, lower is more important.
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            Self::Chat => 0,
            Self::Game => 1,
            Self::Media => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Role;

    #[test]
    fn chats_outrank_game_outranks_media() {
        assert!(Role::Chat.rank() < Role::Game.rank());
        assert!(Role::Game.rank() < Role::Media.rank());
    }
}
