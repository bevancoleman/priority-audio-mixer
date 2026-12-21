//! In-memory graph for tests. It can misbehave on purpose to cover read-back scenarios F1 and F2.

use std::collections::{BTreeMap, VecDeque};

use pam_engine::{Direction, StreamId, StreamProps};

use crate::{Graph, GraphError, GraphEvent, StreamInfo};

/// How the fake misbehaves. All off by default.
#[derive(Debug, Clone, Copy, Default)]
pub struct Behavior {
    /// Writes succeed but nothing changes (F1: wrong node, read-only, app overrides).
    pub ignore_writes: bool,
    /// After every volume write the "app" sets this volume itself (F2).
    pub app_resets_volume_to: Option<f32>,
    /// Writes take effect this many `poll_events` calls later, as on a real server. A read
    /// straight after a write still sees the old value, and with 2 or more the echo of one write
    /// arrives after the next write has been made, as happens during a fade.
    pub lag: u8,
    /// The server is away. Every call fails with [`GraphError::Disconnected`].
    pub disconnected: bool,
    /// What [`Graph::microphone_peak`] reports while it is being watched.
    pub mic_peak: f32,
    /// What [`Graph::has_microphone`] says.
    pub microphone: Option<bool>,
}

/// One write the engine made, in order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Write {
    /// A volume write.
    Volume(StreamId, f32),
    /// A mute write.
    Mute(StreamId, bool),
}

/// An in-memory [`Graph`].
#[derive(Debug, Default)]
pub struct FakeGraph {
    streams: BTreeMap<StreamId, StreamInfo>,
    events: VecDeque<GraphEvent>,
    next_id: u64,
    delayed: Vec<(StreamId, f32, u8)>,
    /// Misbehavior switches.
    pub behavior: Behavior,
    /// Every write attempted, including ones that had no effect.
    pub writes: Vec<Write>,
    /// Whether the microphone level is being read right now.
    pub watching_microphone: bool,
}

impl FakeGraph {
    /// An empty graph.
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_id: 1,
            ..Self::default()
        }
    }

    /// A stream appears. Returns its id and queues [`GraphEvent::Added`].
    pub fn add_stream(
        &mut self,
        direction: Direction,
        props: StreamProps,
        volume: f32,
        muted: bool,
    ) -> StreamId {
        let id = StreamId(self.next_id);
        self.next_id += 1;
        let info = StreamInfo {
            id,
            direction,
            props,
            volume,
            muted,
        };
        self.streams.insert(id, info.clone());
        self.events.push_back(GraphEvent::Added(info));
        id
    }

    /// A stream disappears (app closed or crashed).
    pub fn remove_stream(&mut self, id: StreamId) {
        if self.streams.remove(&id).is_some() {
            self.events.push_back(GraphEvent::Removed(id));
        }
    }

    /// Someone other than the engine changes a volume (the user, or the app itself).
    pub fn external_volume(&mut self, id: StreamId, volume: f32) {
        if let Some(s) = self.streams.get_mut(&id) {
            s.volume = volume;
            self.events.push_back(GraphEvent::Volume(id, volume));
        }
    }

    /// Someone other than the engine mutes or unmutes a stream.
    pub fn external_mute(&mut self, id: StreamId, muted: bool) {
        if let Some(s) = self.streams.get_mut(&id) {
            s.muted = muted;
            self.events.push_back(GraphEvent::Mute(id, muted));
        }
    }

    /// Report a peak level for a playback stream.
    pub fn level(&mut self, id: StreamId, peak: f32) {
        self.events.push_back(GraphEvent::Level(id, peak));
    }

    /// The server goes away: every stream vanishes, calls fail until [`FakeGraph::reconnect`].
    pub fn disconnect(&mut self) {
        self.streams.clear();
        self.behavior.disconnected = true;
        self.events.push_back(GraphEvent::Disconnected);
    }

    /// The server returns with `survivors` still present as new streams (C1).
    pub fn reconnect(&mut self, survivors: Vec<(Direction, StreamProps, f32, bool)>) {
        self.behavior.disconnected = false;
        self.events.push_back(GraphEvent::Reconnected);
        for (d, p, v, m) in survivors {
            self.add_stream(d, p, v, m);
        }
    }

    /// The real state of a stream, bypassing the engine. For assertions.
    #[must_use]
    pub fn stream(&self, id: StreamId) -> Option<&StreamInfo> {
        self.streams.get(&id)
    }

    fn check(&self, id: StreamId) -> Result<(), GraphError> {
        if self.behavior.disconnected {
            return Err(GraphError::Disconnected);
        }
        if self.streams.contains_key(&id) {
            Ok(())
        } else {
            Err(GraphError::NoSuchStream(id))
        }
    }
}

impl Graph for FakeGraph {
    fn set_volume(&mut self, id: StreamId, volume: f32) -> Result<(), GraphError> {
        self.check(id)?;
        self.writes.push(Write::Volume(id, volume));
        if self.behavior.ignore_writes {
            return Ok(());
        }
        let stored = self.behavior.app_resets_volume_to.unwrap_or(volume);
        if self.behavior.lag > 0 {
            self.delayed.push((id, stored, self.behavior.lag));
            return Ok(());
        }
        if let Some(s) = self.streams.get_mut(&id) {
            s.volume = stored;
        }
        self.events.push_back(GraphEvent::Volume(id, stored));
        Ok(())
    }

    fn set_mute(&mut self, id: StreamId, muted: bool) -> Result<(), GraphError> {
        self.check(id)?;
        self.writes.push(Write::Mute(id, muted));
        if self.behavior.ignore_writes {
            return Ok(());
        }
        if let Some(s) = self.streams.get_mut(&id) {
            s.muted = muted;
        }
        self.events.push_back(GraphEvent::Mute(id, muted));
        Ok(())
    }

    fn read_volume(&mut self, id: StreamId) -> Result<f32, GraphError> {
        self.check(id)?;
        Ok(self.streams[&id].volume)
    }

    fn read_mute(&mut self, id: StreamId) -> Result<bool, GraphError> {
        self.check(id)?;
        Ok(self.streams[&id].muted)
    }

    fn connected(&self) -> bool {
        !self.behavior.disconnected
    }

    fn has_microphone(&mut self) -> Option<bool> {
        self.behavior.microphone
    }

    fn watch_microphone(&mut self, on: bool) {
        self.watching_microphone = on;
    }

    fn microphone_peak(&mut self) -> Option<f32> {
        self.watching_microphone.then_some(self.behavior.mic_peak)
    }

    fn poll_events(&mut self) -> Vec<GraphEvent> {
        for (id, volume, left) in std::mem::take(&mut self.delayed) {
            if left > 1 {
                self.delayed.push((id, volume, left - 1));
            } else if let Some(s) = self.streams.get_mut(&id) {
                s.volume = volume;
                self.events.push_back(GraphEvent::Volume(id, volume));
            }
        }
        self.events.drain(..).collect()
    }
}

#[cfg(test)]
#[allow(clippy::assert_is_empty)]
mod tests {
    use super::*;

    fn tone(g: &mut FakeGraph) -> StreamId {
        g.add_stream(Direction::Playback, StreamProps::default(), 1.0, false)
    }

    #[test]
    fn add_remove_and_events_in_order() {
        let mut g = FakeGraph::new();
        let a = tone(&mut g);
        g.remove_stream(a);
        let ev = g.poll_events();
        assert!(matches!(ev[0], GraphEvent::Added(ref i) if i.id == a));
        assert_eq!(ev[1], GraphEvent::Removed(a));
        assert!(g.poll_events().is_empty());
    }

    #[test]
    fn writes_apply_read_back_and_echo() {
        let mut g = FakeGraph::new();
        let a = tone(&mut g);
        g.poll_events();
        g.set_volume(a, 0.35).unwrap();
        g.set_mute(a, true).unwrap();
        assert!((g.read_volume(a).unwrap() - 0.35).abs() < f32::EPSILON);
        assert!(g.read_mute(a).unwrap());
        assert_eq!(
            g.poll_events(),
            vec![GraphEvent::Volume(a, 0.35), GraphEvent::Mute(a, true)]
        );
    }

    #[test]
    fn writing_a_dead_stream_fails_cleanly() {
        let mut g = FakeGraph::new();
        let a = tone(&mut g);
        g.remove_stream(a);
        assert_eq!(g.set_volume(a, 0.5), Err(GraphError::NoSuchStream(a)));
    }

    #[test]
    fn f1_ignored_writes_are_visible_only_through_read_back() {
        let mut g = FakeGraph::new();
        let a = tone(&mut g);
        g.behavior.ignore_writes = true;
        g.set_volume(a, 0.2).unwrap();
        assert!((g.read_volume(a).unwrap() - 1.0).abs() < f32::EPSILON);
        assert_eq!(g.writes, vec![Write::Volume(a, 0.2)]);
    }

    #[test]
    fn f2_app_that_resets_its_own_volume() {
        let mut g = FakeGraph::new();
        let a = tone(&mut g);
        g.behavior.app_resets_volume_to = Some(0.9);
        g.set_volume(a, 0.3).unwrap();
        assert!((g.read_volume(a).unwrap() - 0.9).abs() < f32::EPSILON);
    }

    #[test]
    fn c1_disconnect_clears_streams_and_fails_calls() {
        let mut g = FakeGraph::new();
        let a = tone(&mut g);
        g.disconnect();
        assert_eq!(g.set_mute(a, true), Err(GraphError::Disconnected));
        g.reconnect(vec![(
            Direction::Playback,
            StreamProps::default(),
            0.7,
            false,
        )]);
        let ev = g.poll_events();
        assert!(ev.contains(&GraphEvent::Disconnected) && ev.contains(&GraphEvent::Reconnected));
        assert!(
            ev.iter()
                .any(|e| matches!(e, GraphEvent::Added(i) if i.id != a)),
            "new ids, no reuse"
        );
    }
}
