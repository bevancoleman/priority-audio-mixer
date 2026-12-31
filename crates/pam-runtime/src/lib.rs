//! The driver: owns a [`Graph`], the config and the engine pieces, and turns graph events and the
//! passage of time into volume writes. It reads no clock. The caller passes `now_ms` to
//! [`Runtime::tick`], so every scenario runs as a plain test against `FakeGraph`.

pub mod ipc;
mod state;
mod status;

pub use state::{State, StateError};
/// The name this app's own sounds play under. Streams with it are not programs the user could add,
/// and are never ducked.
pub const OWN_STREAM_NAME: &str = "Priority Audio Mixer";

pub use status::{
    AppStatus, Cues, Detection, Ducking, HotkeyStatus, OtherStream, ProfileInfo, Status,
};

use std::collections::{HashMap, HashSet};

use pam_config::{Action, AppConfig, Config, HotkeyMode, Matcher, ProfileConfig, TalkControl};
use pam_engine::{
    App, Delta, Direction, Effect, Fader, HotkeyStack, Mode, MuteTracker, Role, SetVolume,
    SpeechDetector, SpeechParams, StreamId, VolumeTracker, capture_muted, target_gain,
};
use pam_graph::{Graph, GraphEvent, StreamInfo};

/// Delay between a write and the read that checks it (F1).
const READBACK_MS: u64 = 100;
/// Mismatches inside [`DRIFT_WINDOW_MS`] that make the engine stop fighting a stream (F2).
const GIVE_UP_AFTER: usize = 3;
const DRIFT_WINDOW_MS: u64 = 10_000;
/// A held hotkey whose release never arrives is dropped after this long (D5).
const MAX_HOLD_MS: u64 = 120_000;
/// The same notice is not repeated more often than this.
const NOTICE_EVERY_MS: u64 = 10_000;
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
    /// A talk hotkey targets a chat with no capture stream (D2). Rate limited.
    TargetNotRunning {
        /// The chat that is not running.
        chat: String,
    },
}

/// Something the caller must do outside the audio graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Run the chat's `starttalking` rpc (D1).
    StartTalking(String),
    /// Run the chat's `stoptalking` rpc.
    StopTalking(String),
}

#[derive(Debug)]
struct Managed {
    app: String,
}

#[derive(Debug)]
struct HotkeyDef {
    mode: Mode,
    effect: Effect,
}

/// Writes to one stream that have not been checked yet.
#[derive(Debug)]
struct Pending {
    stream: StreamId,
    /// Recent writes, oldest first. During a fade a new one goes out every tick, and the server
    /// answers a little behind, so any of them is an acceptable reading.
    writes: Vec<f32>,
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
    config: Config,
    last_saved: State,
    recovering_mutes: HashSet<String>,
    base_profile: String,
    hotkeys: HashMap<String, HotkeyDef>,
    stack: HotkeyStack,
    mutes: MuteTracker,
    /// Capture streams of chats that can be muted.
    captures: HashMap<StreamId, Managed>,
    commands: Vec<Command>,
    findings: Vec<Finding>,
    last_notice: HashMap<String, u64>,
    streams: HashMap<StreamId, Managed>,
    /// The gain last said in the log for each app that has audio playing, so the log names an
    /// app that is playing, not every one in the config.
    announced: HashMap<String, f32>,
    levels: HashMap<StreamId, f32>,
    detectors: HashMap<String, SpeechDetector>,
    faders: HashMap<String, Fader>,
    pending: Vec<Pending>,
    mismatches: HashMap<StreamId, Vec<u64>>,
    gave_up: HashSet<StreamId>,
    warned_ambiguous: HashSet<String>,
    /// For each app, the other apps that matched the same stream.
    ambiguous: HashMap<String, Vec<String>>,
    paused: bool,
    /// Chats that were speaking at the last tick, to log changes.
    speaking: HashSet<String>,
    /// The talk target at the last change, to log changes.
    last_target: String,
    /// Every stream the server has shown us, matched or not, as last seen. A config reload
    /// classifies these again, so a new rule takes hold of streams that are already playing.
    known: HashMap<StreamId, StreamInfo>,
}

impl<G: Graph> Runtime<G> {
    /// Start with `config`, which must be valid. Streams already in the graph arrive as
    /// [`GraphEvent::Added`] on the first tick (A1).
    ///
    /// # Panics
    /// If `config.active_profile` names no profile. Validate first.
    #[must_use]
    pub fn new(graph: G, config: &Config) -> Self {
        Self::with_state(graph, config, &State::default())
    }

    /// Start after a crashed run that left `saved` behind (A1, C4). Lowered apps get their base
    /// back when their streams appear, and mutes the old run set are taken over and lifted.
    ///
    /// # Panics
    /// As for [`Runtime::new`].
    #[must_use]
    pub fn with_state(graph: G, config: &Config, saved: &State) -> Self {
        let profile = Self::find_profile(config);
        let apps = Self::apps_of(config);
        let mut rt = Self {
            graph,
            matcher: Matcher::new(config),
            config: config.clone(),
            last_saved: State::default(),
            recovering_mutes: HashSet::new(),
            base_profile: config.active_profile.clone(),
            hotkeys: Self::hotkeys_of(config),
            stack: HotkeyStack::new(),
            mutes: MuteTracker::new(),
            captures: HashMap::new(),
            commands: Vec::new(),
            findings: Vec::new(),
            last_notice: HashMap::new(),
            apps,
            profile,
            tracker: VolumeTracker::new(),
            streams: HashMap::new(),
            announced: HashMap::new(),
            levels: HashMap::new(),
            detectors: HashMap::new(),
            faders: HashMap::new(),
            pending: Vec::new(),
            mismatches: HashMap::new(),
            gave_up: HashSet::new(),
            warned_ambiguous: HashSet::new(),
            ambiguous: HashMap::new(),
            paused: config.paused,
            speaking: HashSet::new(),
            last_target: String::new(),
            known: HashMap::new(),
        };
        for v in &saved.lowered {
            rt.tracker.seed(v);
        }
        rt.recovering_mutes = saved.muted_apps.iter().cloned().collect();
        rt.last_saved = saved.clone();
        rt.rebuild_detectors();
        rt
    }

    /// What a successor needs if this run dies now.
    #[must_use]
    pub fn snapshot(&self) -> State {
        let mut muted_apps: Vec<String> = self
            .captures
            .iter()
            .filter(|(id, _)| self.mutes.is_ours(**id))
            .map(|(_, m)| m.app.clone())
            .collect();
        muted_apps.extend(self.recovering_mutes.iter().cloned());
        muted_apps.sort();
        muted_apps.dedup();
        State {
            version: State::VERSION,
            lowered: self.tracker.lowered_apps(),
            muted_apps,
        }
    }

    /// The state to write to disk, if it changed since the last call. Write it whenever this
    /// returns `Some`, and write an empty one after [`Runtime::shutdown`] (C10).
    pub fn take_state_change(&mut self) -> Option<State> {
        let now = self.snapshot();
        (now != self.last_saved).then(|| {
            self.last_saved = now.clone();
            now
        })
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

    fn hotkeys_of(config: &Config) -> HashMap<String, HotkeyDef> {
        config
            .hotkeys
            .iter()
            .map(|h| {
                let mode = match h.mode {
                    HotkeyMode::Hold => Mode::Hold,
                    HotkeyMode::Toggle => Mode::Toggle,
                };
                let effect = match &h.action {
                    Action::TalkTo { chat, rpc } => Effect::Talk {
                        chat: chat.clone(),
                        rpc: *rpc,
                    },
                    Action::MuteAll => Effect::MuteAll,
                    Action::Profile { profile } => Effect::Profile(profile.clone()),
                };
                (h.id.clone(), HotkeyDef { mode, effect })
            })
            .collect()
    }

    fn rebuild_detectors(&mut self) {
        let p = &self.profile;
        let params = SpeechParams::new(p.speech_start, p.speech_keep, p.speech_min_ms, p.hold_ms);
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

    /// The mixer on or off (E7). Off lets everything fade back to base, ignores triggers and
    /// gives every microphone back, so the app does nothing at all.
    pub fn set_paused(&mut self, paused: bool) {
        if self.paused != paused {
            self.paused = paused;
            self.apply_mutes();
        }
    }

    /// Whether ducking is paused.
    #[must_use]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Start or stop reading the microphone's loudness.
    pub fn watch_microphone(&mut self, on: bool) {
        self.graph.watch_microphone(on);
    }

    /// The loudest the microphone has been since the last call, while it is being watched.
    pub fn microphone_peak(&mut self) -> Option<f32> {
        self.graph.microphone_peak()
    }

    /// The level that starts speech in the profile in effect.
    #[must_use]
    pub const fn speech_start(&self) -> f32 {
        self.profile.speech_start
    }

    /// Whether there is a microphone to record from, or `None` if that could not be told.
    pub fn has_microphone(&mut self) -> Option<bool> {
        self.graph.has_microphone()
    }

    /// Whether the audio server is reachable.
    #[must_use]
    pub fn connected(&self) -> bool {
        self.graph.connected()
    }

    /// The apps that also match the streams of `app`, if it has any streams now.
    #[must_use]
    pub fn also_matched_by(&self, app: &str) -> Vec<String> {
        if self.streams.values().any(|m| m.app == app) {
            self.ambiguous.get(app).cloned().unwrap_or_default()
        } else {
            Vec::new()
        }
    }

    /// The config in force.
    #[must_use]
    pub const fn config(&self) -> &Config {
        &self.config
    }

    /// Playing streams no app claims, grouped by program.
    /// Every stream an app has right now, as `(app id, what it reported)`.
    #[must_use]
    pub fn app_streams(&self) -> Vec<(String, pam_engine::StreamProps)> {
        self.streams
            .iter()
            .filter_map(|(id, m)| Some((m.app.clone(), self.known.get(id)?.props.clone())))
            .collect()
    }

    fn other_streams(&self) -> Vec<OtherStream> {
        /// What tells this program from every other one that plays sound, and the kind of rule
        /// that would pick it out. A binary that is only a runtime many programs share, like
        /// `java` or `wine64-preloader`, says nothing; the stream's name does.
        fn identity(props: &pam_engine::StreamProps) -> Option<(&String, &'static str)> {
            let shared_runtime = props.binary.as_deref().is_some_and(|b| {
                let b = b.to_lowercase();
                (b.contains("wine") && b.contains("preloader"))
                    || ["java", "node", "dotnet", "mono", "electron"].contains(&b.as_str())
                    || b.starts_with("python")
            });
            if let Some(f) = &props.flatpak {
                Some((f, "flatpak"))
            } else if let (Some(b), false) = (&props.binary, shared_runtime) {
                Some((b, "binary"))
            } else if let Some(n) = &props.name {
                Some((n, "name"))
            } else {
                props.binary.as_ref().map(|b| (b, "binary"))
            }
        }

        let mut groups: std::collections::BTreeMap<String, OtherStream> =
            std::collections::BTreeMap::new();
        for info in self.known.values() {
            if info.direction != Direction::Playback
                || self.streams.contains_key(&info.id)
                || info.props.name.as_deref() == Some(OWN_STREAM_NAME)
            {
                continue;
            }
            let props = &info.props;
            let Some((shown, match_by)) = identity(props) else {
                continue;
            };
            // The text-to-speech service shows up once per voice engine. Those are one service.
            let speech = props
                .name
                .as_deref()
                .is_some_and(|n| n.to_lowercase().starts_with("speech-dispatcher"));
            let key = if speech {
                "speech-dispatcher".to_owned()
            } else {
                shown.to_lowercase()
            };
            if self.config.ignored.contains(&key) {
                continue;
            }
            let group = groups.entry(key.clone()).or_insert_with(|| OtherStream {
                key,
                label: if speech {
                    "Text-to-speech (speech-dispatcher)".to_owned()
                } else {
                    props.name.clone().unwrap_or_else(|| shown.clone())
                },
                binary: props.binary.clone(),
                name: props.name.clone(),
                flatpak: props.flatpak.clone(),
                role: props.role.clone(),
                match_by: match_by.to_owned(),
                icon: None,
                streams: 0,
                pids: Vec::new(),
                suggested_role: None,
                reason: None,
            });
            group.streams += 1;
            if let Some(pid) = props.pid.filter(|p| !group.pids.contains(p)) {
                group.pids.push(pid);
            }
            group.icon = group.icon.take().or_else(|| props.icon.clone());
        }
        groups.into_values().collect()
    }

    /// The volume `app` is at when nothing ducks it: the loudest of its streams.
    fn own_volume_of(&self, app: &str) -> Option<f32> {
        self.streams
            .iter()
            .filter(|(_, m)| m.app == app)
            .filter_map(|(id, _)| self.tracker.base(*id))
            .max_by(f32::total_cmp)
    }

    /// Set the own volume of every stream of `app`, as a volume mixer would: a ducked app is
    /// written at that volume lowered, and released to it. Nothing is stored here: the system
    /// remembers a stream's volume. Returns false if the app has no stream.
    pub fn set_volume(&mut self, app: &str, volume: f32, now_ms: u64) -> bool {
        let gain = self.faders.get(app).map_or(1.0, |f| f.value(now_ms));
        let mut ids: Vec<StreamId> = self
            .streams
            .iter()
            .filter(|(_, m)| m.app == app)
            .map(|(id, _)| *id)
            .collect();
        ids.sort();
        for id in &ids {
            if let Some(w) = self.tracker.set_base(*id, volume, gain) {
                self.write(w, now_ms);
            }
        }
        !ids.is_empty()
    }

    /// The volume `app` is at now: the loudest of its streams.
    fn volume_of(&self, app: &str) -> Option<f32> {
        self.streams
            .iter()
            .filter(|(_, m)| m.app == app)
            .filter_map(|(id, _)| Some(self.known.get(id)?.volume))
            .max_by(f32::total_cmp)
    }

    /// A snapshot for clients.
    #[must_use]
    pub fn status(&self, now_ms: u64) -> Status {
        let apps = self
            .config
            .apps
            .iter()
            .map(|a| {
                let (match_by, match_value) = a
                    .simple_rule()
                    .map_or_else(Default::default, |(by, v)| (by.to_owned(), v));
                AppStatus {
                    id: a.id.clone(),
                    label: a.label.clone(),
                    role: a.role,
                    streams: self.streams.values().filter(|m| m.app == a.id).count(),
                    speaking: self.speaking.contains(&a.id),
                    gain: self.faders.get(&a.id).map_or(1.0, |f| f.value(now_ms)),
                    volume: self.volume_of(&a.id),
                    own_volume: self.own_volume_of(&a.id),
                    icon: self
                        .streams
                        .iter()
                        .filter(|(_, m)| m.app == a.id)
                        .filter_map(|(id, _)| self.known.get(id)?.props.icon.clone())
                        .min(),
                    running: self.streams.values().any(|m| m.app == a.id),
                    match_by,
                    match_value,
                    mic: self.mic_state(&a.id).to_owned(),
                }
            })
            .collect();
        Status {
            version: Status::VERSION,
            profile: self.profile.id.clone(),
            talk_target: self.stack.target(&self.profile.default_target).to_owned(),
            default_target: self.profile.default_target.clone(),
            hearing: self.hearing(),
            paused: self.paused,
            profiles: self
                .config
                .profiles
                .iter()
                .map(|p| ProfileInfo {
                    id: p.id.clone(),
                    label: p.label.clone(),
                })
                .collect(),
            priority: self.profile.priority.clone(),
            leave_alone: self.profile.leave_alone.clone(),
            hotkeys: self
                .config
                .hotkeys
                .iter()
                .map(|h| {
                    let (kind, target) = match &h.action {
                        Action::TalkTo { chat, .. } => ("talk-to", chat.clone()),
                        Action::MuteAll => ("mute-all", String::new()),
                        Action::Profile { profile } => ("profile", profile.clone()),
                    };
                    HotkeyStatus {
                        id: h.id.clone(),
                        label: h.label.clone(),
                        trigger: h.trigger.clone(),
                        mode: match h.mode {
                            HotkeyMode::Hold => "hold",
                            HotkeyMode::Toggle => "toggle",
                        }
                        .to_owned(),
                        kind: kind.to_owned(),
                        target,
                        active: self.stack.holds(&h.id),
                        rpc: matches!(h.action, Action::TalkTo { rpc: true, .. }),
                        backend: String::new(),
                        bound: String::new(),
                        fired: false,
                    }
                })
                .collect(),
            others: self.other_streams(),
            ignored: self.config.ignored.clone(),
            cues: Cues {
                enabled: self.config.cues.enabled,
                volume: self.config.cues.volume,
                osd: self.config.cues.osd,
            },
            ducking: Ducking {
                chat: self.profile.duck.chat,
                game: self.profile.duck.game,
                media: self.profile.duck.media,
                attack_ms: self.profile.attack_ms,
                release_ms: self.profile.release_ms,
            },
            detection: Detection {
                start: self.profile.speech_start,
                keep: self.profile.speech_keep,
                min_ms: self.profile.speech_min_ms,
                hold_ms: self.profile.hold_ms,
            },
            apps,
        }
    }

    /// The loudest recent peak of each chat's playback streams, in config order. This is what
    /// the speech detector is fed, so a meter drawn from it shows what the detector sees.
    #[must_use]
    pub fn chat_levels(&self) -> Vec<(String, f32)> {
        self.config
            .apps
            .iter()
            .filter(|a| a.role == pam_config::Role::Chat)
            .map(|a| {
                let loudest = self
                    .streams
                    .iter()
                    .filter(|(_, m)| m.app == a.id)
                    .map(|(id, _)| self.levels.get(id).copied().unwrap_or(0.0))
                    .fold(0.0, f32::max);
                (a.id.clone(), loudest)
            })
            .collect()
    }

    /// Process events and time. Call at about 20 Hz.
    pub fn tick(&mut self, now_ms: u64) -> Vec<Finding> {
        let mut findings = std::mem::take(&mut self.findings);
        for event in self.graph.poll_events() {
            self.handle(event, now_ms, &mut findings);
        }
        let expired = self.stack.expire(now_ms, MAX_HOLD_MS, |k| {
            self.hotkeys.get(k).is_some_and(|d| d.mode == Mode::Hold)
        });
        if !expired.is_empty() {
            self.stack_changed(&expired);
        }
        let mut triggers = self.update_speech(now_ms);
        if self.profile.duck_while_talking && !self.paused {
            triggers.extend(self.stack.talking().map(str::to_owned));
        }
        self.update_gains(now_ms, &triggers);
        self.check_readbacks(now_ms, &mut findings);
        findings.append(&mut self.findings);
        findings
    }

    /// A hotkey went down. Unknown ids are ignored.
    pub fn hotkey_pressed(&mut self, id: &str, now_ms: u64) {
        let Some(def) = self.hotkeys.get(id) else {
            return;
        };
        let Some(delta) = self.stack.press(id, def.mode, &def.effect, now_ms) else {
            return;
        };
        if let Delta::Pushed(entry) = &delta
            && let Effect::Talk { chat, .. } = &entry.effect
            && !self.is_running(chat)
        {
            self.notice(chat, now_ms);
        }
        self.stack_changed(&[delta]);
    }

    /// A hotkey came up.
    pub fn hotkey_released(&mut self, id: &str) {
        let Some(def) = self.hotkeys.get(id) else {
            return;
        };
        if let Some(delta) = self.stack.release(id, def.mode) {
            self.stack_changed(&[delta]);
        }
    }

    /// Treat every held hotkey as released, for example after resume from suspend (C9).
    pub fn release_all_hotkeys(&mut self) {
        let deltas = self.stack.clear();
        self.stack_changed(&deltas);
    }

    /// Switch the base profile. Returns false if no such profile exists.
    pub fn set_profile(&mut self, id: &str) -> bool {
        if !self.config.profiles.iter().any(|p| p.id == id) {
            return false;
        }
        id.clone_into(&mut self.base_profile);
        self.refresh_profile();
        true
    }

    /// Switch to a new config while running (C8). `config` must be valid.
    ///
    /// Everything we lowered or muted goes back to normal first, and held hotkeys are released,
    /// so a rule, role or profile that changed cannot strand a stream. Streams already playing
    /// are then classified again under the new rules. The base profile stays selected if the new
    /// config still has it.
    ///
    /// # Panics
    /// If `config.active_profile` names no profile. Validate first.
    pub fn set_config(&mut self, config: &Config, now_ms: u64) {
        self.release_all_hotkeys();
        for w in self.tracker.restore_all() {
            // A stream that is already gone needs no restore.
            let _ = self.graph.set_volume(w.stream, w.volume);
            if let Some(k) = self.known.get_mut(&w.stream) {
                k.volume = w.volume;
            }
        }
        for id in self.mutes.restore_all() {
            let _ = self.graph.set_mute(id, false);
            if let Some(k) = self.known.get_mut(&id) {
                k.muted = false;
            }
        }
        // An edit to `active_profile` is a request to switch. Otherwise the profile in use stays,
        // unless the edit removed it.
        // Likewise an edit to `paused` is a request, and otherwise the state in use stays.
        if config.paused != self.config.paused {
            self.paused = config.paused;
        }
        let switched = config.active_profile != self.config.active_profile;
        if switched || !config.profiles.iter().any(|p| p.id == self.base_profile) {
            self.base_profile.clone_from(&config.active_profile);
        }
        let mut next = config.clone();
        next.active_profile.clone_from(&self.base_profile);
        self.profile = Self::find_profile(&next);
        self.matcher = Matcher::new(config);
        self.apps = Self::apps_of(config);
        self.hotkeys = Self::hotkeys_of(config);
        self.config = config.clone();
        self.tracker = VolumeTracker::new();
        self.mutes = MuteTracker::new();
        self.streams.clear();
        self.captures.clear();
        let levels = std::mem::take(&mut self.levels);
        self.detectors.clear();
        self.faders.clear();
        self.pending.clear();
        self.mismatches.clear();
        self.gave_up.clear();
        self.speaking.clear();
        self.last_target.clear();
        self.rebuild_detectors();
        let known: Vec<StreamInfo> = self.known.values().cloned().collect();
        let mut findings = Vec::new();
        for info in &known {
            self.added(info, now_ms, &mut findings);
        }
        self.findings.extend(findings);
        // The last level of a stream we still manage carries over: a quiet stream sends no more.
        self.levels = levels
            .into_iter()
            .filter(|(id, _)| self.streams.contains_key(id))
            .collect();
        self.apply_mutes();
    }

    /// Commands the caller must run, oldest first.
    pub fn take_commands(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.commands)
    }

    /// The state of an app's microphone streams, as `AppStatus::mic` says it.
    fn mic_state(&self, app: &str) -> &'static str {
        let mut streams = self
            .captures
            .iter()
            .filter(|(_, m)| m.app == app)
            .map(|(id, _)| *id)
            .peekable();
        if streams.peek().is_none() {
            return "";
        }
        let mut state = "muted";
        for id in streams {
            if !self.mutes.is_muted(id) {
                return "open";
            }
            if self.mutes.muted_by_others(id) {
                state = "muted-other";
            }
        }
        state
    }

    /// Where the microphone is meant to go right now: the held talk-to hotkey's chat, or the
    /// profile's default.
    #[must_use]
    pub fn talk_target(&self) -> &str {
        self.stack.target(&self.profile.default_target)
    }

    /// A chat's place in the priority list of the profile in effect, 0 being the first.
    #[must_use]
    pub fn priority_rank(&self, chat: &str) -> Option<usize> {
        self.profile.priority.iter().position(|c| c == chat)
    }

    /// The chats whose microphone stream is open, in priority order.
    fn hearing(&self) -> Vec<String> {
        self.profile
            .priority
            .iter()
            .filter(|chat| {
                self.captures
                    .iter()
                    .any(|(id, m)| &m.app == *chat && !self.mutes.is_muted(*id))
            })
            .cloned()
            .collect()
    }

    /// Chats that should be hearing the microphone but whose stream someone else has muted: the
    /// app itself, a mixer, or a leftover. Sorted.
    #[must_use]
    pub fn chats_muted_by_others(&self) -> Vec<String> {
        let target = self.stack.target(&self.profile.default_target).to_owned();
        let mute_all = self.stack.mute_all();
        let mut chats: Vec<String> = self
            .captures
            .iter()
            .filter(|(id, m)| {
                self.mutes.muted_by_others(**id) && !self.mic_should_mute(&m.app, &target, mute_all)
            })
            .map(|(_, m)| m.app.clone())
            .collect();
        chats.sort();
        chats.dedup();
        chats
    }

    /// Unmute every microphone stream of `chat`, whoever muted it. Returns how many there were.
    pub fn unmute_chat(&mut self, chat: &str) -> usize {
        let ids: Vec<StreamId> = self
            .captures
            .iter()
            .filter(|(id, m)| m.app == chat && self.mutes.is_muted(**id))
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            let _ = self.graph.set_mute(*id, false);
            self.mutes.observed(*id, false);
        }
        ids.len()
    }

    fn is_running(&self, chat: &str) -> bool {
        self.captures.values().any(|m| m.app == chat)
    }

    fn notice(&mut self, chat: &str, now_ms: u64) {
        let due = self
            .last_notice
            .get(chat)
            .is_none_or(|t| now_ms.saturating_sub(*t) >= NOTICE_EVERY_MS);
        if due {
            self.last_notice.insert(chat.to_owned(), now_ms);
            self.findings.push(Finding::TargetNotRunning {
                chat: chat.to_owned(),
            });
        }
    }

    fn stack_changed(&mut self, deltas: &[Delta]) {
        for d in deltas {
            let (entry, start) = match d {
                Delta::Pushed(e) => (e, true),
                Delta::Popped(e) => (e, false),
            };
            if let Effect::Talk { chat, rpc: true } = &entry.effect {
                self.commands.push(if start {
                    Command::StartTalking(chat.clone())
                } else {
                    Command::StopTalking(chat.clone())
                });
            }
        }
        self.refresh_profile();
        self.apply_mutes();
    }

    /// The profile is the newest profile hotkey's, else the base one (D7).
    fn refresh_profile(&mut self) {
        let want = self.stack.profile().unwrap_or(&self.base_profile);
        if want != self.profile.id
            && let Some(p) = self.config.profiles.iter().find(|p| p.id == want)
        {
            self.profile = p.clone();
            self.rebuild_detectors();
            self.apply_mutes();
        }
    }

    /// Whether `chat`'s capture streams should be muted now: the talk-target rule, except that a
    /// chat the profile leaves alone is not muted just because it is not the target. The "mute
    /// all" key still mutes it, since that is a privacy action.
    fn mic_should_mute(&self, chat: &str, target: &str, mute_all: bool) -> bool {
        if self.paused {
            return false;
        }
        if mute_all {
            return true;
        }
        !self.profile.leave_alone.iter().any(|a| a == chat) && capture_muted(chat, target, false)
    }

    /// The talk target, when it is not there to take the microphone (no capture stream, so not
    /// in a voice channel) and that leaves chats muted with nobody to hear you. `None` while all
    /// is as it should be, paused, or when the mute-all key is the reason.
    #[must_use]
    pub fn missing_target(&self) -> Option<&str> {
        let target = self.stack.target(&self.profile.default_target);
        let muted_for_it = self
            .captures
            .values()
            .any(|m| self.mic_should_mute(&m.app, target, false));
        (!self.paused && !self.stack.mute_all() && !self.is_running(target) && muted_for_it)
            .then_some(target)
    }

    /// Mute and unmute capture streams to match the talk target (rules 1, 4, 5).
    fn apply_mutes(&mut self) {
        let target = self.stack.target(&self.profile.default_target).to_owned();
        if target != self.last_target {
            tracing::info!("talk target is now `{target}`");
            self.last_target.clone_from(&target);
        }
        let mute_all = self.stack.mute_all();
        let mut ids: Vec<(StreamId, bool)> = self
            .captures
            .iter()
            .map(|(id, m)| (*id, self.mic_should_mute(&m.app, &target, mute_all)))
            .collect();
        ids.sort_by_key(|(id, _)| *id);
        for (id, mute) in ids {
            if let Some(write) = self.mutes.want(id, mute) {
                let app = self.captures.get(&id).map_or("?", |m| m.app.as_str());
                tracing::info!(
                    "microphone of `{app}` {}",
                    if write { "muted" } else { "unmuted" }
                );
                // A stream that is gone needs no mute change. Its removal event follows.
                let _ = self.graph.set_mute(id, write);
            }
        }
    }

    /// Restore every base volume. Call before exit (C3).
    pub fn shutdown(&mut self) {
        let writes = self.tracker.restore_all();
        for w in writes {
            // A stream that is already gone needs no restore.
            let _ = self.graph.set_volume(w.stream, w.volume);
        }
        for id in self.mutes.restore_all() {
            let _ = self.graph.set_mute(id, false);
        }
    }

    fn handle(&mut self, event: GraphEvent, now_ms: u64, findings: &mut Vec<Finding>) {
        match event {
            GraphEvent::Added(info) => {
                self.known.insert(info.id, info.clone());
                self.added(&info, now_ms, findings);
            }
            GraphEvent::Removed(id) => {
                self.known.remove(&id);
                self.removed(id);
            }
            GraphEvent::Volume(id, v) => {
                if let Some(k) = self.known.get_mut(&id) {
                    k.volume = v;
                }
                self.tracker.observed(id, v);
            }
            GraphEvent::Level(id, peak) => {
                if self.streams.contains_key(&id) {
                    self.levels.insert(id, peak);
                }
            }
            GraphEvent::Mute(id, muted) => {
                if let Some(k) = self.known.get_mut(&id) {
                    k.muted = muted;
                }
                self.mutes.observed(id, muted);
            }
            GraphEvent::Reconnected => {}
            GraphEvent::Disconnected => self.disconnected(),
        }
    }

    fn added(&mut self, info: &StreamInfo, now_ms: u64, findings: &mut Vec<Finding>) {
        if info.direction == Direction::Capture {
            self.capture_added(info);
            return;
        }
        let class = self.matcher.classify(&info.props);
        let Some(app) = class.app else {
            return; // A9: never touched.
        };
        if !class.also_matched.is_empty() {
            self.ambiguous
                .insert(app.clone(), class.also_matched.clone());
        }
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

    /// Capture streams belong to the talk-target logic, not to ducking. A new one is muted before
    /// this event returns, so it carries no audio unmuted (rule 4).
    fn capture_added(&mut self, info: &StreamInfo) {
        let Some(app) = self.matcher.classify(&info.props).app else {
            return;
        };
        let can_mute = self.config.apps.iter().any(|a| {
            a.id == app
                && a.role == pam_config::Role::Chat
                && a.talk_control.contains(&TalkControl::CaptureMute)
        });
        if !can_mute {
            return;
        }
        if info.muted && self.recovering_mutes.remove(&app) {
            self.mutes.add_stream_ours(info.id);
        } else {
            self.mutes.add_stream(info.id, info.muted);
        }
        self.captures.insert(info.id, Managed { app });
        self.apply_mutes();
    }

    fn removed(&mut self, id: StreamId) {
        if self.captures.remove(&id).is_some() {
            self.mutes.remove_stream(id);
            self.apply_mutes();
        }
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
        self.known.clear();
        let ids: Vec<StreamId> = self.streams.keys().copied().collect();
        for id in ids {
            self.removed(id);
        }
        for d in self.detectors.values_mut() {
            d.reset();
        }
        let capture_ids: Vec<StreamId> = self.captures.keys().copied().collect();
        for id in capture_ids {
            self.captures.remove(&id);
            self.mutes.remove_stream(id);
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
        for app in triggers.difference(&self.speaking) {
            tracing::info!(
                "`{app}` started speaking (level {:.3})",
                peak.get(app.as_str()).copied().unwrap_or(0.0)
            );
        }
        for app in self.speaking.difference(&triggers) {
            tracing::info!("`{app}` stopped speaking");
        }
        self.speaking.clone_from(&triggers);
        triggers
    }

    fn update_gains(&mut self, now_ms: u64, triggers: &HashSet<String>) {
        let profile = self.profile.engine_profile();
        let (attack, release) = (self.profile.attack_ms, self.profile.release_ms);
        let mut writes = Vec::new();
        let playing: HashSet<&str> = self.streams.values().map(|m| m.app.as_str()).collect();
        for app in &self.apps {
            let target = target_gain(app, &self.apps, &profile, triggers);
            let fader = self
                .faders
                .entry(app.id.clone())
                .or_insert_with(|| Fader::new(1.0));
            fader.set_target(now_ms, target, attack, release);
            // Only an app with audio playing is worth a line: a game that is not running is
            // ducked on paper only, and nothing is written for it.
            if playing.contains(app.id.as_str()) {
                let said = self.announced.insert(app.id.clone(), target).unwrap_or(1.0);
                if (said - target).abs() > f32::EPSILON {
                    if target < 1.0 {
                        tracing::info!("`{}` ducked to {:.0}%", app.id, target * 100.0);
                    } else {
                        tracing::info!("`{}` released to full", app.id);
                    }
                }
            } else {
                self.announced.remove(&app.id);
            }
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
                p.writes.push(w.volume);
            } else {
                self.pending.push(Pending {
                    stream: w.stream,
                    writes: vec![w.volume],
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
            let Some(&expected) = p.writes.last() else {
                continue;
            };
            if p.writes.iter().any(|w| (actual - w).abs() <= TOLERANCE) {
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
                        volume: expected,
                    },
                    now_ms,
                );
            }
        }
    }
}

#[cfg(test)]
mod proptests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod lag_tests {
    use super::*;
    use pam_config::Config;
    use pam_engine::StreamProps;
    use pam_graph::fake::FakeGraph;

    const CONFIG: &str = r#"
version = 1
active_profile = "p"
[[apps]]
id = "chat"
label = "Chat"
role = "chat"
match = [{ name = "chat" }]
[[apps]]
id = "music"
label = "Music"
role = "media"
match = [{ name = "music" }]
[[profiles]]
id = "p"
label = "P"
default_target = "chat"
priority = ["chat"]
duck = { chat = 0.35, game = 0.30, media = 0.20 }
"#;

    fn named(n: &str) -> StreamProps {
        StreamProps {
            name: Some(n.into()),
            ..StreamProps::default()
        }
    }

    /// The real server answers a tick late. A fade must neither be mistaken for the user
    /// moving the slider nor be given up on by read-back.
    #[test]
    fn a_fade_on_a_server_that_answers_late_completes_and_keeps_its_base() {
        let mut graph = FakeGraph::new();
        graph.behavior.lag = 2;
        let chat = graph.add_stream(Direction::Playback, named("chat"), 1.0, false);
        let music = graph.add_stream(Direction::Playback, named("music"), 1.0, false);
        let config = Config::from_toml(CONFIG).unwrap();
        let mut rt = Runtime::new(graph, &config);
        let mut now = 0;
        let mut findings = Vec::new();
        let mut run = |rt: &mut Runtime<FakeGraph>, ms: u64| {
            for _ in 0..ms / 50 {
                now += 50;
                findings.extend(rt.tick(now));
            }
        };
        run(&mut rt, 200);
        rt.graph().level(chat, 0.5);
        run(&mut rt, 1000);
        assert!((rt.graph().stream(music).unwrap().volume - 0.2).abs() < 0.02);
        rt.graph().level(chat, 0.0);
        run(&mut rt, 2500);
        assert!(
            (rt.graph().stream(music).unwrap().volume - 1.0).abs() < 0.02,
            "back at full volume, got {}",
            rt.graph().stream(music).unwrap().volume
        );
        assert!((rt.base(music).unwrap() - 1.0).abs() < 0.01);
        assert_eq!(findings, vec![], "no false 'cannot control' finding");
    }
}
