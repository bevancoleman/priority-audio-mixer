//! The `Graph` trait: everything that touches the audio server goes through it (design,
//! "Design constraints from the stack"). Real backends (libpulse, `PipeWire`) and the in-memory
//! [`fake::FakeGraph`] used by tests implement the same trait.
//!
//! Volumes use the Plasma slider (Pulse) scale. Backends convert.

pub mod fake;

use pam_engine::{Direction, StreamId, StreamProps};

/// A stream as the audio server reports it.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamInfo {
    /// Server id, valid while the stream lives.
    pub id: StreamId,
    /// Playback or capture.
    pub direction: Direction,
    /// Properties used for matching.
    pub props: StreamProps,
    /// Current volume.
    pub volume: f32,
    /// Current mute state.
    pub muted: bool,
}

/// Something that happened in the graph.
#[derive(Debug, Clone, PartialEq)]
pub enum GraphEvent {
    /// A stream appeared. Events for our own writes echo back as [`GraphEvent::Volume`].
    Added(StreamInfo),
    /// A stream is gone.
    Removed(StreamId),
    /// A stream's volume changed, by us or by anyone else.
    Volume(StreamId, f32),
    /// A stream's mute state changed.
    Mute(StreamId, bool),
    /// Peak level of a playback stream, `0.0..=1.0`, for speech detection.
    Level(StreamId, f32),
    /// The audio server went away. Tracking must be cleared, a rescan follows (C1).
    Disconnected,
    /// The audio server is back. [`GraphEvent::Added`] events follow for survivors.
    Reconnected,
}

/// A graph operation failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GraphError {
    /// The stream is gone. Not an error to report, the next event removes it.
    #[error("stream {0:?} no longer exists")]
    NoSuchStream(StreamId),
    /// The audio server is not reachable.
    #[error("audio server is not connected")]
    Disconnected,
}

/// The audio graph. Calls are synchronous and cheap. Backends queue server events internally and
/// hand them out through [`Graph::poll_events`].
pub trait Graph {
    /// Write a stream's volume.
    ///
    /// # Errors
    /// [`GraphError::NoSuchStream`] if the stream is gone, [`GraphError::Disconnected`] if the
    /// server is away.
    fn set_volume(&mut self, id: StreamId, volume: f32) -> Result<(), GraphError>;

    /// Write a stream's mute state.
    ///
    /// # Errors
    /// As for [`Graph::set_volume`].
    fn set_mute(&mut self, id: StreamId, muted: bool) -> Result<(), GraphError>;

    /// Read a stream's volume back from the server (design, talk-target rule 6).
    ///
    /// # Errors
    /// As for [`Graph::set_volume`].
    fn read_volume(&mut self, id: StreamId) -> Result<f32, GraphError>;

    /// Read a stream's mute state back from the server.
    ///
    /// # Errors
    /// As for [`Graph::set_volume`].
    fn read_mute(&mut self, id: StreamId) -> Result<bool, GraphError>;

    /// Whether the audio server is reachable right now.
    fn connected(&self) -> bool;

    /// Start or stop reading the loudness of the default microphone. While it is on, the desktop
    /// shows its microphone-in-use indicator, so it is only turned on when that is worth it.
    fn watch_microphone(&mut self, _on: bool) {}

    /// The loudest the microphone has been since the last call, 0 to 1, or `None` when it is not
    /// being watched (or cannot be).
    fn microphone_peak(&mut self) -> Option<f32> {
        None
    }

    /// Whether there is a microphone to record from (a source that is not a sink's monitor), or
    /// `None` if that could not be told.
    fn has_microphone(&mut self) -> Option<bool> {
        None
    }

    /// Take every event since the last call, oldest first.
    fn poll_events(&mut self) -> Vec<GraphEvent>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The least a backend must do. Everything else comes from the trait's defaults.
    struct Bare;

    impl Graph for Bare {
        fn set_volume(&mut self, _id: StreamId, _volume: f32) -> Result<(), GraphError> {
            Ok(())
        }
        fn set_mute(&mut self, _id: StreamId, _muted: bool) -> Result<(), GraphError> {
            Ok(())
        }
        fn read_volume(&mut self, id: StreamId) -> Result<f32, GraphError> {
            Err(GraphError::NoSuchStream(id))
        }
        fn read_mute(&mut self, _id: StreamId) -> Result<bool, GraphError> {
            Err(GraphError::Disconnected)
        }
        fn connected(&self) -> bool {
            true
        }
        fn poll_events(&mut self) -> Vec<GraphEvent> {
            Vec::new()
        }
    }

    #[test]
    fn a_backend_with_no_microphone_support_says_it_does_not_know() {
        let mut g = Bare;
        g.watch_microphone(true); // accepted, and does nothing
        assert_eq!(g.microphone_peak(), None);
        assert_eq!(g.has_microphone(), None);
    }

    #[test]
    fn errors_say_which_stream_or_that_the_server_is_away() {
        assert_eq!(
            GraphError::NoSuchStream(StreamId(7)).to_string(),
            "stream StreamId(7) no longer exists"
        );
        assert_eq!(
            GraphError::Disconnected.to_string(),
            "audio server is not connected"
        );
        let mut g = Bare;
        assert_eq!(
            g.read_volume(StreamId(3)),
            Err(GraphError::NoSuchStream(StreamId(3)))
        );
        assert_eq!(g.read_mute(StreamId(3)), Err(GraphError::Disconnected));
    }
}
