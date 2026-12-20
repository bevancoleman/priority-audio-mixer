//! Gain fades (ducking rule 5). Gain moves along a smooth curve, fast going down (attack) and
//! slower coming back (release). Time is passed in, so tests need no clock.

/// Smoothstep: zero slope at both ends, so a fade starts and lands gently.
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// One gain that moves toward a target over time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fader {
    from: f32,
    to: f32,
    start_ms: u64,
    dur_ms: u64,
}

impl Fader {
    /// A fader resting at `gain`.
    #[must_use]
    pub const fn new(gain: f32) -> Self {
        Self {
            from: gain,
            to: gain,
            start_ms: 0,
            dur_ms: 0,
        }
    }

    /// The gain at `now_ms`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // fade times are far below f32's exact integer range
    pub fn value(&self, now_ms: u64) -> f32 {
        if self.dur_ms == 0 {
            return self.to;
        }
        let x = now_ms.saturating_sub(self.start_ms) as f32 / self.dur_ms as f32;
        self.from + (self.to - self.from) * smooth(x)
    }

    /// The gain the fader is heading for.
    #[must_use]
    pub const fn target(&self) -> f32 {
        self.to
    }

    /// Whether the fader has arrived at its target by `now_ms`.
    #[must_use]
    pub const fn settled(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.start_ms) >= self.dur_ms
    }

    /// Head for `target`. Going down takes `attack_ms`, going up takes `release_ms`. A change of
    /// target mid-fade starts from where the gain is now, so it never jumps. The same target again
    /// changes nothing.
    pub fn set_target(&mut self, now_ms: u64, target: f32, attack_ms: u32, release_ms: u32) {
        if (target - self.to).abs() <= f32::EPSILON {
            return;
        }
        let current = self.value(now_ms);
        self.from = current;
        self.to = target;
        self.start_ms = now_ms;
        self.dur_ms = u64::from(if target < current {
            attack_ms
        } else {
            release_ms
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn duck_takes_the_attack_time_and_lands_on_target() {
        let mut f = Fader::new(1.0);
        f.set_target(1000, 0.3, 80, 700);
        assert!(approx(f.value(1000), 1.0));
        assert!(f.value(1040) < 1.0 && f.value(1040) > 0.3);
        assert!(approx(f.value(1080), 0.3));
        assert!(f.settled(1080) && !f.settled(1079));
    }

    #[test]
    fn release_takes_the_release_time() {
        let mut f = Fader::new(0.3);
        f.set_target(0, 1.0, 80, 700);
        assert!(f.value(80) < 1.0, "not back at base after the attack time");
        assert!(approx(f.value(700), 1.0));
    }

    #[test]
    fn fade_is_monotone() {
        let mut f = Fader::new(1.0);
        f.set_target(0, 0.2, 500, 500);
        let mut prev = f32::MAX;
        for t in (0..=500).step_by(10) {
            let v = f.value(t);
            assert!(v <= prev + 1e-6);
            prev = v;
        }
    }

    #[test]
    fn retarget_mid_fade_starts_from_the_current_gain() {
        let mut f = Fader::new(1.0);
        f.set_target(0, 0.2, 100, 700);
        let mid = f.value(50);
        f.set_target(50, 1.0, 100, 700);
        assert!(approx(f.value(50), mid), "no jump");
        assert!(f.value(400) > mid);
    }

    #[test]
    fn same_target_again_does_not_restart_the_fade() {
        let mut f = Fader::new(1.0);
        f.set_target(0, 0.2, 100, 700);
        let v = f.value(60);
        f.set_target(60, 0.2, 100, 700);
        assert!(approx(f.value(60), v));
        assert!(approx(f.value(100), 0.2));
    }

    #[test]
    fn zero_duration_jumps() {
        let mut f = Fader::new(1.0);
        f.set_target(10, 0.5, 0, 0);
        assert!(approx(f.value(10), 0.5));
    }
}
