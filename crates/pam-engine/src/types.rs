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

/// The `PipeWire` properties of a stream: the three the match rules look at, and two more
/// for showing and detecting it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamProps {
    /// `application.process.binary`.
    pub binary: Option<String>,
    /// `application.name`.
    pub name: Option<String>,
    /// `media.name`.
    pub media: Option<String>,
    /// `application.icon_name`, a name in the icon theme. Not used for matching.
    pub icon: Option<String>,
    /// `application.process.id`. Not used for matching. Inside a Flatpak sandbox this is the id
    /// in the sandbox, which is not a process on the host.
    pub pid: Option<u32>,
    /// `pipewire.access.portal.app_id`: the Flatpak app id of a sandboxed program, such as
    /// `com.mojang.Minecraft`, which says far more than its binary (`java`).
    pub flatpak: Option<String>,
    /// `media.role`, lowercase: what the program says its sound is (`game`, `music`, `phone`).
    pub role: Option<String>,
}
