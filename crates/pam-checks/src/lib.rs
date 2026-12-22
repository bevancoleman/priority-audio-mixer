//! The setup checks from `docs/design.md`. Pure: a snapshot of the system goes in
//! ([`Inputs`]), findings come out, so every check is a plain test. The daemon gathers the
//! snapshot.
//!
//! S3 (`pipewire-pulse`) is part of S1: the daemon talks to PipeWire through it, so being
//! connected proves both.

#![allow(clippy::doc_markdown)] // product names (PipeWire, WirePlumber, PulseAudio) are prose, not code

use serde::{Deserialize, Serialize};

/// How much a finding matters. Ordered, so the worst of a list is its maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Working.
    Ok,
    /// Worth knowing, nothing to do.
    Info,
    /// Something may not work.
    Warn,
    /// Something does not work.
    Error,
}

/// What a button next to a finding does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
pub enum Fix {
    /// `systemctl --user start` these units.
    StartUnits(Vec<String>),
    /// Show these steps to the user.
    Instructions(String),
    /// Open a page of the app or of the system settings (`portal-shortcuts`, `sound`, or
    /// `app:ID`).
    Open(String),
    /// Put every volume and microphone back now.
    RestoreNow,
    /// Unmute this chat's microphone (the chat's id).
    Unmute(String),
}

/// One result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// `S1` to `S14`.
    pub id: String,
    /// How much it matters.
    pub severity: Severity,
    /// What it is about, in plain language.
    pub title: String,
    /// Why, in one line.
    pub cause: String,
    /// What can be done about it.
    pub fix: Option<Fix>,
    /// The app or hotkey it concerns, if there is one.
    pub subject: Option<String>,
}

impl Finding {
    fn new(
        id: &str,
        severity: Severity,
        title: impl Into<String>,
        cause: impl Into<String>,
    ) -> Self {
        Self {
            id: id.to_owned(),
            severity,
            title: title.into(),
            cause: cause.into(),
            fix: None,
            subject: None,
        }
    }

    fn fix(mut self, fix: Fix) -> Self {
        self.fix = Some(fix);
        self
    }

    fn about(mut self, subject: &str) -> Self {
        self.subject = Some(subject.to_owned());
        self
    }
}

/// Which backend is actually delivering a hotkey.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Backend {
    /// The desktop portal bound this trigger (it may differ from the one asked for).
    Portal {
        /// What the portal says it bound.
        bound: String,
    },
    /// Reading the keyboards directly.
    Evdev,
    /// Nothing is delivering it.
    None,
}

/// One hotkey, as the daemon sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)] // independent facts about one key, not a state
pub struct HotkeyInput {
    /// Config id.
    pub id: String,
    /// Display name.
    pub label: String,
    /// The trigger asked for. Empty means none was set.
    pub wanted: String,
    /// Held to act (needs release events) rather than toggled.
    pub hold: bool,
    /// What delivers it.
    pub backend: Backend,
    /// A press has been seen.
    pub press_seen: bool,
    /// A release has been seen.
    pub release_seen: bool,
    /// The key is down right now. Its release cannot have arrived yet.
    #[serde(default)]
    pub held: bool,
}

/// One configured app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInput {
    /// Config id.
    pub id: String,
    /// Display name.
    pub label: String,
    /// Streams currently matched by its rules.
    pub streams: usize,
    /// Other apps whose rules also match its streams.
    pub also_matched_by: Vec<String>,
}

/// A chat whose microphone should be open but has been muted by something other than this app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutedMicrophone {
    /// Config id.
    pub id: String,
    /// Display name.
    pub label: String,
}

/// A key one of our hotkeys wants that another app already has in Plasma.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyConflict {
    /// Config id of our hotkey.
    pub hotkey: String,
    /// Its display name.
    pub label: String,
    /// The key, as the other app has it.
    pub key: String,
    /// The other app, as Plasma names it.
    pub app: String,
    /// What the key does there.
    pub action: String,
}

/// Mumble's remote control, which talk-to hotkeys use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MumbleState {
    /// No hotkey needs it.
    NotNeeded,
    /// Needed, but Mumble is not running.
    NotRunning,
    /// Running, but no command has been sent yet, so nothing is proven.
    Untested,
    /// Works.
    Works,
    /// Mumble ran but the command failed.
    Fails(String),
}

/// The desktop portal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Portal {
    /// Reachable, with global shortcuts.
    Ready,
    /// Missing, or without global shortcuts, with the reason.
    Unavailable(String),
}

/// Everything the checks need to know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inputs {
    /// Connected to the audio server through its PulseAudio interface (S1, S3).
    pub audio_server: bool,
    /// WirePlumber is running, or `None` if that could not be told (S2).
    pub wireplumber: Option<bool>,
    /// The desktop portal, or `None` when no hotkey uses it (S4).
    pub portal: Option<Portal>,
    /// Keyboards that can be read directly: 0 without `input` group membership (S7).
    pub keyboards_readable: usize,
    /// Every hotkey with a trigger (S4 to S7).
    pub hotkeys: Vec<HotkeyInput>,
    /// Every configured app (S8).
    pub apps: Vec<AppInput>,
    /// Mumble's remote control (S9).
    pub mumble: MumbleState,
    /// The message when the last attempt to load the config failed (S12).
    pub config_error: Option<String>,
    /// A default microphone exists, or `None` if that could not be told (S13).
    pub default_microphone: Option<bool>,
    /// Names of other ducking tools that are running (S14).
    pub other_tools: Vec<String>,
    /// Chats that should hear the microphone, whose stream someone else has kept muted for a
    /// while, while the user was heard speaking (S15).
    pub muted_microphones: Vec<MutedMicrophone>,
    /// The chat the microphone is meant to go to when it is not in a voice channel, once the
    /// user has been heard speaking with nobody to hear them (S16).
    pub unreachable_microphone: Option<MutedMicrophone>,
    /// Hotkeys whose key another app also has in Plasma (S17).
    pub key_conflicts: Vec<KeyConflict>,
}

const EVDEV_STEPS: &str = "Add yourself to the `input` group with `sudo usermod -aG input $USER`, then log out and back in.";

/// Run every check.
#[must_use]
pub fn evaluate(inputs: &Inputs) -> Vec<Finding> {
    let mut out = Vec::new();
    s1_audio_server(inputs, &mut out);
    s2_wireplumber(inputs, &mut out);
    s4_portal(inputs, &mut out);
    s5_s6_hotkeys(inputs, &mut out);
    s7_evdev(inputs, &mut out);
    s8_apps(inputs, &mut out);
    s9_mumble(inputs, &mut out);
    s12_config(inputs, &mut out);
    s13_microphone(inputs, &mut out);
    s14_other_tools(inputs, &mut out);
    s15_muted_microphones(inputs, &mut out);
    s16_unreachable_microphone(inputs, &mut out);
    s17_key_conflicts(inputs, &mut out);
    out
}

/// The worst severity among `findings`, or `Ok` when there are none.
#[must_use]
pub fn worst(findings: &[Finding]) -> Severity {
    findings
        .iter()
        .map(|f| f.severity)
        .max()
        .unwrap_or(Severity::Ok)
}

fn s1_audio_server(i: &Inputs, out: &mut Vec<Finding>) {
    out.push(if i.audio_server {
        Finding::new("S1", Severity::Ok, "Audio server found", "Connected to PipeWire through pipewire-pulse.")
    } else {
        Finding::new(
            "S1",
            Severity::Error,
            "Cannot reach the audio server",
            "Could not connect to PipeWire through pipewire-pulse. Nothing can be ducked until it is running.",
        )
        .fix(Fix::StartUnits(vec![
            "pipewire".into(),
            "pipewire-pulse".into(),
            "wireplumber".into(),
        ]))
    });
}

fn s2_wireplumber(i: &Inputs, out: &mut Vec<Finding>) {
    match i.wireplumber {
        Some(true) => out.push(Finding::new(
            "S2",
            Severity::Ok,
            "WirePlumber is running",
            "It restores volumes and connects streams.",
        )),
        Some(false) => out.push(
            Finding::new(
                "S2",
                Severity::Error,
                "WirePlumber is not running",
                "Without it new streams are not connected and volumes are not restored.",
            )
            .fix(Fix::StartUnits(vec!["wireplumber".into()])),
        ),
        None => {}
    }
}

fn s4_portal(i: &Inputs, out: &mut Vec<Finding>) {
    let Some(portal) = &i.portal else {
        return;
    };
    match portal {
        Portal::Ready => out.push(Finding::new(
            "S4",
            Severity::Ok,
            "The desktop can deliver hotkeys",
            "The shortcuts portal is available.",
        )),
        Portal::Unavailable(why) => {
            let evdev_works = i.keyboards_readable > 0;
            let (severity, title) = if evdev_works {
                (
                    Severity::Warn,
                    "Hotkeys are read from the keyboards directly",
                )
            } else {
                (Severity::Error, "Hotkeys cannot work")
            };
            out.push(
                Finding::new(
                    "S4",
                    severity,
                    title,
                    format!("The shortcuts portal is not usable ({why})."),
                )
                .fix(Fix::Instructions(EVDEV_STEPS.into())),
            );
        }
    }
}

fn s5_s6_hotkeys(i: &Inputs, out: &mut Vec<Finding>) {
    for h in &i.hotkeys {
        match &h.backend {
            Backend::None => out.push(
                Finding::new(
                    "S5",
                    Severity::Warn,
                    format!("{} has no working key", h.label),
                    "No backend is delivering it.",
                )
                .fix(Fix::Open("portal-shortcuts".into()))
                .about(&h.id),
            ),
            Backend::Portal { bound } if !bound.eq_ignore_ascii_case(&h.wanted) => out.push(
                Finding::new(
                    "S5",
                    Severity::Warn,
                    format!("{} is on {bound}, not {}", h.label, h.wanted),
                    "The desktop bound a different key than the one asked for.",
                )
                .fix(Fix::Open("portal-shortcuts".into()))
                .about(&h.id),
            ),
            _ if !h.press_seen => out.push(
                // A key another app owns binds without error and never fires (M0.1), so only a
                // seen press proves it.
                Finding::new(
                    "S5",
                    Severity::Info,
                    format!("Press {} once to check it works", h.wanted),
                    "A key that another app already uses is accepted but never arrives, so only a press proves it.",
                )
                .fix(Fix::Open("portal-shortcuts".into()))
                .about(&h.id),
            ),
            _ => out.push(
                Finding::new("S5", Severity::Ok, format!("{} works", h.label), format!("{} was seen.", h.wanted))
                    .about(&h.id),
            ),
        }
        // While the key is still down its release is not late, so there is nothing to judge yet.
        if h.hold && h.press_seen && (h.release_seen || !h.held) {
            out.push(if h.release_seen {
                Finding::new(
                    "S6",
                    Severity::Ok,
                    format!("{} sends releases", h.label),
                    "Hold mode needs them, and they arrive.",
                )
                .about(&h.id)
            } else {
                Finding::new(
                    "S6",
                    Severity::Warn,
                    format!("{} never reported a release", h.label),
                    "Hold mode needs the release to stop talking, so the key would stay on.",
                )
                .fix(Fix::Instructions(EVDEV_STEPS.into()))
                .about(&h.id)
            });
        }
    }
}

fn s7_evdev(i: &Inputs, out: &mut Vec<Finding>) {
    let needs: Vec<&HotkeyInput> = i
        .hotkeys
        .iter()
        .filter(|h| h.backend == Backend::Evdev)
        .collect();
    if needs.is_empty() {
        return;
    }
    out.push(if i.keyboards_readable > 0 {
        Finding::new(
            "S7",
            Severity::Ok,
            "Keyboards can be read",
            format!("{} keyboard(s) are readable.", i.keyboards_readable),
        )
    } else {
        Finding::new(
            "S7",
            Severity::Error,
            "Keyboards cannot be read",
            "Some hotkeys read the keyboards directly, which needs the `input` group.",
        )
        .fix(Fix::Instructions(EVDEV_STEPS.into()))
    });
}

fn s8_apps(i: &Inputs, out: &mut Vec<Finding>) {
    for a in &i.apps {
        if !a.also_matched_by.is_empty() {
            out.push(
                Finding::new(
                    "S8",
                    Severity::Error,
                    format!("{} overlaps with {}", a.label, a.also_matched_by.join(", ")),
                    "A stream matches more than one app, so which one wins depends on their order.",
                )
                .fix(Fix::Open(format!("app:{}", a.id)))
                .about(&a.id),
            );
        } else if a.streams == 0 {
            out.push(
                Finding::new(
                    "S8",
                    Severity::Info,
                    format!("{} is not playing", a.label),
                    "Nothing matches its rules right now.",
                )
                .fix(Fix::Open(format!("app:{}", a.id)))
                .about(&a.id),
            );
        } else {
            out.push(
                Finding::new(
                    "S8",
                    Severity::Ok,
                    format!("{} found", a.label),
                    format!("{} stream(s) match.", a.streams),
                )
                .about(&a.id),
            );
        }
    }
}

fn s9_mumble(i: &Inputs, out: &mut Vec<Finding>) {
    match &i.mumble {
        MumbleState::NotNeeded => {}
        MumbleState::NotRunning => out.push(Finding::new(
            "S9",
            Severity::Info,
            "Mumble is not running",
            "Talking to Mumble from a hotkey needs it open.",
        )),
        MumbleState::Untested => out.push(Finding::new(
            "S9",
            Severity::Info,
            "Mumble is running",
            "Its remote control has not been used yet, so it is not proven to work.",
        )),
        MumbleState::Works => out.push(Finding::new(
            "S9",
            Severity::Ok,
            "Mumble responds",
            "Its remote control works.",
        )),
        MumbleState::Fails(why) => out.push(
            Finding::new(
                "S9",
                Severity::Warn,
                "Mumble did not accept the command",
                format!("`mumble rpc` failed: {why}"),
            )
            .fix(Fix::Instructions("Mumble 1.3.0 or newer is needed.".into())),
        ),
    }
}

fn s12_config(i: &Inputs, out: &mut Vec<Finding>) {
    if let Some(why) = &i.config_error {
        out.push(
            Finding::new(
                "S12",
                Severity::Error,
                "Your config has a problem",
                format!("The previous settings are still in use. {why}"),
            )
            .fix(Fix::Open("config".into())),
        );
    }
}

fn s13_microphone(i: &Inputs, out: &mut Vec<Finding>) {
    if i.default_microphone == Some(false) {
        out.push(
            Finding::new(
                "S13",
                Severity::Warn,
                "No microphone is set up",
                "There is no default microphone, so there is nothing to route to a chat.",
            )
            .fix(Fix::Open("sound".into())),
        );
    }
}

fn s15_muted_microphones(i: &Inputs, out: &mut Vec<Finding>) {
    for chat in &i.muted_microphones {
        out.push(
            Finding::new(
                "S15",
                Severity::Warn,
                format!("{}'s microphone is muted", chat.label),
                format!(
                    "You were speaking, but something other than Priority Audio Mixer has muted it, so {} hears nothing. It may be muted inside {} itself, or in a volume mixer.",
                    chat.label, chat.label
                ),
            )
            .fix(Fix::Unmute(chat.id.clone()))
            .about(&chat.id),
        );
    }
}

fn s16_unreachable_microphone(i: &Inputs, out: &mut Vec<Finding>) {
    if let Some(chat) = &i.unreachable_microphone {
        out.push(
            Finding::new(
                "S16",
                Severity::Warn,
                "Nobody can hear you",
                format!(
                    "Your microphone is going to {}, which is not in a voice channel, so every chat's microphone is muted. Join its channel, or drag another chat onto the microphone card.",
                    chat.label
                ),
            )
            .about(&chat.id),
        );
    }
}

fn s17_key_conflicts(i: &Inputs, out: &mut Vec<Finding>) {
    for c in &i.key_conflicts {
        // Judged from the config and Plasma's file alone, so it shows before the keys have
        // registered. Once they have, how this key is delivered changes what the clash means.
        let evdev = i
            .hotkeys
            .iter()
            .any(|h| h.id == c.hotkey && matches!(h.backend, Backend::Evdev));
        let cause = if evdev {
            format!(
                "{} is read from the keyboard, so pressing {} also does \"{}\" in {}. Remove the key there, or choose another one here.",
                c.label, c.key, c.action, c.app
            )
        } else {
            format!(
                "Plasma gives a key to one app, and it kept it for {}, so {} may never arrive. Remove the key in {} (its own keybinds, or Plasma's shortcut settings), or choose another one here.",
                c.app, c.label, c.app
            )
        };
        out.push(
            Finding::new(
                "S17",
                Severity::Warn,
                format!("{} also has {} in Plasma", c.app, c.key),
                cause,
            )
            .fix(Fix::Open("portal-shortcuts".into()))
            .about(&c.hotkey),
        );
    }
}

fn s14_other_tools(i: &Inputs, out: &mut Vec<Finding>) {
    if !i.other_tools.is_empty() {
        out.push(Finding::new(
            "S14",
            Severity::Info,
            format!("{} is also running", i.other_tools.join(", ")),
            "Two tools that change volumes can undo each other.",
        ));
    }
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)] // `is_empty()` reads better than comparing to an empty list
mod tests;
