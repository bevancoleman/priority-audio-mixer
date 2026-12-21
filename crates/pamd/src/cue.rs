//! The short beep that says where the microphone just went.
//!
//! Its pitch is the chat's place in the priority list: highest for the first chat, a little lower
//! for the second, lower again for the rest. Listening for it tells you which chat has you
//! without looking at the window, in the middle of a game.
//!
//! The sound is made here and handed to `paplay` (part of libpulse, which this app needs anyway)
//! on a throwaway thread, so a slow or missing player can never hold up ducking.

use std::io::Write;
use std::process::{Command, Stdio};

use pam_runtime::OWN_STREAM_NAME as STREAM_NAME;

const RATE: u32 = 48_000;
const LENGTH_MS: u32 = 110;
const FADE_MS: u32 = 12;

/// The pitch, in hertz, for the chat at this place in the priority list (0 is the first).
#[must_use]
pub const fn pitch(rank: usize) -> f32 {
    match rank {
        0 => 880.0,
        1 => 659.25,
        _ => 523.25,
    }
}

/// Mono signed 16-bit little-endian samples of a sine at `hz`, faded in and out so it does not
/// click.
#[must_use]
pub fn tone(hz: f32) -> Vec<u8> {
    let total = RATE * LENGTH_MS / 1000;
    let fade = RATE * FADE_MS / 1000;
    let mut out = Vec::with_capacity(total as usize * 2);
    for i in 0..total {
        let t = f64::from(i) / f64::from(RATE);
        let edge = i.min(total - 1 - i);
        let gain = if edge < fade {
            f64::from(edge) / f64::from(fade)
        } else {
            1.0
        };
        let sample = (t * f64::from(hz) * std::f64::consts::TAU).sin() * gain * 0.6;
        // Inside -0.6..0.6 of full scale, so this cannot overflow.
        #[allow(clippy::cast_possible_truncation)]
        let value = (sample * f64::from(i16::MAX)) as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

/// Play the cue for the chat at `rank`, at `volume` (0 to 1). Returns at once.
pub fn play(rank: usize, volume: f32) {
    let samples = tone(pitch(rank));
    let level = (volume.clamp(0.0, 1.0) * 65_536.0).round();
    std::thread::spawn(move || {
        let child = Command::new("paplay")
            .args([
                "--raw",
                "--format=s16le",
                &format!("--rate={RATE}"),
                "--channels=1",
                &format!("--volume={level:.0}"),
                &format!("--client-name={STREAM_NAME}"),
                "--stream-name=microphone cue",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(mut child) => {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(&samples);
                }
                let _ = child.wait();
            }
            Err(e) => {
                tracing::warn!("cannot play the microphone cue (is `paplay` installed?): {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(bytes: &[u8]) -> Vec<i16> {
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| i16::from_le_bytes(*c))
            .collect()
    }

    #[test]
    fn the_first_chat_is_higher_than_the_second_and_the_second_than_the_rest() {
        assert!(pitch(0) > pitch(1));
        assert!(pitch(1) > pitch(2));
        assert!(
            (pitch(2) - pitch(7)).abs() < f32::EPSILON,
            "every later chat shares one pitch"
        );
    }

    #[test]
    fn the_tone_is_a_tenth_of_a_second_and_fades_at_both_ends() {
        let samples = decode(&tone(880.0));
        assert_eq!(samples.len(), (RATE * LENGTH_MS / 1000) as usize);
        assert!(samples[0].abs() < 200, "starts near silence");
        assert!(
            samples[samples.len() - 1].abs() < 2_000,
            "ends near silence"
        );
        let loudest = samples.iter().map(|s| s.abs()).max().unwrap_or(0);
        assert!(
            loudest > 15_000 && loudest < 25_000,
            "loud enough, with headroom: {loudest}"
        );
    }

    #[test]
    fn the_tone_has_the_pitch_asked_for() {
        let samples = decode(&tone(880.0));
        let crossings = samples.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        // 880 Hz for 0.11 s is about 97 rising crossings.
        assert!((93..=100).contains(&crossings), "{crossings}");
    }
}
