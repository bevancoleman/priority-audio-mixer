//! Base-volume tracking (ducking rules 6 and 8, scenarios A3, A5, A7, A8, E3).
//!
//! The applied volume of a stream is `base * gain`. The tracker remembers each stream's base,
//! tells echoes of its own writes from outside changes, and survives the `WirePlumber` restart
//! trap: `WirePlumber` gives a restarting app its last volume back, which may be a ducked value
//! the engine wrote, so an app's last base and last applied volume are remembered per app.

use std::collections::HashMap;

use crate::StreamId;

/// Volumes closer than this are the same volume (0.5% of full scale).
const EPSILON: f32 = 0.005;

/// A volume write the caller must perform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetVolume {
    /// Stream to write.
    pub stream: StreamId,
    /// New volume, Plasma slider scale.
    pub volume: f32,
}

#[derive(Debug, Clone)]
struct Tracked {
    app: String,
    base: f32,
    /// What the stream is believed to be at right now.
    applied: f32,
    /// Our recent writes whose echo has not been seen yet, oldest first. During a fade a new
    /// write goes out every tick, so the server's report of an earlier one arrives after a later
    /// one has been made. Without this the late echo looks like the user moving the slider.
    pending: Vec<f32>,
}

/// How many unanswered writes are remembered.
const PENDING_MAX: usize = 16;

/// What we know about an app across stream lifetimes.
#[derive(Debug, Clone, Copy)]
struct AppMemory {
    base: f32,
    last_applied: f32,
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= EPSILON
}

/// What must survive a daemon crash for one app: it was lowered, and from what.
#[derive(Debug, Clone, PartialEq)]
pub struct AppVolume {
    /// App id.
    pub app: String,
    /// The volume the user set.
    pub base: f32,
    /// The volume the engine last wrote.
    pub last_applied: f32,
}

/// Tracks base and applied volume per stream.
#[derive(Debug, Default)]
pub struct VolumeTracker {
    streams: HashMap<StreamId, Tracked>,
    apps: HashMap<String, AppMemory>,
}

impl VolumeTracker {
    /// An empty tracker.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn remember(&mut self, stream: StreamId) {
        if let Some(t) = self.streams.get(&stream) {
            self.apps.insert(
                t.app.clone(),
                AppMemory {
                    base: t.base,
                    last_applied: t.applied,
                },
            );
        }
    }

    /// A stream of `app` appeared with `observed` volume while the app's gain is `gain`.
    ///
    /// Decides the base. If the volume equals what the engine last applied to this app, it is
    /// `WirePlumber` restoring a ducked value, so the remembered base is used. Any other volume is
    /// the app's own and becomes the base.
    pub fn add_stream(
        &mut self,
        stream: StreamId,
        app: &str,
        observed: f32,
        gain: f32,
    ) -> Option<SetVolume> {
        let observed = observed.clamp(0.0, 1.0);
        let base = match self.apps.get(app) {
            Some(m) if !close(m.base, m.last_applied) && close(observed, m.last_applied) => m.base,
            _ => observed,
        };
        self.streams.insert(
            stream,
            Tracked {
                app: app.to_owned(),
                base,
                applied: observed,
                pending: Vec::new(),
            },
        );
        self.apply(stream, gain)
    }

    /// The stream is gone. Nothing to restore, and no write to a dead node (A5).
    pub fn remove_stream(&mut self, stream: StreamId) {
        self.remember(stream);
        self.streams.remove(&stream);
    }

    /// The graph reported a volume for `stream`. Our own writes echo back and are ignored. Any
    /// other value is the user's or the app's, and becomes the base (E3, A8). The caller follows
    /// with [`VolumeTracker::apply_gain`] so the applied volume becomes `base * gain`.
    pub fn observed(&mut self, stream: StreamId, observed: f32) {
        let observed = observed.clamp(0.0, 1.0);
        let Some(t) = self.streams.get_mut(&stream) else {
            return;
        };
        if close(observed, t.applied) {
            t.pending.clear();
            return;
        }
        // An echo of one of our earlier writes. Echoes arrive in order, so everything up to it
        // is answered.
        if let Some(i) = t.pending.iter().position(|p| close(*p, observed)) {
            t.pending.drain(..=i);
            return;
        }
        t.pending.clear();
        t.base = observed;
        t.applied = observed;
        self.remember(stream);
    }

    /// The user chose the stream's own volume. It becomes the base, and the stream is written at
    /// `base * gain`.
    pub fn set_base(&mut self, stream: StreamId, base: f32, gain: f32) -> Option<SetVolume> {
        self.streams.get_mut(&stream)?.base = base.clamp(0.0, 1.0);
        self.apply(stream, gain)
    }

    fn apply(&mut self, stream: StreamId, gain: f32) -> Option<SetVolume> {
        let t = self.streams.get_mut(&stream)?;
        let target = (t.base * gain).clamp(0.0, 1.0);
        let write = (!close(target, t.applied)).then_some(SetVolume {
            stream,
            volume: target,
        });
        if write.is_some() {
            if t.pending.len() == PENDING_MAX {
                t.pending.remove(0);
            }
            t.pending.push(target);
        }
        t.applied = target;
        self.remember(stream);
        write
    }

    /// Set the gain of every stream of `app`. Returns the writes needed (A3: all streams of an
    /// app move together).
    pub fn apply_gain(&mut self, app: &str, gain: f32) -> Vec<SetVolume> {
        let mut ids: Vec<StreamId> = self
            .streams
            .iter()
            .filter(|(_, t)| t.app == app)
            .map(|(id, _)| *id)
            .collect();
        ids.sort();
        ids.into_iter()
            .filter_map(|id| self.apply(id, gain))
            .collect()
    }

    /// Restore every stream to its base volume (C3, E7).
    pub fn restore_all(&mut self) -> Vec<SetVolume> {
        let mut ids: Vec<StreamId> = self.streams.keys().copied().collect();
        ids.sort();
        ids.into_iter()
            .filter_map(|id| self.apply(id, 1.0))
            .collect()
    }

    /// Apps that are lowered right now, for the state file (C4). Apps at their base are left
    /// out: there is nothing to recover.
    #[must_use]
    pub fn lowered_apps(&self) -> Vec<AppVolume> {
        let mut v: Vec<AppVolume> = self
            .apps
            .iter()
            .filter(|(_, m)| !close(m.base, m.last_applied))
            .map(|(app, m)| AppVolume {
                app: app.clone(),
                base: m.base,
                last_applied: m.last_applied,
            })
            .collect();
        v.sort_by(|a, b| a.app.cmp(&b.app));
        v
    }

    /// Load what a crashed run recorded. A stream of that app that appears at `last_applied`
    /// gets `base` back, through the same path as a restart (A1, A7).
    pub fn seed(&mut self, saved: &AppVolume) {
        self.apps.insert(
            saved.app.clone(),
            AppMemory {
                base: saved.base.clamp(0.0, 1.0),
                last_applied: saved.last_applied.clamp(0.0, 1.0),
            },
        );
    }

    /// Base volume of a stream, if it is tracked.
    #[must_use]
    pub fn base(&self, stream: StreamId) -> Option<f32> {
        self.streams.get(&stream).map(|t| t.base)
    }

    /// Volume the stream is believed to have right now.
    #[must_use]
    pub fn applied(&self, stream: StreamId) -> Option<f32> {
        self.streams.get(&stream).map(|t| t.applied)
    }
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)] // `is_empty()` reads better than comparing to an empty array
mod tests {
    use super::*;

    const S1: StreamId = StreamId(1);
    const S2: StreamId = StreamId(2);

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn a2_new_stream_is_ducked_at_once_when_a_trigger_is_active() {
        let mut t = VolumeTracker::new();
        let w = t.add_stream(S1, "discord", 1.0, 0.35).unwrap();
        assert!(approx(w.volume, 0.35));
        assert!(approx(t.base(S1).unwrap(), 1.0));
    }

    #[test]
    fn a3_all_streams_of_an_app_move_together_and_one_can_leave() {
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "firefox", 1.0, 1.0);
        t.add_stream(S2, "firefox", 0.8, 1.0);
        let writes = t.apply_gain("firefox", 0.5);
        assert_eq!(writes.len(), 2);
        assert!(approx(t.applied(S1).unwrap(), 0.5) && approx(t.applied(S2).unwrap(), 0.4));
        t.remove_stream(S1);
        let back = t.restore_all();
        assert_eq!(
            back,
            vec![SetVolume {
                stream: S2,
                volume: 0.8
            }]
        );
    }

    #[test]
    fn a5_removed_stream_is_dropped_without_writes() {
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "game", 1.0, 0.3);
        t.remove_stream(S1);
        assert!(t.apply_gain("game", 1.0).is_empty());
        assert!(t.restore_all().is_empty());
    }

    #[test]
    fn a7_restart_after_ducking_does_not_adopt_the_ducked_value() {
        // The `WirePlumber` restart trap: the new stream comes back at the ducked 0.35.
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "discord", 1.0, 1.0);
        t.apply_gain("discord", 0.35);
        t.remove_stream(S1);
        let w = t.add_stream(S2, "discord", 0.35, 1.0).unwrap();
        assert!(
            approx(t.base(S2).unwrap(), 1.0),
            "base must be the remembered 1.0"
        );
        assert!(approx(w.volume, 1.0), "and with no trigger it is restored");
    }

    #[test]
    fn a7_restart_while_still_ducked_keeps_the_duck() {
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "discord", 1.0, 1.0);
        t.apply_gain("discord", 0.35);
        t.remove_stream(S1);
        let w = t.add_stream(S2, "discord", 0.35, 0.35);
        assert!(w.is_none(), "already at base * gain");
        assert!(approx(t.base(S2).unwrap(), 1.0));
    }

    #[test]
    fn a8_app_that_remembers_its_own_volume_has_it_adopted() {
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "discord", 1.0, 1.0);
        t.apply_gain("discord", 0.35);
        t.remove_stream(S1);
        t.add_stream(S2, "discord", 0.6, 1.0);
        assert!(approx(t.base(S2).unwrap(), 0.6));
        let ducked = t.apply_gain("discord", 0.35);
        assert!(approx(ducked[0].volume, 0.21));
        let released = t.apply_gain("discord", 1.0);
        assert!(
            approx(released[0].volume, 0.6),
            "release returns to 0.6, not 1.0"
        );
    }

    #[test]
    fn e3_external_change_while_ducked_becomes_the_base() {
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "game", 1.0, 1.0);
        t.apply_gain("game", 0.3);
        t.observed(S1, 0.5);
        assert!(approx(t.base(S1).unwrap(), 0.5));
        let w = t.apply_gain("game", 0.3);
        assert!(approx(w[0].volume, 0.15), "applied is base * gain");
    }

    #[test]
    fn echo_of_our_own_write_is_not_adopted() {
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "game", 1.0, 1.0);
        t.apply_gain("game", 0.3);
        t.observed(S1, 0.3);
        assert!(approx(t.base(S1).unwrap(), 1.0));
    }

    #[test]
    fn restore_all_returns_every_stream_to_base() {
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "game", 0.9, 1.0);
        t.add_stream(S2, "music", 0.7, 1.0);
        t.apply_gain("game", 0.3);
        t.apply_gain("music", 0.2);
        let mut w = t.restore_all();
        w.sort_by_key(|w| w.stream);
        assert!(approx(w[0].volume, 0.9) && approx(w[1].volume, 0.7));
        assert!(t.restore_all().is_empty(), "idempotent");
    }
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)] // `is_empty()` reads better than comparing to an empty list
mod state_tests {
    use super::*;

    const S1: StreamId = StreamId(1);

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn a1_crash_recovery_restores_the_recorded_base() {
        // Run one: Discord is ducked to 0.35, then the daemon dies.
        let mut before = VolumeTracker::new();
        before.add_stream(StreamId(1), "discord", 1.0, 1.0);
        before.apply_gain("discord", 0.35);
        let saved = before.lowered_apps();
        assert_eq!(saved.len(), 1);
        // Run two: Discord is still at 0.35 when the new daemon starts.
        let mut after = VolumeTracker::new();
        after.seed(&saved[0]);
        let w = after.add_stream(StreamId(1), "discord", 0.35, 1.0).unwrap();
        assert!((w.volume - 1.0).abs() < 1e-6);
        assert!(after.lowered_apps().is_empty(), "nothing left to recover");
    }

    #[test]
    fn late_echoes_of_a_fade_are_not_taken_for_the_user_moving_the_slider() {
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "music", 1.0, 1.0);
        // A fade writes every tick: 0.8, 0.6, 0.4. The server reports them afterwards.
        for g in [0.8, 0.6, 0.4] {
            assert!(!t.apply_gain("music", g).is_empty());
        }
        for echoed in [0.8, 0.6, 0.4] {
            t.observed(S1, echoed);
        }
        assert!(
            approx(t.base(S1).unwrap(), 1.0),
            "base must stay 1.0, not shrink to an old fade step"
        );
        assert!(approx(t.applied(S1).unwrap(), 0.4));
    }

    #[test]
    fn a_real_outside_change_is_still_adopted_among_pending_echoes() {
        let mut t = VolumeTracker::new();
        t.add_stream(S1, "music", 1.0, 1.0);
        t.apply_gain("music", 0.6);
        t.observed(S1, 0.9); // not one of ours
        assert!(approx(t.base(S1).unwrap(), 0.9));
    }

    #[test]
    fn apps_at_base_are_not_recorded() {
        let mut t = VolumeTracker::new();
        t.add_stream(StreamId(1), "game", 0.8, 1.0);
        assert!(t.lowered_apps().is_empty());
    }
}
