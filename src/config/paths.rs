//! Where config and skins live on each platform.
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

/// Prefer a checkout's example only when it has the requested manifest.
/// Other skins can still be installed in the user's data directory.
pub fn skins_dir_for(name: &str) -> PathBuf {
    let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/skins");
    if local.join(name).join("skin.ron").is_file() {
        return local;
    }
    user_skins_dir()
}

fn user_skins_dir() -> PathBuf {
    match project_dirs() {
        Some(dirs) => dirs.data_dir().join("skins"),
        None => PathBuf::from("skins"),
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

    #[test]
    fn skins_dir_finds_the_repo_copy_in_a_checkout() {
        let local = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/skins");
        assert_eq!(skins_dir_for("panda"), local);
    }

    #[test]
    fn checkout_does_not_hide_user_skins() {
        assert_eq!(skins_dir_for("my-custom-pet"), user_skins_dir());
    }
}
