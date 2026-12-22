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

/// A low two-note buzz that falls ("bluut, buuur"): the sound that says you are speaking and
/// nobody can hear you. It is a rough, low sawtooth, so it cannot be mistaken for the clean
/// beep that names a chat.
#[must_use]
pub fn warning() -> Vec<u8> {
    // (hertz, milliseconds): a short higher note, then a longer, lower one.
    const NOTES: [(f32, u32); 2] = [(196.0, 170), (146.83, 330)];
    let fade = RATE * FADE_MS / 1000;
    let mut out = Vec::new();
    for (hz, ms) in NOTES {
        let total = RATE * ms / 1000;
        for i in 0..total {
            let t = f64::from(i) / f64::from(RATE);
            let edge = i.min(total - 1 - i);
            let gain = if edge < fade {
                f64::from(edge) / f64::from(fade)
            } else {
                1.0
            };
            // A sawtooth from -1 to 1, softened a little by a sine so it buzzes without rasping.
            let phase = (t * f64::from(hz)).fract();
            let saw = phase.mul_add(2.0, -1.0);
            let sine = (phase * std::f64::consts::TAU).sin();
            let sample = (saw * 0.7 + sine * 0.3) * gain * 0.5;
            // Inside -0.5..0.5 of full scale, so this cannot overflow.
            #[allow(clippy::cast_possible_truncation)]
            let value = (sample * f64::from(i16::MAX)) as i16;
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
    out
}

/// Play the warning tone at `volume` (0 to 1). Returns at once.
pub fn warn(volume: f32) {
    spawn_player(warning(), volume, "microphone warning");
}

/// Play the cue for the chat at `rank`, at `volume` (0 to 1). Returns at once.
pub fn play(rank: usize, volume: f32) {
    spawn_player(tone(pitch(rank)), volume, "microphone cue");
}

fn spawn_player(samples: Vec<u8>, volume: f32, name: &'static str) {
    std::thread::spawn(move || run_player("paplay", &samples, volume, name));
}

/// Hand `samples` to `program` (`paplay`) and wait for it. A missing player is only a warning.
fn run_player(program: &str, samples: &[u8], volume: f32, name: &str) {
    let level = (volume.clamp(0.0, 1.0) * 65_536.0).round();
    let child = Command::new(program)
        .args([
            "--raw",
            "--format=s16le",
            &format!("--rate={RATE}"),
            "--channels=1",
            &format!("--volume={level:.0}"),
            &format!("--client-name={STREAM_NAME}"),
            &format!("--stream-name={name}"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match child {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(samples);
            }
            let _ = child.wait();
        }
        Err(e) => {
            tracing::warn!("cannot play the {name} (is `{program}` installed?): {e}");
        }
    }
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

    /// A stand-in for `paplay` that keeps what it was given, in a directory of its own.
    fn fake_player(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("pamd-cue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("paplay");
        std::fs::write(
            &script,
            "#!/bin/sh\nd=$(dirname \"$0\")\necho \"$@\" > \"$d/args\"\ncat > \"$d/bytes\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        (script, dir)
    }

    /// Run the stand-in player until it has visibly run. Another test forking while the script
    /// was still open for writing hands the child that open file, and starting the script then
    /// fails with "Text file busy". `run_player` only logs that, so try again.
    fn play(script: &std::path::Path, samples: &[u8], volume: f32, name: &str) {
        let args = script.with_file_name("args");
        let _ = std::fs::remove_file(&args);
        for _ in 0..40 {
            run_player(script.to_str().unwrap(), samples, volume, name);
            if args.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("the stand-in player never ran");
    }

    #[test]
    fn the_player_gets_the_samples_on_stdin_and_the_volume_and_names_on_its_command_line() {
        let (script, dir) = fake_player("run");
        let samples = tone(880.0);
        play(&script, &samples, 0.5, "microphone cue");
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        for want in [
            "--raw",
            "--format=s16le",
            "--rate=48000",
            "--channels=1",
            "--volume=32768",
            "--stream-name=microphone cue",
        ] {
            assert!(args.contains(want), "{want} missing from {args}");
        }
        assert!(args.contains("--client-name="), "{args}");
        assert_eq!(std::fs::read(dir.join("bytes")).unwrap(), samples);
    }

    #[test]
    fn the_volume_is_kept_between_silence_and_full() {
        let (script, dir) = fake_player("volume");
        play(&script, &[0, 0], 7.0, "x");
        assert!(
            std::fs::read_to_string(dir.join("args"))
                .unwrap()
                .contains("--volume=65536")
        );
        play(&script, &[0, 0], -1.0, "x");
        assert!(
            std::fs::read_to_string(dir.join("args"))
                .unwrap()
                .contains("--volume=0")
        );
    }

    #[test]
    fn a_missing_player_is_a_warning_and_nothing_worse() {
        run_player("/nonexistent/paplay", &tone(880.0), 0.3, "microphone cue");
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
    fn the_warning_is_two_low_notes_the_second_lower_and_longer_and_it_fades_at_both_ends() {
        let samples = decode(&warning());
        // 170 ms then 330 ms.
        assert_eq!(samples.len(), (RATE * 500 / 1000) as usize);
        let first_end = (RATE * 170 / 1000) as usize;
        let crossings = |s: &[i16]| {
            let n = s.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
            f32::from(u16::try_from(n).unwrap_or(u16::MAX))
        };
        let high = crossings(&samples[..first_end]) / 0.170;
        let low = crossings(&samples[first_end..]) / 0.330;
        // 196 Hz then 146.83 Hz: a fall of about a third. Zero crossings only follow the pitch
        // loosely for a buzzy wave, so the ratio is what is checked.
        let ratio = high / low;
        assert!((1.2..1.5).contains(&ratio), "it falls: {high} then {low}");
        assert!(high < 600.0, "and stays low: {high}");
        assert!(samples[0].abs() < 200 && samples[samples.len() - 1].abs() < 2_000);
        let loudest = samples.iter().map(|s| s.abs()).max().unwrap_or(0);
        assert!(loudest > 10_000 && loudest < 25_000, "{loudest}");
    }

    #[test]
    fn the_tone_has_the_pitch_asked_for() {
        let samples = decode(&tone(880.0));
        let crossings = samples.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        // 880 Hz for 0.11 s is about 97 rising crossings.
        assert!((93..=100).contains(&crossings), "{crossings}");
    }
}
