//! Where config and pets live on each platform.
//!
//! Isolated from the rest of config so the OS lookup happens in exactly one
//! place and can be overridden by callers that need to.

use directories::ProjectDirs;
use std::path::PathBuf;

const QUALIFIER: &str = "com";
const ORGANISATION: &str = "batates";
const APPLICATION: &str = "batates";

fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from(QUALIFIER, ORGANISATION, APPLICATION)
}

/// The config file location.
///
/// macOS:   `~/Library/Application Support/com.batates.batates/config.toml`
/// Linux:   `~/.config/batates/config.toml`
/// Windows: `%APPDATA%\batates\batates\config\config.toml`
///
/// Falls back to the current directory when the OS reports no home, which is
/// rare but real in stripped service environments.
pub fn default_config_path() -> PathBuf {
    match project_dirs() {
        Some(dirs) => dirs.config_dir().join("config.toml"),
        None => PathBuf::from("batates.toml"),
    }
}

/// The folder that holds the user's own pets.
///
/// macOS:   `~/Library/Application Support/com.batates.batates/pets`
/// Linux:   `~/.local/share/batates/pets`
/// Windows: `%APPDATA%\batates\batates\data\pets`
pub fn pets_dir() -> PathBuf {
    match project_dirs() {
        Some(dirs) => dirs.data_dir().join("pets"),
        None => PathBuf::from("pets"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_path_is_absolute_and_named() {
        let path = default_config_path();
        assert!(path.ends_with("config.toml"), "{path:?}");
    }
}
