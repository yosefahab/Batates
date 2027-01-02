//! Noticing what the user changes in a folder.

use log::warn;
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

/// Asks the system to report changes in a folder. Nothing runs until there is one.
pub struct FolderWatch {
    /// The reports stop when this is dropped.
    _watcher: RecommendedWatcher,
    changes: Receiver<()>,
}

impl FolderWatch {
    /// Watches `dir` and everything in it, even if the user deletes it and makes it
    /// again. It can also be a single file.
    ///
    /// Without a watch the app still works, so a problem is only a warning.
    pub fn new(dir: &Path) -> Option<Self> {
        Self::start(dir)
            .inspect_err(|error| warn!("could not watch {}: {error}", dir.display()))
            .ok()
    }

    fn start(dir: &Path) -> notify::Result<Self> {
        // The watch is on the parent, because one on `dir` ends when `dir` is deleted.
        let (Some(parent), Some(name)) = (dir.parent(), dir.file_name()) else {
            return Err(notify::Error::path_not_found());
        };
        std::fs::create_dir_all(parent)?;
        // Changes are reported by their real paths, without symlinks.
        let parent = parent.canonicalize()?;
        let dir: PathBuf = parent.join(name);

        let (sender, changes) = channel();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            // Linux also reports reading. An error means that changes were missed.
            let changed = event.map_or(true, |event| {
                !event.kind.is_access() && event.paths.iter().any(|path| path.starts_with(&dir))
            });
            if changed {
                // The app is quitting if nobody listens.
                let _ = sender.send(());
            }
        })?;
        watcher.watch(&parent, RecursiveMode::Recursive)?;
        Ok(Self {
            _watcher: watcher,
            changes,
        })
    }

    /// Whether anything changed since the last call.
    pub fn changed(&self) -> bool {
        self.changes.try_iter().count() > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Whether a change arrives in the next seconds. It also waits for the last of
    /// the reports that belong together.
    fn changes(watch: &FolderWatch, wait: Duration) -> bool {
        let changed = watch.changes.recv_timeout(wait).is_ok();
        while watch
            .changes
            .recv_timeout(Duration::from_millis(500))
            .is_ok()
        {}
        changed
    }

    #[test]
    fn a_single_file_can_be_watched() {
        let long = Duration::from_secs(10);
        let root = std::env::temp_dir().join(format!("batates-{}-file", std::process::id()));
        let file = root.join("batates.desktop");
        let watch = FolderWatch::new(&file).expect("the temp dir can be watched");

        std::fs::write(&file, "Hidden=false").expect("the temp dir is writable");
        assert!(changes(&watch, long), "a new file");
        std::fs::write(&file, "Hidden=true").expect("the temp dir is writable");
        assert!(changes(&watch, long), "new text");
        std::fs::remove_file(&file).expect("the file exists");
        assert!(changes(&watch, long), "the file is gone");
        std::fs::write(root.join("other.desktop"), "").expect("the temp dir is writable");
        assert!(!changes(&watch, Duration::from_secs(1)), "another file");
        std::fs::remove_dir_all(&root).expect("the test created this folder");
    }

    #[test]
    fn every_change_in_the_folder_is_noticed() {
        let long = Duration::from_secs(10);
        let root = std::env::temp_dir().join(format!("batates-{}-watch", std::process::id()));
        let pets = root.join("pets");
        let pet = pets.join("bob");
        let watch = FolderWatch::new(&pets).expect("the temp dir can be watched");

        std::fs::create_dir_all(&pet).expect("the temp dir is writable");
        assert!(changes(&watch, long), "a new folder");
        std::fs::write(pet.join("pet.toml"), "fps = 8").expect("the temp dir is writable");
        assert!(changes(&watch, long), "a new file");
        std::fs::remove_dir_all(&pets).expect("the folder exists");
        assert!(changes(&watch, long), "the whole folder is gone");
        std::fs::create_dir_all(&pet).expect("the temp dir is writable");
        assert!(changes(&watch, long), "the folder is back");

        std::fs::write(root.join("config.toml"), "").expect("the temp dir is writable");
        std::fs::read_dir(&pet).expect("the folder exists").count();
        let short = Duration::from_secs(1);
        assert!(
            !changes(&watch, short),
            "a file next to it, and a look inside"
        );
        std::fs::remove_dir_all(&root).expect("the test created this folder");
    }
}
