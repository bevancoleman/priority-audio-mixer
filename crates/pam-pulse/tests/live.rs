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

/// The tests share one audio server and one stream name, so they take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn has_microphone() -> bool {
    let out = Command::new("pactl")
        .args(["list", "short", "sources"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .any(|l| !l.contains(".monitor"))
}

fn serial() -> std::sync::MutexGuard<'static, ()> {
    TURN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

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
        let out = if kind == "playback" {
            cmd.arg("/dev/zero");
            Stdio::null()
        } else {
            // Record to a pipe nobody reads. The recorder blocks but its stream stays up.
            cmd.arg("-");
            Stdio::piped()
        };
        Self(
            cmd.stdout(out)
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

/// Let the server's notifications arrive. A write that changes nothing sends none, and
/// `WirePlumber` restores an app's last volume and mute by name, so tests check state, not events.
fn pump(g: &mut PulseGraph, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        g.poll_events();
        std::thread::sleep(Duration::from_millis(10));
    }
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
    let _turn = serial();
    let mut g = PulseGraph::connect("pam-live-test").expect("connect");
    let tone = Silence::start("playback");
    let info = wait_for(&mut g, |e| ours(e, Direction::Playback));
    assert_eq!(info.props.binary.as_deref(), Some("pam-live-test"));
    let id = info.id;
    // A new stream first shows volume 0, then WirePlumber restores its last one. Writing
    // before that lands would be overwritten, which is the case read-back (F1) exists for.
    pump(&mut g, 500);

    g.set_volume(id, 0.35).unwrap();
    pump(&mut g, 300);
    assert!((g.read_volume(id).unwrap() - 0.35).abs() < 0.01);
    g.set_volume(id, 0.8).unwrap();
    pump(&mut g, 300);
    assert!((g.read_volume(id).unwrap() - 0.8).abs() < 0.01);

    g.set_mute(id, true).unwrap();
    pump(&mut g, 300);
    assert!(g.read_mute(id).unwrap());
    // Leave nothing behind: the server remembers this app's volume and mute by name.
    g.set_mute(id, false).unwrap();
    g.set_volume(id, 1.0).unwrap();
    pump(&mut g, 200);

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
    let _turn = serial();
    if !has_microphone() {
        eprintln!("skipped: no capture device, so a capture stream cannot exist");
        return;
    }
    let mut g = PulseGraph::connect("pam-live-test").expect("connect");
    let _rec = Silence::start("capture");
    let info = wait_for(&mut g, |e| ours(e, Direction::Capture));
    let id: StreamId = info.id;
    g.set_mute(id, true).unwrap();
    pump(&mut g, 300);
    assert!(g.read_mute(id).unwrap());
    g.set_mute(id, false).unwrap();
    pump(&mut g, 200);
}

#[test]
#[ignore = "needs a running PipeWire with pipewire-pulse"]
fn streams_that_exist_before_connecting_are_reported() {
    let _turn = serial();
    let _tone = Silence::start("playback");
    std::thread::sleep(Duration::from_millis(500));
    let mut g = PulseGraph::connect("pam-live-test").expect("connect");
    wait_for(&mut g, |e| ours(e, Direction::Playback));
}

// ---- Levels ----

/// A silent sink that exists only for the test, so a real tone stays inaudible.
struct NullSink {
    module: String,
}

impl NullSink {
    fn load(name: &str) -> Self {
        let out = Command::new("pactl")
            .args([
                "load-module",
                "module-null-sink",
                &format!("sink_name={name}"),
            ])
            .output()
            .expect("pactl");
        assert!(out.status.success(), "could not create the null sink");
        Self {
            module: String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        }
    }
}

impl Drop for NullSink {
    fn drop(&mut self) {
        let _ = Command::new("pactl")
            .args(["unload-module", &self.module])
            .status();
    }
}

fn tone_file() -> std::path::PathBuf {
    // 8 s of a 440 Hz sine at half scale, 48 kHz, stereo, s16le.
    let path = std::env::temp_dir().join("pam-live-test-tone.raw");
    let mut bytes = Vec::new();
    for n in 0..48_000 * 8 {
        let v = (f64::from(n) * 440.0 * std::f64::consts::TAU / 48_000.0).sin() * 0.5;
        #[allow(clippy::cast_possible_truncation)]
        let s = (v * f64::from(i16::MAX)) as i16;
        bytes.extend_from_slice(&s.to_le_bytes());
        bytes.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(&path, bytes).unwrap();
    path
}

fn tone_into(sink: &str) -> Child {
    Command::new("pw-cat")
        .args([
            "-p",
            "--raw",
            "--format",
            "s16",
            "--rate",
            "48000",
            "--channels",
            "2",
        ])
        .args(["--target", sink])
        .args(["-P", &format!("{{ media.name = {MEDIA} }}")])
        .arg(tone_file())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("pw-cat")
}

#[test]
#[ignore = "needs a running PipeWire with pipewire-pulse"]
fn a_playing_stream_reports_its_peak() {
    let _turn = serial();
    let _sink = NullSink::load("pam_live_test_sink");
    let mut g = PulseGraph::connect("pam-live-test").expect("connect");
    let mut tone = Silence(tone_into("pam_live_test_sink"));
    let info = wait_for(&mut g, |e| ours(e, Direction::Playback));
    let id = info.id;

    let peak = wait_for(&mut g, |e| match e {
        GraphEvent::Level(i, p) if *i == id && *p > 0.1 => Some(*p),
        _ => None,
    });
    assert!(
        (0.3..=0.7).contains(&peak),
        "half-scale tone reads about 0.5, got {peak}"
    );

    // Does lowering the stream's volume lower the level the engine sees? Report it either way.
    g.set_volume(id, 0.3).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    let mut after = 0.0_f32;
    for _ in 0..20 {
        for e in g.poll_events() {
            if let GraphEvent::Level(i, p) = e
                && i == id
            {
                after = after.max(p);
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    eprintln!("LEVEL before ducking {peak:.3}, after lowering the stream to 0.3: {after:.3}");

    let _ = tone.0.kill();
    wait_for(&mut g, |e| {
        matches!(e, GraphEvent::Removed(i) if *i == id).then_some(())
    });
}

#[test]
#[ignore = "needs a running PipeWire with pipewire-pulse"]
fn the_engines_own_monitors_are_not_reported_as_streams() {
    let _turn = serial();
    let _sink = NullSink::load("pam_live_test_sink2");
    let mut g = PulseGraph::connect("pam-live-test").expect("connect");
    let _tone = Silence(tone_into("pam_live_test_sink2"));
    wait_for(&mut g, |e| ours(e, Direction::Playback));
    let end = Instant::now() + Duration::from_secs(1);
    while Instant::now() < end {
        for e in g.poll_events() {
            if let GraphEvent::Added(i) = e {
                assert_ne!(i.props.media.as_deref(), Some("pam-level"));
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The microphone level stream opens on request, reports a level, is not mistaken for somebody's
/// microphone, and is gone when closed. It reads the peak level only and keeps nothing.
#[test]
#[ignore = "opens the real microphone for about a second"]
fn live_microphone_level_opens_reads_and_closes() {
    let _turn = serial();
    if !has_microphone() {
        eprintln!("no microphone: skipped");
        return;
    }
    let mut graph = PulseGraph::connect("pam-live-test").expect("audio server");
    assert_eq!(
        graph.microphone_peak(),
        None,
        "nothing is listened to until asked"
    );

    graph.watch_microphone(true);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut peak = None;
    let mut events = Vec::new();
    while peak.is_none() && Instant::now() < deadline {
        events.extend(graph.poll_events());
        std::thread::sleep(Duration::from_millis(100));
        peak = graph.microphone_peak();
    }
    let peak = peak.expect("a level within five seconds");
    assert!((0.0..=1.0).contains(&peak), "{peak}");

    // It is ours, so it must not be offered as an app's microphone.
    let listed = Command::new("pactl")
        .args(["list", "source-outputs"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&listed.stdout).contains("pam-mic-level"));
    events.extend(graph.poll_events());
    assert!(
        !events.iter().any(|e| matches!(
            e,
            GraphEvent::Added(info)
                if info.direction == Direction::Capture
                    && info.props.name.as_deref() == Some("pam-live-test")
        )),
        "our own level stream was reported as a microphone: {events:?}"
    );

    graph.watch_microphone(false);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(graph.microphone_peak(), None);
    let listed = Command::new("pactl")
        .args(["list", "source-outputs"])
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&listed.stdout).contains("pam-mic-level"));
}
