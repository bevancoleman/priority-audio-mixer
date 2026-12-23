//! Serde model. Field names match `docs/design.md`, "Config example".

use serde::{Deserialize, Serialize};

/// What an app is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Voice chat.
    Chat,
    /// The game.
    Game,
    /// Background media.
    Media,
}

impl From<Role> for pam_engine::Role {
    fn from(role: Role) -> Self {
        match role {
            Role::Chat => Self::Chat,
            Role::Game => Self::Game,
            Role::Media => Self::Media,
        }
    }
}

/// How a chat lets its microphone stream be switched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TalkControl {
    /// Mute and unmute the chat's capture stream.
    CaptureMute,
    /// Also run `mumble rpc starttalking` and `stoptalking`.
    MumbleRpc,
}

/// One match entry. It matches when every listed field matches (case-insensitive regex).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MatchEntry {
    /// `application.process.binary`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binary: Option<String>,
    /// `application.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `media.name`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media: Option<String>,
    /// The Flatpak app id of a sandboxed program, for example `^com\.mojang\.Minecraft$`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flatpak: Option<String>,
}

/// A user-named group of streams.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AppConfig {
    /// Stable id.
    pub id: String,
    /// Display name.
    pub label: String,
    /// Role.
    pub role: Role,
    /// Talk controls, for chats.
    #[serde(default)]
    pub talk_control: Vec<TalkControl>,
    /// Match entries, any may match.
    #[serde(rename = "match", default)]
    pub matches: Vec<MatchEntry>,
    /// An icon name from the icon theme, or a path to an image. Without one the program's own
    /// icon is looked up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl AppConfig {
    /// How the app is recognised, when that is one plain program name, as `add_app` and the edit
    /// dialog write it: `("flatpak" | "binary" | "name", the name)`. `None` for anything the
    /// window cannot show as one field (several entries, `media`, or a pattern with real regex in
    /// it), which is then left alone when the app is edited.
    #[must_use]
    pub fn simple_rule(&self) -> Option<(&'static str, String)> {
        let [entry] = self.matches.as_slice() else {
            return None;
        };
        if entry.media.is_some() {
            return None;
        }
        let kinds = [
            ("flatpak", &entry.flatpak),
            ("binary", &entry.binary),
            ("name", &entry.name),
        ];
        let mut set = kinds.iter().filter(|(_, v)| v.is_some());
        let (kind, Some(pattern)) = set.next().copied()? else {
            return None;
        };
        if set.next().is_some() {
            return None;
        }
        Some((kind, literal(pattern)?))
    }
}

/// The text a pattern like `^my\.app$` matches and nothing else, or `None` if it is more than that.
fn literal(pattern: &str) -> Option<String> {
    let inner = pattern.strip_prefix('^')?.strip_suffix('$')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next()?),
            '.' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '^' | '$' => {
                return None;
            }
            c => out.push(c),
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Duck levels, fractions of the base volume.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DuckConfig {
    /// For outranked chats.
    pub chat: f32,
    /// For the game.
    pub game: f32,
    /// For media.
    pub media: f32,
}

const fn default_attack_ms() -> u32 {
    80
}
const fn default_speech_start() -> f32 {
    0.12
}

const fn default_speech_keep() -> f32 {
    0.06
}

const fn default_speech_min_ms() -> u32 {
    250
}

const fn default_hold_ms() -> u32 {
    500
}
const fn default_release_ms() -> u32 {
    700
}

/// A named set of priorities, duck levels and fade times.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileConfig {
    /// Stable id.
    pub id: String,
    /// Display name.
    pub label: String,
    /// Chat that receives the microphone when no hotkey is active.
    pub default_target: String,
    /// Chat ids, highest priority first.
    pub priority: Vec<String>,
    /// Whether the chat you transmit to ducks lower-priority chats.
    #[serde(default)]
    pub duck_while_talking: bool,
    /// Duck levels.
    pub duck: DuckConfig,
    /// Apps this profile never turns down or mutes when the talk target changes, for example a
    /// game you want at full volume in a casual profile. Only the "mute all" hotkey still
    /// mutes a chat.
    #[serde(default)]
    pub leave_alone: Vec<String>,
    /// Fade-down time.
    #[serde(default = "default_attack_ms")]
    pub attack_ms: u32,
    /// Time speech is held after it stops.
    #[serde(default = "default_hold_ms")]
    pub hold_ms: u32,
    /// Fade-up time.
    #[serde(default = "default_release_ms")]
    pub release_ms: u32,
    /// Peak level (0 to 1) a chat must reach to start counting as speech. Raise it if
    /// typing or background noise ducks your audio.
    #[serde(default = "default_speech_start")]
    pub speech_start: f32,
    /// Peak level that keeps speech going once started. Not above `speech_start`.
    #[serde(default = "default_speech_keep")]
    pub speech_keep: f32,
    /// How long the level must stay up before it counts as speech. Raise it to ignore
    /// longer noises such as keystrokes.
    #[serde(default = "default_speech_min_ms")]
    pub speech_min_ms: u32,
}

impl ProfileConfig {
    /// The parts the engine needs for ducking.
    #[must_use]
    pub fn engine_profile(&self) -> pam_engine::Profile {
        pam_engine::Profile {
            priority: self.priority.clone(),
            duck: pam_engine::DuckLevels {
                chat: self.duck.chat,
                game: self.duck.game,
                media: self.duck.media,
            },
            leave_alone: self.leave_alone.clone(),
        }
    }
}

/// Whether a hotkey is active while held or flips on each press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HotkeyMode {
    /// Active while the key is down.
    Hold,
    /// Each press flips it.
    Toggle,
}

const fn default_true() -> bool {
    true
}

/// What a hotkey does.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Action {
    /// Set the talk target.
    TalkTo {
        /// Chat app id.
        chat: String,
        /// Run the chat's rpc commands. `false` leaves transmitting to the chat's own key.
        #[serde(default = "default_true")]
        rpc: bool,
    },
    /// Mute every chat's capture stream.
    MuteAll,
    /// Activate a profile.
    Profile {
        /// Profile id.
        profile: String,
    },
}

/// A global hotkey.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HotkeyConfig {
    /// Stable id.
    pub id: String,
    /// Display name.
    pub label: String,
    /// Hold or toggle.
    pub mode: HotkeyMode,
    /// Preferred trigger, empty when unbound.
    #[serde(default)]
    pub trigger: String,
    /// What it does.
    pub action: Action,
}

const fn default_cues_enabled() -> bool {
    true
}

const fn default_cue_volume() -> f32 {
    0.3
}

/// The short sound that says which chat the microphone just went to. Its pitch tells the chat's
/// rank in the priority list, highest for the first.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CuesConfig {
    /// Play it.
    #[serde(default = "default_cues_enabled")]
    pub enabled: bool,
    /// How loud, from just above 0 to 1.
    #[serde(default = "default_cue_volume")]
    pub volume: f32,
    /// Also show the chat's name on the Plasma on-screen display when the microphone moves.
    #[serde(default = "default_cues_enabled")]
    pub osd: bool,
}

impl Default for CuesConfig {
    fn default() -> Self {
        Self {
            enabled: default_cues_enabled(),
            volume: default_cue_volume(),
            osd: default_cues_enabled(),
        }
    }
}

/// The whole config file.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Format version.
    pub version: u32,
    /// Id of the active profile.
    pub active_profile: String,
    /// The mixer is switched off: no ducking, no microphone switching. Kept across restarts.
    #[serde(default)]
    pub paused: bool,
    /// Apps.
    #[serde(default)]
    pub apps: Vec<AppConfig>,
    /// Profiles.
    #[serde(default)]
    pub profiles: Vec<ProfileConfig>,
    /// Hotkeys.
    #[serde(default)]
    pub hotkeys: Vec<HotkeyConfig>,
    /// The sound that says where the microphone went.
    #[serde(default)]
    pub cues: CuesConfig,
    /// Programs the user asked not to be told about: the keys the daemon lists them under.
    #[serde(default)]
    pub ignored: Vec<String>,
}
