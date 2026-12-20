//! Scenario tests from `docs/design.md`, run end to end against `FakeGraph`.

use pam_config::Config;
use pam_engine::{Direction, StreamId, StreamProps};
use pam_graph::fake::{FakeGraph, Write};

use super::{Finding, Runtime};

const CONFIG: &str = r#"
version = 1
active_profile = "ops"

[[apps]]
id = "discord"
label = "Discord"
role = "chat"
match = [{ binary = "discord" }]

[[apps]]
id = "mumble"
label = "Mumble"
role = "chat"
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
duck = { chat = 0.35, game = 0.30, media = 0.20 }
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
        let config = Config::from_toml(CONFIG).unwrap();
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
    r.run(200); // speech from 150 ms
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
