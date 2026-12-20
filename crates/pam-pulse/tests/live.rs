//! Runs against the real audio server, so it is ignored by default:
//! `cargo test -p pam-pulse -- --ignored`
//!
//! It plays 100% silence from a stream it starts and kills itself, and touches nothing else.

use std::{
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use pam_engine::{Direction, StreamId};
use pam_graph::{Graph, GraphEvent, StreamInfo};
use pam_pulse::PulseGraph;

const MEDIA: &str = "pam-live-test-stream";

struct Silence(Child);

impl Silence {
    fn start(kind: &str) -> Self {
        let flag = if kind == "playback" { "-p" } else { "-r" };
        let mut cmd = Command::new("pw-cat");
        cmd.args([
            flag,
            "--raw",
            "--format",
            "s16",
            "--rate",
            "48000",
            "--channels",
            "2",
        ])
        .args([
            "-P",
            &format!("{{ media.name = {MEDIA} application.process.binary = pam-live-test }}"),
        ]);
        if kind == "playback" {
            cmd.arg("/dev/zero");
        } else {
            cmd.arg("/dev/null");
        }
        Self(
            cmd.stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("pw-cat"),
        )
    }
}

impl Drop for Silence {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Poll until `f` returns something, or fail after 5 s. Collects nothing it does not need.
fn wait_for<T>(g: &mut PulseGraph, mut f: impl FnMut(&GraphEvent) -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        for e in g.poll_events() {
            if let Some(t) = f(&e) {
                return t;
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for the audio server");
}

fn ours(e: &GraphEvent, dir: Direction) -> Option<StreamInfo> {
    match e {
        GraphEvent::Added(i) if i.direction == dir && i.props.media.as_deref() == Some(MEDIA) => {
            Some(i.clone())
        }
        _ => None,
    }
}

#[test]
#[ignore = "needs a running PipeWire with pipewire-pulse"]
fn playback_stream_volume_mute_and_removal() {
    let mut g = PulseGraph::connect("pam-live-test").expect("connect");
    let tone = Silence::start("playback");
    let info = wait_for(&mut g, |e| ours(e, Direction::Playback));
    assert_eq!(info.props.binary.as_deref(), Some("pam-live-test"));
    let id = info.id;

    g.set_volume(id, 0.35).unwrap();
    let v = wait_for(&mut g, |e| match e {
        GraphEvent::Volume(i, v) if *i == id => Some(*v),
        _ => None,
    });
    assert!((v - 0.35).abs() < 0.01, "event says {v}");
    assert!((g.read_volume(id).unwrap() - 0.35).abs() < 0.01);

    g.set_mute(id, true).unwrap();
    wait_for(&mut g, |e| {
        matches!(e, GraphEvent::Mute(i, true) if *i == id).then_some(())
    });
    assert!(g.read_mute(id).unwrap());

    drop(tone);
    wait_for(&mut g, |e| {
        matches!(e, GraphEvent::Removed(i) if *i == id).then_some(())
    });
    assert!(
        g.set_volume(id, 0.5).is_err(),
        "no write to a dead stream (A5)"
    );
}

#[test]
#[ignore = "needs a running PipeWire with pipewire-pulse"]
fn capture_stream_is_seen_and_can_be_muted() {
    let mut g = PulseGraph::connect("pam-live-test").expect("connect");
    let _rec = Silence::start("capture");
    let info = wait_for(&mut g, |e| ours(e, Direction::Capture));
    let id: StreamId = info.id;
    g.set_mute(id, true).unwrap();
    wait_for(&mut g, |e| {
        matches!(e, GraphEvent::Mute(i, true) if *i == id).then_some(())
    });
    assert!(g.read_mute(id).unwrap());
}

#[test]
#[ignore = "needs a running PipeWire with pipewire-pulse"]
fn streams_that_exist_before_connecting_are_reported() {
    let _tone = Silence::start("playback");
    std::thread::sleep(Duration::from_millis(500));
    let mut g = PulseGraph::connect("pam-live-test").expect("connect");
    wait_for(&mut g, |e| ours(e, Direction::Playback));
}
