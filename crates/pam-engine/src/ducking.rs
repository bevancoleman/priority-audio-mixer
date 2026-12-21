//! Ducking rules 1 to 3 of the design: ranking, triggers and target gain.

use std::{collections::HashSet, hash::BuildHasher};

use crate::Role;

/// An app as the engine sees it: a stable id and a role.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct App {
    /// Stable id from the config, for example `"discord"`.
    pub id: String,
    /// What the app is for.
    pub role: Role,
}

impl App {
    /// Build an app.
    #[must_use]
    pub fn new(id: &str, role: Role) -> Self {
        Self {
            id: id.to_owned(),
            role,
        }
    }
}

/// Gain applied to a source, as a fraction of its base volume, per source role.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DuckLevels {
    /// Level for chats that are outranked by an active trigger.
    pub chat: f32,
    /// Level for the game.
    pub game: f32,
    /// Level for background media.
    pub media: f32,
}

impl DuckLevels {
    const fn for_role(self, role: Role) -> f32 {
        match role {
            Role::Chat => self.chat,
            Role::Game => self.game,
            Role::Media => self.media,
        }
    }
}

/// The parts of a profile that decide ducking.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// Chat app ids, highest priority first.
    pub priority: Vec<String>,
    /// Duck levels per role.
    pub duck: DuckLevels,
    /// Apps this profile never turns down, whoever is speaking.
    pub leave_alone: Vec<String>,
}

impl Profile {
    /// Position of a chat in the priority list. Chats missing from the list rank last.
    fn chat_position(&self, id: &str) -> usize {
        self.priority
            .iter()
            .position(|p| p == id)
            .unwrap_or(self.priority.len())
    }

    /// Sort key for ranking, lower is more important (rule 1).
    fn rank_key(&self, app: &App) -> (u8, usize) {
        match app.role {
            Role::Chat => (Role::Chat.rank(), self.chat_position(&app.id)),
            other => (other.rank(), 0),
        }
    }
}

/// Target gain for `source` given the active triggers (rules 1 to 3).
///
/// A source is ducked when any active trigger ranks strictly above it, to the duck level of
/// the source's own role. A trigger is never ducked by one that ranks below it. Game and media
/// are never triggers, so ids in `triggers` that are not chats are ignored. Ducking never
/// mutes, so the result is always above zero when the levels are. An app the profile leaves
/// alone is never ducked, though a chat left alone still counts as a trigger while it speaks.
#[must_use]
pub fn target_gain<S: BuildHasher>(
    source: &App,
    apps: &[App],
    profile: &Profile,
    triggers: &HashSet<String, S>,
) -> f32 {
    if profile.leave_alone.contains(&source.id) {
        return 1.0;
    }
    let source_key = profile.rank_key(source);
    let outranked = apps
        .iter()
        .filter(|a| a.role == Role::Chat && triggers.contains(&a.id))
        .any(|t| profile.rank_key(t) < source_key);
    if outranked {
        profile.duck.for_role(source.role)
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Vec<App>, Profile) {
        let apps = vec![
            App::new("discord", Role::Chat),
            App::new("mumble", Role::Chat),
            App::new("game", Role::Game),
            App::new("music", Role::Media),
        ];
        // Profile `ops` from the design: Mumble above Discord.
        let profile = Profile {
            priority: vec!["mumble".into(), "discord".into()],
            duck: DuckLevels {
                chat: 0.35,
                game: 0.30,
                media: 0.20,
            },
            leave_alone: Vec::new(),
        };
        (apps, profile)
    }

    fn gains(triggers: &[&str]) -> [f32; 4] {
        let (apps, profile) = setup();
        let t: HashSet<String> = triggers.iter().map(|s| (*s).to_owned()).collect();
        let g = |id: &str| {
            let a = apps.iter().find(|a| a.id == id).unwrap();
            target_gain(a, &apps, &profile, &t)
        };
        [g("discord"), g("mumble"), g("game"), g("music")]
    }

    // Worked examples table, columns: Discord, Mumble, Game, Media.

    #[test]
    fn worked_nobody_speaking() {
        assert_eq!(gains(&[]), [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn worked_discord_speaking_ducks_game_and_media_only() {
        assert_eq!(gains(&["discord"]), [1.0, 1.0, 0.30, 0.20]);
    }

    #[test]
    fn worked_mumble_speaking_ducks_discord_too() {
        assert_eq!(gains(&["mumble"]), [0.35, 1.0, 0.30, 0.20]);
    }

    #[test]
    fn e1_both_chats_speaking_higher_ranked_stays_at_base() {
        assert_eq!(gains(&["mumble", "discord"]), [0.35, 1.0, 0.30, 0.20]);
    }

    #[test]
    fn worked_hotkey_trigger_behaves_like_speech() {
        // F9 held with nobody speaking: the hotkey makes Mumble a trigger.
        assert_eq!(gains(&["mumble"]), [0.35, 1.0, 0.30, 0.20]);
    }

    #[test]
    fn lower_ranked_trigger_never_ducks_a_higher_ranked_chat() {
        let (apps, mut profile) = setup();
        profile.priority = vec!["discord".into(), "mumble".into()];
        let t: HashSet<String> = ["mumble".to_owned()].into();
        let discord = &apps[0];
        assert!((target_gain(discord, &apps, &profile, &t) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn game_and_media_are_never_triggers() {
        assert_eq!(gains(&["game", "music"]), [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn ducking_never_mutes() {
        for g in gains(&["mumble", "discord"]) {
            assert!(g > 0.0);
        }
    }
}
