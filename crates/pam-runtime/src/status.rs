//! What a client (the GUI, `pamctl`) is shown: a plain snapshot, easy to send as JSON.

use pam_config::Role;
use serde::{Deserialize, Serialize};

/// One app from the config and what it is doing now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppStatus {
    /// Config id.
    pub id: String,
    /// Display name.
    pub label: String,
    /// Chat, game or media.
    pub role: Role,
    /// How many of its streams are playing.
    pub streams: usize,
    /// A chat that is speaking (chats only).
    pub speaking: bool,
    /// Where ducking has it, as a share of its own volume: 1.0 is untouched.
    pub gain: f32,
}

/// Everything a client needs to draw the main page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Status {
    /// Bumped if fields change incompatibly.
    pub version: u32,
    /// The profile in effect now (a held hotkey can change it).
    pub profile: String,
    /// The chat that has the microphone now.
    pub talk_target: String,
    /// Ducking is paused.
    pub paused: bool,
    /// Every configured app, in config order.
    pub apps: Vec<AppStatus>,
}

impl Status {
    /// The current layout of [`Status`].
    pub const VERSION: u32 = 1;
}
