//! Scenario tests from `docs/design.md`, run end to end against `FakeGraph`.

use pam_config::Config;
use pam_engine::{Direction, StreamId, StreamProps};
use pam_graph::fake::{FakeGraph, Write};

use super::{Command, Finding, Runtime, State};

pub(crate) const CONFIG: &str = r#"
version = 1
active_profile = "ops"

[[apps]]
id = "discord"
label = "Discord"
role = "chat"
talk_control = ["capture-mute"]
match = [{ binary = "discord" }]

[[apps]]
id = "mumble"
label = "Mumble"
role = "chat"
talk_control = ["capture-mute", "mumble-rpc"]
match = [{ binary = "mumble" }]

[[apps]]
id = "game"
label = "Game"
role = "game"
match = [{ binary = "mygame" }]

[[apps]]
id = "music"
label = "Music"
role = "media"
match = [{ binary = "spotify" }]

[[profiles]]
id = "ops"
label = "Ops"
default_target = "discord"
priority = ["mumble", "discord"]
duck_while_talking = true
duck = { chat = 0.35, game = 0.30, media = 0.20 }

[[profiles]]
id = "casual"
label = "Casual"
default_target = "discord"
priority = ["discord", "mumble"]
duck_while_talking = true
duck = { chat = 0.50, game = 0.50, media = 0.35 }

[[hotkeys]]
id = "talk-mumble"
label = "Talk to Mumble"
mode = "hold"
trigger = "F9"
action = { kind = "talk-to", chat = "mumble", rpc = true }

[[hotkeys]]
id = "shout-mumble"
label = "Shout"
mode = "hold"
trigger = "F10"
action = { kind = "talk-to", chat = "mumble", rpc = false }

[[hotkeys]]
id = "talk-toggle"
label = "Toggle talk to Mumble"
mode = "toggle"
trigger = ""
action = { kind = "talk-to", chat = "mumble", rpc = true }

[[hotkeys]]
id = "casual-hold"
label = "Casual while held"
mode = "hold"
trigger = ""
action = { kind = "profile", profile = "casual" }
"#;

fn props(binary: &str) -> StreamProps {
    StreamProps {
        binary: Some(binary.into()),
        ..StreamProps::default()
    }
}

struct Rig {
    rt: Runtime<FakeGraph>,
    now: u64,
}

impl Rig {
    fn new() -> Self {
        Self::with_config(CONFIG)
    }

    fn with_config(text: &str) -> Self {
        let config = Config::from_toml(text).unwrap();
        assert_eq!(config.validate(), vec![]);
        Self {
            rt: Runtime::new(FakeGraph::new(), &config),
            now: 0,
        }
    }

    fn play(&mut self, binary: &str, volume: f32) -> StreamId {
        self.rt
            .graph()
            .add_stream(Direction::Playback, props(binary), volume, false)
    }

    /// Tick every 50 ms for `ms`, collecting findings.
    fn run(&mut self, ms: u64) -> Vec<Finding> {
        let mut all = Vec::new();
        for _ in 0..ms / 50 {
            self.now += 50;
            all.extend(self.rt.tick(self.now));
        }
        all
    }

    fn volume(&mut self, id: StreamId) -> f32 {
        self.rt.graph().stream(id).unwrap().volume
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.02
}

/// Everyone running at full volume, nobody speaking.
fn quartet() -> (Rig, [StreamId; 4]) {
    let mut r = Rig::new();
    let ids = [
        r.play("discord", 1.0),
        r.play("mumble", 1.0),
        r.play("mygame", 1.0),
        r.play("spotify", 1.0),
    ];
    r.run(100);
    (r, ids)
}

#[test]
fn a1_starting_with_apps_running_changes_nothing() {
    let (mut r, ids) = quartet();
    for id in ids {
        assert!(near(r.volume(id), 1.0));
    }
    assert_eq!(r.rt.graph().writes, vec![]);
}

#[test]
fn worked_example_mumble_speaking_ducks_everyone_below() {
    let (mut r, [discord, mumble, game, music]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    assert!(near(r.volume(discord), 0.35));
    assert!(near(r.volume(mumble), 1.0));
    assert!(near(r.volume(game), 0.30));
    assert!(near(r.volume(music), 0.20));
}

#[test]
fn only_apps_with_audio_playing_are_announced_as_ducked() {
    // Mumble speaks, but the game and the music in the config are not running.
    let mut r = Rig::new();
    let mumble = r.play("mumble", 1.0);
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    assert!(
        r.rt.announced.is_empty() || r.rt.announced.keys().all(|id| id == "mumble"),
        "nothing is said of apps that are not playing: {:?}",
        r.rt.announced
    );
    // The game starts while Mumble is still speaking: it is announced as ducked from then on.
    let game = r.play("mygame", 1.0);
    r.run(50);
    assert!(near(r.volume(game), 0.30));
    assert!(near(r.rt.announced["game"], 0.30), "{:?}", r.rt.announced);
}

#[test]
fn status_gives_the_volume_an_app_is_at_not_only_the_ducking_share() {
    let mut r = Rig::new();
    r.play("mygame", 0.6);
    let mumble = r.play("mumble", 1.0);
    r.run(100);
    let volume = |r: &mut Rig, id: &str| {
        let status = r.rt.status(r.now);
        status.apps.iter().find(|a| a.id == id).unwrap().volume
    };
    assert!(near(volume(&mut r, "game").unwrap(), 0.6));
    assert_eq!(volume(&mut r, "music"), None, "no stream, no volume");

    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    // Ducked to 30% of its own 60%.
    assert!(near(volume(&mut r, "game").unwrap(), 0.18));
}

#[test]
fn a_volume_set_while_ducked_is_written_lowered_and_released_to() {
    let mut r = Rig::new();
    let game = r.play("mygame", 1.0);
    let mumble = r.play("mumble", 1.0);
    r.run(100);
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    assert!(near(r.volume(game), 0.30));
    assert!(r.rt.set_volume("game", 0.5, r.now));
    r.run(100);
    assert!(near(r.volume(game), 0.15), "got {}", r.volume(game));
    r.rt.graph().level(mumble, 0.0);
    r.run(3000);
    assert!(near(r.volume(game), 0.5), "got {}", r.volume(game));
    assert!(!r.rt.set_volume("music", 0.5, r.now), "it has no stream");
}

#[test]
fn e1_two_chats_speaking_higher_ranked_stays_at_base() {
    let (mut r, [discord, mumble, game, _]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.rt.graph().level(discord, 0.5);
    r.run(600);
    assert!(near(r.volume(mumble), 1.0));
    assert!(near(r.volume(discord), 0.35));
    assert!(near(r.volume(game), 0.30));
}

#[test]
fn a2_stream_added_while_a_trigger_is_active_is_ducked_at_once() {
    let mut r = Rig::new();
    let mumble = r.play("mumble", 1.0);
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    let game = r.play("mygame", 1.0);
    r.run(50);
    assert!(near(r.volume(game), 0.30));
}

#[test]
fn e2_speech_holds_then_releases_over_the_release_time() {
    let (mut r, [_, mumble, game, _]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(350); // speech from 250 ms
    r.rt.graph().level(mumble, 0.0);
    r.run(400); // 400 ms of silence, inside the 500 ms hold
    assert!(near(r.volume(game), 0.30), "still ducked during the hold");
    r.run(1500); // hold ends, 700 ms release
    assert!(near(r.volume(game), 1.0));
}

#[test]
fn e6_a_click_does_not_duck() {
    let (mut r, [_, mumble, game, _]) = quartet();
    r.rt.graph().level(mumble, 0.9);
    r.run(50);
    r.rt.graph().level(mumble, 0.0);
    r.run(1000);
    assert!(near(r.volume(game), 1.0));
}

#[test]
fn e5_capture_activity_does_not_duck() {
    let (mut r, [.., game, _]) = quartet();
    let mic =
        r.rt.graph()
            .add_stream(Direction::Capture, props("mumble"), 1.0, false);
    r.rt.graph().level(mic, 0.9);
    r.run(1000);
    assert!(near(r.volume(game), 1.0));
}

#[test]
fn a6_chat_crash_while_speaking_returns_everything_after_hold_and_release() {
    let (mut r, [discord, mumble, game, _]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    r.rt.graph().remove_stream(mumble);
    r.run(300);
    assert!(near(r.volume(game), 0.30), "hold still running");
    r.run(1500);
    assert!(near(r.volume(game), 1.0));
    assert!(near(r.volume(discord), 1.0));
}

#[test]
fn a5_removed_stream_is_never_written() {
    let (mut r, [_, mumble, game, _]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    r.rt.graph().remove_stream(game);
    r.rt.graph().writes.clear();
    r.run(2000);
    assert!(
        r.rt.graph()
            .writes
            .iter()
            .all(|w| !matches!(w, Write::Volume(id, _) if *id == game))
    );
}

#[test]
fn a9_unmatched_streams_are_never_touched() {
    let mut r = Rig::new();
    let mumble = r.play("mumble", 1.0);
    let other = r.play("firefox", 0.8);
    r.rt.graph().level(mumble, 0.5);
    r.run(1000);
    assert!(near(r.volume(other), 0.8));
    assert!(
        r.rt.graph()
            .writes
            .iter()
            .all(|w| !matches!(w, Write::Volume(id, _) if *id == other))
    );
}

#[test]
fn a10_ambiguous_match_is_reported_once_and_first_wins() {
    let mut config = Config::from_toml(CONFIG).unwrap();
    config.apps[1].matches[0].binary = Some("discord|mumble".into());
    let mut r = Rig {
        rt: Runtime::new(FakeGraph::new(), &config),
        now: 0,
    };
    r.play("discord", 1.0);
    r.play("discord", 1.0);
    let findings = r.run(100);
    assert_eq!(
        findings,
        vec![Finding::AmbiguousMatch {
            winner: "discord".into(),
            also: vec!["mumble".into()]
        }]
    );
}

#[test]
fn e3_external_volume_change_while_ducked_becomes_the_base() {
    let (mut r, [_, mumble, game, _]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    r.rt.graph().external_volume(game, 0.5);
    r.run(300);
    assert!(near(r.volume(game), 0.15), "0.5 * 0.30");
    assert!(near(r.rt.base(game).unwrap(), 0.5));
}

#[test]
fn e7_pause_returns_to_base_and_ignores_triggers() {
    let (mut r, [_, mumble, game, _]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    r.rt.set_paused(true);
    r.run(1000);
    assert!(near(r.volume(game), 1.0));
    r.rt.set_paused(false);
    r.run(600);
    assert!(near(r.volume(game), 0.30));
}

#[test]
fn c1_audio_server_restart_clears_and_rescans() {
    let (mut r, [_, mumble, ..]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    r.rt.graph().disconnect();
    r.run(200);
    r.rt.graph()
        .reconnect(vec![(Direction::Playback, props("mygame"), 1.0, false)]);
    r.run(200);
    let game = StreamId(5); // ids are never reused
    assert!(
        near(r.volume(game), 1.0),
        "no stale speech ducks the new game stream"
    );
}

#[test]
fn c3_shutdown_restores_every_base_volume() {
    let (mut r, [discord, mumble, game, music]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    r.rt.shutdown();
    for id in [discord, game, music] {
        assert!(near(r.volume(id), 1.0));
    }
}

#[test]
fn f1_writes_that_do_not_stick_raise_a_finding_after_one_retry() {
    let (mut r, [_, mumble, game, _]) = quartet();
    r.rt.graph().behavior.ignore_writes = true;
    r.rt.graph().level(mumble, 0.5);
    let findings = r.run(1000);
    assert!(findings.contains(&Finding::CannotControl {
        app: "game".into(),
        gave_up: false
    }));
    assert!(near(r.volume(game), 1.0), "nothing changed, as arranged");
}

#[test]
fn f2_an_app_that_resets_its_volume_stops_the_fight() {
    let (mut r, [_, mumble, _game, _]) = quartet();
    r.rt.graph().behavior.app_resets_volume_to = Some(0.9);
    r.rt.graph().level(mumble, 0.5);
    let findings = r.run(3000);
    assert!(findings.contains(&Finding::CannotControl {
        app: "game".into(),
        gave_up: true
    }));
    r.rt.graph().writes.clear();
    r.run(3000);
    assert!(
        r.rt.graph().writes.is_empty(),
        "no write spam once given up"
    );
}

// ---- Talk target (D1 to D9, E4, B5) ----

impl Rig {
    fn mic(&mut self, binary: &str) -> StreamId {
        self.rt
            .graph()
            .add_stream(Direction::Capture, props(binary), 1.0, false)
    }

    fn muted(&mut self, id: StreamId) -> bool {
        self.rt.graph().stream(id).unwrap().muted
    }

    fn press(&mut self, key: &str) {
        self.rt.hotkey_pressed(key, self.now);
    }
}

/// Both chats running with a microphone each.
fn with_mics() -> (Rig, StreamId, StreamId) {
    let (mut r, _) = quartet();
    let discord = r.mic("discord");
    let mumble = r.mic("mumble");
    r.run(100);
    (r, discord, mumble)
}

#[test]
fn rule1_default_target_is_audible_and_the_others_are_muted() {
    let (mut r, discord, mumble) = with_mics();
    assert!(!r.muted(discord), "default target is discord");
    assert!(r.muted(mumble));
}

#[test]
fn d1_hold_talks_to_mumble_and_release_goes_back() {
    let (mut r, discord, mumble) = with_mics();
    r.press("talk-mumble");
    r.run(600);
    assert!(r.muted(discord) && !r.muted(mumble));
    assert_eq!(
        r.rt.take_commands(),
        vec![Command::StartTalking("mumble".into())]
    );
    r.rt.hotkey_released("talk-mumble");
    r.run(100);
    assert!(!r.muted(discord) && r.muted(mumble));
    assert_eq!(
        r.rt.take_commands(),
        vec![Command::StopTalking("mumble".into())]
    );
}

#[test]
fn d1_talking_ducks_lower_ranked_output_when_the_profile_says_so() {
    let (mut r, _) = quartet();
    r.press("talk-mumble");
    r.run(600);
    let ids: Vec<StreamId> = (1..=4).map(StreamId).collect();
    assert!(near(r.volume(ids[0]), 0.35), "discord output ducked");
    assert!(near(r.volume(ids[2]), 0.30), "game ducked");
    r.rt.hotkey_released("talk-mumble");
    r.run(1500);
    assert!(near(r.volume(ids[2]), 1.0));
}

#[test]
fn d2_target_not_running_still_mutes_the_others_and_the_notice_is_rate_limited() {
    let (mut r, _) = quartet();
    let discord = r.mic("discord");
    r.run(100);
    r.press("talk-mumble");
    let findings = r.run(100);
    assert!(
        r.muted(discord),
        "nobody hears the user, rather than another chat"
    );
    assert_eq!(r.rt.missing_target(), Some("mumble"));
    assert_eq!(
        findings,
        vec![Finding::TargetNotRunning {
            chat: "mumble".into()
        }]
    );
    r.rt.hotkey_released("talk-mumble");
    r.press("talk-mumble");
    assert!(r.run(100).is_empty(), "within 10 s: no second notice");
}

#[test]
fn d3_without_rpc_the_chat_is_not_called_but_discord_is_muted() {
    let (mut r, discord, _) = with_mics();
    r.press("shout-mumble");
    r.run(100);
    assert!(r.muted(discord));
    assert_eq!(r.rt.take_commands(), vec![]);
}

#[test]
fn d4_two_holds_discord_stays_muted_until_both_are_released() {
    let (mut r, discord, _) = with_mics();
    r.press("talk-mumble");
    r.press("shout-mumble");
    r.rt.hotkey_released("talk-mumble");
    r.run(100);
    assert!(r.muted(discord));
    r.rt.hotkey_released("shout-mumble");
    r.run(100);
    assert!(!r.muted(discord));
}

#[test]
fn d5_a_lost_release_is_cleared_by_the_watchdog() {
    let (mut r, discord, _) = with_mics();
    r.press("talk-mumble");
    r.run(100_000);
    assert!(r.muted(discord));
    r.run(30_000);
    assert!(!r.muted(discord));
}

#[test]
fn d6_toggle_two_presses_restore_the_original_state() {
    let (mut r, discord, _) = with_mics();
    r.press("talk-toggle");
    r.rt.hotkey_released("talk-toggle");
    r.run(100);
    assert!(r.muted(discord), "still on after the key came up");
    r.press("talk-toggle");
    r.run(100);
    assert!(!r.muted(discord));
}

#[test]
fn d7_profile_switch_while_held_changes_depths_and_keeps_the_hold() {
    let (mut r, discord, _) = with_mics();
    r.press("talk-mumble");
    r.run(600);
    let game = StreamId(3);
    assert!(near(r.volume(game), 0.30));
    r.press("casual-hold");
    r.run(900); // 0.30 to 0.50 is a release fade
    assert!(near(r.volume(game), 0.50), "casual depth");
    assert!(r.muted(discord), "talk hold survives the switch");
    r.rt.hotkey_released("casual-hold");
    r.run(300);
    assert!(near(r.volume(game), 0.30));
}

#[test]
fn d8_held_hotkey_keeps_its_target_when_the_default_changes() {
    let (mut r, discord, mumble) = with_mics();
    r.press("talk-mumble");
    r.run(100);
    assert!(r.rt.set_profile("casual")); // default target is still discord
    r.run(100);
    assert!(r.muted(discord) && !r.muted(mumble));
    r.rt.hotkey_released("talk-mumble");
    r.run(100);
    assert!(!r.muted(discord) && r.muted(mumble));
}

#[test]
fn d9_target_stream_vanishes_during_hold_and_returns() {
    let (mut r, discord, mumble) = with_mics();
    r.press("talk-mumble");
    r.run(100);
    r.rt.graph().remove_stream(mumble);
    r.run(100);
    assert!(
        r.muted(discord),
        "no target stream: nobody hears the user, rather than another chat"
    );
    assert_eq!(r.rt.missing_target(), Some("mumble"));
    let again = r.mic("mumble");
    r.run(100);
    assert!(r.muted(discord) && !r.muted(again), "hold state was kept");
    r.rt.hotkey_released("talk-mumble");
    r.run(100);
    assert!(!r.muted(discord));
}

#[test]
fn rule4_a_late_capture_stream_is_muted_in_the_event_that_announces_it() {
    let (mut r, _, _) = with_mics();
    r.press("talk-mumble");
    r.run(100);
    let late = r.mic("discord");
    r.run(50);
    assert!(r.muted(late));
}

#[test]
fn e4_a_mute_the_user_set_is_not_undone() {
    let (mut r, discord, _) = with_mics();
    r.rt.graph().external_mute(discord, true);
    r.run(100);
    r.press("talk-mumble");
    r.rt.hotkey_released("talk-mumble");
    r.run(100);
    assert!(r.muted(discord));
}

/// `CONFIG` with the `ops` profile leaving `app` alone.
fn leaving_alone(app: &str) -> Rig {
    let text = pam_config::edit::set_leave_alone(CONFIG, "ops", app, true).unwrap();
    Rig::with_config(&text)
}

#[test]
fn an_app_the_profile_leaves_alone_is_not_ducked_but_the_others_still_are() {
    let mut r = leaving_alone("game");
    let [discord, mumble, game, music] = [
        r.play("discord", 1.0),
        r.play("mumble", 1.0),
        r.play("mygame", 1.0),
        r.play("spotify", 1.0),
    ];
    r.run(100);
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    assert!(near(r.volume(game), 1.0), "left alone");
    assert!(near(r.volume(discord), 0.35));
    assert!(near(r.volume(music), 0.20));
    assert_eq!(
        r.rt.status(r.now).leave_alone,
        ["game"],
        "the status says so"
    );
}

#[test]
fn a_chat_left_alone_keeps_its_volume_and_microphone_but_still_ducks_the_others() {
    let mut r = leaving_alone("mumble");
    let [discord, mumble, game, _] = [
        r.play("discord", 1.0),
        r.play("mumble", 1.0),
        r.play("mygame", 1.0),
        r.play("spotify", 1.0),
    ];
    let (mic_d, mic_m) = (r.mic("discord"), r.mic("mumble"));
    r.run(100);
    // Discord is the target, so Mumble's microphone would normally be muted. It is not.
    assert!(!r.muted(mic_d));
    assert!(!r.muted(mic_m), "left alone");
    // It still counts as the speaker that ducks the rest.
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    assert!(near(r.volume(mumble), 1.0));
    assert!(near(r.volume(discord), 0.35));
    assert!(near(r.volume(game), 0.30));
}

#[test]
fn mute_all_still_mutes_a_chat_that_is_left_alone() {
    let text = pam_config::edit::set_leave_alone(CONFIG, "ops", "mumble", true).unwrap();
    let text = format!(
        "{text}\n[[hotkeys]]\nid = \"mute-all\"\nlabel = \"Mute all\"\nmode = \"hold\"\ntrigger = \"F1\"\naction = {{ kind = \"mute-all\" }}\n"
    );
    let mut r = Rig::with_config(&text);
    let _ = r.play("discord", 1.0);
    let _ = r.play("mumble", 1.0);
    let (mic_d, mic_m) = (r.mic("discord"), r.mic("mumble"));
    r.run(100);
    r.press("mute-all");
    r.run(100);
    assert!(r.muted(mic_d));
    assert!(r.muted(mic_m), "privacy wins over leaving it alone");
    r.rt.hotkey_released("mute-all");
    r.run(100);
    assert!(!r.muted(mic_m));
}

#[test]
fn the_microphone_is_heard_by_the_chats_with_an_open_stream_not_just_the_target() {
    let (mut r, discord, mumble) = with_mics();
    let hearing = |r: &Rig| r.rt.status(r.now).hearing;
    // Discord is the target and Mumble's microphone is muted by the engine.
    assert_eq!(hearing(&r), ["discord"]);
    r.press("talk-mumble");
    r.run(100);
    assert_eq!(hearing(&r), ["mumble"]);
    r.rt.hotkey_released("talk-mumble");
    r.run(100);
    // Discord quits: it is still the target, and it is not there to take the microphone, so
    // Mumble stays muted and nobody hears you.
    r.rt.graph().remove_stream(discord);
    r.run(100);
    assert_eq!(r.rt.status(r.now).talk_target, "discord");
    assert_eq!(hearing(&r), Vec::<String>::new());
    assert_eq!(r.rt.missing_target(), Some("discord"));
    assert!(r.muted(mumble));
}

#[test]
fn pausing_gives_every_microphone_back_and_resuming_takes_them_again() {
    let (mut r, discord, mumble) = with_mics();
    assert!(!r.muted(discord) && r.muted(mumble));
    r.rt.set_paused(true);
    r.run(100);
    assert!(
        !r.muted(discord) && !r.muted(mumble),
        "the app does nothing while paused"
    );
    assert_eq!(r.rt.missing_target(), None);
    // Keys do not switch anything while paused either.
    r.press("talk-mumble");
    r.run(100);
    assert!(!r.muted(discord) && !r.muted(mumble));
    r.rt.hotkey_released("talk-mumble");
    r.rt.set_paused(false);
    r.run(100);
    assert!(
        !r.muted(discord) && r.muted(mumble),
        "back to the talk target"
    );
}

#[test]
fn a_config_that_says_paused_starts_paused_and_an_edit_switches_it() {
    let mut paused = Config::from_toml(CONFIG).unwrap();
    paused.paused = true;
    let mut r = Rig::with_config(CONFIG);
    let (discord, mumble) = (r.mic("discord"), r.mic("mumble"));
    r.run(100);
    assert!(r.muted(mumble), "running");
    r.rt.set_config(&paused, r.now);
    r.run(100);
    assert!(r.rt.is_paused());
    assert!(!r.muted(discord) && !r.muted(mumble));
    let mut started =
        Rig::with_config(&CONFIG.replacen("active_profile", "paused = true\nactive_profile", 1));
    assert!(
        started.rt.is_paused(),
        "a saved pause is still there after a restart"
    );
    started.run(100);
}

#[test]
fn a_mute_someone_else_set_on_the_chat_that_should_hear_is_reported_and_can_be_undone() {
    let (mut r, discord, mumble) = with_mics();
    // Discord is the target, so it should hear. The engine muted Mumble, which is fine.
    assert_eq!(r.rt.chats_muted_by_others(), Vec::<String>::new());
    r.rt.graph().external_mute(discord, true);
    r.run(100);
    assert_eq!(r.rt.chats_muted_by_others(), ["discord"]);
    assert!(!r.rt.status(r.now).hearing.contains(&"discord".to_owned()));
    // A mute the engine put on Mumble itself is not "someone else's".
    assert!(r.muted(mumble));
    assert!(!r.rt.chats_muted_by_others().contains(&"mumble".to_owned()));
    assert_eq!(r.rt.unmute_chat("discord"), 1);
    r.run(100);
    assert!(!r.muted(discord));
    assert_eq!(r.rt.chats_muted_by_others(), Vec::<String>::new());
    assert_eq!(r.rt.unmute_chat("nope"), 0);
}

#[test]
fn each_chat_says_whether_its_microphone_is_open_muted_by_us_or_muted_by_someone_else() {
    let (mut r, discord, _) = with_mics();
    let mic = |r: &Rig, app: &str| {
        r.rt.status(r.now)
            .apps
            .into_iter()
            .find(|a| a.id == app)
            .unwrap()
            .mic
    };
    assert_eq!(mic(&r, "discord"), "open");
    assert_eq!(
        mic(&r, "mumble"),
        "muted",
        "we muted it for the talk target"
    );
    r.rt.graph().external_mute(discord, true);
    r.run(100);
    assert_eq!(mic(&r, "discord"), "muted-other");
    assert_eq!(mic(&r, "music"), "", "no microphone stream, no state");
}

#[test]
fn b5_server_restart_during_a_hold_reapplies_the_target() {
    let (mut r, _, _) = with_mics();
    r.press("talk-mumble");
    r.run(100);
    r.rt.graph().disconnect();
    r.run(100);
    r.rt.graph().reconnect(vec![
        (Direction::Capture, props("discord"), 1.0, false),
        (Direction::Capture, props("mumble"), 1.0, false),
    ]);
    r.run(100);
    let (d, m) = (StreamId(7), StreamId(8));
    assert!(r.muted(d) && !r.muted(m));
    r.rt.hotkey_released("talk-mumble");
    r.run(100);
    assert!(!r.muted(d));
}

#[test]
fn c3_shutdown_unmutes_what_the_engine_muted() {
    let (mut r, _, mumble) = with_mics();
    assert!(r.muted(mumble));
    r.rt.shutdown();
    assert!(!r.muted(mumble));
}

#[test]
fn c9_resume_releases_every_held_hotkey() {
    let (mut r, discord, _) = with_mics();
    r.press("talk-mumble");
    r.run(100);
    r.rt.release_all_hotkeys();
    r.run(100);
    assert!(!r.muted(discord));
}

// ---- State file (A1, C4, C10) and bursts (B6) ----

#[test]
fn a1_crash_while_ducked_is_repaired_by_the_next_run() {
    // Run one: Mumble speaks, Discord and the game are ducked. Then the daemon is killed.
    let (mut r, [_, mumble, ..]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    let saved = r.rt.take_state_change().expect("something is lowered");
    assert!(!saved.is_empty());
    let saved = State::from_json(&saved.to_json()).unwrap(); // through the file

    // Run two: the streams are still at their ducked volume when the new daemon starts.
    let mut graph = FakeGraph::new();
    let ids = [
        graph.add_stream(Direction::Playback, props("discord"), 0.35, false),
        graph.add_stream(Direction::Playback, props("mumble"), 1.0, false),
        graph.add_stream(Direction::Playback, props("mygame"), 0.30, false),
        graph.add_stream(Direction::Playback, props("spotify"), 0.20, false),
    ];
    let config = Config::from_toml(CONFIG).unwrap();
    let mut r2 = Rig {
        rt: Runtime::with_state(graph, &config, &saved),
        now: 0,
    };
    r2.run(300);
    for id in ids {
        assert!(near(r2.volume(id), 1.0), "restored to the recorded base");
    }
    assert!(
        r2.rt.take_state_change().unwrap().is_empty(),
        "file cleared"
    );
}

#[test]
fn c4_crash_while_muted_is_repaired_by_the_next_run() {
    // Run one: F9 held, Discord's microphone muted. Killed.
    let (mut r, _, _) = with_mics();
    r.press("talk-mumble");
    r.run(100);
    let saved = r.rt.take_state_change().unwrap();
    assert_eq!(saved.muted_apps, vec!["discord".to_owned()]);

    // Run two: the microphone is still muted, nothing is held.
    let mut graph = FakeGraph::new();
    let mic = graph.add_stream(Direction::Capture, props("discord"), 1.0, true);
    let config = Config::from_toml(CONFIG).unwrap();
    let mut r2 = Rig {
        rt: Runtime::with_state(graph, &config, &saved),
        now: 0,
    };
    r2.run(200);
    assert!(
        !r2.muted(mic),
        "Discord is the default target and is unmuted"
    );
}

#[test]
fn a_mute_the_user_set_is_not_claimed_without_a_recorded_one() {
    let mut graph = FakeGraph::new();
    let mic = graph.add_stream(Direction::Capture, props("discord"), 1.0, true);
    let config = Config::from_toml(CONFIG).unwrap();
    let mut r = Rig {
        rt: Runtime::with_state(graph, &config, &State::default()),
        now: 0,
    };
    r.run(200);
    assert!(r.muted(mic), "E4: a mute we did not set stays");
}

#[test]
fn c10_after_shutdown_the_state_is_empty() {
    let (mut r, [_, mumble, ..]) = quartet();
    r.rt.graph().level(mumble, 0.5);
    r.run(600);
    assert!(!r.rt.take_state_change().unwrap().is_empty());
    r.rt.shutdown();
    assert!(r.rt.take_state_change().unwrap().is_empty());
    assert!(r.rt.take_state_change().is_none(), "no change, no write");
}

#[test]
fn b6_a_burst_of_adds_and_removes_raises_nothing_and_ends_clean() {
    let (mut r, _) = quartet();
    let mut findings = Vec::new();
    for _ in 0..20 {
        let id = r.play("firefox", 0.8);
        let mic = r.mic("discord");
        findings.extend(r.run(50));
        r.rt.graph().remove_stream(id);
        r.rt.graph().remove_stream(mic);
        findings.extend(r.run(0));
    }
    findings.extend(r.run(500));
    assert_eq!(findings, vec![]);
}

/// C8: the config changes while the daemon runs.
mod reload_tests {
    use super::*;

    fn config_with(edits: &[(&str, &str)]) -> Config {
        let mut text = CONFIG.to_owned();
        for (from, to) in edits {
            assert!(text.contains(from), "test config has no `{from}`");
            text = text.replacen(from, to, 1);
        }
        let config = Config::from_toml(&text).unwrap();
        assert_eq!(config.validate(), vec![]);
        config
    }

    #[test]
    fn a_reload_mid_duck_puts_things_back_then_ducks_again_from_the_same_base() {
        let mut r = Rig::new();
        let mumble = r.play("mumble", 1.0);
        let music = r.play("spotify", 0.8);
        r.rt.graph().level(mumble, 0.5);
        r.run(1000);
        assert!(near(r.volume(music), 0.8 * 0.20));

        r.rt.set_config(&config_with(&[]), r.now);
        assert!(near(r.volume(music), 0.8), "back to its own volume at once");

        r.run(1000);
        assert!(
            near(r.volume(music), 0.8 * 0.20),
            "speech continues, so it ducks again"
        );
        r.rt.graph().level(mumble, 0.0);
        r.run(2500);
        assert!(near(r.volume(music), 0.8), "and the base was not lost");
    }

    #[test]
    fn a_new_rule_takes_hold_of_a_stream_that_is_already_playing() {
        let mut r = Rig::new();
        let mumble = r.play("mumble", 1.0);
        let other = r.play("othergame", 0.8);
        r.rt.graph().level(mumble, 0.5);
        r.run(1000);
        assert!(near(r.volume(other), 0.8), "not matched, so untouched (A9)");

        r.rt.set_config(
            &config_with(&[(r#"binary = "mygame""#, r#"binary = "mygame|othergame""#)]),
            r.now,
        );
        r.run(1000);
        assert!(near(r.volume(other), 0.8 * 0.30));
        r.rt.graph().level(mumble, 0.0);
        r.run(2500);
        assert!(near(r.volume(other), 0.8));
    }

    #[test]
    fn a_rule_that_stops_matching_hands_the_stream_back_at_its_base() {
        let mut r = Rig::new();
        let mumble = r.play("mumble", 1.0);
        let music = r.play("spotify", 0.8);
        r.rt.graph().level(mumble, 0.5);
        r.run(1000);
        assert!(near(r.volume(music), 0.8 * 0.20));

        r.rt.set_config(
            &config_with(&[(r#"binary = "spotify""#, r#"binary = "nothing-plays-this""#)]),
            r.now,
        );
        r.run(1000);
        assert!(
            near(r.volume(music), 0.8),
            "no longer managed, so not ducked"
        );
    }

    #[test]
    fn new_speech_levels_apply_to_the_running_detector() {
        let mut r = Rig::new();
        let mumble = r.play("mumble", 1.0);
        let music = r.play("spotify", 1.0);
        r.rt.graph().level(mumble, 0.30);
        r.run(1000);
        assert!(
            near(r.volume(music), 0.20),
            "0.30 is speech at the defaults"
        );

        let mut c = config_with(&[]);
        for p in &mut c.profiles {
            p.speech_start = 0.6;
            p.speech_keep = 0.4;
        }
        r.rt.set_config(&c, r.now);
        r.run(1500);
        assert!(
            near(r.volume(music), 1.0),
            "0.30 is now below the start level"
        );
    }

    #[test]
    fn a_new_default_target_moves_the_microphone_mute() {
        let mut r = Rig::new();
        let discord =
            r.rt.graph()
                .add_stream(Direction::Capture, props("discord"), 1.0, false);
        let mumble =
            r.rt.graph()
                .add_stream(Direction::Capture, props("mumble"), 1.0, false);
        r.run(100);
        assert!(!r.rt.graph().stream(discord).unwrap().muted);
        assert!(r.rt.graph().stream(mumble).unwrap().muted);

        let mut c = config_with(&[]);
        for p in &mut c.profiles {
            p.default_target = "mumble".into();
        }
        r.rt.set_config(&c, r.now);
        r.run(100);
        assert!(r.rt.graph().stream(discord).unwrap().muted);
        assert!(!r.rt.graph().stream(mumble).unwrap().muted);
    }

    #[test]
    fn editing_active_profile_switches_to_it_and_other_edits_keep_the_profile_in_use() {
        let mut r = Rig::new();
        assert_eq!(r.rt.status(0).profile, "ops");
        r.rt.set_config(
            &config_with(&[("active_profile = \"ops\"", "active_profile = \"casual\"")]),
            0,
        );
        assert_eq!(r.rt.status(0).profile, "casual", "the edit asked for it");

        // An unrelated edit does not undo a switch made some other way.
        assert!(r.rt.set_profile("ops"));
        r.rt.set_config(
            &config_with(&[("active_profile = \"ops\"", "active_profile = \"casual\"")]),
            0,
        );
        assert_eq!(
            r.rt.status(0).profile,
            "ops",
            "active_profile in the file did not change"
        );
    }

    #[test]
    fn a_profile_removed_by_the_edit_falls_back_to_the_active_one() {
        let mut r = Rig::new();
        assert!(r.rt.set_profile("casual"));
        let mumble = r.play("mumble", 1.0);
        let music = r.play("spotify", 1.0);
        r.rt.graph().level(mumble, 0.5);
        r.run(1000);
        assert!(near(r.volume(music), 0.35), "casual profile");

        let text = CONFIG
            .replace(
                "\n[[profiles]]\nid = \"casual\"",
                "\n[[profiles]]\nid = \"relaxed\"",
            )
            .replace(
                r#"action = { kind = "profile", profile = "casual" }"#,
                r#"action = { kind = "profile", profile = "relaxed" }"#,
            );
        let c = Config::from_toml(&text).unwrap();
        assert_eq!(c.validate(), vec![]);
        r.rt.set_config(&c, r.now);
        r.run(1000);
        assert!(near(r.volume(music), 0.20), "back on `ops`");
    }
}

mod status_tests {
    use super::*;
    use pam_config::Role;

    #[test]
    fn status_shows_who_is_speaking_who_is_ducked_and_where_the_microphone_is() {
        let mut r = Rig::new();
        let mumble = r.play("mumble", 1.0);
        r.play("spotify", 1.0);
        r.play("spotify", 1.0);
        r.rt.graph().level(mumble, 0.5);
        r.run(1000);

        let s = r.rt.status(r.now);
        assert_eq!(s.profile, "ops");
        assert_eq!(s.talk_target, "discord");
        assert!(!s.paused);
        let app = |id: &str| s.apps.iter().find(|a| a.id == id).unwrap().clone();
        assert!(app("mumble").speaking);
        assert!(!app("discord").speaking);
        assert_eq!(app("music").streams, 2);
        assert_eq!(app("music").role, Role::Media);
        assert!(near(app("music").gain, 0.20));
        assert!(near(app("mumble").gain, 1.0));
        assert_eq!(
            s.apps.len(),
            4,
            "every configured app, even one with no streams"
        );
        assert_eq!(app("game").streams, 0);
        assert_eq!(
            s.profiles.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["ops", "casual"]
        );
        assert_eq!(s.priority, ["mumble", "discord"]);
    }

    #[test]
    fn streams_no_app_claims_are_listed_by_program_and_apps_report_their_icon() {
        let mut r = Rig::new();
        let with_icon = |binary: &str, icon: Option<&str>| StreamProps {
            binary: Some(binary.into()),
            icon: icon.map(Into::into),
            ..StreamProps::default()
        };
        r.rt.graph().add_stream(
            Direction::Playback,
            with_icon("mumble", Some("mumble")),
            1.0,
            false,
        );
        // Two streams of one unclaimed program, one of them carrying an icon, and one with
        // neither binary nor name, which cannot be told apart and is left out.
        for icon in [None, Some("steam")] {
            r.rt.graph()
                .add_stream(Direction::Playback, with_icon("Steam", icon), 1.0, false);
        }
        r.rt.graph()
            .add_stream(Direction::Playback, StreamProps::default(), 1.0, false);
        // A capture stream is not something to assign a role to.
        r.rt.graph()
            .add_stream(Direction::Capture, with_icon("obs", None), 1.0, false);
        // Neither is this app's own microphone cue.
        r.rt.graph().add_stream(
            Direction::Playback,
            StreamProps {
                binary: Some("paplay".into()),
                name: Some(crate::OWN_STREAM_NAME.into()),
                ..StreamProps::default()
            },
            1.0,
            false,
        );
        r.run(200);

        let s = r.rt.status(r.now);
        assert_eq!(s.others.len(), 1, "{:?}", s.others);
        let steam = &s.others[0];
        assert_eq!((steam.key.as_str(), steam.streams), ("steam", 2));
        assert_eq!(steam.binary.as_deref(), Some("Steam"));
        assert_eq!(
            steam.icon.as_deref(),
            Some("steam"),
            "the icon of whichever stream has one"
        );

        let mumble = s.apps.iter().find(|a| a.id == "mumble").unwrap();
        assert_eq!(mumble.icon.as_deref(), Some("mumble"));
        assert!(mumble.running);
        assert!(!s.apps.iter().find(|a| a.id == "discord").unwrap().running);
    }

    #[test]
    fn programs_that_share_a_runtime_are_told_apart_by_name_and_sandboxed_ones_by_id() {
        let mut r = Rig::new();
        let stream = |binary: &str, name: &str, flatpak: Option<&str>| StreamProps {
            binary: Some(binary.into()),
            name: Some(name.into()),
            flatpak: flatpak.map(Into::into),
            ..StreamProps::default()
        };
        // Two Windows games under Proton share one binary, and three streams for one of them.
        for _ in 0..3 {
            r.rt.graph().add_stream(
                Direction::Playback,
                stream("wine64-preloader", "Subnautica 2", None),
                1.0,
                false,
            );
        }
        r.rt.graph().add_stream(
            Direction::Playback,
            stream("wine64-preloader", "Star Citizen", None),
            1.0,
            false,
        );
        r.rt.graph().add_stream(
            Direction::Playback,
            stream("java", "java", Some("com.mojang.Minecraft")),
            1.0,
            false,
        );
        r.rt.graph().add_stream(
            Direction::Playback,
            stream("java", "java", None),
            1.0,
            false,
        );
        r.rt.graph().add_stream(
            Direction::Playback,
            stream("steamwebhelper", "Steam", None),
            1.0,
            false,
        );
        for engine in ["speech-dispatcher-dummy", "speech-dispatcher-espeak-ng"] {
            r.rt.graph().add_stream(
                Direction::Playback,
                stream("sd_dummy", engine, None),
                1.0,
                false,
            );
        }
        r.run(200);

        let others = r.rt.status(r.now).others;
        let speech: Vec<_> = others
            .iter()
            .filter(|o| o.key.starts_with("speech"))
            .collect();
        assert_eq!(
            speech.len(),
            1,
            "one service, not one per voice: {others:?}"
        );
        assert_eq!(
            (speech[0].streams, speech[0].label.as_str()),
            (2, "Text-to-speech (speech-dispatcher)")
        );
        let find = |key: &str| {
            others
                .iter()
                .find(|o| o.key == key)
                .unwrap_or_else(|| panic!("{key} in {others:?}"))
        };
        assert_eq!(
            (
                find("subnautica 2").match_by.as_str(),
                find("subnautica 2").streams
            ),
            ("name", 3)
        );
        assert_eq!(find("star citizen").match_by, "name");
        assert_eq!(find("com.mojang.minecraft").match_by, "flatpak");
        assert_eq!(
            find("java").match_by,
            "name",
            "a Java program with no sandbox id: by its name"
        );
        assert_eq!(
            find("steamwebhelper").match_by,
            "binary",
            "an ordinary program: by its binary"
        );
    }

    #[test]
    fn status_lists_the_hotkeys_and_lights_up_the_one_that_is_held() {
        let mut r = Rig::new();
        let before = r.rt.status(r.now).hotkeys;
        let talk = before
            .iter()
            .find(|h| h.kind == "talk-to")
            .expect("a talk hotkey")
            .clone();
        assert!(before.iter().all(|h| !h.active));
        assert_eq!(talk.mode, "hold");
        assert_ne!(talk.target, "");

        r.rt.hotkey_pressed(&talk.id, r.now);
        let held = r.rt.status(r.now);
        assert!(
            held.hotkeys
                .iter()
                .find(|h| h.id == talk.id)
                .unwrap()
                .active
        );
        assert_eq!(
            held.talk_target, talk.target,
            "and the microphone follows it"
        );

        r.rt.hotkey_released(&talk.id);
        assert!(r.rt.status(r.now).hotkeys.iter().all(|h| !h.active));
    }

    #[test]
    fn status_follows_a_profile_switch_and_a_held_talk_key() {
        let mut r = Rig::new();
        r.rt.hotkey_pressed("talk-mumble", 0);
        assert_eq!(r.rt.status(0).talk_target, "mumble");
        assert_eq!(
            r.rt.status(0).default_target,
            "discord",
            "holding a key moves the microphone, not the default"
        );
        r.rt.hotkey_released("talk-mumble");
        assert!(r.rt.set_profile("casual"));
        assert_eq!(r.rt.status(0).profile, "casual");
    }

    #[test]
    fn chat_levels_are_what_the_detector_is_fed_and_status_carries_the_thresholds() {
        let mut r = Rig::new();
        let m1 = r.play("mumble", 1.0);
        let m2 = r.play("mumble", 1.0);
        r.play("spotify", 1.0);
        r.rt.graph().level(m1, 0.10);
        r.rt.graph().level(m2, 0.30);
        r.run(100);
        let levels = r.rt.chat_levels();
        assert_eq!(
            levels.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            ["discord", "mumble"],
            "chats only, in config order"
        );
        assert!(near(levels[1].1, 0.30), "the loudest of its streams");
        assert!(near(levels[0].1, 0.0), "a chat with no stream is silent");

        let d = r.rt.status(0).detection;
        assert!(near(d.start, 0.12) && near(d.keep, 0.06));
        assert_eq!((d.min_ms, d.hold_ms), (250, 500));
    }

    #[test]
    fn status_round_trips_through_json() {
        let r = Rig::new();
        let s = r.rt.status(0);
        let text = serde_json::to_string(&s).unwrap();
        assert_eq!(
            serde_json::from_str::<super::super::Status>(&text).unwrap(),
            s
        );
    }
}
