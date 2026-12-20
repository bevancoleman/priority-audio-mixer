//! Tells the daemon when its config file is saved.

use std::path::Path;

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use tokio::sync::mpsc::UnboundedSender;

/// Send `()` on `tx` whenever `file` is created, written or replaced. Editors differ (some write
/// in place, some write a temp file and rename it over), so the directory is watched and events
/// are filtered by name. Hold on to the result: dropping it stops the watch.
///
/// Returns `None`, after logging why, when the directory cannot be watched. The daemon then
/// works as before, and needs a restart to see edits.
pub fn watch(file: &Path, tx: UnboundedSender<()>) -> Option<RecommendedWatcher> {
    let dir = file.parent()?;
    let name = file.file_name()?.to_owned();
    let mut watcher =
        match notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if let Ok(event) = event
                && !event.kind.is_access()
                && event
                    .paths
                    .iter()
                    .any(|p| p.file_name() == Some(name.as_os_str()))
            {
                let _ = tx.send(());
            }
        }) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!("cannot watch the config for changes ({e}); restart to apply edits");
                return None;
            }
        };
    if let Err(e) = watcher.watch(dir, RecursiveMode::NonRecursive) {
        tracing::warn!(
            "cannot watch {} for changes ({e}); restart to apply edits",
            dir.display()
        );
        return None;
    }
    Some(watcher)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn saving_the_file_by_writing_or_by_renaming_is_noticed() {
        let dir = std::env::temp_dir().join(format!("pamd-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        std::fs::write(&file, "a").unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let _watcher = watch(&file, tx).expect("a temp dir can be watched");

        std::fs::write(&file, "b").unwrap();
        tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .expect("a write is noticed")
            .unwrap();
        while rx.try_recv().is_ok() {}

        let temp = dir.join(".config.toml.swp");
        std::fs::write(&temp, "c").unwrap();
        std::fs::rename(&temp, &file).unwrap();
        tokio::time::timeout(Duration::from_secs(3), rx.recv())
            .await
            .expect("a rename over the file is noticed")
            .unwrap();
        while rx.try_recv().is_ok() {}

        // Events from the rename can still be on their way: let them land and drop them.
        tokio::time::sleep(Duration::from_millis(500)).await;
        while rx.try_recv().is_ok() {}

        std::fs::write(dir.join("other.txt"), "x").unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(rx.try_recv().is_err(), "other files are ignored");
    }
}
