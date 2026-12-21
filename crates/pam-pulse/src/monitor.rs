//! Per-stream peak levels for speech detection (spike M0.6).
//!
//! Each playback stream gets a record stream on its sink's monitor, tied to that one stream with
//! `set_monitor_stream` and set to peak-detect at 25 Hz, so every sample is the peak of 40 ms.
//! The record streams are read from the caller's thread inside `poll_events`, so there are no
//! callbacks and no shared stream handles.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use libpulse_binding::{
    callbacks::ListResult,
    def::BufferAttr,
    proplist::Proplist,
    sample::{Format, Spec},
    stream::{FlagSet, PeekResult, State as StreamState, Stream},
};
use pam_engine::StreamId;
use pam_graph::GraphEvent;

use crate::{Connection, Shared, index_of, lock};

/// Marks our own record streams so they are never reported as someone's microphone.
pub const MARKER: &str = "pam.internal";
/// With no sample for this long a stream counts as silent.
const SILENCE_AFTER: Duration = Duration::from_millis(250);
const RATE: u32 = 25;

struct Monitor {
    stream: Stream,
    sink: u32,
    last_data: Instant,
    last_level: f32,
}

#[derive(Default)]
pub struct Monitors {
    live: HashMap<StreamId, Monitor>,
    /// Streams we could not monitor. Not retried until the stream changes sink.
    failed: HashMap<StreamId, u32>,
    /// When each unknown sink name was last asked for. A sink that has just appeared may not be
    /// answerable yet, so the question is repeated.
    asked: HashMap<u32, Instant>,
}

impl std::fmt::Debug for Monitors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Monitors")
            .field("live", &self.live.len())
            .finish_non_exhaustive()
    }
}

impl Monitors {
    /// Forget everything, for example after the connection was lost.
    pub fn clear(&mut self) {
        self.live.clear();
        self.failed.clear();
        self.asked.clear();
    }

    /// Open monitors for new playback streams, drop those of gone ones, and read the peaks.
    pub fn poll(
        &mut self,
        conn: &mut Connection,
        shared: &std::sync::Arc<std::sync::Mutex<Shared>>,
    ) -> Vec<GraphEvent> {
        let (wanted, names): (Vec<(StreamId, u32)>, HashMap<u32, String>) = {
            let s = lock(shared);
            (
                s.cache
                    .iter()
                    .filter_map(|(id, c)| c.sink.map(|k| (*id, k)))
                    .collect(),
                s.sink_names.clone(),
            )
        };
        let ids: HashSet<StreamId> = wanted.iter().map(|(id, _)| *id).collect();

        conn.mainloop.lock();
        self.live.retain(|id, _| ids.contains(id));
        self.failed.retain(|id, _| ids.contains(id));
        for (id, sink) in wanted {
            let moved = self.live.get(&id).is_some_and(|m| m.sink != sink)
                || self.failed.get(&id).is_some_and(|k| *k != sink);
            if moved {
                self.live.remove(&id);
                self.failed.remove(&id);
            }
            if self.live.contains_key(&id) || self.failed.contains_key(&id) {
                continue;
            }
            let Some(name) = names.get(&sink) else {
                let due = self
                    .asked
                    .get(&sink)
                    .is_none_or(|t| t.elapsed() > Duration::from_millis(500));
                if due {
                    self.asked.insert(sink, Instant::now());
                    ask_sink_name(conn, shared, sink);
                }
                continue;
            };
            if let Some(stream) = open(conn, id, name) {
                self.live.insert(
                    id,
                    Monitor {
                        stream,
                        sink,
                        last_data: Instant::now(),
                        last_level: 0.0,
                    },
                );
            } else {
                tracing::debug!("no level monitor for {id:?}");
                self.failed.insert(id, sink);
            }
        }

        let mut events = Vec::new();
        for (id, m) in &mut self.live {
            if m.stream.get_state() != StreamState::Ready {
                continue;
            }
            let mut peak: Option<f32> = None;
            while let Ok(r) = m.stream.peek() {
                match r {
                    PeekResult::Empty => break,
                    PeekResult::Hole(_) => {}
                    PeekResult::Data(bytes) => {
                        for c in bytes.as_chunks::<4>().0 {
                            let v = f32::from_le_bytes(*c).abs();
                            peak = Some(peak.map_or(v, |p| p.max(v)));
                        }
                    }
                }
                if m.stream.discard().is_err() {
                    break;
                }
            }
            let now = Instant::now();
            match peak {
                Some(p) => {
                    m.last_data = now;
                    m.last_level = p;
                    events.push(GraphEvent::Level(*id, p));
                }
                // An idle stream may send nothing at all. Say so, or a stale loud level would
                // keep ducking forever.
                None if m.last_level > 0.0 && now.duration_since(m.last_data) > SILENCE_AFTER => {
                    m.last_level = 0.0;
                    events.push(GraphEvent::Level(*id, 0.0));
                }
                None => {}
            }
        }
        conn.mainloop.unlock();
        events
    }
}

fn ask_sink_name(
    conn: &mut Connection,
    shared: &std::sync::Arc<std::sync::Mutex<Shared>>,
    sink: u32,
) {
    let shared = std::sync::Arc::clone(shared);
    let _op = conn
        .context
        .introspect()
        .get_sink_info_by_index(sink, move |r| {
            if let ListResult::Item(i) = r
                && let Some(name) = i.name.as_deref()
            {
                lock(&shared).sink_names.insert(i.index, name.to_owned());
            }
        });
}

/// Open a peak-detecting record stream on one playback stream. Call with the mainloop locked.
/// A peak-detecting record stream on the default microphone, open only while someone needs to
/// know whether the user is speaking.
#[derive(Default)]
pub struct MicWatch {
    stream: Option<Stream>,
}

impl std::fmt::Debug for MicWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "MicWatch({})",
            if self.stream.is_some() { "on" } else { "off" }
        )
    }
}

impl MicWatch {
    /// Open or close the stream. Opening twice, or closing twice, does nothing.
    pub fn set(&mut self, conn: &mut Connection, on: bool) {
        conn.mainloop.lock();
        if !on {
            if let Some(mut stream) = self.stream.take() {
                let _ = stream.disconnect();
            }
        } else if self.stream.is_none() {
            self.stream = open_microphone(conn);
            if self.stream.is_none() {
                tracing::debug!("could not open the microphone level stream");
            }
        }
        conn.mainloop.unlock();
    }

    /// Forget the stream, for example after the connection was lost.
    pub fn clear(&mut self) {
        self.stream = None;
    }

    /// The loudest peak since the last call, `None` while off or not ready yet.
    pub fn peak(&mut self, conn: &mut Connection) -> Option<f32> {
        conn.mainloop.lock();
        let peak = self.stream.as_mut().and_then(|stream| {
            if stream.get_state() != StreamState::Ready {
                return None;
            }
            let mut peak = 0.0_f32;
            while let Ok(r) = stream.peek() {
                match r {
                    PeekResult::Empty => break,
                    PeekResult::Hole(_) => {}
                    PeekResult::Data(bytes) => {
                        for c in bytes.as_chunks::<4>().0 {
                            peak = peak.max(f32::from_le_bytes(*c).abs());
                        }
                    }
                }
                if stream.discard().is_err() {
                    break;
                }
            }
            Some(peak)
        });
        conn.mainloop.unlock();
        peak
    }
}

fn open_microphone(conn: &mut Connection) -> Option<Stream> {
    let spec = Spec {
        format: Format::F32le,
        channels: 1,
        rate: RATE,
    };
    let mut props = Proplist::new()?;
    props.set_str(MARKER, "1").ok()?;
    let mut stream =
        Stream::new_with_proplist(&mut conn.context, "pam-mic-level", &spec, None, &mut props)?;
    let attr = BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: 4,
    };
    stream
        .connect_record(
            None,
            Some(&attr),
            FlagSet::PEAK_DETECT | FlagSet::ADJUST_LATENCY,
        )
        .ok()?;
    Some(stream)
}

fn open(conn: &mut Connection, id: StreamId, sink_name: &str) -> Option<Stream> {
    let spec = Spec {
        format: Format::F32le,
        channels: 1,
        rate: RATE,
    };
    let mut props = Proplist::new()?;
    props.set_str(MARKER, "1").ok()?;
    let mut stream =
        Stream::new_with_proplist(&mut conn.context, "pam-level", &spec, None, &mut props)?;
    stream.set_monitor_stream(index_of(id)).ok()?;
    let attr = BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: 4, // one f32 sample, so one 40 ms peak per fragment
    };
    stream
        .connect_record(
            Some(&format!("{sink_name}.monitor")),
            Some(&attr),
            FlagSet::DONT_MOVE | FlagSet::PEAK_DETECT | FlagSet::ADJUST_LATENCY,
        )
        .ok()?;
    Some(stream)
}
