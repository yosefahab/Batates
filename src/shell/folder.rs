//! Showing a folder to the user.

use log::error;
use std::path::PathBuf;
use std::process::Command;

#[cfg(target_os = "macos")]
const FILE_MANAGER: &str = "open";
#[cfg(target_os = "linux")]
const FILE_MANAGER: &str = "xdg-open";
#[cfg(target_os = "windows")]
const FILE_MANAGER: &str = "explorer";

/// Opens `dir` in the system's file manager.
///
/// It waits on its own thread, because some file managers only return when
/// their window closes. The exit status means nothing: Windows Explorer always
/// reports a failure.
pub fn show(dir: PathBuf) {
    std::thread::spawn(move || {
        if let Err(error) = Command::new(FILE_MANAGER).arg(&dir).status() {
            error!("could not open {}: {error}", dir.display());
        }
    });
}
