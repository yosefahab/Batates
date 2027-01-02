//! User configuration.
//!
//! Two types: [`RawConfig`] mirrors the file and is all-optional, [`Config`] is
//! validated and concrete. Nothing downstream ever sees an unchecked number.

pub mod paths;

use bevy::prelude::*;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use thiserror::Error;

use crate::core::input::GestureConfig;
use crate::core::rng::Seed;
use crate::kind::PetName;

/// The most pets a config can ask for.
const MAX_PETS: usize = 64;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("could not read config at {path}: {source}")]
    Read {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("could not parse config at {path}: {source}")]
    Parse {
        path: String,
        #[source]
        source: Box<toml::de::Error>,
    },
    #[error("pets must list from 1 to {MAX_PETS} names, got {got}")]
    PetCount { got: usize },
    #[error("scale must be greater than 0 and at most 16, got {got}")]
    Scale { got: f32 },
    #[error("{field} must be greater than zero")]
    NotPositive { field: &'static str },
    #[error("`{name}` is not a pet name: use the name of a folder, not a path")]
    PetName { name: String },
}

/// Sprite scale multiplier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PetScale(pub f32);

/// The file as written on disk. Every field optional so a partial config works.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawConfig {
    #[serde(default)]
    pub app: RawApp,
    #[serde(default)]
    pub behavior: RawBehavior,
    #[serde(default)]
    pub debug: RawDebug,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawDebug {
    pub overlay: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawApp {
    pub pets: Option<Vec<String>>,
    pub scale: Option<f32>,
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawBehavior {
    pub click_to_summon: Option<bool>,
    pub double_click_ms: Option<u64>,
    pub drag_threshold_ms: Option<u64>,
}

/// Validated configuration.
#[derive(Resource, Debug, Clone)]
pub struct Config {
    /// One name per pet on screen. Never empty.
    pub pets: Vec<PetName>,
    pub scale: PetScale,
    pub seed: Seed,
    pub click_to_summon: bool,
    pub gestures: GestureConfig,
    /// Draws each pet's hitbox and the cursor the app believes in.
    pub debug_overlay: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pets: vec![PetName::new("koala").expect("koala is a folder name")],
            scale: PetScale(1.5),
            seed: Seed(0),
            click_to_summon: true,
            gestures: GestureConfig::default(),
            debug_overlay: false,
        }
    }
}

impl TryFrom<RawConfig> for Config {
    type Error = ConfigError;

    fn try_from(raw: RawConfig) -> Result<Self, Self::Error> {
        let mut config = Config::default();

        if let Some(pets) = raw.app.pets {
            if !(1..=MAX_PETS).contains(&pets.len()) {
                return Err(ConfigError::PetCount { got: pets.len() });
            }
            config.pets = pets
                .into_iter()
                .map(|name| PetName::new(&name).ok_or(ConfigError::PetName { name }))
                .collect::<Result<_, _>>()?;
        }

        if let Some(scale) = raw.app.scale {
            if !(scale.is_finite() && scale > 0.0 && scale <= 16.0) {
                return Err(ConfigError::Scale { got: scale });
            }
            config.scale = PetScale(scale);
        }

        if let Some(seed) = raw.app.seed {
            config.seed = Seed(seed);
        }

        if let Some(click_to_summon) = raw.behavior.click_to_summon {
            config.click_to_summon = click_to_summon;
        }

        if let Some(overlay) = raw.debug.overlay {
            config.debug_overlay = overlay;
        }

        config.gestures.double_click =
            positive_millis(raw.behavior.double_click_ms, "double_click_ms")?
                .unwrap_or(config.gestures.double_click);
        config.gestures.drag_threshold =
            positive_millis(raw.behavior.drag_threshold_ms, "drag_threshold_ms")?
                .unwrap_or(config.gestures.drag_threshold);

        Ok(config)
    }
}

fn positive_millis(
    value: Option<u64>,
    field: &'static str,
) -> Result<Option<Duration>, ConfigError> {
    match value {
        None => Ok(None),
        Some(0) => Err(ConfigError::NotPositive { field }),
        Some(ms) => Ok(Some(Duration::from_millis(ms))),
    }
}

/// Reads the config file if it is there.
///
/// `Ok(None)` means the file is absent, which is expected and yields defaults.
/// `Err` means it exists but is unusable: a typo should be reported, not
/// silently ignored, so the caller is expected to fail loudly.
pub fn load_config(path: &Path) -> Result<Option<Config>, ConfigError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(ConfigError::Read {
                path: path.display().to_string(),
                source,
            });
        }
    };

    let raw: RawConfig = toml::from_str(&text).map_err(|source| ConfigError::Parse {
        path: path.display().to_string(),
        source: Box::new(source),
    })?;

    Config::try_from(raw).map(Some)
}

/// Resolves the config path: `$BATATES_CONFIG` wins, else the platform default.
///
/// Env is read here, at the edge, so nothing deeper depends on ambient state.
pub fn config_path() -> PathBuf {
    match std::env::var_os("BATATES_CONFIG") {
        Some(path) => PathBuf::from(path),
        None => paths::default_config_path(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Config, ConfigError> {
        let raw: RawConfig = toml::from_str(text).map_err(|source| ConfigError::Parse {
            path: "test".into(),
            source: Box::new(source),
        })?;
        Config::try_from(raw)
    }

    fn names(config: &Config) -> Vec<String> {
        config.pets.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn empty_config_is_all_defaults() {
        let config = parse("").expect("empty is valid");
        assert_eq!(names(&config), ["koala"]);
        assert_eq!(config.scale.0, 1.5);
        assert!(config.click_to_summon);
    }

    #[test]
    fn partial_config_keeps_other_defaults() {
        let config = parse("[app]\npets = [\"floyd\"]\n").expect("valid");
        assert_eq!(names(&config), ["floyd"]);
        assert_eq!(config.scale.0, 1.5, "untouched fields keep their default");
    }

    #[test]
    fn full_config_parses() {
        let config = parse(
            r#"
            [app]
            pets = ["panda", "floyd", "floyd"]
            scale = 2.0
            seed = 99

            [behavior]
            click_to_summon = false
            double_click_ms = 300
            drag_threshold_ms = 100
            "#,
        )
        .expect("valid");
        assert_eq!(names(&config), ["panda", "floyd", "floyd"]);
        assert_eq!(config.scale.0, 2.0);
        assert_eq!(config.seed, Seed(99));
        assert!(!config.click_to_summon);
        assert_eq!(config.gestures.double_click, Duration::from_millis(300));
    }

    /// A typo must be an error, not a silently ignored default.
    #[test]
    fn unknown_keys_are_rejected() {
        assert!(matches!(
            parse("[app]\nwalk_spede = 3\n"),
            Err(ConfigError::Parse { .. })
        ));
        assert!(matches!(
            parse("[nonsense]\nx = 1\n"),
            Err(ConfigError::Parse { .. })
        ));
    }

    #[test]
    fn the_number_of_pets_is_limited() {
        let pets = |count| parse(&format!("[app]\npets = {:?}\n", vec!["koala"; count]));
        assert!(matches!(pets(0), Err(ConfigError::PetCount { got: 0 })));
        assert!(pets(64).is_ok());
        assert!(matches!(pets(65), Err(ConfigError::PetCount { got: 65 })));
    }

    #[test]
    fn non_positive_scale_is_rejected() {
        assert!(matches!(
            parse("[app]\nscale = 0.0\n"),
            Err(ConfigError::Scale { .. })
        ));
        assert!(matches!(
            parse("[app]\nscale = -2.0\n"),
            Err(ConfigError::Scale { .. })
        ));
    }

    #[test]
    fn zero_durations_are_rejected() {
        assert!(matches!(
            parse("[behavior]\ndouble_click_ms = 0\n"),
            Err(ConfigError::NotPositive {
                field: "double_click_ms"
            })
        ));
    }

    #[test]
    fn a_pet_cannot_be_a_path() {
        assert!(matches!(
            parse("[app]\npets = [\"koala\", \"../../etc\"]\n"),
            Err(ConfigError::PetName { name }) if name == "../../etc"
        ));
    }

    #[test]
    fn missing_file_yields_none_not_an_error() {
        let result = load_config(Path::new("/nonexistent/batates/config.toml"));
        assert!(matches!(result, Ok(None)));
    }
}
