//! One step of the daemon: tick the runtime, run its commands, keep the state file current.
//! Generic over the graph so it runs against `FakeGraph` in tests.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Command as Process,
    sync::{Arc, Mutex, PoisonError},
};

use pam_checks::{AppInput, Backend, HotkeyInput, Inputs, MumbleState, Portal};
use pam_config::{Action, Config, HotkeyMode, TalkControl};
use pam_graph::Graph;
use pam_hotkeys::KeyEvent;
use pam_runtime::{Command, Finding, Runtime};

use crate::{dbus::Request, files, system};

/// What the hotkey backends reported once they had registered. They register in the
/// background, so this starts empty.
pub type Registration = Arc<Mutex<Option<pam_hotkeys::Started>>>;

pub struct Daemon<G: Graph> {
    runtime: Runtime<G>,
    config: Config,
    state_path: Option<PathBuf>,
    /// Where the config file is, or would be. Settings changed over D-Bus are saved there.
    config_path: Option<PathBuf>,
    /// A client asked for levels until this time (milliseconds on the daemon's clock).
    watch_until: Option<u64>,
    /// The same for the log, and the newest line already sent.
    log_watch_until: Option<u64>,
    /// Apps whose program is running, found by looking at the process list now and then.
    running_apps: HashSet<String>,
    running_scan_at: Option<u64>,
    /// What the daemon makes of each unclaimed program, by the key `Status` gives it.
    detections: HashMap<String, crate::detect::Detected>,
    sources: crate::detect::Sources,
    /// App id to the icon its program has, when its streams name none.
    app_icons: HashMap<String, String>,
    /// When each chat's microphone was first seen muted by something else (S15).
    muted_since: HashMap<String, u64>,
    /// The chats whose microphone has been muted by something else for long enough to look into.
    muted_long: Vec<String>,
    /// Whether the microphone level is being read, which it is only while `muted_long` is not
    /// empty.
    mic_watching: bool,
    /// How long the user has been heard speaking while the talk target is missing.
    unheard_ms: u64,
    /// When the warning tone last played, while the target stays missing.
    last_warning_ms: Option<u64>,
    /// The warning tone is wanted now, at this volume.
    warning_due: Option<f32>,
    /// The missing target, once the user has been heard speaking into nothing (S16).
    unreachable: Option<String>,
    /// The microphone's peak at the last look, 0 to 1, while it is being read.
    mic_level: f32,
    /// How long the user has been heard speaking while a chat's microphone was muted.
    heard_ms: u64,
    /// When the microphone level was last read.
    mic_polled_at: u64,
    /// The chats to warn about (S15): muted by something else, and the user is speaking into it.
    muted_mics: Vec<String>,
    /// The setup checks should run now: something time-based changed what they would find.
    checks_due: bool,
    /// The hotkeys changed, so the backends must be registered again.
    hotkeys_due: bool,
    /// Whether there is a microphone at all, as of the last look.
    microphone: Option<bool>,
    /// Where the microphone was meant to go at the last look, to notice when that changes.
    last_target: Option<String>,
    /// The cue to play: the chat's place in the priority list.
    cue_due: Option<usize>,
    /// The message for the on-screen display: who has the microphone now.
    osd_due: Option<String>,
    log_sent: u64,
    log: crate::logbuf::LogBuffer,
    registration: Registration,
    press_seen: HashSet<String>,
    release_seen: HashSet<String>,
    /// Hotkeys that are down right now, and since when.
    held: HashMap<String, std::time::Instant>,
    /// How the last `mumble rpc` went, written by the thread that ran it.
    rpc: Arc<Mutex<Option<Result<(), String>>>>,
    /// Why the config file could not be loaded, while that is so (S12).
    config_error: Option<String>,
    /// The findings last published.
    findings: Vec<pam_checks::Finding>,
}

/// How long a `WatchLevels(true)` lasts without being renewed.
const WATCH_LEASE_MS: u64 = 30_000;

/// How often the process list is read to see which apps are running.
const RUNNING_SCAN_MS: u64 = 2_000;

/// How long a chat's microphone must stay muted by something else before it is reported (S15).
/// How long the user must be heard, while muted, before it is worth a warning.
const MIC_SPEECH_MS: u64 = 600;
/// One reading stands for at most this long, so a stalled daemon does not count a gap as speech.
const MIC_POLL_CAP_MS: u64 = 250;
/// While the user keeps talking with nobody to hear them, the warning tone repeats this often.
const UNHEARD_REPEAT_MS: u64 = 15_000;
const MUTED_MIC_GRACE_MS: u64 = 6_000;
/// How long a held key is given to report its release before the check calls that a fault.
const HELD_GRACE: std::time::Duration = std::time::Duration::from_secs(60);

impl<G: Graph> Daemon<G> {
    /// Start, repairing whatever a crashed run left in the state file (A1, C4).
    pub fn new(graph: G, config: Config, state_path: Option<PathBuf>) -> Self {
        let saved = state_path
            .as_deref()
            .map(files::load_state)
            .unwrap_or_default();
        if !saved.is_empty() {
            tracing::warn!("a previous run left volumes lowered or microphones muted, repairing");
        }
        let runtime = Runtime::with_state(graph, &config, &saved);
        Self {
            runtime,
            config,
            state_path,
            config_path: None,
            watch_until: None,
            log_watch_until: None,
            running_apps: HashSet::new(),
            running_scan_at: None,
            detections: HashMap::new(),
            sources: crate::detect::Sources::find(),
            app_icons: HashMap::new(),
            muted_since: HashMap::new(),
            muted_long: Vec::new(),
            mic_watching: false,
            unheard_ms: 0,
            last_warning_ms: None,
            warning_due: None,
            unreachable: None,
            mic_level: 0.0,
            heard_ms: 0,
            mic_polled_at: 0,
            muted_mics: Vec::new(),
            checks_due: false,
            hotkeys_due: false,
            microphone: None,
            last_target: None,
            cue_due: None,
            osd_due: None,
            log_sent: 0,
            log: crate::logbuf::LogBuffer::default(),
            registration: Registration::default(),
            press_seen: HashSet::new(),
            release_seen: HashSet::new(),
            held: HashMap::new(),
            rpc: Arc::default(),
            config_error: None,
            findings: Vec::new(),
        }
    }

    /// Where the hotkey backends report their registration.
    #[must_use]
    pub fn with_registration(mut self, registration: Registration) -> Self {
        self.registration = registration;
        self
    }

    fn has_rpc(&self, chat: &str) -> bool {
        self.config
            .apps
            .iter()
            .any(|a| a.id == chat && a.talk_control.contains(&TalkControl::MumbleRpc))
    }

    /// Say how each hotkey is registered, what the portal bound, and whether it has fired.
    fn describe_hotkeys(&self, status: &mut pam_runtime::Status) {
        let started = self
            .registration
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for hotkey in &mut status.hotkeys {
            hotkey.fired = self.press_seen.contains(&hotkey.id);
            let backend = if hotkey.trigger.trim().is_empty() {
                "unbound"
            } else if pam_hotkeys::Chord::parse(&hotkey.trigger).is_err() {
                "invalid"
            } else if let Some(s) = started.as_ref() {
                if let Some(bound) = s.portal.iter().find(|b| b.id == hotkey.id) {
                    hotkey.bound.clone_from(&bound.trigger);
                    "portal"
                } else if s.evdev.contains(&hotkey.id) {
                    "evdev"
                } else {
                    "none"
                }
            } else {
                "pending"
            };
            backend.clone_into(&mut hotkey.backend);
        }
    }

    /// The snapshot the setup checks run on.
    fn inputs(
        &self,
        programs: &HashSet<String>,
        keyboards_readable: usize,
        plasma: &[system::PlasmaBinding],
    ) -> Inputs {
        let started = self
            .registration
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let portal = started.as_ref().and_then(|s| {
            if let Some(e) = &s.portal_error {
                Some(Portal::Unavailable(e.to_string()))
            } else if s.portal.is_empty() {
                None
            } else {
                Some(Portal::Ready)
            }
        });
        // Until the backends have registered there is nothing to judge.
        let hotkeys = started.as_ref().map_or_else(Vec::new, |s| {
            self.config
                .hotkeys
                .iter()
                .filter(|h| !h.trigger.is_empty())
                .map(|h| HotkeyInput {
                    id: h.id.clone(),
                    label: h.label.clone(),
                    wanted: h.trigger.clone(),
                    hold: h.mode == HotkeyMode::Hold,
                    backend: if let Some(b) = s.portal.iter().find(|b| b.id == h.id) {
                        Backend::Portal {
                            bound: b.trigger.clone(),
                        }
                    } else if s.evdev.contains(&h.id) {
                        Backend::Evdev
                    } else {
                        Backend::None
                    },
                    press_seen: self.press_seen.contains(&h.id),
                    release_seen: self.release_seen.contains(&h.id),
                    held: self
                        .held
                        .get(&h.id)
                        .is_some_and(|since| since.elapsed() < HELD_GRACE),
                })
                .collect()
        });
        drop(started);

        let rpc_wanted =
            self.config.hotkeys.iter().any(
                |h| matches!(&h.action, Action::TalkTo { chat, rpc: true } if self.has_rpc(chat)),
            );
        let mumble = if !rpc_wanted {
            MumbleState::NotNeeded
        } else if !programs.contains("mumble") {
            MumbleState::NotRunning
        } else {
            match &*self.rpc.lock().unwrap_or_else(PoisonError::into_inner) {
                None => MumbleState::Untested,
                Some(Ok(())) => MumbleState::Works,
                Some(Err(why)) => MumbleState::Fails(why.clone()),
            }
        };
        let apps = self
            .runtime
            .status(0)
            .apps
            .into_iter()
            .map(|a| AppInput {
                also_matched_by: self.runtime.also_matched_by(&a.id),
                id: a.id,
                label: a.label,
                streams: a.streams,
            })
            .collect();
        Inputs {
            audio_server: self.runtime.connected(),
            wireplumber: Some(programs.contains("wireplumber")),
            portal,
            keyboards_readable,
            hotkeys,
            apps,
            mumble,
            config_error: self.config_error.clone(),
            default_microphone: self.microphone,
            other_tools: system::other_tools(programs),
            key_conflicts: self.key_conflicts(plasma),
            unreachable_microphone: self.unreachable.as_ref().and_then(|id| {
                let app = self.config.apps.iter().find(|a| &a.id == id)?;
                Some(pam_checks::MutedMicrophone {
                    id: app.id.clone(),
                    label: app.label.clone(),
                })
            }),
            muted_microphones: self
                .muted_mics
                .iter()
                .filter_map(|id| {
                    let app = self.config.apps.iter().find(|a| &a.id == id)?;
                    Some(pam_checks::MutedMicrophone {
                        id: app.id.clone(),
                        label: app.label.clone(),
                    })
                })
                .collect(),
        }
    }

    /// The hotkeys whose key `plasma` (what other apps hold) also has.
    fn key_conflicts(&self, plasma: &[system::PlasmaBinding]) -> Vec<pam_checks::KeyConflict> {
        let mut found = Vec::new();
        for h in &self.config.hotkeys {
            let Ok(mine) = pam_hotkeys::Chord::parse(&h.trigger) else {
                continue;
            };
            for b in plasma {
                for key in &b.keys {
                    if pam_hotkeys::Chord::parse(key).is_ok_and(|theirs| theirs == mine) {
                        found.push(pam_checks::KeyConflict {
                            hotkey: h.id.clone(),
                            label: h.label.clone(),
                            key: key.clone(),
                            app: b.app.clone(),
                            action: b.action.clone(),
                        });
                    }
                }
            }
        }
        found
    }

    /// Run the setup checks against the machine as it is now.
    pub fn check_now(&self) -> Vec<pam_checks::Finding> {
        let own = self.config.hotkeys.iter().map(|h| h.id.clone()).collect();
        let inputs = self.inputs(
            &system::running_programs(),
            pam_hotkeys::evdev_backend::readable_keyboards(),
            &system::plasma_bindings(&own),
        );
        pam_checks::evaluate(&inputs)
    }

    /// Run the checks and return the findings if they differ from the last ones.
    pub fn refresh_findings(&mut self) -> Option<Vec<pam_checks::Finding>> {
        let now = self.check_now();
        self.record_findings(now)
    }

    /// Keep `now` as the current findings and return it if it differs from the last ones.
    fn record_findings(
        &mut self,
        now: Vec<pam_checks::Finding>,
    ) -> Option<Vec<pam_checks::Finding>> {
        if now == self.findings {
            return None;
        }
        for f in now
            .iter()
            .filter(|f| f.severity >= pam_checks::Severity::Warn && !self.findings.contains(f))
        {
            tracing::warn!("{}: {} ({})", f.id, f.title, f.cause);
        }
        self.findings.clone_from(&now);
        Some(now)
    }

    /// The most severe finding, as a word.
    #[must_use]
    pub fn worst_severity(&self) -> String {
        format!("{:?}", pam_checks::worst(&self.findings)).to_lowercase()
    }

    /// Serve the log from this buffer.
    #[must_use]
    pub fn with_log(mut self, log: crate::logbuf::LogBuffer) -> Self {
        self.log = log;
        self
    }

    /// New log lines to send now, if a client is watching the log.
    pub fn log_to_send(&mut self, now_ms: u64) -> Option<Vec<crate::logbuf::LogLine>> {
        match self.log_watch_until {
            Some(until) if now_ms < until => {
                let lines = self.log.since(self.log_sent, "debug");
                self.log_sent = self.log.last_seq();
                (!lines.is_empty()).then_some(lines)
            }
            Some(_) => {
                self.log_watch_until = None;
                None
            }
            None => None,
        }
    }

    /// The microphone level to send with the chat levels, if a client is watching and there is
    /// a microphone to read.
    #[must_use]
    pub fn mic_level_to_send(&self, now_ms: u64) -> Option<f64> {
        let watching = self.watch_until.is_some_and(|until| now_ms < until);
        (watching && self.mic_watching).then(|| f64::from(self.mic_level))
    }

    /// The chat levels to send now, if a client is watching them.
    pub fn levels_to_send(&mut self, now_ms: u64) -> Option<Vec<(String, f64)>> {
        match self.watch_until {
            Some(until) if now_ms < until => Some(
                self.runtime
                    .chat_levels()
                    .into_iter()
                    .map(|(id, peak)| (id, f64::from(peak)))
                    .collect(),
            ),
            Some(_) => {
                self.watch_until = None;
                None
            }
            None => None,
        }
    }

    /// Save settings changed by clients to this file.
    #[must_use]
    pub fn with_config_path(mut self, path: Option<PathBuf>) -> Self {
        self.config_path = path;
        self
    }

    /// Change the config text with `change`, save it, and switch to it at once. Nothing is
    /// written unless the result is a valid config.
    fn edit_config(
        &mut self,
        now_ms: u64,
        change: impl FnOnce(&str) -> Result<String, pam_config::edit::EditError>,
    ) -> Result<(), String> {
        let path = self
            .config_path
            .clone()
            .ok_or("there is no config location to save to")?;
        let current = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                pam_config::DEFAULT_TOML.to_owned()
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let text = change(&current).map_err(|e| e.to_string())?;
        let config = files::parse_config(&text)?;
        files::write_atomic(&path, text.as_bytes())
            .map_err(|e| format!("{}: {e}", path.display()))?;
        self.adopt(config, now_ms);
        self.save();
        Ok(())
    }

    /// Switch to `config`, and note if the hotkeys need registering again.
    fn adopt(&mut self, config: Config, now_ms: u64) {
        if config.hotkeys != self.config.hotkeys {
            self.hotkeys_due = true;
        }
        self.runtime.set_config(&config, now_ms);
        self.config = config;
    }

    /// Whether the hotkeys changed since the last call: stop the old backends and register the
    /// new plan. Anything held is let go first, so a key that was down does not stay down.
    pub fn take_hotkey_plan(&mut self) -> Option<pam_hotkeys::Plan> {
        if !std::mem::take(&mut self.hotkeys_due) {
            return None;
        }
        let ids: Vec<String> = self.config.hotkeys.iter().map(|h| h.id.clone()).collect();
        for id in ids {
            self.runtime.hotkey_released(&id);
        }
        self.press_seen.clear();
        self.release_seen.clear();
        self.held.clear();
        Some(pam_hotkeys::plan(&self.config))
    }

    /// Process events and time. Call about 20 times a second.
    pub fn step(&mut self, now_ms: u64) {
        // Looking at every process is not free, and an app starting does not need to show
        // sooner than this.
        if self
            .running_scan_at
            .is_none_or(|at| now_ms.saturating_sub(at) >= RUNNING_SCAN_MS)
        {
            self.running_scan_at = Some(now_ms);
            self.note_running_programs(&system::running_programs());
            self.note_detections(Path::new("/proc"), now_ms);
            self.note_muted_microphones(now_ms);
            let microphone = self.runtime.has_microphone();
            if microphone != self.microphone {
                match microphone {
                    Some(true) => tracing::info!("a microphone is available"),
                    Some(false) => tracing::warn!("there is no microphone to record from"),
                    None => {}
                }
                self.microphone = microphone;
            }
        }
        self.note_microphone_speech(now_ms);
        self.note_target();
        for finding in self.runtime.tick(now_ms) {
            log_finding(&finding);
        }
        for command in self.runtime.take_commands() {
            self.run(&command);
        }
        self.save();
    }

    /// The config file changed: load it and switch to it (C8). A file that is broken, or gone,
    /// leaves the running config alone and says why.
    pub fn reload(&mut self, path: &Path, now_ms: u64) {
        let config = match files::load_config(Some(path)) {
            Ok((config, files::Source::File(_))) => config,
            Ok(_) => {
                tracing::warn!("config file is gone, keeping the current config");
                return;
            }
            Err(e) => {
                tracing::error!("config not reloaded, still using the old one:\n{e}");
                self.config_error = Some(e);
                return;
            }
        };
        self.config_error = None;
        if config == self.config {
            return;
        }
        self.adopt(config, now_ms);
        self.save();
        tracing::info!("config reloaded");
    }

    /// What a client sees right now.
    pub fn status(&self, now_ms: u64) -> pam_runtime::Status {
        let mut status = self.runtime.status(now_ms);
        for app in &mut status.apps {
            app.running |= self.running_apps.contains(&app.id);
            // What the stream names, else what the config keeps, else the program's launcher.
            if app.icon.is_none() {
                app.icon = self
                    .config
                    .apps
                    .iter()
                    .find(|a| a.id == app.id)
                    .and_then(|a| a.icon.clone())
                    .or_else(|| self.app_icons.get(&app.id).cloned());
            }
        }
        self.describe_hotkeys(&mut status);
        for other in &mut status.others {
            if let Some(found) = self.detections.get(&other.key) {
                other.suggested_role = found.role.map(str::to_owned);
                other.reason.clone_from(&found.reason);
                if let Some(label) = &found.label {
                    other.label.clone_from(label);
                }
                if other.icon.is_none() {
                    other.icon.clone_from(&found.icon);
                }
            }
        }
        status
    }

    /// Decide which of the unclaimed programs look like games, by looking at their processes
    /// under `proc`.
    /// Change a setting of the microphone beep, in the file and live.
    fn set_cues(&mut self, key: &str, value: &str, now_ms: u64) -> Result<(), String> {
        let result = self.edit_config(now_ms, |text| pam_config::edit::set_cues(text, key, value));
        if let Err(e) = &result {
            tracing::warn!("setting cues.{key} refused: {e}");
        }
        result
    }

    /// Unmute a chat's microphone, whoever muted it. Returns how many streams it unmuted.
    fn unmute_microphone(&mut self, chat: &str) -> Result<u32, String> {
        if !self.config.apps.iter().any(|a| a.id == chat) {
            return Err(format!("there is no app `{chat}`"));
        }
        let n = self.runtime.unmute_chat(chat);
        self.muted_since.remove(chat);
        self.muted_long.retain(|c| c != chat);
        self.muted_mics.retain(|c| c != chat);
        tracing::info!("microphone of `{chat}` unmuted ({n} stream(s))");
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// Remember which chats have had their microphone muted by something else, and since when. A
    /// mute only counts once it has lasted a few seconds: some apps flip it as they go.
    fn note_muted_microphones(&mut self, now_ms: u64) {
        let now = self.runtime.chats_muted_by_others();
        self.muted_since.retain(|chat, _| now.contains(chat));
        for chat in now {
            self.muted_since.entry(chat).or_insert(now_ms);
        }
        let mut long: Vec<String> = self
            .muted_since
            .iter()
            .filter(|(_, since)| now_ms.saturating_sub(**since) >= MUTED_MIC_GRACE_MS)
            .map(|(chat, _)| chat.clone())
            .collect();
        long.sort();
        self.muted_long = long;
        self.report_muted_microphones();
    }

    /// While a chat's microphone is muted by something else, listen to the microphone (and only
    /// then): if the user is speaking into it, nobody hears them and that is worth a warning.
    /// Silence while muted is just somebody who muted themselves.
    fn note_microphone_speech(&mut self, now_ms: u64) {
        // The microphone is read for the warning (a chat muted by something else) and for the
        // meter on the Now page (only while a window is watching levels).
        let muted = !self.muted_long.is_empty();
        // Nobody to take the microphone: the target is not in a voice channel.
        let missing = self.runtime.missing_target().map(str::to_owned);
        let show = self.watch_until.is_some_and(|until| now_ms < until);
        let want = muted || missing.is_some() || show;
        if want != self.mic_watching {
            self.runtime.watch_microphone(want);
            self.mic_watching = want;
            self.heard_ms = 0;
            self.mic_polled_at = now_ms;
        }
        if want {
            let elapsed = now_ms
                .saturating_sub(self.mic_polled_at)
                .min(MIC_POLL_CAP_MS);
            self.mic_polled_at = now_ms;
            let peak = self.runtime.microphone_peak();
            self.mic_level = peak.unwrap_or(0.0);
            let speaking = peak.is_some_and(|p| p > self.runtime.speech_start());
            if muted && speaking {
                self.heard_ms += elapsed;
            }
            if missing.is_some() && speaking {
                self.unheard_ms += elapsed;
                self.warn_if_unheard(now_ms);
            }
        } else {
            self.mic_level = 0.0;
        }
        if missing.is_none() {
            self.unheard_ms = 0;
            self.last_warning_ms = None;
        }
        self.report_unreachable_microphone(missing);
        self.report_muted_microphones();
    }

    /// The user has been speaking for a moment with nobody to hear them: ask for the warning
    /// tone, and again every so often while they keep going.
    fn warn_if_unheard(&mut self, now_ms: u64) {
        let due = self
            .last_warning_ms
            .is_none_or(|t| now_ms.saturating_sub(t) >= UNHEARD_REPEAT_MS);
        if self.unheard_ms >= MIC_SPEECH_MS && due {
            self.last_warning_ms = Some(now_ms);
            self.warning_due = self.config.cues.enabled.then_some(self.config.cues.volume);
        }
    }

    /// The warning tone to play now (its volume), if the user is talking and nobody hears them.
    pub const fn take_warning(&mut self) -> Option<f32> {
        self.warning_due.take()
    }

    /// Settle whether the missing target is reported (S16), and ask for the checks to run when
    /// that changes.
    fn report_unreachable_microphone(&mut self, missing: Option<String>) {
        let reported = missing.filter(|_| self.unheard_ms >= MIC_SPEECH_MS);
        if reported != self.unreachable {
            self.unreachable = reported;
            self.checks_due = true;
        }
    }

    /// Settle which chats are reported, and ask for the checks to run when that changes.
    fn report_muted_microphones(&mut self) {
        let reported = if self.heard_ms >= MIC_SPEECH_MS {
            self.muted_long.clone()
        } else {
            Vec::new()
        };
        if reported != self.muted_mics {
            self.muted_mics = reported;
            self.checks_due = true;
        }
    }

    /// Notice that the microphone's target changed (a talk-to key pressed or let go, or another
    /// profile) and ask for a cue naming the new one. The first look only remembers.
    fn note_target(&mut self) {
        let target = self.runtime.talk_target();
        if self.last_target.as_deref() == Some(target) {
            return;
        }
        let target = target.to_owned();
        let first = self.last_target.replace(target.clone()).is_none();
        if !first && self.config.cues.enabled {
            self.cue_due = self.runtime.priority_rank(&target);
            if self.config.cues.osd {
                let label = self
                    .config
                    .apps
                    .iter()
                    .find(|a| a.id == target)
                    .map_or(target.as_str(), |a| a.label.as_str());
                self.osd_due = Some(format!("Microphone: {label}"));
            }
        }
    }

    /// The text for Plasma's on-screen display, if the microphone's target just changed.
    pub const fn take_osd(&mut self) -> Option<String> {
        self.osd_due.take()
    }

    /// The cue to play now, if the microphone's target just changed: its place in the priority
    /// list and the volume to play it at.
    pub fn take_cue(&mut self) -> Option<(usize, f32)> {
        let rank = self.cue_due.take()?;
        Some((rank, self.config.cues.volume))
    }

    /// Whether something that happened by itself (a mute that has now lasted long enough) means
    /// the setup checks should run, and forget that it did.
    pub fn take_checks_due(&mut self) -> bool {
        std::mem::take(&mut self.checks_due)
    }

    fn note_detections(&mut self, proc: &Path, now_ms: u64) {
        for app in &self.config.apps {
            if !self.app_icons.contains_key(&app.id)
                && let Some(icon) = crate::detect::launcher_icon(app, &self.sources.launchers)
            {
                self.app_icons.insert(app.id.clone(), icon);
            }
        }
        // An app's stream may name no icon (a Proton game), so remember the one its program
        // has. Kept after the program closes, so its card does not lose it.
        // It wins over the launcher found above, which is only a match by name.
        for (app, props) in self.runtime.app_streams() {
            let unsaved = self
                .config
                .apps
                .iter()
                .any(|a| a.id == app && a.icon.is_none());
            if props.icon.is_none()
                && unsaved
                && let Some(icon) = crate::detect::detect(
                    proc,
                    &crate::detect::Program {
                        pid: props.pid,
                        binary: props.binary.as_deref(),
                        flatpak: props.flatpak.as_deref(),
                        role: props.role.as_deref(),
                    },
                    &self.sources,
                )
                .and_then(|d| d.icon)
                && self.app_icons.get(&app) != Some(&icon)
            {
                // An app added before its icon was kept gets it saved now, once, so it still
                // has it when closed and after a restart.
                let saved = self.edit_config(now_ms, |text| {
                    Ok(pam_config::edit::set_app_icon(text, &app, &icon)?
                        .unwrap_or_else(|| text.to_owned()))
                });
                match saved {
                    Ok(()) => tracing::info!("kept the icon `{icon}` with app `{app}`"),
                    Err(e) => tracing::warn!("could not keep the icon for `{app}`: {e}"),
                }
                self.app_icons.insert(app, icon);
            }
        }
        self.detections = self
            .runtime
            .status(now_ms)
            .others
            .iter()
            .filter_map(|o| {
                let look = |pid| {
                    crate::detect::detect(
                        proc,
                        &crate::detect::Program {
                            pid,
                            binary: o.binary.as_deref(),
                            flatpak: o.flatpak.as_deref(),
                            role: o.role.as_deref(),
                        },
                        &self.sources,
                    )
                };
                let found = o
                    .pids
                    .iter()
                    .find_map(|pid| look(Some(*pid)))
                    .or_else(|| look(None))?;
                Some((o.key.clone(), found))
            })
            .collect();
    }

    /// Remember which apps have a program running, from the process names in `programs`.
    fn note_running_programs(&mut self, programs: &HashSet<String>) {
        self.running_apps = pam_config::Matcher::new(&self.config)
            .running_apps(programs)
            .into_iter()
            .collect();
    }

    /// Answer a client's call.
    #[allow(clippy::too_many_lines)] // one arm per request: a dispatcher, not logic
    /// The requests that add, change or remove a hotkey. Anything else is handed back.
    fn hotkey_request(&mut self, request: Request, now_ms: u64) -> Option<Request> {
        match request {
            Request::EditHotkey(id, form, reply) => {
                let result = self.change_hotkey(&form, now_ms, |text, change| {
                    pam_config::edit::edit_hotkey(text, &id, change).map(|t| (t, id.clone()))
                });
                log_hotkey_change("changed", &id, &result);
                let _ = reply.send(result.map(|_| ()));
            }
            Request::AddHotkey(form, reply) => {
                let result = self.change_hotkey(&form, now_ms, pam_config::edit::add_hotkey);
                if let Ok(id) = &result {
                    tracing::info!("hotkey `{id}` added");
                }
                let _ = reply.send(result);
            }
            Request::RemoveHotkey(id, reply) => {
                let result = self
                    .edit_config(now_ms, |text| pam_config::edit::delete_hotkey(text, &id))
                    .inspect(|()| tracing::info!("hotkey `{id}` removed"));
                let _ = reply.send(result);
            }
            other => return Some(other),
        }
        None
    }

    /// Read a hotkey's fields, check its key is one we know, and write the change. `change`
    /// returns the new text and the hotkey's id.
    fn change_hotkey(
        &mut self,
        form: &str,
        now_ms: u64,
        change: impl FnOnce(
            &str,
            &pam_config::edit::HotkeyChange<'_>,
        ) -> Result<(String, String), pam_config::edit::EditError>,
    ) -> Result<String, String> {
        let form: HotkeyForm =
            serde_json::from_str(form).map_err(|e| format!("not a hotkey description: {e}"))?;
        let trigger = form.trigger.trim();
        if !trigger.is_empty() {
            pam_hotkeys::Chord::parse(trigger).map_err(|e| e.to_string())?;
        }
        let change_fields = pam_config::edit::HotkeyChange {
            label: &form.label,
            mode: &form.mode,
            trigger,
            kind: &form.kind,
            target: &form.target,
            rpc: form.rpc,
        };
        let mut id = String::new();
        self.edit_config(now_ms, |text| {
            let (text, found) = change(text, &change_fields)?;
            id = found;
            Ok(text)
        })?;
        Ok(id)
    }

    /// The requests that switch, add, change or remove a profile. Anything else is handed back.
    fn profile_request(&mut self, request: Request, now_ms: u64) -> Option<Request> {
        match request {
            Request::SetProfile(name, reply) => {
                let known = self.config.profiles.iter().any(|p| p.id == name);
                if known {
                    // Saved, so it is still the profile after a restart. Without a config
                    // location it only lasts until then.
                    let saved = self.edit_config(now_ms, |text| {
                        pam_config::edit::set_active_profile(text, &name)
                    });
                    if let Err(e) = saved {
                        tracing::warn!("profile switched but not saved: {e}");
                        self.runtime.set_profile(&name);
                    }
                    tracing::info!("profile is now `{name}`");
                }
                let _ = reply.send(known);
            }
            Request::SetProfileField(profile, key, value, reply) => {
                let result = self.edit_config(now_ms, |text| {
                    pam_config::edit::set_profile_field(text, &profile, &key, &value)
                });
                match &result {
                    Ok(()) => tracing::info!("{profile}.{key} = {value}"),
                    Err(e) => tracing::warn!("setting {profile}.{key} refused: {e}"),
                }
                let _ = reply.send(result);
            }
            Request::AddProfile(name, reply) => {
                let mut id = String::new();
                let result = self
                    .edit_config(now_ms, |text| {
                        let (out, new) = pam_config::edit::add_profile(text, &name)?;
                        id = new;
                        Ok(out)
                    })
                    .map(|()| id);
                log_profile_change("added", &name, &result);
                let _ = reply.send(result);
            }
            Request::CloneProfile(source, name, reply) => {
                let mut id = String::new();
                let result = self
                    .edit_config(now_ms, |text| {
                        let (out, new) = pam_config::edit::clone_profile(text, &source, &name)?;
                        id = new;
                        Ok(out)
                    })
                    .map(|()| id);
                log_profile_change("cloned", &name, &result);
                let _ = reply.send(result);
            }
            Request::RenameProfile(profile, name, reply) => {
                let result = self.edit_config(now_ms, |text| {
                    pam_config::edit::rename_profile(text, &profile, &name)
                });
                log_profile_change("renamed", &profile, &result);
                let _ = reply.send(result);
            }
            Request::DeleteProfile(profile, reply) => {
                let result = self.edit_config(now_ms, |text| {
                    pam_config::edit::delete_profile(text, &profile)
                });
                log_profile_change("deleted", &profile, &result);
                let _ = reply.send(result);
            }
            other => return Some(other),
        }
        None
    }

    /// The requests that add, change or remove an app, or act on a chat's microphone. Anything
    /// else is handed back.
    fn app_request(&mut self, request: Request, now_ms: u64) -> Option<Request> {
        match request {
            Request::AddApp(label, role, binary, name, flatpak, reply) => {
                let mut id = String::new();
                // The icon of the program being added, kept so the card has it when closed.
                let icon = self
                    .status(now_ms)
                    .others
                    .into_iter()
                    .find(|o| {
                        let same =
                            |a: &Option<String>, b: &str| !b.is_empty() && a.as_deref() == Some(b);
                        match o.match_by.as_str() {
                            "flatpak" => same(&o.flatpak, &flatpak),
                            "name" => same(&o.name, &name),
                            _ => same(&o.binary, &binary),
                        }
                    })
                    .and_then(|o| o.icon)
                    .unwrap_or_default();
                let result = self
                    .edit_config(now_ms, |text| {
                        let by = pam_config::edit::Recognise {
                            flatpak: Some(&flatpak),
                            binary: Some(&binary),
                            name: Some(&name),
                            icon: Some(&icon),
                        };
                        let (out, new) = pam_config::edit::add_app(text, &label, &role, &by)?;
                        id = new;
                        Ok(out)
                    })
                    .map(|()| id);
                match &result {
                    Ok(id) => tracing::info!("app `{id}` added as {role}"),
                    Err(e) => tracing::warn!("app `{label}` not added: {e}"),
                }
                let _ = reply.send(result);
            }
            Request::EditApp(app, label, role, binary, name, flatpak, reply) => {
                let result = self.edit_config(now_ms, |text| {
                    let by = pam_config::edit::Recognise {
                        flatpak: Some(&flatpak),
                        binary: Some(&binary),
                        name: Some(&name),
                        icon: None,
                    };
                    let change = pam_config::edit::AppChange {
                        label: Some(label.as_str()).filter(|l| !l.is_empty()),
                        role: Some(role.as_str()).filter(|r| !r.is_empty()),
                        by: (!(flatpak.is_empty() && binary.is_empty() && name.is_empty()))
                            .then_some(by),
                    };
                    pam_config::edit::edit_app(text, &app, &change)
                });
                match &result {
                    Ok(()) => tracing::info!("app `{app}` changed"),
                    Err(e) => tracing::warn!("app `{app}` not changed: {e}"),
                }
                let _ = reply.send(result);
            }
            Request::UnmuteMicrophone(chat, reply) => {
                let _ = reply.send(self.unmute_microphone(&chat));
            }
            Request::RemoveApp(app, reply) => {
                let result =
                    self.edit_config(now_ms, |text| pam_config::edit::delete_app(text, &app));
                match &result {
                    Ok(()) => tracing::info!("app `{app}` removed"),
                    Err(e) => tracing::warn!("app `{app}` not removed: {e}"),
                }
                self.app_icons.remove(&app);
                let _ = reply.send(result);
            }
            other => return Some(other),
        }
        None
    }

    /// The requests that change one setting in the config file. Anything else is handed back.
    fn settings_request(&mut self, request: Request, now_ms: u64) -> Option<Request> {
        match request {
            Request::SetPriority(profile, order, reply) => {
                let result = self.edit_config(now_ms, |text| {
                    pam_config::edit::set_priority(text, &profile, &order)
                });
                log_profile_change("reordered", &profile, &result);
                let _ = reply.send(result);
            }
            Request::Ignore(key, ignore, reply) => {
                let result = self.edit_config(now_ms, |text| {
                    pam_config::edit::set_ignored(text, &key, ignore)
                });
                tracing::info!(
                    "{} `{key}`",
                    if ignore { "ignoring" } else { "listing again" }
                );
                let _ = reply.send(result);
            }
            Request::SetCues(key, value, reply) => {
                let _ = reply.send(self.set_cues(&key, &value, now_ms));
            }
            Request::LeaveAlone(profile, app, leave, reply) => {
                let result = self.edit_config(now_ms, |text| {
                    pam_config::edit::set_leave_alone(text, &profile, &app, leave)
                });
                let what = if leave {
                    "now leaves"
                } else {
                    "no longer leaves"
                };
                match &result {
                    Ok(()) => tracing::info!("profile `{profile}` {what} `{app}` alone"),
                    Err(e) => tracing::warn!("profile `{profile}` not changed for `{app}`: {e}"),
                }
                let _ = reply.send(result);
            }
            Request::SetVolume(app, volume, reply) => {
                #[allow(clippy::cast_possible_truncation)] // a share between 0 and 1
                let result = if !(0.0..=1.0).contains(&volume) {
                    Err(format!("a volume is from 0 to 1, not {volume}"))
                } else if self.runtime.set_volume(&app, volume as f32, now_ms) {
                    Ok(())
                } else {
                    Err(format!("`{app}` is not playing anything"))
                };
                let _ = reply.send(result);
            }
            Request::SetDefaultTarget(profile, chat, reply) => {
                let result = self.edit_config(now_ms, |text| {
                    pam_config::edit::set_default_target(text, &profile, &chat)
                });
                log_profile_change("retargeted", &profile, &result);
                let _ = reply.send(result);
            }
            other => return Some(other),
        }
        None
    }

    pub fn request(&mut self, request: Request, now_ms: u64) {
        let Some(request) = self.settings_request(request, now_ms) else {
            return;
        };
        let Some(request) = self.app_request(request, now_ms) else {
            return;
        };
        let Some(request) = self.profile_request(request, now_ms) else {
            return;
        };
        let Some(request) = self.hotkey_request(request, now_ms) else {
            return;
        };
        match request {
            // Answered by the three methods above.
            Request::SetPriority(..)
            | Request::Ignore(..)
            | Request::SetCues(..)
            | Request::SetDefaultTarget(..)
            | Request::SetVolume(..)
            | Request::LeaveAlone(..)
            | Request::AddApp(..)
            | Request::EditApp(..)
            | Request::RemoveApp(..)
            | Request::UnmuteMicrophone(..)
            | Request::SetProfile(..)
            | Request::SetProfileField(..)
            | Request::AddProfile(..)
            | Request::CloneProfile(..)
            | Request::RenameProfile(..)
            | Request::DeleteProfile(..)
            | Request::EditHotkey(..)
            | Request::AddHotkey(..)
            | Request::RemoveHotkey(..) => {}
            Request::GetState(reply) => {
                let text = serde_json::to_string(&self.status(now_ms)).unwrap_or_default();
                let _ = reply.send(text);
            }
            Request::GetConfig(reply) => {
                let _ = reply.send(toml::to_string(self.runtime.config()).unwrap_or_default());
            }
            Request::GetFindings(reply) => {
                let findings = if self.findings.is_empty() {
                    self.check_now()
                } else {
                    self.findings.clone()
                };
                let _ = reply.send(serde_json::to_string(&findings).unwrap_or_default());
            }
            Request::RunChecks(reply) => {
                // The loop publishes whatever changed right after this request.
                let _ = reply.send(());
            }
            Request::GetLog(after, level, reply) => {
                let lines = self.log.since(after, &level);
                let _ = reply.send(serde_json::to_string(&lines).unwrap_or_default());
            }
            Request::WatchLog(on, reply) => {
                if on {
                    if self.log_watch_until.is_none() {
                        // Start from now: a client reads what came before with `GetLog`.
                        self.log_sent = self.log.last_seq();
                    }
                    self.log_watch_until = Some(now_ms + WATCH_LEASE_MS);
                } else {
                    self.log_watch_until = None;
                }
                let _ = reply.send(());
            }
            Request::WatchLevels(on, reply) => {
                self.watch_until = on.then(|| now_ms + WATCH_LEASE_MS);
                let _ = reply.send(());
            }
            Request::SetPaused(paused, reply) => {
                if self.runtime.is_paused() != paused {
                    tracing::info!("the mixer is {}", if paused { "paused" } else { "resumed" });
                }
                // Saved, so it is the same after a restart. Without a config location it only
                // lasts until then.
                let saved =
                    self.edit_config(now_ms, |text| pam_config::edit::set_paused(text, paused));
                if let Err(e) = saved {
                    tracing::warn!("pause changed but not saved: {e}");
                    self.runtime.set_paused(paused);
                }
                let _ = reply.send(());
            }
        }
    }

    /// A hotkey went down or up.
    pub fn hotkey(&mut self, event: &KeyEvent, now_ms: u64) {
        match event {
            KeyEvent::Pressed(id) => {
                self.press_seen.insert(id.clone());
                self.held.insert(id.clone(), std::time::Instant::now());
                self.runtime.hotkey_pressed(id, now_ms);
            }
            KeyEvent::Released(id) => {
                self.release_seen.insert(id.clone());
                self.held.remove(id);
                self.runtime.hotkey_released(id);
            }
        }
        // Mutes and rpc commands follow the hotkey at once, not on the next tick.
        for command in self.runtime.take_commands() {
            self.run(&command);
        }
        self.save();
    }

    /// Restore every volume and microphone, then leave an empty state file (C3, C10).
    pub fn shutdown(&mut self) {
        self.runtime.shutdown();
        self.save();
    }

    #[cfg(test)]
    pub const fn runtime(&mut self) -> &mut Runtime<G> {
        &mut self.runtime
    }

    fn save(&mut self) {
        let Some(path) = &self.state_path else { return };
        if let Some(state) = self.runtime.take_state_change()
            && let Err(e) = files::save_state(path, &state)
        {
            tracing::warn!("could not write {}: {e}", path.display());
        }
    }

    /// Run `mumble rpc starttalking` and its pair for chats that have that control (D1). The
    /// process is started and left to finish on its own thread, so a slow call never delays
    /// ducking.
    fn run(&self, command: &Command) {
        let (chat, verb) = match command {
            Command::StartTalking(c) => (c, "starttalking"),
            Command::StopTalking(c) => (c, "stoptalking"),
        };
        if !self.has_rpc(chat) {
            return;
        }
        let result = Arc::clone(&self.rpc);
        std::thread::spawn(move || {
            let outcome = match Process::new("mumble").args(["rpc", verb]).status() {
                Ok(s) if s.success() => Ok(()),
                Ok(s) => Err(format!("exited with {s}")),
                Err(e) => Err(e.to_string()),
            };
            if let Err(why) = &outcome {
                tracing::warn!("mumble rpc {verb} failed: {why}");
            }
            *result.lock().unwrap_or_else(PoisonError::into_inner) = Some(outcome);
        });
    }
}

fn log_finding(f: &Finding) {
    match f {
        Finding::AmbiguousMatch { winner, also } => {
            tracing::warn!("a stream matches several apps, using `{winner}` (also: {also:?})");
        }
        Finding::CannotControl { app, gave_up } => {
            if *gave_up {
                tracing::warn!("`{app}` keeps changing its own volume, no longer fighting it");
            } else {
                tracing::warn!("could not control `{app}`'s volume");
            }
        }
        Finding::TargetNotRunning { chat } => tracing::warn!("`{chat}` is not running"),
    }
}

/// What the state file would hold, for tests.
#[cfg(test)]
pub fn snapshot<G: Graph>(d: &Daemon<G>) -> pam_runtime::State {
    d.runtime.snapshot()
}

/// A hotkey's fields as the window sends them.
#[derive(Debug, serde::Deserialize)]
struct HotkeyForm {
    label: String,
    mode: String,
    #[serde(default)]
    trigger: String,
    kind: String,
    #[serde(default)]
    target: String,
    #[serde(default)]
    rpc: bool,
}

fn log_hotkey_change<T>(what: &str, which: &str, result: &Result<T, String>) {
    match result {
        Ok(_) => tracing::info!("hotkey `{which}` {what}"),
        Err(e) => tracing::warn!("hotkey `{which}` not {what}: {e}"),
    }
}

fn log_profile_change<T>(what: &str, which: &str, result: &Result<T, String>) {
    match result {
        Ok(_) => tracing::info!("profile `{which}` {what}"),
        Err(e) => tracing::warn!("profile `{which}` not {what}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pam_engine::{Direction, StreamProps};
    use pam_graph::fake::FakeGraph;
    use pam_runtime::State;

    fn props(binary: &str) -> StreamProps {
        StreamProps {
            binary: Some(binary.into()),
            ..StreamProps::default()
        }
    }

    fn temp_state(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pamd-daemon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("state.json")
    }

    fn config() -> Config {
        files::parse_config(pam_config::DEFAULT_TOML).unwrap()
    }

    /// The default config with the whisper key given F10, which is how someone who uses it has it.
    fn config_with_f10() -> Config {
        let toml = pam_config::DEFAULT_TOML.replacen("trigger = \"\"", "trigger = \"F10\"", 1);
        files::parse_config(&toml).unwrap()
    }

    #[test]
    fn ducking_writes_a_state_file_and_shutdown_empties_it() {
        let path = temp_state("duck");
        let mut graph = FakeGraph::new();
        let mumble = graph.add_stream(
            Direction::Playback,
            StreamProps {
                name: Some("Mumble".into()),
                ..StreamProps::default()
            },
            1.0,
            false,
        );
        let music = graph.add_stream(Direction::Playback, props("spotify"), 1.0, false);
        let mut d = Daemon::new(graph, config(), Some(path.clone()));
        d.step(50);
        d.runtime().graph().level(mumble, 0.5);
        for n in 2..40 {
            d.step(n * 50);
        }
        assert!(d.runtime().graph().stream(music).unwrap().volume < 0.3);
        let on_disk = files::load_state(&path);
        assert_eq!(on_disk.lowered.len(), 1, "music is lowered and recorded");
        assert_eq!(on_disk.lowered[0].app, "music");

        d.shutdown();
        assert!((d.runtime().graph().stream(music).unwrap().volume - 1.0).abs() < 0.01);
        assert!(files::load_state(&path).is_empty(), "C10");
    }

    #[test]
    fn a_hotkey_event_mutes_the_other_chat_at_once_and_release_restores_it() {
        let mut graph = FakeGraph::new();
        let named = |n: &str| StreamProps {
            name: Some(n.into()),
            ..StreamProps::default()
        };
        let discord = graph.add_stream(Direction::Capture, props("discord"), 1.0, false);
        let mumble = graph.add_stream(Direction::Capture, named("Mumble"), 1.0, false);
        let mut d = Daemon::new(graph, config(), None);
        d.step(50);
        // Default target is discord, so mumble's microphone starts muted.
        assert!(d.runtime().graph().stream(mumble).unwrap().muted);
        assert!(!d.runtime().graph().stream(discord).unwrap().muted);

        d.hotkey(&KeyEvent::Pressed("talk-mumble".into()), 100);
        assert!(
            d.runtime().graph().stream(discord).unwrap().muted,
            "no tick needed"
        );
        assert!(!d.runtime().graph().stream(mumble).unwrap().muted);

        d.hotkey(&KeyEvent::Released("talk-mumble".into()), 200);
        assert!(!d.runtime().graph().stream(discord).unwrap().muted);
        assert!(d.runtime().graph().stream(mumble).unwrap().muted);
    }

    #[test]
    fn a_cue_names_the_chat_the_microphone_moves_to_by_its_place_in_the_priority_list() {
        let mut d = Daemon::new(FakeGraph::new(), config(), None);
        d.step(50);
        assert_eq!(d.take_cue(), None, "starting up is not a change");

        let discord = d.runtime().priority_rank("discord").expect("in the list");
        let mumble = d.runtime().priority_rank("mumble").expect("in the list");
        assert_ne!(discord, mumble);

        d.hotkey(&KeyEvent::Pressed("talk-mumble".into()), 100);
        d.step(150);
        assert_eq!(d.take_cue(), Some((mumble, 0.3)));
        assert_eq!(d.take_cue(), None, "once");
        d.step(250);
        assert_eq!(d.take_cue(), None, "nothing changed");

        d.hotkey(&KeyEvent::Released("talk-mumble".into()), 300);
        d.step(350);
        assert_eq!(d.take_cue(), Some((discord, 0.3)), "back to the default");
    }

    #[test]
    fn the_on_screen_message_names_the_chat_the_microphone_moves_to() {
        let mut d = Daemon::new(FakeGraph::new(), config(), None);
        d.step(50);
        assert_eq!(d.take_osd(), None, "starting up is not a change");

        d.hotkey(&KeyEvent::Pressed("talk-mumble".into()), 100);
        d.step(150);
        assert_eq!(d.take_osd().as_deref(), Some("Microphone: Mumble"));
        assert_eq!(d.take_osd(), None, "once");

        d.hotkey(&KeyEvent::Released("talk-mumble".into()), 300);
        d.step(350);
        assert_eq!(
            d.take_osd().as_deref(),
            Some("Microphone: Discord"),
            "back to the default"
        );
    }

    #[test]
    fn no_on_screen_message_when_it_or_the_cues_are_turned_off() {
        let run = |cues: bool, osd: bool| {
            let mut cfg = config();
            cfg.cues.enabled = cues;
            cfg.cues.osd = osd;
            let mut d = Daemon::new(FakeGraph::new(), cfg, None);
            d.step(50);
            d.hotkey(&KeyEvent::Pressed("talk-mumble".into()), 100);
            d.step(150);
            d.take_osd()
        };
        assert!(run(true, true).is_some());
        assert_eq!(run(true, false), None, "osd off");
        assert_eq!(run(false, true), None, "cues off");
    }

    #[test]
    fn no_cue_when_they_are_turned_off() {
        let mut cfg = config();
        cfg.cues.enabled = false;
        let mut d = Daemon::new(FakeGraph::new(), cfg, None);
        d.step(50);
        d.hotkey(&KeyEvent::Pressed("talk-mumble".into()), 100);
        d.step(150);
        assert_eq!(d.take_cue(), None);
    }

    #[test]
    fn speaking_with_nobody_to_hear_you_plays_the_warning_tone_and_reports_it() {
        let mut graph = FakeGraph::new();
        // Only Mumble has a microphone stream. Discord, the target, is not in a voice channel.
        let mumble = graph.add_stream(Direction::Capture, props("mumble"), 1.0, false);
        let mut d = Daemon::new(graph, config(), None);
        d.step(50);
        assert!(d.runtime().graph().stream(mumble).unwrap().muted);
        assert_eq!(d.take_warning(), None);
        let found = |d: &Daemon<FakeGraph>| {
            pam_checks::evaluate(&d.inputs(&HashSet::new(), 0, &[]))
                .into_iter()
                .any(|f| f.id == "S16")
        };

        // Silence: somebody who is not talking. Nothing to say.
        d.runtime().graph().behavior.mic_peak = 0.0;
        for t in (100..3_000).step_by(100) {
            d.step(t);
        }
        assert_eq!(d.take_warning(), None);
        assert!(!found(&d));

        // Talking: a cough is not enough, a sentence is.
        d.runtime().graph().behavior.mic_peak = 0.4;
        for t in (3_000..3_400).step_by(100) {
            d.step(t);
        }
        assert_eq!(d.take_warning(), None, "under a moment of speech");
        for t in (3_400..4_000).step_by(100) {
            d.step(t);
        }
        assert_eq!(d.take_warning(), Some(0.3), "the tone");
        assert!(found(&d), "and the finding");
        assert!(d.take_checks_due());

        // Still talking: not again straight away, but again after a while.
        for t in (4_000..16_000).step_by(100) {
            d.step(t);
        }
        assert_eq!(d.take_warning(), None);
        for t in (16_000..19_500).step_by(100) {
            d.step(t);
        }
        assert_eq!(d.take_warning(), Some(0.3), "a reminder");

        // Discord joins a voice channel: it takes the microphone and the warning clears.
        d.runtime()
            .graph()
            .add_stream(Direction::Capture, props("discord"), 1.0, false);
        d.step(19_700);
        d.step(19_800);
        assert!(!found(&d));
        assert_eq!(d.take_warning(), None);
    }

    #[test]
    fn no_tone_while_paused_or_with_the_cues_turned_off() {
        let build = |cues: bool, paused: bool| {
            let mut graph = FakeGraph::new();
            graph.add_stream(Direction::Capture, props("mumble"), 1.0, false);
            let mut cfg = config();
            cfg.cues.enabled = cues;
            cfg.paused = paused;
            let mut d = Daemon::new(graph, cfg, None);
            d.runtime().graph().behavior.mic_peak = 0.4;
            for t in (50..3_000).step_by(100) {
                d.step(t);
            }
            d
        };
        assert_eq!(build(true, false).take_warning(), Some(0.3), "control");
        assert_eq!(build(false, false).take_warning(), None, "cues off");
        let mut paused = build(true, true);
        assert_eq!(paused.take_warning(), None, "paused: the app does nothing");
        assert!(!paused.runtime().graph().watching_microphone);
    }

    #[test]
    fn pausing_is_saved_and_is_still_there_after_a_restart() {
        let (mut d, file) = saved_rig("paused");
        assert!(!d.status(0).paused);
        ask(&mut d, |r| Request::SetPaused(true, r));
        assert!(d.status(0).paused);
        drop(d);

        let d = restarted(&file);
        assert!(d.status(0).paused, "paused again after a restart");
        let mut d = d;
        ask(&mut d, |r| Request::SetPaused(false, r));
        assert!(!d.status(0).paused);
        drop(d);
        assert!(!restarted(&file).status(0).paused);
    }

    #[test]
    fn a_muted_microphone_is_reported_only_if_the_user_is_heard_speaking_into_it() {
        let mut graph = FakeGraph::new();
        let discord = graph.add_stream(Direction::Capture, props("discord"), 1.0, false);
        let mut d = Daemon::new(graph, config(), None);
        d.step(50);
        let reported = |d: &Daemon<FakeGraph>| d.inputs(&HashSet::new(), 0, &[]).muted_microphones;

        // Discord is the default target, so it should hear. Something else mutes it.
        d.runtime().graph().external_mute(discord, true);
        d.step(100);
        d.note_muted_microphones(100);
        assert!(
            !d.runtime().graph().watching_microphone,
            "nothing is listened to inside the grace: apps flip this as they go"
        );
        d.note_muted_microphones(6_000);
        d.step(6_000);
        assert!(
            !d.runtime().graph().watching_microphone,
            "5.9 s is still inside the grace"
        );
        d.note_muted_microphones(6_200);
        d.step(6_200);
        assert!(
            d.runtime().graph().watching_microphone,
            "now it listens, and only now"
        );

        // Silence: somebody who muted themselves. Nothing to say, however long it goes on.
        d.runtime().graph().behavior.mic_peak = 0.0;
        for t in (6_300..12_000).step_by(100) {
            d.step(t);
        }
        assert_eq!(reported(&d), Vec::new());

        // Speaking into it: nobody hears them.
        d.runtime().graph().behavior.mic_peak = 0.4;
        for t in (12_000..12_500).step_by(100) {
            d.step(t);
        }
        assert_eq!(reported(&d), Vec::new(), "half a second is a cough");
        for t in (12_500..13_000).step_by(100) {
            d.step(t);
        }
        let found = reported(&d);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "discord");
        assert!(
            d.take_checks_due(),
            "the checks are asked to run when the mute becomes news"
        );
        assert!(!d.take_checks_due(), "once");
        let findings = pam_checks::evaluate(&d.inputs(&HashSet::new(), 0, &[]));
        assert!(
            findings
                .iter()
                .any(|f| f.id == "S15" && f.fix == Some(pam_checks::Fix::Unmute("discord".into())))
        );

        // The mute goes away: the warning clears and the microphone is let go of.
        d.runtime().graph().external_mute(discord, false);
        d.step(13_100);
        d.note_muted_microphones(13_100);
        d.step(13_200);
        assert_eq!(reported(&d), Vec::new());
        assert!(!d.runtime().graph().watching_microphone);
    }

    #[test]
    fn the_unmute_button_clears_the_warning_and_lets_go_of_the_microphone() {
        let mut graph = FakeGraph::new();
        let discord = graph.add_stream(Direction::Capture, props("discord"), 1.0, false);
        let mut d = Daemon::new(graph, config(), None);
        d.step(50);
        d.runtime().graph().behavior.mic_peak = 0.4;
        d.runtime().graph().external_mute(discord, true);
        d.step(100);
        d.note_muted_microphones(100);
        d.note_muted_microphones(7_000);
        for t in (7_000..8_000).step_by(100) {
            d.step(t);
        }
        let reported = |d: &Daemon<FakeGraph>| d.inputs(&HashSet::new(), 0, &[]).muted_microphones;
        assert_eq!(reported(&d).len(), 1);

        let n = ask(&mut d, |r| Request::UnmuteMicrophone("discord".into(), r)).unwrap();
        assert_eq!(n, 1);
        assert!(!d.runtime().graph().stream(discord).unwrap().muted);
        assert_eq!(reported(&d), Vec::new());
        d.step(8_100);
        assert!(!d.runtime().graph().watching_microphone);
        assert!(ask(&mut d, |r| Request::UnmuteMicrophone("nope".into(), r)).is_err());
    }

    #[test]
    fn a_state_file_from_a_crashed_run_is_repaired_at_start() {
        let path = temp_state("repair");
        // The dead run left music lowered to 0.2 from 1.0.
        let mut crashed = State::default();
        crashed.lowered.push(pam_engine::AppVolume {
            app: "music".into(),
            base: 1.0,
            last_applied: 0.2,
        });
        files::save_state(&path, &crashed).unwrap();

        let mut graph = FakeGraph::new();
        let music = graph.add_stream(Direction::Playback, props("spotify"), 0.2, false);
        let mut d = Daemon::new(graph, config(), Some(path.clone()));
        for n in 1..10 {
            d.step(n * 50);
        }
        assert!((d.runtime().graph().stream(music).unwrap().volume - 1.0).abs() < 0.01);
        assert!(files::load_state(&path).is_empty(), "A1: file cleared");
        assert!(snapshot(&d).is_empty());
    }

    /// Duck music with a rule that matches `binary`, then reload with rules for `other`.
    fn reload_rig(name: &str) -> (Daemon<FakeGraph>, PathBuf, pam_engine::StreamId) {
        let dir = std::env::temp_dir().join(format!("pamd-reload-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        std::fs::write(&file, pam_config::DEFAULT_TOML).unwrap();
        let mut graph = FakeGraph::new();
        let player = graph.add_stream(Direction::Playback, props("someplayer"), 0.8, false);
        let d = Daemon::new(graph, config(), None);
        (d, file, player)
    }

    #[test]
    fn an_edited_config_file_takes_effect_without_a_restart() {
        let (mut d, file, player) = reload_rig("edit");
        let mumble = d.runtime().graph().add_stream(
            Direction::Playback,
            StreamProps {
                name: Some("Mumble".into()),
                ..StreamProps::default()
            },
            1.0,
            false,
        );
        d.runtime().graph().level(mumble, 0.5);
        let mut now = 0;
        let mut run = |d: &mut Daemon<FakeGraph>, ms: u64| {
            for _ in 0..ms / 50 {
                now += 50;
                d.step(now);
            }
            now
        };
        run(&mut d, 1000);
        let volume = |d: &mut Daemon<FakeGraph>| d.runtime().graph().stream(player).unwrap().volume;
        assert!(
            (volume(&mut d) - 0.8).abs() < 0.01,
            "no rule matches it yet"
        );

        let edited = pam_config::DEFAULT_TOML.replace("spotify|vlc", "someplayer");
        assert_ne!(
            edited,
            pam_config::DEFAULT_TOML,
            "the edit changed the music rule"
        );
        std::fs::write(&file, edited).unwrap();
        let at = run(&mut d, 0);
        d.reload(&file, at);
        run(&mut d, 1000);
        assert!(
            (volume(&mut d) - 0.8 * 0.20).abs() < 0.02,
            "the player is now music, ducked under Mumble"
        );
    }

    #[test]
    fn a_broken_edit_keeps_the_running_config() {
        let (mut d, file, _) = reload_rig("broken");
        let before = d.config.clone();
        std::fs::write(&file, "version = 1\nactive_profile = \n").unwrap();
        d.reload(&file, 100);
        assert_eq!(d.config, before);
    }

    #[test]
    fn a_deleted_config_file_keeps_the_running_config() {
        let (mut d, file, _) = reload_rig("deleted");
        let before = d.config.clone();
        std::fs::remove_file(&file).unwrap();
        d.reload(&file, 100);
        assert_eq!(d.config, before);
    }

    fn saved_rig(name: &str) -> (Daemon<FakeGraph>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pamd-save-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        std::fs::write(&file, pam_config::DEFAULT_TOML).unwrap();
        let d = Daemon::new(FakeGraph::new(), config(), None).with_config_path(Some(file.clone()));
        (d, file)
    }

    fn set_field(d: &mut Daemon<FakeGraph>, key: &str, value: &str) -> Result<(), String> {
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        d.request(
            Request::SetProfileField("ops".into(), key.into(), value.into(), tx),
            0,
        );
        rx.try_recv().expect("answered at once")
    }

    #[test]
    fn a_setting_changed_by_a_client_is_saved_keeps_comments_and_applies_at_once() {
        let (mut d, file) = saved_rig("field");
        set_field(&mut d, "speech_start", "0.9").unwrap();

        let text = std::fs::read_to_string(&file).unwrap();
        for line in pam_config::DEFAULT_TOML.lines().filter(|l| l.contains('#')) {
            assert!(text.contains(line), "lost: {line}");
        }
        assert!(text.contains("speech_start = 0.9"), "{text}");
        assert!(
            (d.config.profiles[0].speech_start - 0.9).abs() < f32::EPSILON,
            "the running config follows"
        );

        // And it acts: 0.5 is speech at the old level but not at 0.9.
        let mumble = d.runtime().graph().add_stream(
            Direction::Playback,
            StreamProps {
                name: Some("Mumble".into()),
                ..StreamProps::default()
            },
            1.0,
            false,
        );
        let music =
            d.runtime()
                .graph()
                .add_stream(Direction::Playback, props("spotify"), 1.0, false);
        d.runtime().graph().level(mumble, 0.5);
        for n in 1..=40 {
            d.step(n * 50);
        }
        let volume = d.runtime().graph().stream(music).unwrap().volume;
        assert!(
            (volume - 1.0).abs() < 0.01,
            "0.5 is below the new start level"
        );
    }

    #[test]
    fn log_lines_are_served_on_request_and_pushed_only_while_watched() {
        let log = crate::logbuf::LogBuffer::default();
        let (d, _) = saved_rig("log");
        let mut d = d.with_log(log.clone());
        log.push(1, "INFO", "before".into());
        assert!(d.log_to_send(0).is_none(), "nobody asked");

        let (tx, mut rx) = tokio::sync::oneshot::channel();
        d.request(Request::GetLog(0, "info".into(), tx), 0);
        let backlog: serde_json::Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
        assert_eq!(backlog[0]["text"], "before");

        let watch = |d: &mut Daemon<FakeGraph>, on, now| {
            let (tx, mut rx) = tokio::sync::oneshot::channel();
            d.request(Request::WatchLog(on, tx), now);
            rx.try_recv().unwrap();
        };
        watch(&mut d, true, 1_000);
        assert!(
            d.log_to_send(1_050).is_none(),
            "the backlog is not sent again"
        );
        log.push(2, "WARN", "after".into());
        let sent = d.log_to_send(1_100).expect("a new line");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].text, "after");
        assert!(d.log_to_send(1_150).is_none(), "each line is sent once");

        log.push(3, "INFO", "late".into());
        assert!(d.log_to_send(31_001).is_none(), "the lease ran out");
        watch(&mut d, true, 40_000);
        watch(&mut d, false, 40_100);
        log.push(4, "INFO", "unseen".into());
        assert!(d.log_to_send(40_200).is_none(), "stopped on request");
    }

    #[test]
    fn a_refused_setting_leaves_the_file_exactly_as_it_was() {
        let (mut d, file) = saved_rig("refused");
        let before = std::fs::read(&file).unwrap();
        for (key, value) in [
            ("speech_keep", "0.9"),
            ("speech_start", "loud"),
            ("colour", "1"),
        ] {
            assert!(set_field(&mut d, key, value).is_err(), "{key}");
        }
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    fn ask<T>(
        d: &mut Daemon<FakeGraph>,
        make: impl FnOnce(tokio::sync::oneshot::Sender<T>) -> Request,
    ) -> T {
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        d.request(make(tx), 0);
        rx.try_recv().expect("answered at once")
    }

    #[test]
    fn profiles_are_added_cloned_renamed_and_deleted_and_each_change_is_saved() {
        let (mut d, file) = saved_rig("profiles");
        let saved =
            |file: &PathBuf| files::parse_config(&std::fs::read_to_string(file).unwrap()).unwrap();

        let added = ask(&mut d, |r| Request::AddProfile("Night raid".into(), r)).unwrap();
        assert_eq!(added, "night-raid");
        let cloned = ask(&mut d, |r| {
            Request::CloneProfile("ops".into(), "Ops but quiet".into(), r)
        })
        .unwrap();
        assert_eq!(cloned, "ops-but-quiet");
        ask(&mut d, |r| {
            Request::RenameProfile(cloned.clone(), "Quiet ops".into(), r)
        })
        .unwrap();
        let ids: Vec<_> = saved(&file).profiles.iter().map(|p| p.id.clone()).collect();
        assert_eq!(ids, ["ops", "casual", "night-raid", "ops-but-quiet"]);
        assert_eq!(
            d.config.profiles.len(),
            4,
            "the running daemon sees them at once"
        );
        assert_eq!(d.config.profiles[3].label, "Quiet ops");

        // Deleting the one in use moves to another and saves that too.
        assert!(ask(&mut d, |r| Request::SetProfile("night-raid".into(), r)));
        ask(&mut d, |r| Request::DeleteProfile("night-raid".into(), r)).unwrap();
        assert_eq!(d.status(0).profile, "ops");
        let c = saved(&file);
        assert_eq!(c.active_profile, "ops");
        assert_eq!(c.profiles.len(), 3);
    }

    #[test]
    fn an_app_removed_over_dbus_is_gone_from_the_file_and_at_once_but_not_while_in_use() {
        let (mut d, file) = saved_rig("remove-app");
        ask(&mut d, |r| Request::RemoveApp("music".into(), r)).unwrap();
        let c = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(c.apps.iter().all(|a| a.id != "music"));
        assert!(
            d.status(0).apps.iter().all(|a| a.id != "music"),
            "live, without a restart"
        );

        // An app a hotkey talks to is not removable, and nothing is written for a refusal.
        let before = std::fs::read(&file).unwrap();
        let err = ask(&mut d, |r| Request::RemoveApp("mumble".into(), r)).unwrap_err();
        assert!(err.contains("hotkey"), "{err}");
        assert!(ask(&mut d, |r| Request::RemoveApp("nope".into(), r)).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn an_app_edited_over_dbus_is_saved_and_live_and_a_refusal_writes_nothing() {
        let (mut d, file) = saved_rig("edit-app");
        let edit = |d: &mut Daemon<FakeGraph>, id: &str, label: &str, role: &str, binary: &str| {
            ask(d, |r| {
                Request::EditApp(
                    id.into(),
                    label.into(),
                    role.into(),
                    binary.into(),
                    String::new(),
                    String::new(),
                    r,
                )
            })
        };
        edit(&mut d, "music", "Tunes", "game", "tunes").unwrap();
        let c = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let a = c.apps.iter().find(|a| a.id == "music").unwrap();
        assert_eq!(a.label, "Tunes");
        assert_eq!(a.role, pam_config::Role::Game);
        assert_eq!(a.simple_rule(), Some(("binary", "tunes".to_owned())));
        let live = d
            .status(0)
            .apps
            .into_iter()
            .find(|a| a.id == "music")
            .unwrap();
        assert_eq!(
            (
                live.label.as_str(),
                live.match_by.as_str(),
                live.match_value.as_str()
            ),
            ("Tunes", "binary", "tunes"),
            "live, without a restart"
        );

        // Empty label and role and no rule: nothing to change, nothing breaks.
        edit(&mut d, "music", "", "", "").unwrap();
        let before = std::fs::read(&file).unwrap();
        let err = edit(&mut d, "mumble", "", "media", "").unwrap_err();
        assert!(err.contains("hotkey"), "{err}");
        assert!(edit(&mut d, "nope", "X", "", "").is_err());
        assert!(edit(&mut d, "music", "", "boss", "").is_err());
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn an_app_added_over_dbus_is_saved_and_takes_over_its_streams_at_once() {
        let (mut d, file) = saved_rig("add-app");
        let id = ask(&mut d, |r| {
            Request::AddApp(
                "Steam".into(),
                "game".into(),
                "steam".into(),
                String::new(),
                String::new(),
                r,
            )
        })
        .unwrap();
        assert_eq!(id, "steam");
        let c = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(c.apps.iter().any(|a| a.id == "steam"));
        assert!(
            d.status(0).apps.iter().any(|a| a.id == "steam"),
            "live, without a restart"
        );

        let before = std::fs::read(&file).unwrap();
        assert!(
            ask(&mut d, |r| {
                Request::AddApp(
                    "X".into(),
                    "boss".into(),
                    "x".into(),
                    String::new(),
                    String::new(),
                    r,
                )
            })
            .is_err()
        );
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn a_steam_game_among_the_unclaimed_programs_is_suggested_with_its_name() {
        let (mut d, _) = saved_rig("detect");
        let root = std::env::temp_dir().join(format!("pamd-daemon-detect-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let pid = 4_000_000_000_u32;
        std::fs::create_dir_all(root.join("proc").join(pid.to_string())).unwrap();
        std::fs::write(
            root.join("proc").join(pid.to_string()).join("environ"),
            "SteamAppId=553850\0HOME=/x",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("steamapps")).unwrap();
        std::fs::write(
            root.join("steamapps/appmanifest_553850.acf"),
            "\"AppState\"\n{\n\t\"name\"\t\t\"HELLDIVERS 2\"\n}\n",
        )
        .unwrap();
        d.sources.steam = vec![root.join("steamapps")];
        d.runtime().graph().add_stream(
            Direction::Playback,
            StreamProps {
                binary: Some("helldivers2".into()),
                name: Some("helldivers2".into()),
                pid: Some(pid),
                ..StreamProps::default()
            },
            1.0,
            false,
        );
        d.runtime().graph().add_stream(
            Direction::Playback,
            StreamProps {
                binary: Some("firefox".into()),
                ..StreamProps::default()
            },
            1.0,
            false,
        );
        d.step(50);
        d.note_detections(&root.join("proc"), 50);

        let others = d.status(50).others;
        let game = others.iter().find(|o| o.key == "helldivers2").unwrap();
        assert_eq!(game.suggested_role.as_deref(), Some("game"));
        assert_eq!(game.reason.as_deref(), Some("launched by Steam"));
        assert_eq!(game.label, "HELLDIVERS 2", "named from Steam's manifest");
        let browser = others.iter().find(|o| o.key == "firefox").unwrap();
        assert_eq!(
            browser.suggested_role, None,
            "nothing says a browser is a game"
        );
    }

    #[test]
    fn a_steam_games_icon_is_kept_in_its_config_entry_so_it_survives_closing_the_game() {
        let (mut d, file) = saved_rig("icon-kept");
        let root = std::env::temp_dir().join(format!("pamd-daemon-icon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let pid = 4_000_000_001_u32;
        std::fs::create_dir_all(root.join("proc").join(pid.to_string())).unwrap();
        std::fs::write(
            root.join("proc").join(pid.to_string()).join("environ"),
            "SteamAppId=1962700\0",
        )
        .unwrap();
        let stream = StreamProps {
            binary: Some("wine64-preloader".into()),
            name: Some("Subnautica 2".into()),
            pid: Some(pid),
            ..StreamProps::default()
        };
        d.runtime()
            .graph()
            .add_stream(Direction::Playback, stream, 1.0, false);
        d.step(50);

        // Added by a client that never saw the game's icon (as an older version did).
        ask(&mut d, |r| {
            Request::AddApp(
                "Subnautica 2".into(),
                "game".into(),
                String::new(),
                "Subnautica 2".into(),
                String::new(),
                r,
            )
        })
        .unwrap();
        let text = || std::fs::read_to_string(&file).unwrap();
        assert!(!text().contains("steam_icon"), "nothing knew it yet");

        // A launcher with the game's name, and not whatever this machine has installed.
        d.sources.launchers = vec![crate::detect::Launcher {
            name: "subnautica 2".into(),
            icon: "from-a-launcher".into(),
            ..crate::detect::Launcher::default()
        }];

        // The next look at its process finds the icon and keeps it, once.
        d.step(100);
        d.note_detections(&root.join("proc"), 100);
        assert_eq!(
            text().matches("steam_icon_1962700").count(),
            1,
            "{}",
            text()
        );
        d.note_detections(&root.join("proc"), 200);
        assert_eq!(
            text().matches("steam_icon_1962700").count(),
            1,
            "not written again"
        );
        let c = files::parse_config(&text()).unwrap();
        let app = c.apps.iter().find(|a| a.id == "subnautica-2").unwrap();
        assert_eq!(app.icon.as_deref(), Some("steam_icon_1962700"));
        assert_eq!(
            d.status(300)
                .apps
                .iter()
                .find(|a| a.id == "subnautica-2")
                .unwrap()
                .icon
                .as_deref(),
            Some("steam_icon_1962700")
        );
    }

    #[test]
    fn an_app_with_no_stream_shows_as_running_when_its_program_is() {
        let (mut d, _) = saved_rig("running");
        let programs = ["mumble".to_owned()].into_iter().collect();
        d.note_running_programs(&programs);
        let status = d.status(0);
        let running = |id: &str| status.apps.iter().find(|a| a.id == id).unwrap().running;
        assert!(running("mumble"));
        assert!(!running("discord"));
        assert_eq!(
            status
                .apps
                .iter()
                .find(|a| a.id == "mumble")
                .unwrap()
                .streams,
            0,
            "running, with nothing playing"
        );
    }

    /// A daemon started the way `pamd` starts: from whatever is in the config file.
    fn restarted(file: &Path) -> Daemon<FakeGraph> {
        let config = files::parse_config(&std::fs::read_to_string(file).unwrap()).unwrap();
        Daemon::new(FakeGraph::new(), config, None).with_config_path(Some(file.to_owned()))
    }

    #[test]
    fn the_profile_and_the_priority_order_are_the_same_after_a_restart() {
        let (mut d, file) = saved_rig("restart");
        assert_eq!(d.status(0).profile, "ops");
        assert_eq!(d.status(0).priority, ["mumble", "discord"]);

        // What the window does when a profile is picked, and when a chat is moved.
        assert!(ask(&mut d, |r| Request::SetProfile("casual".into(), r)));
        let order = vec!["discord".to_owned(), "mumble".to_owned()];
        ask(&mut d, |r| {
            Request::SetPriority("casual".into(), order.clone(), r)
        })
        .unwrap();
        ask(&mut d, |r| {
            Request::SetDefaultTarget("casual".into(), "mumble".into(), r)
        })
        .unwrap();
        ask(&mut d, |r| {
            Request::SetProfileField("casual".into(), "duck.game".into(), "0.25".into(), r)
        })
        .unwrap();
        drop(d);

        let d = restarted(&file);
        let s = d.status(0);
        assert_eq!(s.profile, "casual", "the profile picked is the one in use");
        assert_eq!(s.priority, order, "the order the chats were moved to");
        assert_eq!(s.talk_target, "mumble");
        assert!((s.ducking.game - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn leaving_an_app_alone_is_saved_for_that_profile_only_and_survives_a_restart() {
        let (mut d, file) = saved_rig("leave-alone");
        assert_eq!(d.status(0).leave_alone, Vec::<String>::new());
        ask(&mut d, |r| {
            Request::LeaveAlone("ops".into(), "music".into(), true, r)
        })
        .unwrap();
        assert_eq!(d.status(0).leave_alone, ["music"]);
        // A name that is not an app is refused and changes nothing.
        assert!(
            ask(&mut d, |r| Request::LeaveAlone(
                "ops".into(),
                "ghost".into(),
                true,
                r
            ))
            .is_err()
        );
        assert!(
            ask(&mut d, |r| Request::LeaveAlone(
                "nope".into(),
                "music".into(),
                true,
                r
            ))
            .is_err()
        );
        drop(d);

        let mut d = restarted(&file);
        assert_eq!(d.status(0).leave_alone, ["music"], "kept");
        // Another profile does not leave it alone.
        assert!(ask(&mut d, |r| Request::SetProfile("casual".into(), r)));
        assert_eq!(d.status(0).leave_alone, Vec::<String>::new());
        assert!(ask(&mut d, |r| Request::SetProfile("ops".into(), r)));
        ask(&mut d, |r| {
            Request::LeaveAlone("ops".into(), "music".into(), false, r)
        })
        .unwrap();
        assert_eq!(d.status(0).leave_alone, Vec::<String>::new());
    }

    #[test]
    fn another_profiles_order_is_kept_apart_from_the_one_in_use() {
        let (mut d, file) = saved_rig("restart-other");
        let order = vec!["discord".to_owned(), "mumble".to_owned()];
        ask(&mut d, |r| {
            Request::SetPriority("ops".into(), order.clone(), r)
        })
        .unwrap();
        drop(d);
        let d = restarted(&file);
        let cfg = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            cfg.profiles
                .iter()
                .find(|p| p.id == "ops")
                .unwrap()
                .priority,
            order
        );
        let original = files::parse_config(pam_config::DEFAULT_TOML).unwrap();
        let casual = |c: &Config| {
            c.profiles
                .iter()
                .find(|p| p.id == "casual")
                .unwrap()
                .priority
                .clone()
        };
        assert_eq!(casual(&cfg), casual(&original), "casual was not touched");
        assert_eq!(d.status(0).priority, order);
    }

    fn form(label: &str, trigger: &str, kind: &str, target: &str) -> String {
        serde_json::json!({
            "label": label, "mode": "hold", "trigger": trigger,
            "kind": kind, "target": target, "rpc": true,
        })
        .to_string()
    }

    #[test]
    fn editing_a_hotkey_saves_it_and_asks_for_the_keys_to_be_registered_again() {
        let (mut d, file) = saved_rig("hotkey-edit");
        assert!(d.take_hotkey_plan().is_none(), "nothing changed yet");
        d.press_seen.insert("talk-mumble".into());

        ask(&mut d, |r| {
            Request::EditHotkey(
                "talk-mumble".into(),
                form("Talk to Discord", "Ctrl+F9", "talk-to", "discord"),
                r,
            )
        })
        .unwrap();
        let c = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let h = c.hotkeys.iter().find(|h| h.id == "talk-mumble").unwrap();
        assert_eq!(
            (h.label.as_str(), h.trigger.as_str()),
            ("Talk to Discord", "Ctrl+F9")
        );

        let plan = d
            .take_hotkey_plan()
            .expect("the keys must be registered again");
        assert!(
            plan.hotkeys
                .iter()
                .any(|p| p.id == "talk-mumble" && p.trigger == "Ctrl+F9")
        );
        assert!(d.take_hotkey_plan().is_none(), "once");
        assert!(d.press_seen.is_empty(), "a new key has not been proven yet");

        // A change that is not about hotkeys does not touch them.
        ask(&mut d, |r| {
            Request::SetCues("volume".into(), "0.5".into(), r)
        })
        .unwrap();
        assert!(d.take_hotkey_plan().is_none());
    }

    #[test]
    fn a_key_that_is_not_a_key_and_a_hotkey_that_is_not_there_are_refused_and_change_nothing() {
        let (mut d, file) = saved_rig("hotkey-refuse");
        let before = std::fs::read(&file).unwrap();
        for (id, f) in [
            (
                "talk-mumble",
                form("x", "Hyper+Banana", "talk-to", "discord"),
            ),
            ("nope", form("x", "F9", "talk-to", "discord")),
            ("talk-mumble", form("x", "F9", "talk-to", "ghost")),
            ("talk-mumble", "not json".to_owned()),
        ] {
            assert!(
                ask(&mut d, |r| Request::EditHotkey(id.into(), f.clone(), r)).is_err(),
                "{id} {f}"
            );
        }
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(d.take_hotkey_plan().is_none());
    }

    #[test]
    fn hotkeys_are_added_and_removed_and_a_key_may_be_left_unbound() {
        let (mut d, file) = saved_rig("hotkey-add");
        let id = ask(&mut d, |r| {
            Request::AddHotkey(form("Talk to Discord", "", "talk-to", "discord"), r)
        })
        .unwrap();
        assert_eq!(id, "talk-to-discord");
        assert!(d.take_hotkey_plan().unwrap().unbound.contains(&id));
        let c = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(c.hotkeys.len(), 4);

        ask(&mut d, |r| Request::RemoveHotkey(id.clone(), r)).unwrap();
        assert!(d.take_hotkey_plan().is_some());
        assert!(ask(&mut d, |r| Request::RemoveHotkey(id.clone(), r)).is_err());
    }

    #[test]
    fn the_status_says_how_each_hotkey_is_registered() {
        let mut d = Daemon::new(FakeGraph::new(), config_with_f10(), None);
        let backends = |d: &Daemon<FakeGraph>| -> Vec<(String, String, String)> {
            d.status(0)
                .hotkeys
                .iter()
                .map(|h| (h.id.clone(), h.backend.clone(), h.bound.clone()))
                .collect()
        };
        assert_eq!(backends(&d)[0].1, "pending", "not registered yet");
        registered(&d, &[("talk-mumble", "F9 (Plasma)")], &["whisper-mumble"]);
        let b = backends(&d);
        assert_eq!(
            b[0],
            ("talk-mumble".into(), "portal".into(), "F9 (Plasma)".into())
        );
        assert_eq!(b[1].1, "evdev");
        assert_eq!(b[2].1, "unbound", "the casual-mode key has no key yet");
        assert!(!d.status(0).hotkeys[0].fired);
        d.press_seen.insert("talk-mumble".into());
        assert!(d.status(0).hotkeys[0].fired);
    }

    #[test]
    fn no_microphone_at_all_is_reported_as_s13() {
        let mut d = Daemon::new(FakeGraph::new(), config(), None);
        d.runtime().graph().behavior.microphone = Some(false);
        d.step(5_000);
        let findings = pam_checks::evaluate(&d.inputs(&HashSet::new(), 0, &[]));
        assert!(findings.iter().any(|f| f.id == "S13"), "{findings:?}");

        d.runtime().graph().behavior.microphone = Some(true);
        d.step(10_000);
        let findings = pam_checks::evaluate(&d.inputs(&HashSet::new(), 0, &[]));
        assert!(
            !findings
                .iter()
                .any(|f| f.id == "S13" && f.severity != pam_checks::Severity::Ok)
        );
    }

    #[test]
    fn an_ignored_program_leaves_the_other_apps_list_and_comes_back() {
        let (mut d, file) = saved_rig("ignore");
        let tts = StreamProps {
            name: Some("speech-dispatcher-espeak".into()),
            ..StreamProps::default()
        };
        d.runtime()
            .graph()
            .add_stream(Direction::Playback, tts, 1.0, false);
        d.step(50);
        assert_eq!(d.status(60).others.len(), 1);

        ask(&mut d, |r| {
            Request::Ignore("speech-dispatcher".into(), true, r)
        })
        .unwrap();
        assert_eq!(d.status(70).others, Vec::new());
        assert_eq!(d.status(70).ignored, ["speech-dispatcher"]);
        let c = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(c.ignored, ["speech-dispatcher"]);

        ask(&mut d, |r| {
            Request::Ignore("speech-dispatcher".into(), false, r)
        })
        .unwrap();
        assert_eq!(d.status(80).others.len(), 1);
        assert_eq!(d.status(80).ignored, Vec::<String>::new());
    }

    #[test]
    fn the_beep_can_be_turned_down_and_off_and_nonsense_is_refused() {
        let (mut d, file) = saved_rig("cues");
        ask(&mut d, |r| {
            Request::SetCues("volume".into(), "0.6".into(), r)
        })
        .unwrap();
        ask(&mut d, |r| {
            Request::SetCues("enabled".into(), "false".into(), r)
        })
        .unwrap();
        let c = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(!c.cues.enabled);
        assert!((c.cues.volume - 0.6).abs() < f32::EPSILON);
        assert!(!d.config.cues.enabled, "the running daemon follows");

        let before = std::fs::read(&file).unwrap();
        assert!(ask(&mut d, |r| Request::SetCues("volume".into(), "0".into(), r)).is_err());
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "a refusal changes nothing"
        );
    }

    #[test]
    fn reordering_chats_and_the_default_target_are_saved_and_live() {
        let (mut d, file) = saved_rig("reorder");
        let order = vec!["discord".to_owned(), "mumble".to_owned()];
        ask(&mut d, |r| {
            Request::SetPriority("ops".into(), order.clone(), r)
        })
        .unwrap();
        ask(&mut d, |r| {
            Request::SetDefaultTarget("ops".into(), "mumble".into(), r)
        })
        .unwrap();
        let c = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(c.profiles[0].priority, order);
        assert_eq!(c.profiles[0].default_target, "mumble");
        assert_eq!(
            d.config.profiles[0].priority, order,
            "the running daemon follows"
        );

        let before = std::fs::read(&file).unwrap();
        assert!(
            ask(&mut d, |r| Request::SetPriority(
                "ops".into(),
                vec!["mumble".into()],
                r
            ))
            .is_err()
        );
        assert!(
            ask(&mut d, |r| Request::SetDefaultTarget(
                "ops".into(),
                "spotify".into(),
                r
            ))
            .is_err()
        );
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn a_refused_profile_change_leaves_the_file_as_it_was() {
        let (mut d, file) = saved_rig("profiles-refused");
        let before = std::fs::read(&file).unwrap();
        assert!(ask(&mut d, |r| Request::AddProfile(" ".into(), r)).is_err());
        assert!(
            ask(&mut d, |r| Request::CloneProfile(
                "nope".into(),
                "x".into(),
                r
            ))
            .is_err()
        );
        assert!(
            ask(&mut d, |r| Request::RenameProfile(
                "nope".into(),
                "x".into(),
                r
            ))
            .is_err()
        );
        assert!(
            ask(&mut d, |r| Request::DeleteProfile("casual".into(), r))
                .unwrap_err()
                .contains("switches to it"),
        );
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn switching_profile_over_dbus_is_saved() {
        let (mut d, file) = saved_rig("profile");
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        d.request(Request::SetProfile("casual".into(), tx), 0);
        assert_eq!(rx.try_recv(), Ok(true));
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(files::parse_config(&text).unwrap().active_profile, "casual");
        assert_eq!(d.status(0).profile, "casual");

        let (tx, mut rx) = tokio::sync::oneshot::channel();
        d.request(Request::SetProfile("nope".into(), tx), 0);
        assert_eq!(rx.try_recv(), Ok(false));
        assert_eq!(d.status(0).profile, "casual");
    }

    #[test]
    fn with_no_config_file_yet_the_first_change_creates_it_from_the_built_in_config() {
        let dir = std::env::temp_dir().join(format!("pamd-save-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("sub").join("config.toml");
        let mut d =
            Daemon::new(FakeGraph::new(), config(), None).with_config_path(Some(file.clone()));
        set_field(&mut d, "hold_ms", "800").unwrap();
        let saved = files::parse_config(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(saved.profiles[0].hold_ms, 800);
        assert_eq!(
            saved.apps.len(),
            config().apps.len(),
            "the rest is the built-in config"
        );
    }

    #[test]
    fn the_microphone_level_is_read_and_sent_only_while_a_client_is_watching() {
        let mut d = Daemon::new(FakeGraph::new(), config(), None);
        d.runtime().graph().behavior.mic_peak = 0.4;
        d.step(100);
        assert_eq!(d.mic_level_to_send(100), None, "nobody asked");
        assert!(
            !d.runtime().graph().watching_microphone,
            "and the microphone is not opened for nothing"
        );

        let (tx, _rx) = tokio::sync::oneshot::channel();
        d.request(Request::WatchLevels(true, tx), 1_000);
        d.step(1_100);
        d.step(1_200);
        let level = d.mic_level_to_send(1_200).expect("watching");
        assert!((level - 0.4).abs() < 1e-6, "{level}");

        d.step(31_500);
        assert_eq!(d.mic_level_to_send(31_500), None, "the lease ran out");
        assert!(
            !d.runtime().graph().watching_microphone,
            "so the microphone is let go of"
        );
    }

    #[test]
    fn levels_are_sent_only_while_a_client_is_watching_and_the_lease_runs_out() {
        let mut d = Daemon::new(FakeGraph::new(), config(), None);
        assert!(d.levels_to_send(0).is_none(), "nobody asked");

        let ask = |d: &mut Daemon<FakeGraph>, on, now| {
            let (tx, _rx) = tokio::sync::oneshot::channel();
            d.request(Request::WatchLevels(on, tx), now);
        };
        ask(&mut d, true, 1_000);
        let sent = d.levels_to_send(1_100).expect("watching");
        assert!(sent.iter().any(|(id, _)| id == "mumble"));
        assert!(d.levels_to_send(30_999).is_some(), "still inside the lease");
        assert!(d.levels_to_send(31_001).is_none(), "the client went away");
        assert!(d.levels_to_send(31_100).is_none());

        ask(&mut d, true, 40_000);
        ask(&mut d, false, 40_100);
        assert!(d.levels_to_send(40_200).is_none(), "stopped on request");
    }

    /// The default config's hotkeys: `talk-mumble` (F9, portal) and, with a key given,
    /// `whisper-mumble` (F10, evdev).
    fn registered(d: &Daemon<FakeGraph>, portal: &[(&str, &str)], evdev: &[&str]) {
        let mut started = pam_hotkeys::Started::default();
        started.portal = portal
            .iter()
            .map(|(id, trigger)| pam_hotkeys::Bound {
                id: (*id).into(),
                trigger: (*trigger).into(),
            })
            .collect();
        started.evdev = evdev.iter().map(|s| (*s).to_owned()).collect();
        *d.registration.lock().unwrap() = Some(started);
    }

    fn findings_of(d: &Daemon<FakeGraph>, programs: &[&str]) -> Vec<pam_checks::Finding> {
        let programs = programs.iter().map(|p| (*p).to_owned()).collect();
        pam_checks::evaluate(&d.inputs(&programs, 2, &[]))
    }

    fn one<'a>(
        f: &'a [pam_checks::Finding],
        id: &str,
        subject: Option<&str>,
    ) -> &'a pam_checks::Finding {
        f.iter()
            .find(|x| x.id == id && x.subject.as_deref() == subject)
            .unwrap_or_else(|| panic!("no {id} for {subject:?} in {f:#?}"))
    }

    #[test]
    fn a_key_is_only_proven_by_a_press_and_a_hold_key_also_by_its_release() {
        let d = Daemon::new(FakeGraph::new(), config(), None);
        registered(&d, &[("talk-mumble", "F9")], &["whisper-mumble"]);
        let mut d = d;

        let f = findings_of(&d, &["wireplumber", "mumble"]);
        assert_eq!(
            one(&f, "S5", Some("talk-mumble")).severity,
            pam_checks::Severity::Info
        );

        d.hotkey(&KeyEvent::Pressed("talk-mumble".into()), 100);
        let f = findings_of(&d, &["wireplumber", "mumble"]);
        assert_eq!(
            one(&f, "S5", Some("talk-mumble")).severity,
            pam_checks::Severity::Ok
        );
        assert!(
            f.iter()
                .all(|x| !(x.id == "S6" && x.subject.as_deref() == Some("talk-mumble"))),
            "still held: its release is not late yet"
        );

        // Held for longer than any real press, with no release: now it is a finding.
        d.held.insert(
            "talk-mumble".into(),
            std::time::Instant::now()
                .checked_sub(HELD_GRACE + std::time::Duration::from_secs(1))
                .expect("the clock has run for longer than that"),
        );
        let f = findings_of(&d, &["wireplumber", "mumble"]);
        assert_eq!(
            one(&f, "S6", Some("talk-mumble")).severity,
            pam_checks::Severity::Warn,
            "pressed and never released"
        );
        d.held
            .insert("talk-mumble".into(), std::time::Instant::now());

        d.hotkey(&KeyEvent::Released("talk-mumble".into()), 200);
        let f = findings_of(&d, &["wireplumber", "mumble"]);
        assert_eq!(
            one(&f, "S6", Some("talk-mumble")).severity,
            pam_checks::Severity::Ok
        );
    }

    #[test]
    fn a_hotkey_nothing_delivers_and_a_moved_one_are_reported() {
        let d = Daemon::new(FakeGraph::new(), config_with_f10(), None);
        registered(&d, &[("talk-mumble", "Shift+F9")], &[]);
        let f = findings_of(&d, &["wireplumber"]);
        assert!(
            one(&f, "S5", Some("talk-mumble"))
                .title
                .contains("Shift+F9"),
            "moved"
        );
        assert_eq!(
            one(&f, "S5", Some("whisper-mumble")).severity,
            pam_checks::Severity::Warn,
            "no backend has it"
        );
    }

    #[test]
    fn a_key_another_app_has_in_plasma_is_a_finding_whatever_the_spelling() {
        let d = Daemon::new(FakeGraph::new(), config(), None);
        let theirs = |keys: &[&str]| {
            vec![system::PlasmaBinding {
                app: "Discord".into(),
                action: "Toggle Mute".into(),
                keys: keys.iter().map(|k| (*k).to_owned()).collect(),
            }]
        };
        // The default config's talk-mumble is on F9.
        let conflicts = |keys: &[&str]| d.key_conflicts(&theirs(keys));
        let found = conflicts(&["Ctrl+F1", "F9"]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].hotkey, "talk-mumble");
        assert_eq!(found[0].app, "Discord");
        assert_eq!(found[0].key, "F9");
        assert_eq!(conflicts(&["f9"]).len(), 1, "case does not matter");
        assert!(conflicts(&["Shift+F9"]).is_empty(), "another chord");
        assert!(conflicts(&["Launch (C)"]).is_empty(), "not a key we know");
    }

    #[test]
    fn nothing_is_judged_before_the_hotkeys_have_registered() {
        let d = Daemon::new(FakeGraph::new(), config(), None);
        let f = findings_of(&d, &["wireplumber"]);
        assert!(f.iter().all(|x| x.id != "S5" && x.id != "S4"), "{f:#?}");
    }

    #[test]
    fn mumble_is_untested_until_a_command_has_run_and_missing_when_it_is_not_running() {
        let d = Daemon::new(FakeGraph::new(), config(), None);
        let f = findings_of(&d, &["wireplumber"]);
        assert_eq!(one(&f, "S9", None).title, "Mumble is not running");
        let f = findings_of(&d, &["wireplumber", "mumble"]);
        assert_eq!(one(&f, "S9", None).title, "Mumble is running");

        *d.rpc.lock().unwrap() = Some(Err("exited with 1".into()));
        let f = findings_of(&d, &["wireplumber", "mumble"]);
        assert_eq!(one(&f, "S9", None).severity, pam_checks::Severity::Warn);
        *d.rpc.lock().unwrap() = Some(Ok(()));
        let f = findings_of(&d, &["wireplumber", "mumble"]);
        assert_eq!(one(&f, "S9", None).severity, pam_checks::Severity::Ok);
    }

    #[test]
    fn a_lost_audio_server_and_a_stopped_wireplumber_are_errors() {
        let mut d = Daemon::new(FakeGraph::new(), config(), None);
        assert_eq!(
            one(&findings_of(&d, &["wireplumber"]), "S1", None).severity,
            pam_checks::Severity::Ok
        );
        d.runtime().graph().disconnect();
        let f = findings_of(&d, &[]);
        assert_eq!(one(&f, "S1", None).severity, pam_checks::Severity::Error);
        assert_eq!(one(&f, "S2", None).severity, pam_checks::Severity::Error);
    }

    #[test]
    fn a_broken_config_edit_is_a_finding_until_it_is_fixed() {
        let (mut d, file, _) = reload_rig("finding");
        std::fs::write(&file, "version = 1\nactive_profile = \n").unwrap();
        d.reload(&file, 100);
        let f = findings_of(&d, &["wireplumber"]);
        assert_eq!(one(&f, "S12", None).severity, pam_checks::Severity::Error);

        std::fs::write(&file, pam_config::DEFAULT_TOML).unwrap();
        d.reload(&file, 200);
        assert!(
            findings_of(&d, &["wireplumber"])
                .iter()
                .all(|x| x.id != "S12")
        );
    }

    #[test]
    fn findings_are_published_once_then_only_when_they_change() {
        // Fixed inputs, not the machine: the real checks read the process list and the
        // keyboards, which change from one run to the next.
        let mut d = Daemon::new(FakeGraph::new(), config(), None);
        let programs = HashSet::new();
        let check = |d: &Daemon<FakeGraph>| pam_checks::evaluate(&d.inputs(&programs, 1, &[]));
        let first = check(&d);
        assert!(d.record_findings(first).is_some(), "the first run is news");
        let same = check(&d);
        assert!(d.record_findings(same).is_none(), "nothing changed");
        assert!(["ok", "info", "warn", "error"].contains(&d.worst_severity().as_str()));
    }
}
