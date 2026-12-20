//! Types shared by the engine, the config matcher and graph backends.

/// Opaque id of a stream, valid while the stream lives. Never an identity: apps are tracked by
/// match rules, not by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StreamId(pub u64);

/// Whether a stream plays audio to you or captures your microphone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// `Stream/Output/Audio`: what you hear.
    Playback,
    /// `Stream/Input/Audio`: what is recorded.
    Capture,
}

/// The `PipeWire` properties the match rules look at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamProps {
    /// `application.process.binary`.
    pub binary: Option<String>,
    /// `application.name`.
    pub name: Option<String>,
    /// `media.name`.
    pub media: Option<String>,
}
