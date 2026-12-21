//! Property tests: whatever happens, once every trigger has ended the audio is back as it was.
//!
//! The rule from `docs/design.md`: for any sequence of stream add, remove, volume-change and
//! hotkey events, the final state after all triggers end equals the base volumes and no mute set
//! by the engine remains.

use pam_config::Config;
use pam_engine::{Direction, StreamId, StreamProps};
use pam_graph::fake::FakeGraph;
use proptest::prelude::*;

use super::Runtime;
use super::tests::CONFIG;

const BINARIES: [&str; 4] = ["discord", "mumble", "mygame", "spotify"];
const HOTKEYS: [&str; 4] = ["talk-mumble", "shout-mumble", "talk-toggle", "casual-hold"];
/// Volumes a person might set. None is a value the engine writes while ducking at rest (the
/// gains are 0.2 to 0.5 of the base).
const USER_VOLUMES: [f32; 4] = [1.0, 0.9, 0.8, 0.7];
/// Long enough for every hold and fade to finish.
const SETTLE: u64 = 60;

#[derive(Debug, Clone)]
enum Event {
    Add {
        binary: usize,
        capture: bool,
        volume: usize,
    },
    Remove(usize),
    UserVolume {
        stream: usize,
        volume: usize,
    },
    Speak {
        stream: usize,
        loud: bool,
    },
    Press(usize),
    Release(usize),
    Profile(bool),
    Wait(u8),
}

fn event() -> impl Strategy<Value = Event> {
    prop_oneof![
        3 => (0..BINARIES.len(), any::<bool>(), 0..USER_VOLUMES.len())
            .prop_map(|(binary, capture, volume)| Event::Add { binary, capture, volume }),
        1 => (0..8usize).prop_map(Event::Remove),
        2 => (0..8usize, 0..USER_VOLUMES.len())
            .prop_map(|(stream, volume)| Event::UserVolume { stream, volume }),
        4 => (0..8usize, any::<bool>()).prop_map(|(stream, loud)| Event::Speak { stream, loud }),
        3 => (0..HOTKEYS.len()).prop_map(Event::Press),
        3 => (0..HOTKEYS.len()).prop_map(Event::Release),
        1 => any::<bool>().prop_map(Event::Profile),
        4 => (1..30u8).prop_map(Event::Wait),
    ]
}

/// A stream the test put in the graph, and the volume it should end at.
struct Seen {
    id: StreamId,
    binary: usize,
    capture: bool,
    base: f32,
    alive: bool,
}

fn run(events: &[Event]) -> Result<(), TestCaseError> {
    let config = Config::from_toml(CONFIG).unwrap();
    let mut rt = Runtime::new(FakeGraph::new(), &config);
    let mut now = 0u64;
    let mut seen: Vec<Seen> = Vec::new();
    let tick = |rt: &mut Runtime<FakeGraph>, now: &mut u64, steps: u64| {
        for _ in 0..steps {
            *now += 50;
            rt.tick(*now);
        }
    };

    for e in events {
        match *e {
            Event::Add {
                binary,
                capture,
                volume,
            } => {
                let props = StreamProps {
                    binary: Some(BINARIES[binary].into()),
                    ..StreamProps::default()
                };
                let dir = if capture {
                    Direction::Capture
                } else {
                    Direction::Playback
                };
                let base = USER_VOLUMES[volume];
                if !capture {
                    // A new stream whose volume equals the last one the engine wrote for its
                    // app is taken for WirePlumber handing back a ducked value, and a user
                    // change equal to a pending write is taken for its echo. Both are
                    // deliberate, and a value mid-fade can match, so let the fade finish first.
                    tick(&mut rt, &mut now, SETTLE);
                }
                let id = rt.graph().add_stream(dir, props, base, false);
                seen.push(Seen {
                    id,
                    binary,
                    capture,
                    base,
                    alive: true,
                });
            }
            Event::Remove(n) => {
                if let Some(s) = seen.get_mut(n).filter(|s| s.alive) {
                    s.alive = false;
                    rt.graph().remove_stream(s.id);
                }
            }
            Event::UserVolume { stream, volume } => {
                if let Some(s) = seen.get_mut(stream).filter(|s| s.alive && !s.capture) {
                    tick(&mut rt, &mut now, SETTLE);
                    s.base = USER_VOLUMES[volume];
                    rt.graph().external_volume(s.id, s.base);
                    // Let the change land before anything else moves, as it does for a person.
                    tick(&mut rt, &mut now, 2);
                }
            }
            Event::Speak { stream, loud } => {
                if let Some(s) = seen.get(stream).filter(|s| s.alive && !s.capture) {
                    rt.graph().level(s.id, if loud { 0.5 } else { 0.0 });
                }
            }
            Event::Press(k) => rt.hotkey_pressed(HOTKEYS[k], now),
            Event::Release(k) => rt.hotkey_released(HOTKEYS[k]),
            Event::Profile(casual) => {
                rt.set_profile(if casual { "casual" } else { "ops" });
            }
            Event::Wait(n) => tick(&mut rt, &mut now, u64::from(n)),
        }
        tick(&mut rt, &mut now, 1);
    }

    // Every trigger ends: nobody speaks, every key is up.
    for s in seen.iter().filter(|s| s.alive && !s.capture) {
        rt.graph().level(s.id, 0.0);
    }
    rt.release_all_hotkeys();
    rt.set_profile("ops");
    // Longest hold plus release, with room to spare.
    tick(&mut rt, &mut now, 100);

    check_at_rest(&mut rt, &config, &seen)
}

/// Compare the runtime with what it should look like at rest.
fn check_at_rest(
    rt: &mut Runtime<FakeGraph>,
    config: &Config,
    seen: &[Seen],
) -> Result<(), TestCaseError> {
    // What the same streams look like in a runtime that never saw any of this. A chat that is not
    // the talk target is muted there too, so that is the resting state to compare with.
    let mut fresh = Runtime::new(FakeGraph::new(), config);
    let reference: Vec<StreamId> = seen
        .iter()
        .filter(|s| s.alive)
        .map(|s| {
            let props = StreamProps {
                binary: Some(BINARIES[s.binary].into()),
                ..StreamProps::default()
            };
            let dir = if s.capture {
                Direction::Capture
            } else {
                Direction::Playback
            };
            fresh.graph().add_stream(dir, props, 1.0, false)
        })
        .collect();
    for step in 1..=100 {
        fresh.tick(step * 50);
    }

    for (s, twin) in seen.iter().filter(|s| s.alive).zip(reference) {
        let real = rt.graph().stream(s.id).unwrap().clone();
        let resting = fresh.graph().stream(twin).unwrap().muted;
        prop_assert_eq!(
            real.muted,
            resting,
            "stream {:?} ({}) is muted differently from a runtime at rest",
            s.id,
            BINARIES[s.binary]
        );
        if !s.capture {
            prop_assert!(
                (real.volume - s.base).abs() < 0.02,
                "stream {:?} ends at {} but its base is {}",
                s.id,
                real.volume,
                s.base
            );
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn once_every_trigger_ends_the_audio_is_back_as_it_was(
        events in prop::collection::vec(event(), 0..60)
    ) {
        run(&events)?;
    }
}
