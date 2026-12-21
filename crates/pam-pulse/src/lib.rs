//! libpulse backend for [`Graph`]. It talks to `pipewire-pulse` (or `PulseAudio`) through
//! `libpulse`, which Plasma's own volume applet also uses, so volumes here are exactly the
//! Plasma slider scale (spike M0.2).
//!
//! Playback streams are sink inputs and capture streams are source outputs. The two have
//! separate index spaces in the server, so [`StreamId`] carries the direction in bit 32.
//!
//! `read_volume` and `read_mute` read a cache that only the server's own notifications update,
//! never our writes. A write that did not take effect therefore reads back as the old value,
//! which is what the F1 and F2 checks need.

mod monitor;

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use libpulse_binding::{
    callbacks::ListResult,
    context::{
        Context, FlagSet, State,
        introspect::{Introspector, SinkInputInfo, SourceOutputInfo},
        subscribe::{Facility, InterestMaskSet, Operation},
    },
    mainloop::threaded::Mainloop,
    proplist::{Proplist, properties},
    volume::{ChannelVolumes, Volume},
};
use pam_engine::{Direction, StreamId, StreamProps};
use pam_graph::{Graph, GraphError, GraphEvent, StreamInfo};

const CAPTURE_BIT: u64 = 1 << 32;
/// Reconnect delays: 1 s, 2 s, 4 s, up to 15 s (C1).
const BACKOFF_START: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(15);
/// Volumes this close are the same volume.
const SAME: f32 = 1e-4;

#[allow(clippy::cast_possible_truncation)] // pulse indexes are u32 by definition
const fn index_of(id: StreamId) -> u32 {
    id.0 as u32
}

const fn id_of(direction: Direction, index: u32) -> StreamId {
    match direction {
        Direction::Playback => StreamId(index as u64),
        Direction::Capture => StreamId(CAPTURE_BIT | index as u64),
    }
}

const fn direction_of(id: StreamId) -> Direction {
    if id.0 & CAPTURE_BIT == 0 {
        Direction::Playback
    } else {
        Direction::Capture
    }
}

#[allow(clippy::cast_precision_loss)] // volumes are well below f32's exact integer range
fn to_slider(v: Volume) -> f32 {
    v.0 as f32 / Volume::NORMAL.0 as f32
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)] // clamped to 0..=1 first, and 65536 is exact in f32
fn from_slider(v: f32) -> Volume {
    Volume((v.clamp(0.0, 1.0) * Volume::NORMAL.0 as f32).round() as u32)
}

#[derive(Debug, Clone)]
struct Cached {
    info: StreamInfo,
    channels: u8,
    /// Sink of a playback stream, for its level monitor.
    sink: Option<u32>,
}

#[derive(Default)]
struct Shared {
    events: VecDeque<GraphEvent>,
    cache: HashMap<StreamId, Cached>,
    sink_names: HashMap<u32, String>,
    /// What each client says about itself. A program that talks to the server directly puts its
    /// binary and Flatpak id there, not on its streams.
    clients: HashMap<u32, StreamProps>,
}

impl std::fmt::Debug for Shared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shared")
            .field("streams", &self.cache.len())
            .finish_non_exhaustive()
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    // A panic in a callback must not wedge the audio logic: the data is still consistent.
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Fold what the server says about a stream into the cache and queue the matching events.
fn update(
    shared: &Mutex<Shared>,
    mut info: StreamInfo,
    channels: u8,
    sink: Option<u32>,
    client: Option<u32>,
) {
    let mut s = lock(shared);
    if let Some(from) = client.and_then(|c| s.clients.get(&c)) {
        merge_client(&mut info.props, from);
    }
    let id = info.id;
    let old = s.cache.get(&id).map(|c| (c.info.volume, c.info.muted));
    match old {
        None => s.events.push_back(GraphEvent::Added(info.clone())),
        Some((volume, muted)) => {
            if (volume - info.volume).abs() > SAME {
                s.events.push_back(GraphEvent::Volume(id, info.volume));
            }
            if muted != info.muted {
                s.events.push_back(GraphEvent::Mute(id, info.muted));
            }
        }
    }
    s.cache.insert(
        id,
        Cached {
            info,
            channels,
            sink,
        },
    );
}

fn props_of(list: &Proplist, name: Option<&str>) -> StreamProps {
    StreamProps {
        binary: list.get_str(properties::APPLICATION_PROCESS_BINARY),
        name: list.get_str(properties::APPLICATION_NAME),
        media: list
            .get_str(properties::MEDIA_NAME)
            .or_else(|| name.map(str::to_owned)),
        icon: list.get_str(properties::APPLICATION_ICON_NAME),
        pid: list
            .get_str(properties::APPLICATION_PROCESS_ID)
            .and_then(|p| p.parse().ok()),
        flatpak: list.get_str("pipewire.access.portal.app_id"),
        role: list
            .get_str(properties::MEDIA_ROLE)
            .map(|r| r.to_lowercase()),
    }
}

/// Fill in what a stream does not say from its client.
fn merge_client(props: &mut StreamProps, client: &StreamProps) {
    let c = client.clone();
    props.binary = props.binary.take().or(c.binary);
    props.name = props.name.take().or(c.name);
    props.icon = props.icon.take().or(c.icon);
    props.pid = props.pid.or(c.pid);
    props.flatpak = props.flatpak.take().or(c.flatpak);
    props.role = props.role.take().or(c.role);
}

fn fetch_client(intro: &Introspector, shared: &Arc<Mutex<Shared>>, index: u32) {
    let shared = Arc::clone(shared);
    let _op = intro.get_client_info(index, move |r| {
        if let ListResult::Item(c) = r {
            lock(&shared)
                .clients
                .insert(c.index, props_of(&c.proplist, None));
        }
    });
}

fn from_sink_input(i: &SinkInputInfo<'_>) -> (StreamInfo, u8, Option<u32>) {
    (
        StreamInfo {
            id: id_of(Direction::Playback, i.index),
            direction: Direction::Playback,
            props: props_of(&i.proplist, i.name.as_deref()),
            volume: to_slider(i.volume.avg()),
            muted: i.mute,
        },
        i.volume.len(),
        // u32::MAX is PA_INVALID_INDEX: a stream not (yet) connected to a sink.
        Some(i.sink).filter(|k| *k != u32::MAX),
    )
}

fn from_source_output(i: &SourceOutputInfo<'_>) -> (StreamInfo, u8, Option<u32>) {
    (
        StreamInfo {
            id: id_of(Direction::Capture, i.index),
            direction: Direction::Capture,
            props: props_of(&i.proplist, i.name.as_deref()),
            volume: to_slider(i.volume.avg()),
            muted: i.mute,
        },
        i.volume.len(),
        None,
    )
}

fn fetch_sink_input(intro: &Introspector, shared: &Arc<Mutex<Shared>>, index: u32) {
    let shared = Arc::clone(shared);
    let _op = intro.get_sink_input_info(index, move |r| {
        if let ListResult::Item(i) = r {
            let (info, ch, sink) = from_sink_input(i);
            update(&shared, info, ch, sink, i.client);
        }
    });
}

fn fetch_source_output(intro: &Introspector, shared: &Arc<Mutex<Shared>>, index: u32) {
    let shared = Arc::clone(shared);
    let _op = intro.get_source_output_info(index, move |r| {
        if let ListResult::Item(i) = r {
            if i.proplist.get_str(monitor::MARKER).is_some() {
                return; // our own level monitor
            }
            let (info, ch, sink) = from_source_output(i);
            update(&shared, info, ch, sink, i.client);
        }
    });
}

/// The clients and streams that exist already. The server answers in order, so a stream is
/// read after its client.
fn fetch_existing(intro: &Introspector, shared: &Arc<Mutex<Shared>>) {
    let s = Arc::clone(shared);
    let _op = intro.get_client_info_list(move |r| {
        if let ListResult::Item(c) = r {
            lock(&s)
                .clients
                .insert(c.index, props_of(&c.proplist, None));
        }
    });
    let s = Arc::clone(shared);
    let _op = intro.get_sink_input_info_list(move |r| {
        if let ListResult::Item(i) = r {
            let (info, ch, sink) = from_sink_input(i);
            update(&s, info, ch, sink, i.client);
        }
    });
    let s = Arc::clone(shared);
    let _op = intro.get_source_output_info_list(move |r| {
        if let ListResult::Item(i) = r {
            if i.proplist.get_str(monitor::MARKER).is_some() {
                return;
            }
            let (info, ch, sink) = from_source_output(i);
            update(&s, info, ch, sink, i.client);
        }
    });
}

/// The server could not be reached.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConnectError {
    /// libpulse could not set itself up.
    #[error("could not initialise libpulse")]
    Init,
    /// The server refused or is not running.
    #[error("could not connect to the audio server: {0}")]
    Server(String),
}

struct Connection {
    mainloop: Mainloop,
    context: Context,
}

impl Connection {
    fn open(app_name: &str, shared: &Arc<Mutex<Shared>>) -> Result<Self, ConnectError> {
        let mut props = Proplist::new().ok_or(ConnectError::Init)?;
        props
            .set_str(properties::APPLICATION_NAME, app_name)
            .map_err(|()| ConnectError::Init)?;
        let mut mainloop = Mainloop::new().ok_or(ConnectError::Init)?;
        let mut context =
            Context::new_with_proplist(&mainloop, app_name, &props).ok_or(ConnectError::Init)?;

        mainloop.lock();
        let started = context
            .connect(None, FlagSet::NOFLAGS, None)
            .map_err(|e| ConnectError::Server(e.to_string().unwrap_or_default()))
            .and_then(|()| {
                mainloop
                    .start()
                    .map_err(|e| ConnectError::Server(e.to_string().unwrap_or_default()))
            });
        mainloop.unlock();
        started?;

        // Wait for the connection without signalling machinery: look every few milliseconds.
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            mainloop.lock();
            let state = context.get_state();
            mainloop.unlock();
            match state {
                State::Ready => break,
                State::Failed | State::Terminated => {
                    mainloop.lock();
                    context.disconnect();
                    mainloop.unlock();
                    mainloop.stop();
                    return Err(ConnectError::Server("connection failed".into()));
                }
                _ if Instant::now() > deadline => {
                    mainloop.lock();
                    context.disconnect();
                    mainloop.unlock();
                    mainloop.stop();
                    return Err(ConnectError::Server("timed out".into()));
                }
                _ => std::thread::sleep(Duration::from_millis(5)),
            }
        }

        mainloop.lock();
        let intro = context.introspect();
        {
            let (intro, shared) = (context.introspect(), Arc::clone(shared));
            context.set_subscribe_callback(Some(Box::new(move |facility, op, index| {
                match (facility, op) {
                    (Some(Facility::Client), Some(Operation::Removed)) => {
                        lock(&shared).clients.remove(&index);
                    }
                    (Some(Facility::Client), Some(_)) => {
                        fetch_client(&intro, &shared, index);
                    }
                    (Some(Facility::SinkInput), Some(Operation::Removed)) => {
                        remove(&shared, id_of(Direction::Playback, index));
                    }
                    (Some(Facility::SourceOutput), Some(Operation::Removed)) => {
                        remove(&shared, id_of(Direction::Capture, index));
                    }
                    (Some(Facility::SinkInput), Some(_)) => {
                        fetch_sink_input(&intro, &shared, index);
                    }
                    (Some(Facility::SourceOutput), Some(_)) => {
                        fetch_source_output(&intro, &shared, index);
                    }
                    _ => {}
                }
            })));
        }
        let _op = context.subscribe(
            InterestMaskSet::CLIENT | InterestMaskSet::SINK_INPUT | InterestMaskSet::SOURCE_OUTPUT,
            |_| {},
        );
        fetch_existing(&intro, shared);
        mainloop.unlock();
        Ok(Self { mainloop, context })
    }

    fn alive(&mut self) -> bool {
        self.mainloop.lock();
        let ok = self.context.get_state() == State::Ready;
        self.mainloop.unlock();
        ok
    }

    /// Wait until the server has answered a question asked now. It answers in order, so every
    /// write made before has been processed by then. Without this, a daemon that restores
    /// volumes and exits straight away can lose the last writes (SIGTERM, C3).
    fn flush(&mut self) {
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.mainloop.lock();
        let flag = Arc::clone(&done);
        let _op = self.context.introspect().get_server_info(move |_| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        self.mainloop.unlock();
        let deadline = Instant::now() + Duration::from_millis(500);
        while !done.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Whether any source is not a sink's monitor, which is to say a microphone. `None` if the
    /// server does not answer in time.
    fn has_microphone(&mut self) -> Option<bool> {
        let found = Arc::new(Mutex::new((false, false)));
        let sink = Arc::clone(&found);
        self.mainloop.lock();
        let _op = self
            .context
            .introspect()
            .get_source_info_list(move |r| match r {
                ListResult::Item(info) => {
                    if info.monitor_of_sink.is_none() {
                        sink.lock().unwrap_or_else(PoisonError::into_inner).0 = true;
                    }
                }
                ListResult::End | ListResult::Error => {
                    sink.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
                }
            });
        self.mainloop.unlock();
        let deadline = Instant::now() + Duration::from_millis(500);
        while !found.lock().unwrap_or_else(PoisonError::into_inner).1 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        let (any, done) = *found.lock().unwrap_or_else(PoisonError::into_inner);
        done.then_some(any)
    }

    fn close(mut self) {
        self.flush();
        self.mainloop.lock();
        self.context.set_subscribe_callback(None);
        self.context.disconnect();
        self.mainloop.unlock();
        self.mainloop.stop();
    }
}

fn remove(shared: &Mutex<Shared>, id: StreamId) {
    let mut s = lock(shared);
    if s.cache.remove(&id).is_some() {
        s.events.push_back(GraphEvent::Removed(id));
    }
}

/// The audio graph, through libpulse.
pub struct PulseGraph {
    app_name: String,
    shared: Arc<Mutex<Shared>>,
    conn: Option<Connection>,
    backoff: Duration,
    retry_at: Instant,
    monitors: monitor::Monitors,
    mic_watch: monitor::MicWatch,
}

impl std::fmt::Debug for PulseGraph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PulseGraph")
            .field("connected", &self.conn.is_some())
            .finish_non_exhaustive()
    }
}

impl PulseGraph {
    /// Connect to the audio server. Streams that exist arrive as [`GraphEvent::Added`] from
    /// [`Graph::poll_events`].
    ///
    /// # Errors
    /// [`ConnectError`] when the server is not reachable. A daemon starts anyway and keeps
    /// waiting (C2): use [`PulseGraph::disconnected`] for that.
    pub fn connect(app_name: &str) -> Result<Self, ConnectError> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let conn = Connection::open(app_name, &shared)?;
        Ok(Self {
            app_name: app_name.to_owned(),
            shared,
            conn: Some(conn),
            backoff: BACKOFF_START,
            retry_at: Instant::now(),
            monitors: monitor::Monitors::default(),
            mic_watch: monitor::MicWatch::default(),
        })
    }

    /// A graph that starts without a server and connects when one appears (C2).
    #[must_use]
    pub fn disconnected(app_name: &str) -> Self {
        Self {
            app_name: app_name.to_owned(),
            shared: Arc::new(Mutex::new(Shared::default())),
            conn: None,
            backoff: BACKOFF_START,
            retry_at: Instant::now(),
            monitors: monitor::Monitors::default(),
            mic_watch: monitor::MicWatch::default(),
        }
    }

    fn with_conn<T>(
        &mut self,
        id: StreamId,
        f: impl FnOnce(&mut Connection, u8) -> T,
    ) -> Result<T, GraphError> {
        let channels = lock(&self.shared)
            .cache
            .get(&id)
            .map(|c| c.channels)
            .ok_or(GraphError::NoSuchStream(id))?;
        let conn = self.conn.as_mut().ok_or(GraphError::Disconnected)?;
        conn.mainloop.lock();
        let out = f(conn, channels);
        conn.mainloop.unlock();
        Ok(out)
    }

    fn lost(&mut self) {
        if let Some(c) = self.conn.take() {
            c.close();
        }
        self.monitors.clear();
        self.mic_watch.clear();
        let mut s = lock(&self.shared);
        s.sink_names.clear();
        s.cache.clear();
        s.events.clear();
        s.events.push_back(GraphEvent::Disconnected);
    }
}

impl Graph for PulseGraph {
    fn set_volume(&mut self, id: StreamId, volume: f32) -> Result<(), GraphError> {
        self.with_conn(id, |c, channels| {
            let mut cv = ChannelVolumes::default();
            cv.set(channels.max(1), from_slider(volume));
            let mut intro = c.context.introspect();
            let _op = match direction_of(id) {
                Direction::Playback => intro.set_sink_input_volume(index_of(id), &cv, None),
                Direction::Capture => intro.set_source_output_volume(index_of(id), &cv, None),
            };
        })
    }

    fn set_mute(&mut self, id: StreamId, muted: bool) -> Result<(), GraphError> {
        self.with_conn(id, |c, _| {
            let mut intro = c.context.introspect();
            let _op = match direction_of(id) {
                Direction::Playback => intro.set_sink_input_mute(index_of(id), muted, None),
                Direction::Capture => intro.set_source_output_mute(index_of(id), muted, None),
            };
        })
    }

    fn read_volume(&mut self, id: StreamId) -> Result<f32, GraphError> {
        if self.conn.is_none() {
            return Err(GraphError::Disconnected);
        }
        lock(&self.shared)
            .cache
            .get(&id)
            .map(|c| c.info.volume)
            .ok_or(GraphError::NoSuchStream(id))
    }

    fn read_mute(&mut self, id: StreamId) -> Result<bool, GraphError> {
        if self.conn.is_none() {
            return Err(GraphError::Disconnected);
        }
        lock(&self.shared)
            .cache
            .get(&id)
            .map(|c| c.info.muted)
            .ok_or(GraphError::NoSuchStream(id))
    }

    fn connected(&self) -> bool {
        self.conn.is_some()
    }

    fn has_microphone(&mut self) -> Option<bool> {
        self.conn.as_mut()?.has_microphone()
    }

    fn watch_microphone(&mut self, on: bool) {
        match self.conn.as_mut() {
            Some(conn) => self.mic_watch.set(conn, on),
            None => self.mic_watch.clear(),
        }
    }

    fn microphone_peak(&mut self) -> Option<f32> {
        let conn = self.conn.as_mut()?;
        self.mic_watch.peak(conn)
    }

    fn poll_events(&mut self) -> Vec<GraphEvent> {
        if let Some(c) = self.conn.as_mut()
            && !c.alive()
        {
            tracing::warn!("audio server connection lost");
            self.lost();
            self.retry_at = Instant::now() + self.backoff;
        }
        if self.conn.is_none() && Instant::now() >= self.retry_at {
            match Connection::open(&self.app_name, &self.shared) {
                Ok(conn) => {
                    self.conn = Some(conn);
                    self.backoff = BACKOFF_START;
                    lock(&self.shared).events.push_back(GraphEvent::Reconnected);
                }
                Err(e) => {
                    tracing::debug!("audio server not reachable: {e}");
                    self.retry_at = Instant::now() + self.backoff;
                    self.backoff = (self.backoff * 2).min(BACKOFF_MAX);
                }
            }
        }
        let levels = match self.conn.as_mut() {
            Some(c) => self.monitors.poll(c, &self.shared),
            None => Vec::new(),
        };
        let mut events: Vec<GraphEvent> = lock(&self.shared).events.drain(..).collect();
        events.extend(levels);
        events
    }
}

impl Drop for PulseGraph {
    fn drop(&mut self) {
        if let Some(c) = self.conn.take() {
            c.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_keep_direction_and_index() {
        for (d, i) in [(Direction::Playback, 7), (Direction::Capture, 7)] {
            let id = id_of(d, i);
            assert_eq!(direction_of(id), d);
            assert_eq!(index_of(id), i);
        }
        assert_ne!(id_of(Direction::Playback, 7), id_of(Direction::Capture, 7));
    }

    #[test]
    fn slider_scale_round_trips() {
        for v in [0.0, 0.35, 0.5, 1.0] {
            assert!((to_slider(from_slider(v)) - v).abs() < 1e-4);
        }
        assert_eq!(from_slider(2.0), Volume::NORMAL, "clamped to full scale");
    }
}
