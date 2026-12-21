//! Picks speech thresholds from two short recordings of a chat's level: one of everything that
//! should be ignored (typing, a chair, room noise) and one of the user talking. Found while
//! testing: keystrokes on a desk microphone reached 0.09 and held speech open at the default
//! 0.05, while the same voice read 0.19.
//!
//! Pure: samples in, numbers out. `pamctl tune` and the GUI both call it.

/// Never choose a start level below this: it is within the noise of an idle microphone.
const MIN_START: f32 = 0.03;
/// The voice must reach at least this, or there is too little signal to separate from noise.
const MIN_VOICE: f32 = 0.05;
/// Start at least this much above the loudest ignorable sound.
const NOISE_MARGIN: f32 = 1.3;
/// And at most this share of the voice level.
const VOICE_SHARE: f32 = 0.7;
/// The hold level, as a share of the start level.
const KEEP_SHARE: f32 = 0.5;
/// How long a sound must last to count, in milliseconds: long enough to skip keystrokes.
const MIN_MS: u32 = 250;

/// What to set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Suggestion {
    /// Level that starts speech.
    pub start: f32,
    /// Level that keeps speech going.
    pub keep: f32,
    /// How long the level must hold.
    pub min_ms: u32,
    /// The loudest ignorable sound that was heard (99th percentile).
    pub noise: f32,
    /// How loud the voice typically was (75th percentile).
    pub voice: f32,
    /// The voice is only a little louder than the noise, so mistakes are likely.
    pub tight: bool,
}

/// Why no thresholds can be suggested.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum Problem {
    /// A recording had no samples.
    #[error("nothing was recorded")]
    NoSamples,
    /// The voice barely registered.
    #[error(
        "the voice was too quiet to measure (reached {voice:.3}): speak up or turn the microphone up"
    )]
    TooQuiet {
        /// What was measured.
        voice: f32,
    },
    /// Typing is as loud as speech, so no level separates them.
    #[error(
        "the noise ({noise:.3}) is nearly as loud as the voice ({voice:.3}): no level separates them. Move the microphone away from the keyboard, or turn its gain down"
    )]
    Overlap {
        /// The loudest ignorable sound.
        noise: f32,
        /// The voice.
        voice: f32,
    },
}

/// The value below which `p` (0 to 1) of `samples` fall.
fn percentile(samples: &[f32], p: f32) -> f32 {
    let mut sorted: Vec<f32> = samples.iter().copied().filter(|x| x.is_finite()).collect();
    sorted.sort_by(f32::total_cmp);
    if sorted.is_empty() {
        return 0.0;
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let at = ((sorted.len() - 1) as f32 * p).round() as usize;
    sorted[at.min(sorted.len() - 1)]
}

/// Thresholds that ignore `noise` and catch `voice`, both peak levels sampled over time.
///
/// # Errors
/// [`Problem`] when the recordings cannot be separated.
pub fn suggest(noise: &[f32], voice: &[f32]) -> Result<Suggestion, Problem> {
    if noise.is_empty() || voice.is_empty() {
        return Err(Problem::NoSamples);
    }
    let noise_level = percentile(noise, 0.99);
    // Speech has pauses, so the typical loud part is judged, not the median.
    let voice_level = percentile(voice, 0.75);
    if voice_level < MIN_VOICE {
        return Err(Problem::TooQuiet { voice: voice_level });
    }
    if voice_level < noise_level * NOISE_MARGIN {
        return Err(Problem::Overlap {
            noise: noise_level,
            voice: voice_level,
        });
    }
    let wanted = noise_level * NOISE_MARGIN;
    let ceiling = voice_level * VOICE_SHARE;
    let (start, tight) = if wanted <= ceiling {
        (wanted, false)
    } else {
        // Not enough room for both margins: split the gap.
        ((noise_level * voice_level).sqrt(), true)
    };
    let start = start.max(MIN_START);
    Ok(Suggestion {
        start,
        keep: start * KEEP_SHARE,
        min_ms: MIN_MS,
        noise: noise_level,
        voice: voice_level,
        tight,
    })
}

/// Thresholds for the chat that heard the voice loudest, from two recordings of every chat's
/// level (by chat id). Returns that chat's id and the suggestion. On a tie the first id in
/// alphabetical order wins, so the answer does not depend on map order.
///
/// # Errors
/// Text for the user: nothing was heard, or [`Problem`] says why no level separates the two.
pub fn suggest_for_loudest<S: std::hash::BuildHasher>(
    noise: &std::collections::HashMap<String, Vec<f32>, S>,
    voice: &std::collections::HashMap<String, Vec<f32>, S>,
) -> Result<(String, Suggestion), String> {
    let loudest = |samples: &Vec<f32>| samples.iter().copied().fold(0.0, f32::max);
    let (chat, voice_samples) = voice
        .iter()
        .max_by(|a, b| {
            loudest(a.1)
                .total_cmp(&loudest(b.1))
                .then_with(|| b.0.cmp(a.0))
        })
        .ok_or("no levels arrived: is a chat playing (for Mumble, turn on local loopback)?")?;
    let no_samples = Vec::new();
    let noise_samples = noise.get(chat).unwrap_or(&no_samples);
    let suggestion = suggest(noise_samples, voice_samples).map_err(|e| e.to_string())?;
    Ok((chat.clone(), suggestion))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `n` samples spread evenly from `low` to `high`.
    fn spread(low: f32, high: f32, n: u16) -> Vec<f32> {
        (0..n)
            .map(|i| low + (high - low) * f32::from(i) / f32::from(n - 1))
            .collect()
    }

    #[test]
    fn it_reproduces_the_numbers_found_by_hand_on_a_desk_microphone() {
        // Typing: mostly small thumps up to 0.09. Voice: pauses, then 0.10 to 0.30.
        let mut typing = spread(0.0, 0.05, 90);
        typing.extend(spread(0.07, 0.09, 10));
        let mut speech = spread(0.0, 0.03, 30);
        speech.extend(spread(0.12, 0.30, 70));
        let s = suggest(&typing, &speech).unwrap();
        assert!((s.noise - 0.09).abs() < 0.005, "{s:?}");
        assert!(
            (s.start - 0.117).abs() < 0.01,
            "start {}: close to the hand-tuned 0.12",
            s.start
        );
        assert!((s.keep - s.start / 2.0).abs() < f32::EPSILON);
        assert_eq!(s.min_ms, 250);
        assert!(!s.tight);
        assert!(
            s.start > s.noise && s.start < s.voice,
            "between typing and voice"
        );
    }

    #[test]
    fn a_quiet_room_gets_the_floor_not_a_tiny_threshold() {
        let s = suggest(&[0.0, 0.001, 0.002], &spread(0.1, 0.3, 50)).unwrap();
        assert!((s.start - MIN_START).abs() < f32::EPSILON);
    }

    #[test]
    fn a_voice_only_a_little_louder_than_the_noise_is_flagged_tight_but_still_separated() {
        let s = suggest(&spread(0.0, 0.10, 100), &spread(0.14, 0.16, 100)).unwrap();
        assert!(s.tight, "{s:?}");
        assert!(s.start > s.noise && s.start < s.voice, "{s:?}");
    }

    #[test]
    fn typing_as_loud_as_speech_is_refused_with_advice() {
        let e = suggest(&spread(0.0, 0.2, 100), &spread(0.1, 0.2, 100)).unwrap_err();
        assert!(matches!(e, Problem::Overlap { .. }), "{e:?}");
        assert!(e.to_string().contains("Move the microphone"));
    }

    #[test]
    fn a_voice_that_barely_registers_is_refused() {
        let e = suggest(&[0.0, 0.01], &spread(0.0, 0.04, 20)).unwrap_err();
        assert!(matches!(e, Problem::TooQuiet { .. }), "{e:?}");
    }

    #[test]
    fn empty_or_garbage_recordings_are_refused_not_trusted() {
        assert_eq!(suggest(&[], &[0.3]), Err(Problem::NoSamples));
        assert_eq!(suggest(&[0.1], &[]), Err(Problem::NoSamples));
        assert!(matches!(
            suggest(&[f32::NAN], &[f32::NAN]),
            Err(Problem::TooQuiet { .. })
        ));
    }

    #[test]
    fn the_result_always_passes_config_validation_rules() {
        // keep <= start <= 1, both above zero: the rules `pam-config` enforces.
        for (noise, voice) in [(0.02, 0.3), (0.09, 0.19), (0.2, 0.9), (0.0, 0.06)] {
            let s = suggest(&[noise], &[voice]).unwrap();
            assert!(s.keep > 0.0 && s.keep <= s.start && s.start <= 1.0, "{s:?}");
        }
    }

    fn recording(entries: &[(&str, &[f32])]) -> std::collections::HashMap<String, Vec<f32>> {
        entries
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.to_vec()))
            .collect()
    }

    #[test]
    fn the_chat_that_heard_the_voice_loudest_is_tuned_and_ties_go_to_the_first_name() {
        let noise = recording(&[("a", &[0.01, 0.02]), ("b", &[0.01, 0.02])]);
        let voice = recording(&[("a", &[0.1, 0.11, 0.12]), ("b", &[0.3, 0.31, 0.29])]);
        assert_eq!(suggest_for_loudest(&noise, &voice).unwrap().0, "b");
        let same = recording(&[("z", &[0.3, 0.3, 0.3]), ("m", &[0.3, 0.3, 0.3])]);
        let quiet = recording(&[("z", &[0.01, 0.01]), ("m", &[0.01, 0.01])]);
        assert_eq!(suggest_for_loudest(&quiet, &same).unwrap().0, "m");
    }

    #[test]
    fn nothing_heard_is_an_error_to_show_the_user() {
        let none = recording(&[]);
        let err = suggest_for_loudest(&none, &none).unwrap_err();
        assert!(err.contains("no levels"), "{err}");
        // A chat that was heard but had no quiet recording cannot be separated from noise.
        let voice = recording(&[("m", &[0.3, 0.3])]);
        assert!(suggest_for_loudest(&none, &voice).is_err());
    }
}
