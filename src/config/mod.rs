//! User configuration.
//!
//! Two types: [`RawConfig`] mirrors the file and is all-optional, [`Config`] is
//! validated and concrete. Nothing downstream ever sees an unchecked number.

pub mod paths;

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use thiserror::Error;

use crate::core::kind::PetName;
use crate::core::rng::Seed;
use crate::core::screen::PetScale;

/// The most pets a config can ask for.
pub const MAX_PETS: usize = 64;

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
    #[error("scale must be from 1 to {}, got {got}", PetScale::MAX)]
    Scale { got: u32 },
    #[error("{field} must be greater than zero")]
    NotPositive { field: &'static str },
    #[error("`{name}` is not a pet name: use the name of a folder, not a path")]
    PetName { name: String },
}

/// The file as written on disk. Every field optional so a partial config works.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawConfig {
    #[serde(default)]
    pub app: RawApp,
    #[serde(default)]
    pub behavior: RawBehavior,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawApp {
    pub pets: Option<Vec<String>>,
    pub scale: Option<u32>,
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawBehavior {
    pub click_to_summon: Option<bool>,
    pub wander: Option<bool>,
    pub double_click_ms: Option<u64>,
}

/// Validated configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// One name per pet on screen. Never empty.
    pub pets: Vec<PetName>,
    pub scale: PetScale,
    pub seed: Seed,
    pub click_to_summon: bool,
    /// Whether pets go anywhere by themselves.
    pub wander: bool,
    /// Two clicks closer together than this are a double click.
    pub double_click: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pets: vec![PetName::new("tato").expect("tato is a folder name")],
            scale: PetScale::new(2).expect("2 is a valid scale"),
            seed: Seed(0),
            click_to_summon: true,
            wander: true,
            double_click: Duration::from_millis(250),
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
            config.scale = PetScale::new(scale).ok_or(ConfigError::Scale { got: scale })?;
        }

        if let Some(seed) = raw.app.seed {
            config.seed = Seed(seed);
        }

        if let Some(click_to_summon) = raw.behavior.click_to_summon {
            config.click_to_summon = click_to_summon;
        }

        if let Some(wander) = raw.behavior.wander {
            config.wander = wander;
        }

        if let Some(ms) = raw.behavior.double_click_ms {
            if ms == 0 {
                return Err(ConfigError::NotPositive {
                    field: "double_click_ms",
                });
            }
            config.double_click = Duration::from_millis(ms);
        }

        Ok(config)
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

/// Why a setting could not be saved.
#[derive(Debug, Error)]
pub enum SaveError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Parse(#[from] toml_edit::TomlError),
    #[error("`{0}` is not a table")]
    NotATable(&'static str),
}

/// A setting that the tray menu can change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    Pets(Vec<PetName>),
    ClickToSummon(bool),
    Wander(bool),
}

impl Setting {
    /// The table and the key of this setting in the file.
    fn key(&self) -> (&'static str, &'static str) {
        match self {
            Self::Pets(_) => ("app", "pets"),
            Self::ClickToSummon(_) => ("behavior", "click_to_summon"),
            Self::Wander(_) => ("behavior", "wander"),
        }
    }

    fn value(&self) -> toml_edit::Value {
        match self {
            Self::Pets(names) => {
                let names = names.iter().map(PetName::as_str);
                names.collect::<toml_edit::Array>().into()
            }
            Self::ClickToSummon(on) | Self::Wander(on) => (*on).into(),
        }
    }
}

/// The pets to save: those on screen, and those that could not be loaded, so that a
/// pet comes back once the user has fixed it.
pub fn pets_to_save<'a>(
    on_screen: impl Iterator<Item = &'a PetName>,
    broken: &'a [PetName],
) -> Setting {
    Setting::Pets(on_screen.chain(broken).take(MAX_PETS).cloned().collect())
}

/// Writes one setting to the config file and leaves the rest of the file as it
/// is. Creates the file if there is none.
pub fn save(path: &Path, setting: &Setting) -> Result<(), SaveError> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error.into()),
    };
    let text = with_setting(&text, setting)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    Ok(std::fs::write(path, text)?)
}

/// The text of a config file with one setting replaced.
fn with_setting(text: &str, setting: &Setting) -> Result<String, SaveError> {
    let (table_name, key) = setting.key();
    let mut document: toml_edit::DocumentMut = text.parse()?;
    let table = document
        .entry(table_name)
        .or_insert(toml_edit::table())
        .as_table_like_mut()
        .ok_or(SaveError::NotATable(table_name))?;
    let mut value = setting.value();
    match table.get_mut(key).and_then(toml_edit::Item::as_value_mut) {
        Some(old) => {
            // Keeps a comment that follows the value.
            *value.decor_mut() = old.decor().clone();
            *old = value;
        }
        None => {
            table.insert(key, toml_edit::Item::Value(value));
        }
    }
    Ok(document.to_string())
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

    fn name(name: &str) -> PetName {
        PetName::new(name).expect("test names are valid")
    }

    fn names(config: &Config) -> Vec<String> {
        config.pets.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn empty_config_is_all_defaults() {
        let config = parse("").expect("empty is valid");
        assert_eq!(names(&config), ["tato"]);
        assert_eq!(Some(config.scale), PetScale::new(2));
        assert!(config.click_to_summon && config.wander);
    }

    #[test]
    fn partial_config_keeps_other_defaults() {
        let config = parse("[app]\npets = [\"felix\"]\n").expect("valid");
        assert_eq!(names(&config), ["felix"]);
        assert_eq!(
            Some(config.scale),
            PetScale::new(2),
            "untouched fields keep their default"
        );
    }

    #[test]
    fn full_config_parses() {
        let config = parse(
            r#"
            [app]
            pets = ["frank", "floyd", "floyd"]
            scale = 3
            seed = 99

            [behavior]
            click_to_summon = false
            wander = false
            double_click_ms = 300
            "#,
        )
        .expect("valid");
        assert_eq!(names(&config), ["frank", "floyd", "floyd"]);
        assert_eq!(Some(config.scale), PetScale::new(3));
        assert_eq!(config.seed, Seed(99));
        assert!(!config.click_to_summon && !config.wander);
        assert_eq!(config.double_click, Duration::from_millis(300));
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
        let pets = |count| parse(&format!("[app]\npets = {:?}\n", vec!["floyd"; count]));
        assert!(matches!(pets(0), Err(ConfigError::PetCount { got: 0 })));
        assert!(pets(64).is_ok());
        assert!(matches!(pets(65), Err(ConfigError::PetCount { got: 65 })));
    }

    #[test]
    fn the_scale_is_a_small_whole_number() {
        for bad in [0, 9] {
            assert!(matches!(
                parse(&format!("[app]\nscale = {bad}\n")),
                Err(ConfigError::Scale { got }) if got == bad
            ));
        }
        assert!(matches!(
            parse("[app]\nscale = 1.5\n"),
            Err(ConfigError::Parse { .. })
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
            parse("[app]\npets = [\"floyd\", \"../../etc\"]\n"),
            Err(ConfigError::PetName { name }) if name == "../../etc"
        ));
    }

    #[test]
    fn saving_the_pets_keeps_the_rest_of_the_file() {
        let names = vec![name("floyd"), name("tato")];
        let setting = Setting::Pets(names.clone());
        let save = |text| with_setting(text, &setting).expect("the file is valid");
        assert_eq!(
            save("# mine\n[app]\npets = [\"felix\"] # friends\nscale = 3\n"),
            "# mine\n[app]\npets = [\"floyd\", \"tato\"] # friends\nscale = 3\n"
        );
        for text in [
            "",
            "[app]\nscale = 3\n",
            "[behavior]\nclick_to_summon = false\n",
        ] {
            let saved = parse(&save(text)).expect("the saved file is valid");
            assert_eq!(saved.pets, names, "{text:?}");
        }
    }

    #[test]
    fn a_pet_that_could_not_be_loaded_stays_in_the_file() {
        let broken = [name("my_cat")];
        assert_eq!(
            pets_to_save([name("tato"), name("floyd")].iter(), &broken),
            Setting::Pets(vec![name("tato"), name("floyd"), name("my_cat")])
        );
        let many = vec![name("tato"); MAX_PETS];
        assert_eq!(
            pets_to_save(many.iter(), &broken),
            Setting::Pets(many.clone()),
            "a longer list would not load"
        );
    }

    #[test]
    fn a_file_that_cannot_be_edited_is_not_overwritten() {
        let setting = Setting::Pets(vec![name("floyd")]);
        assert!(with_setting("[app", &setting).is_err());
        assert!(with_setting("app = 1", &setting).is_err());
    }

    #[test]
    fn a_saved_switch_is_read_back() {
        let text = "[behavior]\nwander = true # lively\n";
        let text = with_setting(text, &Setting::Wander(false)).expect("the file is valid");
        assert_eq!(text, "[behavior]\nwander = false # lively\n");
        let text = with_setting(&text, &Setting::ClickToSummon(false)).expect("the file is valid");
        let config = parse(&text).expect("the saved file is valid");
        assert!(!config.wander && !config.click_to_summon);
    }

    /// The example file claims to show the defaults.
    #[test]
    fn the_example_file_holds_the_defaults() {
        let example = parse(include_str!("../../config.example.toml")).expect("it is valid");
        assert_eq!(format!("{example:?}"), format!("{:?}", Config::default()));
    }

    #[test]
    fn missing_file_yields_none_not_an_error() {
        let result = load_config(Path::new("/nonexistent/batates/config.toml"));
        assert!(matches!(result, Ok(None)));
    }
}
