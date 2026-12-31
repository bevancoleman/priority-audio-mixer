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
    /// The volume the app is at now, as a volume mixer shows it (1.0 is 100%): the loudest of
    /// its streams. `None` while it has no stream.
    #[serde(default)]
    pub volume: Option<f32>,
    /// The volume the app is at when nothing ducks it, on the same scale as `volume`.
    #[serde(default)]
    pub own_volume: Option<f32>,
    /// The icon name one of its streams reported, if any.
    #[serde(default)]
    pub icon: Option<String>,
    /// The app is running, even if it has no stream. The runtime only sees streams, so it
    /// reports `streams > 0` here and the daemon adds the programs it finds running.
    #[serde(default)]
    pub running: bool,
    /// What the app is recognised by (`flatpak`, `binary` or `name`) when that is one plain
    /// program name, and the name. Both are empty for a rule the window cannot show as one field,
    /// such as several entries, which an edit then leaves alone.
    #[serde(default)]
    pub match_by: String,
    /// See `match_by`.
    #[serde(default)]
    pub match_value: String,
    /// The app's microphone: `open`, `muted` (by this app, as the talk target needs), `muted-other`
    /// (by something else) or empty when it has no microphone stream.
    #[serde(default)]
    pub mic: String,
}

/// Audio streams that no app in the config claims, grouped by program. The GUI offers them to
/// be assigned a role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtherStream {
    /// What identifies the program: its Flatpak app id, else its binary, else its name, lowercase.
    pub key: String,
    /// What to call it.
    pub label: String,
    /// `application.process.binary`.
    pub binary: Option<String>,
    /// `application.name`.
    pub name: Option<String>,
    /// The Flatpak app id, for a sandboxed program.
    #[serde(default)]
    pub flatpak: Option<String>,
    /// What the program says its sound is (`media.role`), such as `game`.
    #[serde(default)]
    pub role: Option<String>,
    /// What to recognise it by when adding it: `flatpak`, `binary` or `name`. A runtime that many
    /// programs share (`java`, `wine64-preloader`) is not an identity, so those use the name.
    #[serde(default)]
    pub match_by: String,
    /// The icon name it reported, if any.
    pub icon: Option<String>,
    /// How many of its streams are playing.
    pub streams: usize,
    /// Process ids of the streams, for the daemon to look at.
    #[serde(default)]
    pub pids: Vec<u32>,
    /// A role the daemon thinks it should have (`game`), and why, in words.
    #[serde(default)]
    pub suggested_role: Option<String>,
    /// Why that role is suggested, for example "Steam game".
    #[serde(default)]
    pub reason: Option<String>,
}

/// A profile a client can switch to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileInfo {
    /// Config id.
    pub id: String,
    /// Display name.
    pub label: String,
}

/// How far, and how fast, other sound is lowered while a chat speaks, in the profile in effect.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Ducking {
    /// What outranked chats are lowered to, as a share of normal.
    pub chat: f32,
    /// What games are lowered to.
    pub game: f32,
    /// What media is lowered to.
    pub media: f32,
    /// How long lowering takes.
    pub attack_ms: u32,
    /// How long coming back up takes.
    pub release_ms: u32,
}

impl Default for Ducking {
    fn default() -> Self {
        Self {
            chat: 0.5,
            game: 0.5,
            media: 0.5,
            attack_ms: 100,
            release_ms: 500,
        }
    }
}

/// The beep that says where the microphone went.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Cues {
    /// Whether it plays.
    pub enabled: bool,
    /// How loud, above 0 and at most 1.
    pub volume: f32,
    /// Whether the chat's name is also shown on the Plasma on-screen display.
    #[serde(default)]
    pub osd: bool,
}

impl Default for Cues {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.3,
            osd: true,
        }
    }
}

/// The speech detector's settings in the profile in effect, so a client can draw them on a
/// level meter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Detection {
    /// Level that starts speech.
    pub start: f32,
    /// Level that keeps speech going.
    pub keep: f32,
    /// How long the level must hold before it counts.
    pub min_ms: u32,
    /// How long speech lasts after the level drops.
    pub hold_ms: u32,
}

/// One hotkey, what it does and whether it is in effect now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HotkeyStatus {
    /// The hotkey's id.
    pub id: String,
    /// Display name.
    pub label: String,
    /// The key it is set to, empty when unbound.
    pub trigger: String,
    /// `hold` or `toggle`.
    pub mode: String,
    /// `talk-to`, `mute-all` or `profile`.
    pub kind: String,
    /// What it switches to: a chat id for `talk-to`, a profile id for `profile`, else empty.
    pub target: String,
    /// It is down, or switched on, right now.
    pub active: bool,
    /// For `talk-to`: also runs the chat's own remote control (Mumble's `rpc`).
    #[serde(default)]
    pub rpc: bool,
    /// How it is registered: `portal`, `evdev`, `pending` (not registered yet), `unbound` (no
    /// key), `invalid` (a key the daemon does not know) or `none` (nobody could take it).
    #[serde(default)]
    pub backend: String,
    /// The key the portal says it bound, which may differ from the one asked for. Empty unless
    /// `backend` is `portal`.
    #[serde(default)]
    pub bound: String,
    /// A press of it has arrived since it was registered.
    #[serde(default)]
    pub fired: bool,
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
    /// The chat that has the microphone when no key is held, in the profile in effect. It differs
    /// from `talk_target` while a key is held. Older daemons do not send it.
    #[serde(default)]
    pub default_target: String,
    /// The chats whose microphone stream is open right now, highest priority first. This is where
    /// the sound really goes, which differs from `talk_target` when that chat is not running (then
    /// nobody is muted, so whatever is capturing hears you).
    #[serde(default)]
    pub hearing: Vec<String>,
    /// Ducking is paused.
    pub paused: bool,
    /// Every profile, in config order.
    pub profiles: Vec<ProfileInfo>,
    /// Chat ids, highest priority first, in the profile in effect.
    pub priority: Vec<String>,
    /// Apps the profile in effect never turns down.
    #[serde(default)]
    pub leave_alone: Vec<String>,
    /// The speech detector's settings in the profile in effect.
    pub detection: Detection,
    /// How far, and how fast, other sound is lowered while a chat speaks.
    #[serde(default)]
    pub ducking: Ducking,
    /// Whether the microphone cue plays, and how loud.
    #[serde(default)]
    pub cues: Cues,
    /// The keys of the programs the user chose not to be told about.
    #[serde(default)]
    pub ignored: Vec<String>,
    /// Playing streams that match no app.
    #[serde(default)]
    pub others: Vec<OtherStream>,
    /// Every configured hotkey, in config order.
    #[serde(default)]
    pub hotkeys: Vec<HotkeyStatus>,
    /// Every configured app, in config order.
    pub apps: Vec<AppStatus>,
}

impl Status {
    /// The current layout of [`Status`].
    pub const VERSION: u32 = 1;
}
