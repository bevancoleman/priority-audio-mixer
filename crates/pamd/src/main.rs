//! `pamd`: the Priority Audio Mixer daemon.

fn main() {
    tracing_subscriber::fmt().with_target(false).init();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        "pamd starting (scaffold, no audio control yet)"
    );
}
