//! A `KRunner` plugin: type "pause", "resume" or a profile's name into Plasma's search (Alt+Space)
//! and the mixer answers.
//!
//! `KRunner` talks to D-Bus runners over `org.kde.krunner1`. The daemon already owns a bus name, so
//! it serves that interface on a second object and `packaging/desktop/` installs the one small
//! file that tells `KRunner` where to find it. What matches is decided by [`fn@matches`], which knows
//! nothing about D-Bus.

use std::collections::HashMap;

use pam_runtime::{ProfileInfo, Status};
use tokio::sync::{mpsc::UnboundedSender, oneshot};
use zbus::{Variant, fdo, interface};

use crate::dbus::Request;

/// Where `KRunner` finds this object. The runner file in `packaging/desktop/` names the same path.
pub const PATH: &str = "/runner";

/// The shortest search worth answering, so typing "p" does not fill `KRunner` with our entries.
const MIN_QUERY: usize = 3;

/// `KRunner`'s match types (`QueryMatch::Type`).
const EXACT: i32 = 100;
const POSSIBLE: i32 = 30;

/// One thing the user can do from `KRunner`.
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    /// What `run` is given back: `pause`, `resume` or `profile:<id>`.
    pub id: String,
    /// The line `KRunner` shows.
    pub text: String,
    pub icon: &'static str,
    /// `KRunner`'s match type: [`EXACT`] when the search is the start of a word of the line.
    pub kind: i32,
    pub relevance: f64,
}

/// The search words for a line: the text itself plus a few ways people say it.
fn words(text: &str, aliases: &[&str]) -> Vec<String> {
    text.split_whitespace()
        .chain(aliases.iter().copied())
        .map(str::to_lowercase)
        .collect()
}

/// How well `query` fits: starting a word is a good match, appearing inside one a weak one.
fn fit(query: &str, words: &[String]) -> Option<(i32, f64)> {
    if words.iter().any(|w| w.starts_with(query)) {
        Some((EXACT, 1.0))
    } else if words.iter().any(|w| w.contains(query)) {
        Some((POSSIBLE, 0.5))
    } else {
        None
    }
}

/// What the mixer offers for this search, given how it is now.
#[must_use]
pub fn matches(query: &str, paused: bool, active: &str, profiles: &[ProfileInfo]) -> Vec<Match> {
    let query = query.trim().to_lowercase();
    // "profile casual" and "casual" mean the same.
    let query = query.strip_prefix("profile ").unwrap_or(&query).trim();
    if query.chars().count() < MIN_QUERY {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut offer = |id: String, text: String, icon: &'static str, aliases: &[&str]| {
        if let Some((kind, relevance)) = fit(query, &words(&text, aliases)) {
            out.push(Match {
                id,
                text,
                icon,
                kind,
                relevance,
            });
        }
    };
    if paused {
        offer(
            "resume".into(),
            "Resume the mixer".into(),
            "media-playback-start",
            &["unpause", "ducking", "audio", "priority"],
        );
    } else {
        offer(
            "pause".into(),
            "Pause the mixer".into(),
            "media-playback-pause",
            &["ducking", "audio", "priority"],
        );
    }
    for profile in profiles.iter().filter(|p| p.id != active) {
        offer(
            format!("profile:{}", profile.id),
            format!("Switch to {}", profile.label),
            "preferences-system-sound",
            &["profile", &profile.id],
        );
    }
    out
}

/// What a chosen match asks the daemon to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    Pause(bool),
    Profile(String),
}

/// Read back a match id from [`fn@matches`].
#[must_use]
pub fn choice(id: &str) -> Option<Choice> {
    match id {
        "pause" => Some(Choice::Pause(true)),
        "resume" => Some(Choice::Pause(false)),
        _ => id
            .strip_prefix("profile:")
            .map(|p| Choice::Profile(p.to_owned())),
    }
}

/// The reply of `Match`: id, text, icon, type, relevance, properties.
type Reply<'a> = (
    String,
    String,
    String,
    i32,
    f64,
    HashMap<String, Variant<'a>>,
);

/// The `org.kde.krunner1` object.
pub struct Runner {
    pub tx: UnboundedSender<Request>,
}

impl Runner {
    async fn status(&self) -> fdo::Result<Status> {
        let (reply, answer) = oneshot::channel();
        let gone = || fdo::Error::Failed("the daemon is shutting down".into());
        self.tx.send(Request::GetState(reply)).map_err(|_| gone())?;
        let json = answer.await.map_err(|_| gone())?;
        serde_json::from_str(&json).map_err(|e| fdo::Error::Failed(e.to_string()))
    }
}

#[interface(name = "org.kde.krunner1")]
impl Runner {
    async fn r#match(&self, query: String) -> fdo::Result<Vec<Reply<'static>>> {
        let status = self.status().await?;
        Ok(
            matches(&query, status.paused, &status.profile, &status.profiles)
                .into_iter()
                .map(|m| {
                    (
                        m.id,
                        m.text,
                        m.icon.to_owned(),
                        m.kind,
                        m.relevance,
                        HashMap::new(),
                    )
                })
                .collect(),
        )
    }

    /// No extra buttons on a match.
    #[allow(clippy::unused_self)] // the interface macro needs a method
    const fn actions(&self) -> Vec<(String, String, String)> {
        Vec::new()
    }

    async fn run(&self, match_id: String, action_id: String) -> fdo::Result<()> {
        drop(action_id); // matches have no extra buttons
        match choice(&match_id) {
            Some(Choice::Pause(paused)) => {
                let (reply, answer) = oneshot::channel();
                self.tx
                    .send(Request::SetPaused(paused, reply))
                    .map_err(|_| fdo::Error::Failed("the daemon is shutting down".into()))?;
                let _ = answer.await;
                Ok(())
            }
            Some(Choice::Profile(id)) => {
                let (reply, answer) = oneshot::channel();
                self.tx
                    .send(Request::SetProfile(id.clone(), reply))
                    .map_err(|_| fdo::Error::Failed("the daemon is shutting down".into()))?;
                match answer.await {
                    Ok(true) => Ok(()),
                    _ => Err(fdo::Error::Failed(format!("no profile `{id}`"))),
                }
            }
            None => Err(fdo::Error::InvalidArgs(format!(
                "unknown match `{match_id}`"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use pam_runtime::ProfileInfo;

    use super::*;

    fn profiles() -> Vec<ProfileInfo> {
        vec![
            ProfileInfo {
                id: "ops".into(),
                label: "Command and control".into(),
            },
            ProfileInfo {
                id: "casual".into(),
                label: "Casual".into(),
            },
        ]
    }

    fn ids(query: &str, paused: bool) -> Vec<String> {
        matches(query, paused, "ops", &profiles())
            .into_iter()
            .map(|m| m.id)
            .collect()
    }

    #[test]
    fn pause_is_offered_while_running_and_resume_while_paused() {
        assert_eq!(ids("pause", false), ["pause"]);
        assert_eq!(ids("resume", true), ["resume"]);
        assert_eq!(
            ids("pause", true),
            ["resume"],
            "already paused: the way back, not a second pause"
        );
        assert_eq!(
            ids("resume", false),
            Vec::<String>::new(),
            "nothing to resume"
        );
        assert_eq!(ids("unpause", true), ["resume"]);
    }

    #[test]
    fn other_profiles_are_offered_by_name_or_id_and_the_current_one_is_not() {
        assert_eq!(ids("casual", false), ["profile:casual"]);
        assert_eq!(ids("profile casual", false), ["profile:casual"]);
        assert_eq!(
            ids("command", false),
            Vec::<String>::new(),
            "that one is in use"
        );
        assert!(ids("profile", false).contains(&"profile:casual".to_owned()));
    }

    #[test]
    fn a_short_or_unrelated_search_matches_nothing() {
        assert_eq!(ids("pa", false), Vec::<String>::new());
        assert_eq!(ids("", false), Vec::<String>::new());
        assert_eq!(ids("firefox", false), Vec::<String>::new());
    }

    #[test]
    fn the_start_of_a_word_ranks_above_the_middle_of_one() {
        let start = &matches("pause", false, "ops", &profiles())[0];
        assert_eq!((start.kind, start.relevance), (EXACT, 1.0));
        let inside = &matches("ixer", false, "ops", &profiles())[0];
        assert_eq!((inside.kind, inside.relevance), (POSSIBLE, 0.5));
    }

    #[test]
    fn a_match_id_reads_back_as_what_to_do() {
        assert_eq!(choice("pause"), Some(Choice::Pause(true)));
        assert_eq!(choice("resume"), Some(Choice::Pause(false)));
        assert_eq!(
            choice("profile:casual"),
            Some(Choice::Profile("casual".into()))
        );
        assert_eq!(choice("rm -rf"), None);
    }
}
