//! Talk target, the hotkey stack and mute bookkeeping (talk-target rules 1 to 6; scenarios D1 to
//! D9 and E4). Pure: time comes in as milliseconds and nothing here touches the audio server.

use crate::StreamId;
use std::collections::HashMap;

/// How a hotkey stays active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Active while the key is down.
    Hold,
    /// Each press flips it.
    Toggle,
}

/// What an active hotkey does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Transmit to this chat. `rpc` runs the chat's start and stop talking commands.
    Talk {
        /// Chat app id.
        chat: String,
        /// Whether to run rpc commands.
        rpc: bool,
    },
    /// Mute every chat's capture stream.
    MuteAll,
    /// Use this profile while active.
    Profile(String),
}

/// A hotkey that is active now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Hotkey id.
    pub key: String,
    /// What it does.
    pub effect: Effect,
    /// When it became active, for the watchdog.
    pub since_ms: u64,
}

/// A change to the stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delta {
    /// A hotkey became active.
    Pushed(Entry),
    /// A hotkey stopped being active.
    Popped(Entry),
}

/// Active hotkeys, oldest first. The most recent press wins (rule 2).
#[derive(Debug, Default)]
pub struct HotkeyStack {
    entries: Vec<Entry>,
}

impl HotkeyStack {
    /// An empty stack.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The key went down. A held key repeating changes nothing.
    pub fn press(&mut self, key: &str, mode: Mode, effect: &Effect, now_ms: u64) -> Option<Delta> {
        let at = self.entries.iter().position(|e| e.key == key);
        match (at, mode) {
            (Some(i), Mode::Toggle) => Some(Delta::Popped(self.entries.remove(i))),
            (Some(_), Mode::Hold) => None,
            (None, _) => {
                let entry = Entry {
                    key: key.to_owned(),
                    effect: effect.clone(),
                    since_ms: now_ms,
                };
                self.entries.push(entry.clone());
                Some(Delta::Pushed(entry))
            }
        }
    }

    /// Whether the key is down (hold) or switched on (toggle) right now.
    #[must_use]
    pub fn holds(&self, key: &str) -> bool {
        self.entries.iter().any(|e| e.key == key)
    }

    /// The key came up. Only hold mode cares.
    pub fn release(&mut self, key: &str, mode: Mode) -> Option<Delta> {
        if mode != Mode::Hold {
            return None;
        }
        let i = self.entries.iter().position(|e| e.key == key)?;
        Some(Delta::Popped(self.entries.remove(i)))
    }

    /// Drop hold-mode entries held longer than `max_ms`, in case the release was lost (D5).
    /// `is_hold` says whether a key is hold mode. Toggles stay.
    pub fn expire(
        &mut self,
        now_ms: u64,
        max_ms: u64,
        is_hold: impl Fn(&str) -> bool,
    ) -> Vec<Delta> {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|e| is_hold(&e.key) && now_ms.saturating_sub(e.since_ms) >= max_ms);
        self.entries = kept;
        gone.into_iter().map(Delta::Popped).collect()
    }

    /// Release everything, for example after resume from suspend (C9).
    pub fn clear(&mut self) -> Vec<Delta> {
        std::mem::take(&mut self.entries)
            .into_iter()
            .map(Delta::Popped)
            .collect()
    }

    /// Active entries, oldest first.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The chat that receives the microphone: the newest talk hotkey, else `default` (rules 1, 2).
    #[must_use]
    pub fn target<'a>(&'a self, default: &'a str) -> &'a str {
        self.entries
            .iter()
            .rev()
            .find_map(|e| match &e.effect {
                Effect::Talk { chat, .. } => Some(chat.as_str()),
                _ => None,
            })
            .unwrap_or(default)
    }

    /// Chats with an active talk hotkey. They count as ducking triggers when the profile says so.
    pub fn talking(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().filter_map(|e| match &e.effect {
            Effect::Talk { chat, .. } => Some(chat.as_str()),
            _ => None,
        })
    }

    /// Whether a mute-everything hotkey is active.
    #[must_use]
    pub fn mute_all(&self) -> bool {
        self.entries.iter().any(|e| e.effect == Effect::MuteAll)
    }

    /// The profile a held or toggled profile hotkey asks for, newest first (D7).
    #[must_use]
    pub fn profile(&self) -> Option<&str> {
        self.entries.iter().rev().find_map(|e| match &e.effect {
            Effect::Profile(p) => Some(p.as_str()),
            _ => None,
        })
    }
}

/// Whether the capture streams of `chat` should be muted (rules 1 and 5).
///
/// Everything but the target is muted, whether or not the target is there. If the target has no
/// capture stream (Discord open but not in a voice channel, say) nobody hears the user, which
/// is better than a different chat quietly taking the microphone.
#[must_use]
pub fn capture_muted(chat: &str, target: &str, mute_all: bool) -> bool {
    mute_all || chat != target
}

#[derive(Debug, Clone, Copy)]
struct MuteState {
    /// What the stream is believed to be now.
    actual: bool,
    /// Whether the mute was put there by the engine.
    ours: bool,
}

/// Tracks which mutes the engine set, so a mute the user set is never undone (E4).
#[derive(Debug, Default)]
pub struct MuteTracker {
    streams: HashMap<StreamId, MuteState>,
}

impl MuteTracker {
    /// An empty tracker.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// A stream appeared with this mute state. It is not ours.
    pub fn add_stream(&mut self, id: StreamId, muted: bool) {
        self.streams.insert(
            id,
            MuteState {
                actual: muted,
                ours: false,
            },
        );
    }

    /// A stream appeared muted by the engine's previous run, which crashed (C4). It is ours, so
    /// the next change of target unmutes it.
    pub fn add_stream_ours(&mut self, id: StreamId) {
        self.streams.insert(
            id,
            MuteState {
                actual: true,
                ours: true,
            },
        );
    }

    /// The stream is gone.
    pub fn remove_stream(&mut self, id: StreamId) {
        self.streams.remove(&id);
    }

    /// The graph reported a mute state. Our own writes echo and are ignored. A mute from someone
    /// else is left alone. An unmute of one of ours is dropped from our books, so the next
    /// [`MuteTracker::want`] puts it back.
    pub fn observed(&mut self, id: StreamId, muted: bool) {
        let Some(s) = self.streams.get_mut(&id) else {
            return;
        };
        if s.actual != muted {
            s.actual = muted;
            if !muted {
                s.ours = false;
            }
        }
    }

    /// Say whether the stream should be muted. Returns the write to perform, if any.
    pub fn want(&mut self, id: StreamId, mute: bool) -> Option<bool> {
        let s = self.streams.get_mut(&id)?;
        if mute && !s.actual {
            *s = MuteState {
                actual: true,
                ours: true,
            };
            Some(true)
        } else if !mute && s.ours {
            *s = MuteState {
                actual: false,
                ours: false,
            };
            Some(false)
        } else {
            None
        }
    }

    /// Unmute every stream the engine muted (C3). Mutes set by others stay (E4).
    pub fn restore_all(&mut self) -> Vec<StreamId> {
        let mut ids: Vec<StreamId> = self
            .streams
            .iter()
            .filter(|(_, s)| s.ours)
            .map(|(id, _)| *id)
            .collect();
        ids.sort();
        for id in &ids {
            self.streams.insert(
                *id,
                MuteState {
                    actual: false,
                    ours: false,
                },
            );
        }
        ids
    }

    /// Whether the stream is muted right now, by anyone.
    #[must_use]
    pub fn is_muted(&self, id: StreamId) -> bool {
        self.streams.get(&id).is_some_and(|s| s.actual)
    }

    /// Whether the stream is muted by someone other than the engine.
    #[must_use]
    pub fn muted_by_others(&self, id: StreamId) -> bool {
        self.streams.get(&id).is_some_and(|s| s.actual && !s.ours)
    }

    /// Whether the engine currently holds a mute on this stream.
    #[must_use]
    pub fn is_ours(&self, id: StreamId) -> bool {
        self.streams.get(&id).is_some_and(|s| s.ours)
    }
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)] // `is_empty()` reads better than comparing to an empty list
mod tests {
    use super::*;

    fn talk(chat: &str, rpc: bool) -> Effect {
        Effect::Talk {
            chat: chat.into(),
            rpc,
        }
    }

    #[test]
    fn default_target_when_nothing_is_held() {
        let s = HotkeyStack::new();
        assert_eq!(s.target("discord"), "discord");
    }

    #[test]
    fn hold_pushes_and_release_pops() {
        let mut s = HotkeyStack::new();
        assert!(matches!(
            s.press("f9", Mode::Hold, &talk("mumble", true), 0),
            Some(Delta::Pushed(_))
        ));
        assert_eq!(s.target("discord"), "mumble");
        assert!(matches!(
            s.release("f9", Mode::Hold),
            Some(Delta::Popped(_))
        ));
        assert_eq!(s.target("discord"), "discord");
    }

    #[test]
    fn key_repeat_does_not_push_twice() {
        let mut s = HotkeyStack::new();
        s.press("f9", Mode::Hold, &talk("mumble", true), 0);
        assert!(
            s.press("f9", Mode::Hold, &talk("mumble", true), 10)
                .is_none()
        );
        assert_eq!(s.entries().len(), 1);
    }

    #[test]
    fn d4_two_holds_the_most_recent_wins_and_the_last_release_empties() {
        let mut s = HotkeyStack::new();
        s.press("f9", Mode::Hold, &talk("mumble", true), 0);
        s.press("f10", Mode::Hold, &talk("discord", false), 5);
        assert_eq!(s.target("x"), "discord");
        s.release("f9", Mode::Hold);
        assert_eq!(s.target("x"), "discord", "still held: f10");
        s.release("f10", Mode::Hold);
        assert_eq!(s.target("x"), "x");
        assert!(s.entries().is_empty());
    }

    #[test]
    fn releasing_the_top_returns_to_the_one_below() {
        let mut s = HotkeyStack::new();
        s.press("a", Mode::Hold, &talk("mumble", true), 0);
        s.press("b", Mode::Hold, &talk("discord", true), 5);
        s.release("b", Mode::Hold);
        assert_eq!(s.target("x"), "mumble");
    }

    #[test]
    fn d6_toggle_two_presses_restore_and_release_is_ignored() {
        let mut s = HotkeyStack::new();
        s.press("t", Mode::Toggle, &talk("mumble", true), 0);
        assert!(s.release("t", Mode::Toggle).is_none());
        assert_eq!(s.target("x"), "mumble");
        assert!(matches!(
            s.press("t", Mode::Toggle, &talk("mumble", true), 9),
            Some(Delta::Popped(_))
        ));
        assert_eq!(s.target("x"), "x");
    }

    #[test]
    fn toggle_pops_from_anywhere_in_the_stack() {
        let mut s = HotkeyStack::new();
        s.press("t", Mode::Toggle, &talk("mumble", true), 0);
        s.press("h", Mode::Hold, &talk("discord", true), 1);
        s.press("t", Mode::Toggle, &talk("mumble", true), 2);
        assert_eq!(s.target("x"), "discord");
        assert_eq!(s.entries().len(), 1);
    }

    #[test]
    fn d5_lost_release_expires_holds_but_not_toggles() {
        let mut s = HotkeyStack::new();
        s.press("h", Mode::Hold, &talk("mumble", true), 0);
        s.press("t", Mode::Toggle, &talk("discord", true), 0);
        let gone = s.expire(120_000, 120_000, |k| k == "h");
        assert_eq!(gone.len(), 1);
        assert_eq!(s.target("x"), "discord");
        assert!(s.expire(500_000, 120_000, |k| k == "h").is_empty());
    }

    #[test]
    fn c9_clear_releases_everything() {
        let mut s = HotkeyStack::new();
        s.press("h", Mode::Hold, &talk("mumble", true), 0);
        s.press("m", Mode::Hold, &Effect::MuteAll, 0);
        assert_eq!(s.clear().len(), 2);
        assert!(!s.mute_all() && s.entries().is_empty());
    }

    #[test]
    fn profile_hold_returns_to_the_previous_profile_on_release() {
        let mut s = HotkeyStack::new();
        assert_eq!(s.profile(), None);
        s.press("p", Mode::Hold, &Effect::Profile("casual".into()), 0);
        assert_eq!(s.profile(), Some("casual"));
        s.release("p", Mode::Hold);
        assert_eq!(s.profile(), None);
    }

    #[test]
    fn talking_lists_every_active_talk_hotkey() {
        let mut s = HotkeyStack::new();
        s.press("a", Mode::Hold, &talk("mumble", true), 0);
        s.press("b", Mode::Hold, &Effect::MuteAll, 0);
        assert_eq!(s.talking().collect::<Vec<_>>(), vec!["mumble"]);
    }

    #[test]
    fn capture_mute_rules() {
        // Rule 1: the others are muted, the target is not.
        assert!(capture_muted("discord", "mumble", false));
        assert!(!capture_muted("mumble", "mumble", false));
        // D2: the target is not there, the others are still muted. Nobody hears the user.
        // (Whether the target is there makes no difference to the rule.)
        // Mute-all wins over everything.
        assert!(capture_muted("mumble", "mumble", true));
    }

    const S: StreamId = StreamId(7);

    #[test]
    fn muting_and_unmuting_our_own_mute() {
        let mut m = MuteTracker::new();
        m.add_stream(S, false);
        assert_eq!(m.want(S, true), Some(true));
        assert_eq!(m.want(S, true), None, "already muted");
        m.observed(S, true); // echo
        assert!(m.is_ours(S));
        assert_eq!(m.want(S, false), Some(false));
    }

    #[test]
    fn e4_a_mute_set_by_the_user_is_never_undone() {
        let mut m = MuteTracker::new();
        m.add_stream(S, true); // already muted when it appeared
        assert_eq!(m.want(S, true), None);
        assert_eq!(m.want(S, false), None, "not ours, leave it");
        assert!(m.restore_all().is_empty());
        // Same when the user mutes it later.
        m.add_stream(StreamId(8), false);
        m.observed(StreamId(8), true);
        assert_eq!(m.want(StreamId(8), false), None);
    }

    #[test]
    fn the_user_unmuting_our_mute_is_put_back() {
        let mut m = MuteTracker::new();
        m.add_stream(S, false);
        m.want(S, true);
        m.observed(S, false);
        assert!(!m.is_ours(S));
        assert_eq!(m.want(S, true), Some(true));
    }

    #[test]
    fn restore_all_unmutes_only_ours() {
        let mut m = MuteTracker::new();
        m.add_stream(StreamId(1), false);
        m.add_stream(StreamId(2), true);
        m.want(StreamId(1), true);
        assert_eq!(m.restore_all(), vec![StreamId(1)]);
    }
}
