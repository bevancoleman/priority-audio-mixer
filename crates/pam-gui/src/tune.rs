//! "Tune it for me": turns the two recordings the Speech page makes into thresholds. The page
//! records in QML (it already receives every level); the maths is `pam-engine`'s, shared with
//! `pamctl tune`.

use std::collections::HashMap;

type Recording = HashMap<String, Vec<f32>>;

/// The suggestion for two recordings, as JSON text for QML: either
/// `{"ok":true,"chat":..,"start":..,"keep":..,"min_ms":..,"noise":..,"voice":..,"tight":..}`
/// or `{"ok":false,"error":"..."}`.
///
/// Each recording is `{"chat id": [level, ...]}`.
pub fn suggestion_json(noise: &str, voice: &str) -> String {
    let parse = |text: &str| serde_json::from_str::<Recording>(text).map_err(|e| e.to_string());
    let result = parse(noise).and_then(|noise| {
        let voice = parse(voice)?;
        pam_engine::calibrate::suggest_for_loudest(&noise, &voice)
    });
    let json = match result {
        Ok((chat, s)) => serde_json::json!({
            "ok": true,
            "chat": chat,
            "start": s.start,
            "keep": s.keep,
            "min_ms": s.min_ms,
            "noise": s.noise,
            "voice": s.voice,
            "tight": s.tight,
        }),
        Err(error) => serde_json::json!({ "ok": false, "error": error }),
    };
    json.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(text: &str) -> serde_json::Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn a_quiet_recording_and_a_clear_voice_give_thresholds_between_them() {
        let noise = r#"{"mumble": [0.01, 0.02, 0.08, 0.03, 0.02, 0.01]}"#;
        let voice = r#"{"mumble": [0.28, 0.30, 0.25, 0.31, 0.29, 0.27]}"#;
        let v = parsed(&suggestion_json(noise, voice));
        assert_eq!(v["ok"], true, "{v}");
        assert_eq!(v["chat"], "mumble");
        let (start, keep) = (v["start"].as_f64().unwrap(), v["keep"].as_f64().unwrap());
        assert!(
            start > 0.08 && start < 0.28,
            "between noise and voice: {start}"
        );
        assert!(keep < start && keep > 0.0);
        assert!(v["min_ms"].as_u64().unwrap() > 0);
    }

    #[test]
    fn the_chat_that_heard_the_voice_loudest_is_the_one_tuned() {
        let noise = r#"{"a": [0.01, 0.02], "b": [0.01, 0.02]}"#;
        let voice = r#"{"a": [0.10, 0.11, 0.12], "b": [0.30, 0.31, 0.29]}"#;
        assert_eq!(parsed(&suggestion_json(noise, voice))["chat"], "b");
    }

    #[test]
    fn nothing_heard_or_unreadable_input_is_an_error_to_show_not_a_crash() {
        let silent = suggestion_json("{}", "{}");
        let v = parsed(&silent);
        assert_eq!(v["ok"], false);
        assert!(v["error"].as_str().unwrap().contains("no levels"), "{v}");
        assert_eq!(parsed(&suggestion_json("not json", "{}"))["ok"], false);
        // Typing as loud as speech cannot be told apart from it.
        let same = r#"{"m": [0.2, 0.21, 0.2, 0.22]}"#;
        assert_eq!(parsed(&suggestion_json(same, same))["ok"], false);
    }
}
