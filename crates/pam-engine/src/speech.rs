//! Speech detection (ducking rule 4, scenarios E2 and E6).
//!
//! Energy based, with hysteresis: the level needed to start speech is higher than the level needed
//! to keep it. A minimum duration keeps clicks and notification sounds from ducking, and a hold
//! time bridges short pauses. Time is passed in as milliseconds, so the detector never reads a
//! clock and tests run instantly.

/// Thresholds and timings for one chat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeechParams {
    /// Peak level needed to start speech.
    pub start: f32,
    /// Peak level needed to keep speech going. Lower than `start`.
    pub keep: f32,
    /// Loud for this long before it counts as speech (E6).
    pub min_ms: u32,
    /// Stay active this long after the level drops (E2). Comes from the profile.
    pub hold_ms: u32,
}

impl SpeechParams {
    /// Levels and timings from a profile.
    #[must_use]
    pub const fn new(start: f32, keep: f32, min_ms: u32, hold_ms: u32) -> Self {
        Self {
            start,
            keep,
            min_ms,
            hold_ms,
        }
    }

    /// Starting values, to be tuned against real Discord and Mumble streams (spike M0.7).
    #[must_use]
    pub const fn with_hold(hold_ms: u32) -> Self {
        Self {
            start: 0.05,
            keep: 0.02,
            min_ms: 150,
            hold_ms,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Idle,
    /// Loud since this time, not yet long enough.
    Rising(u64),
    /// Last time the level was at or above `keep`.
    Active(u64),
}

/// Detects speech on one chat from a stream of peak levels.
#[derive(Debug, Clone)]
pub struct SpeechDetector {
    params: SpeechParams,
    state: State,
}

impl SpeechDetector {
    /// A detector that starts silent.
    #[must_use]
    pub const fn new(params: SpeechParams) -> Self {
        Self {
            params,
            state: State::Idle,
        }
    }

    /// Change the parameters, for example when the profile changes. Keeps the current state.
    pub const fn set_params(&mut self, params: SpeechParams) {
        self.params = params;
    }

    /// Feed a level sample taken at `now_ms`. Returns whether speech is active. A chat with no
    /// stream feeds `0.0`, so its hold time still runs (A6).
    pub fn update(&mut self, now_ms: u64, level: f32) -> bool {
        let p = self.params;
        self.state = match self.state {
            State::Idle if level >= p.start => State::Rising(now_ms),
            State::Idle => State::Idle,
            State::Rising(_) if level < p.keep => State::Idle,
            State::Rising(since) if now_ms.saturating_sub(since) >= u64::from(p.min_ms) => {
                State::Active(now_ms)
            }
            State::Rising(since) => State::Rising(since),
            State::Active(_) if level >= p.keep => State::Active(now_ms),
            State::Active(last) if now_ms.saturating_sub(last) >= u64::from(p.hold_ms) => {
                State::Idle
            }
            State::Active(last) => State::Active(last),
        };
        self.is_active()
    }

    /// Whether speech is active now.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        matches!(self.state, State::Active(_))
    }

    /// Forget everything, for example after the audio server restarted (C1).
    pub const fn reset(&mut self) {
        self.state = State::Idle;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: u64 = 50; // 20 Hz sampling

    fn det() -> SpeechDetector {
        SpeechDetector::new(SpeechParams::with_hold(500))
    }

    /// Feed `level` for `ms`, starting at `*t`, and return the active flag at the end.
    fn feed(d: &mut SpeechDetector, t: &mut u64, level: f32, ms: u64) -> bool {
        let mut active = d.is_active();
        for _ in 0..ms / STEP {
            *t += STEP;
            active = d.update(*t, level);
        }
        active
    }

    #[test]
    fn e6_a_short_click_does_not_trigger() {
        let mut d = det();
        let mut t = 0;
        assert!(!feed(&mut d, &mut t, 0.9, STEP));
        assert!(!feed(&mut d, &mut t, 0.0, 1000));
    }

    #[test]
    fn sustained_speech_triggers_after_the_minimum_duration() {
        let mut d = det();
        let mut t = 0;
        assert!(!feed(&mut d, &mut t, 0.5, 100));
        assert!(feed(&mut d, &mut t, 0.5, 100));
    }

    #[test]
    fn e2_a_short_burst_holds_for_the_hold_time() {
        let mut d = det();
        let mut t = 0;
        feed(&mut d, &mut t, 0.5, 200); // 200 ms burst, active from 150 ms
        assert!(d.is_active());
        assert!(feed(&mut d, &mut t, 0.0, 400), "no release before 500 ms");
        assert!(!feed(&mut d, &mut t, 0.0, 150), "released after the hold");
    }

    #[test]
    fn hysteresis_keeps_speech_between_the_thresholds() {
        let mut d = det();
        let mut t = 0;
        feed(&mut d, &mut t, 0.5, 300);
        // 0.03 is below `start` (0.05) but above `keep` (0.02): stays active indefinitely.
        assert!(feed(&mut d, &mut t, 0.03, 5000));
        // And it could not have started at that level.
        let mut fresh = det();
        let mut t2 = 0;
        assert!(!feed(&mut fresh, &mut t2, 0.03, 1000));
    }

    #[test]
    fn a_gap_shorter_than_the_hold_bridges() {
        let mut d = det();
        let mut t = 0;
        feed(&mut d, &mut t, 0.5, 300);
        feed(&mut d, &mut t, 0.0, 300);
        assert!(feed(&mut d, &mut t, 0.5, 100));
        assert!(feed(&mut d, &mut t, 0.0, 400));
    }

    #[test]
    fn a6_a_vanished_stream_feeds_silence_and_releases_after_the_hold() {
        let mut d = det();
        let mut t = 0;
        feed(&mut d, &mut t, 0.5, 500);
        assert!(feed(&mut d, &mut t, 0.0, 400));
        assert!(!feed(&mut d, &mut t, 0.0, 100));
    }

    #[test]
    fn reset_clears_speech() {
        let mut d = det();
        let mut t = 0;
        feed(&mut d, &mut t, 0.5, 500);
        d.reset();
        assert!(!d.is_active());
    }
}
