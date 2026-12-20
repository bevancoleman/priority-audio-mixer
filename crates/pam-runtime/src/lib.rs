//! The driver: owns a [`Graph`], the config and the engine pieces, and turns graph events and the
//! passage of time into volume writes. It reads no clock. The caller passes `now_ms` to
//! [`Runtime::tick`], so every scenario runs as a plain test against `FakeGraph`.

use std::collections::{HashMap, HashSet};

use pam_config::{AppConfig, Config, Matcher, ProfileConfig};
use pam_engine::{
    App, Direction, Fader, Role, SetVolume, SpeechDetector, SpeechParams, StreamId, VolumeTracker,
    target_gain,
};
use pam_graph::{Graph, GraphEvent, StreamInfo};

/// Delay between a write and the read that checks it (F1).
const READBACK_MS: u64 = 100;
/// Mismatches inside [`DRIFT_WINDOW_MS`] that make the engine stop fighting a stream (F2).
const GIVE_UP_AFTER: usize = 3;
const DRIFT_WINDOW_MS: u64 = 10_000;
/// A read-back this close to what was written counts as a match.
const TOLERANCE: f32 = 0.01;

/// Something the user should be told about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finding {
    /// Two apps match one stream. The first wins (A10).
    AmbiguousMatch {
        /// App that owns the stream.
        winner: String,
        /// Apps that also matched.
        also: Vec<String>,
    },
    /// Writes to a stream do not stick (F1). `gave_up` is set once the engine stops writing (F2).
    CannotControl {
        /// App the stream belongs to.
        app: String,
        /// Whether the engine has stopped trying.
        gave_up: bool,
    },
}

#[derive(Debug)]
struct Managed {
    app: String,
}

#[derive(Debug)]
struct Pending {
    stream: StreamId,
    expected: f32,
    due_ms: u64,
}

/// The engine driver.
#[derive(Debug)]
pub struct Runtime<G: Graph> {
    graph: G,
    matcher: Matcher,
    apps: Vec<App>,
    profile: ProfileConfig,
    tracker: VolumeTracker,
    streams: HashMap<StreamId, Managed>,
    levels: HashMap<StreamId, f32>,
    detectors: HashMap<String, SpeechDetector>,
    faders: HashMap<String, Fader>,
    pending: Vec<Pending>,
    mismatches: HashMap<StreamId, Vec<u64>>,
    gave_up: HashSet<StreamId>,
    warned_ambiguous: HashSet<String>,
    paused: bool,
}

impl<G: Graph> Runtime<G> {
    /// Start with `config`, which must be valid. Streams already in the graph arrive as
    /// [`GraphEvent::Added`] on the first tick (A1).
    ///
    /// # Panics
    /// If `config.active_profile` names no profile. Validate first.
    #[must_use]
    pub fn new(graph: G, config: &Config) -> Self {
        let profile = Self::find_profile(config);
        let apps = Self::apps_of(config);
        let mut rt = Self {
            graph,
            matcher: Matcher::new(config),
            apps,
            profile,
            tracker: VolumeTracker::new(),
            streams: HashMap::new(),
            levels: HashMap::new(),
            detectors: HashMap::new(),
            faders: HashMap::new(),
            pending: Vec::new(),
            mismatches: HashMap::new(),
            gave_up: HashSet::new(),
            warned_ambiguous: HashSet::new(),
            paused: false,
        };
        rt.rebuild_detectors();
        rt
    }

    fn find_profile(config: &Config) -> ProfileConfig {
        config
            .profiles
            .iter()
            .find(|p| p.id == config.active_profile)
            .expect("validated config names an existing active profile")
            .clone()
    }

    fn apps_of(config: &Config) -> Vec<App> {
        config
            .apps
            .iter()
            .map(|a: &AppConfig| App::new(&a.id, a.role.into()))
            .collect()
    }

    fn rebuild_detectors(&mut self) {
        let params = SpeechParams::with_hold(self.profile.hold_ms);
        for app in self.apps.iter().filter(|a| a.role == Role::Chat) {
            self.detectors
                .entry(app.id.clone())
                .and_modify(|d| d.set_params(params))
                .or_insert_with(|| SpeechDetector::new(params));
        }
    }

    /// The graph, for assertions and for backends that need driving.
    pub const fn graph(&mut self) -> &mut G {
        &mut self.graph
    }

    /// Base volume of a stream, if managed.
    #[must_use]
    pub fn base(&self, id: StreamId) -> Option<f32> {
        self.tracker.base(id)
    }

    /// Ducking on or off (E7). Off lets everything fade back to base and ignores triggers.
    pub const fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Process events and time. Call at about 20 Hz.
    pub fn tick(&mut self, now_ms: u64) -> Vec<Finding> {
        let mut findings = Vec::new();
        for event in self.graph.poll_events() {
            self.handle(event, now_ms, &mut findings);
        }
        let triggers = self.update_speech(now_ms);
        self.update_gains(now_ms, &triggers);
        self.check_readbacks(now_ms, &mut findings);
        findings
    }

    /// Restore every base volume. Call before exit (C3).
    pub fn shutdown(&mut self) {
        let writes = self.tracker.restore_all();
        for w in writes {
            // A stream that is already gone needs no restore.
            let _ = self.graph.set_volume(w.stream, w.volume);
        }
    }

    fn handle(&mut self, event: GraphEvent, now_ms: u64, findings: &mut Vec<Finding>) {
        match event {
            GraphEvent::Added(info) => self.added(&info, now_ms, findings),
            GraphEvent::Removed(id) => self.removed(id),
            GraphEvent::Volume(id, v) => {
                self.tracker.observed(id, v);
            }
            GraphEvent::Level(id, peak) => {
                if self.streams.contains_key(&id) {
                    self.levels.insert(id, peak);
                }
            }
            GraphEvent::Mute(..) | GraphEvent::Reconnected => {}
            GraphEvent::Disconnected => self.disconnected(),
        }
    }

    fn added(&mut self, info: &StreamInfo, now_ms: u64, findings: &mut Vec<Finding>) {
        // Capture streams belong to the talk-target logic, not to ducking.
        if info.direction != Direction::Playback {
            return;
        }
        let class = self.matcher.classify(&info.props);
        let Some(app) = class.app else {
            return; // A9: never touched.
        };
        if !class.also_matched.is_empty() && self.warned_ambiguous.insert(app.clone()) {
            findings.push(Finding::AmbiguousMatch {
                winner: app.clone(),
                also: class.also_matched,
            });
        }
        let gain = self.faders.get(&app).map_or(1.0, |f| f.value(now_ms));
        let write = self.tracker.add_stream(info.id, &app, info.volume, gain);
        self.streams.insert(info.id, Managed { app });
        if let Some(w) = write {
            self.write(w, now_ms);
        }
    }

    fn removed(&mut self, id: StreamId) {
        if self.streams.remove(&id).is_some() {
            self.tracker.remove_stream(id);
        }
        self.levels.remove(&id);
        self.pending.retain(|p| p.stream != id);
        self.mismatches.remove(&id);
        self.gave_up.remove(&id);
    }

    /// The server went away. Every id is dead (C1). Detectors reset so no stale speech ducks.
    fn disconnected(&mut self) {
        let ids: Vec<StreamId> = self.streams.keys().copied().collect();
        for id in ids {
            self.removed(id);
        }
        for d in self.detectors.values_mut() {
            d.reset();
        }
        // Fail safe: whatever the new server shows is at base until a trigger says otherwise.
        self.faders.clear();
    }

    /// Feed each chat's detector with the loudest of its playback streams (A3, E5).
    fn update_speech(&mut self, now_ms: u64) -> HashSet<String> {
        let mut peak: HashMap<&str, f32> = HashMap::new();
        for (id, m) in &self.streams {
            let level = self.levels.get(id).copied().unwrap_or(0.0);
            let p = peak.entry(m.app.as_str()).or_insert(0.0);
            *p = p.max(level);
        }
        let mut triggers = HashSet::new();
        for (app, det) in &mut self.detectors {
            let level = peak.get(app.as_str()).copied().unwrap_or(0.0);
            if det.update(now_ms, level) && !self.paused {
                triggers.insert(app.clone());
            }
        }
        triggers
    }

    fn update_gains(&mut self, now_ms: u64, triggers: &HashSet<String>) {
        let profile = self.profile.engine_profile();
        let (attack, release) = (self.profile.attack_ms, self.profile.release_ms);
        let mut writes = Vec::new();
        for app in &self.apps {
            let target = target_gain(app, &self.apps, &profile, triggers);
            let fader = self
                .faders
                .entry(app.id.clone())
                .or_insert_with(|| Fader::new(1.0));
            fader.set_target(now_ms, target, attack, release);
            writes.extend(self.tracker.apply_gain(&app.id, fader.value(now_ms)));
        }
        for w in writes {
            self.write(w, now_ms);
        }
    }

    fn write(&mut self, w: SetVolume, now_ms: u64) {
        if self.gave_up.contains(&w.stream) {
            return;
        }
        if self.graph.set_volume(w.stream, w.volume).is_ok() {
            // A stream written every tick (mid-fade) keeps its earliest due time, or it would
            // never be checked.
            if let Some(p) = self.pending.iter_mut().find(|p| p.stream == w.stream) {
                p.expected = w.volume;
            } else {
                self.pending.push(Pending {
                    stream: w.stream,
                    expected: w.volume,
                    due_ms: now_ms + READBACK_MS,
                });
            }
        }
    }

    /// Check writes that are due. A mismatch is retried once, then reported (F1). Three in ten
    /// seconds and the engine stops writing to that stream (F2).
    fn check_readbacks(&mut self, now_ms: u64, findings: &mut Vec<Finding>) {
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|p| p.due_ms <= now_ms);
        self.pending = later;
        for p in due {
            let Ok(actual) = self.graph.read_volume(p.stream) else {
                continue;
            };
            if (actual - p.expected).abs() <= TOLERANCE {
                self.mismatches.remove(&p.stream);
                continue;
            }
            let hits = self.mismatches.entry(p.stream).or_default();
            hits.retain(|t| now_ms.saturating_sub(*t) < DRIFT_WINDOW_MS);
            hits.push(now_ms);
            let count = hits.len();
            let Some(app) = self.streams.get(&p.stream).map(|m| m.app.clone()) else {
                continue;
            };
            if count >= GIVE_UP_AFTER {
                self.gave_up.insert(p.stream);
                findings.push(Finding::CannotControl { app, gave_up: true });
            } else {
                if count == 2 {
                    findings.push(Finding::CannotControl {
                        app,
                        gave_up: false,
                    });
                }
                self.write(
                    SetVolume {
                        stream: p.stream,
                        volume: p.expected,
                    },
                    now_ms,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests;
