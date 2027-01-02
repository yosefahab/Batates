//! Kinds of pet: loading them from disk or from the binary.
//!
//! A kind is a folder with a `pet.toml` and a `sheet.png`. Files are read once
//! at startup with `std::fs`, because Bevy's `AssetServer` forbids paths outside
//! its own root by default.

pub mod manifest;

use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use std::collections::HashMap;
use std::fmt;
use std::path::{Component as PathPart, Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;

use crate::core::behaviour::Behaviour;
use manifest::{ManifestError, SheetGrid};

/// The name of a kind of pet, which is also the name of its folder.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PetName(String);

impl PetName {
    /// Returns `None` unless `name` is a single folder name, so a config cannot
    /// reach outside the pets folder.
    pub fn new(name: &str) -> Option<Self> {
        let mut parts = Path::new(name).components();
        let single = matches!(
            (parts.next(), parts.next()),
            (Some(PathPart::Normal(_)), None)
        );
        (single && !name.contains(['/', '\\'])).then(|| Self(name.to_string()))
    }
}

impl fmt::Display for PetName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A pet compiled into the binary, so the app runs with nothing installed.
struct BuiltinPet {
    name: &'static str,
    manifest: &'static str,
    sheet: &'static [u8],
}

macro_rules! builtin_pet {
    ($name:literal) => {
        BuiltinPet {
            name: $name,
            manifest: include_str!(concat!("../../assets/pets/", $name, "/pet.toml")),
            sheet: include_bytes!(concat!("../../assets/pets/", $name, "/sheet.png")),
        }
    };
}

const KOALA: BuiltinPet = builtin_pet!("koala");

const BUILTIN_PETS: [BuiltinPet; 6] = [
    KOALA,
    builtin_pet!("panda"),
    builtin_pet!("felix"),
    builtin_pet!("finn"),
    builtin_pet!("floyd"),
    builtin_pet!("frank"),
];

/// Why a pet could not be loaded.
#[derive(Debug, Error)]
pub enum LoadError {
    #[error("there is no built-in pet with this name, and no folder at {}", .0.display())]
    NotFound(PathBuf),
    #[error("could not read {}: {source}", .path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("sheet.png is not a readable PNG image: {0}")]
    Image(String),
    #[error("pet.toml: {0}")]
    Manifest(#[from] ManifestError),
}

/// A loaded kind of pet, shared by every pet of that kind.
#[derive(Debug)]
pub struct PetKind {
    pub name: PetName,
    pub image: Handle<Image>,
    pub layout: Handle<TextureAtlasLayout>,
    pub grid: SheetGrid,
    pub behaviour: Behaviour,
}

impl PetKind {
    /// Frame size in pixels, as a float vector for hitbox maths.
    pub fn frame_size(&self) -> Vec2 {
        self.grid.frame_size.as_vec2()
    }
}

/// The pets the config asks for, one entry per pet. Never empty.
#[derive(Resource, Debug)]
pub struct Roster(pub Vec<Arc<PetKind>>);

/// Loads every named pet.
///
/// A broken pet is skipped with a warning, because the others still work. The
/// koala steps in when none is left.
pub fn load_roster(
    names: &[PetName],
    pets_dir: &Path,
    images: &mut Assets<Image>,
    layouts: &mut Assets<TextureAtlasLayout>,
) -> Roster {
    let mut loaded: HashMap<&PetName, Option<Arc<PetKind>>> = HashMap::new();
    let mut roster = Vec::with_capacity(names.len());
    for name in names {
        let kind = loaded.entry(name).or_insert_with(|| {
            load(name, pets_dir, images, layouts)
                .inspect_err(|error| warn!("skipped the pet `{name}`: {error}"))
                .ok()
                .map(Arc::new)
        });
        roster.extend(kind.clone());
    }

    if roster.is_empty() {
        warn!("no pet could be loaded; using the built-in koala");
        let name = PetName(KOALA.name.to_string());
        let koala = build(name, KOALA.manifest, KOALA.sheet, images, layouts)
            .expect("the built-in koala is valid");
        roster.push(Arc::new(koala));
    }
    Roster(roster)
}

/// Loads one pet. A folder in `pets_dir` wins over a built-in pet.
fn load(
    name: &PetName,
    pets_dir: &Path,
    images: &mut Assets<Image>,
    layouts: &mut Assets<TextureAtlasLayout>,
) -> Result<PetKind, LoadError> {
    let dir = pets_dir.join(&name.0);
    if dir.is_dir() {
        let manifest_path = dir.join("pet.toml");
        let manifest =
            std::fs::read_to_string(&manifest_path).map_err(|source| LoadError::Read {
                path: manifest_path,
                source,
            })?;
        let sheet_path = dir.join("sheet.png");
        let sheet = std::fs::read(&sheet_path).map_err(|source| LoadError::Read {
            path: sheet_path,
            source,
        })?;
        return build(name.clone(), &manifest, &sheet, images, layouts);
    }

    let pet = BUILTIN_PETS
        .iter()
        .find(|pet| pet.name == name.0)
        .ok_or(LoadError::NotFound(dir))?;
    build(name.clone(), pet.manifest, pet.sheet, images, layouts)
}

/// Validates a pet's two files and turns them into Bevy assets.
fn build(
    name: PetName,
    manifest: &str,
    sheet: &[u8],
    images: &mut Assets<Image>,
    layouts: &mut Assets<TextureAtlasLayout>,
) -> Result<PetKind, LoadError> {
    let image = Image::from_buffer(
        sheet,
        ImageType::Extension("png"),
        CompressedImageFormats::NONE,
        true,
        ImageSampler::nearest(),
        RenderAssetUsages::default(),
    )
    .map_err(|error| LoadError::Image(error.to_string()))?;

    let (grid, behaviour) = manifest::parse(manifest, image.size())?;
    let layout =
        TextureAtlasLayout::from_grid(grid.frame_size, grid.columns, grid.rows, None, None);

    Ok(PetKind {
        name,
        image: images.add(image),
        layout: layouts.add(layout),
        grid,
        behaviour,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::behaviour::AnimationId;
    use crate::core::brain::{BrainInput, BrainStep, PetBrain, step_brain};
    use crate::core::rng::{PetRng, Seed};
    use std::collections::HashSet;
    use std::time::Duration;

    fn name(name: &str) -> PetName {
        PetName::new(name).expect("test names are valid")
    }

    /// The repo's own pets, used as if a user had installed them.
    fn repo_pets() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/pets")
    }

    fn no_pets() -> PathBuf {
        PathBuf::from("/nonexistent/pets")
    }

    fn roster(names: &[PetName], dir: &Path) -> Vec<Arc<PetKind>> {
        load_roster(names, dir, &mut Assets::default(), &mut Assets::default()).0
    }

    fn try_build(manifest: &str, sheet: &[u8]) -> Result<PetKind, LoadError> {
        build(
            name("test"),
            manifest,
            sheet,
            &mut Assets::default(),
            &mut Assets::default(),
        )
    }

    #[test]
    fn a_name_is_never_a_path() {
        for bad in ["", ".", "..", "../etc", "a/b", "a/", "/", "a\\b"] {
            assert_eq!(PetName::new(bad), None, "{bad:?}");
        }
        for good in ["koala", "my_cat", "My Cat 2"] {
            assert!(PetName::new(good).is_some(), "{good:?}");
        }
    }

    /// Every built-in pet must load, and each of its animations except the drag
    /// must lead on to others.
    #[test]
    fn builtin_pets_are_valid_and_never_get_stuck() {
        for pet in &BUILTIN_PETS {
            let kind = try_build(pet.manifest, pet.sheet)
                .unwrap_or_else(|error| panic!("{}: {error}", pet.name));
            let pet_behaviour = &kind.behaviour;
            for start in (0..pet_behaviour.animations.len()).map(AnimationId) {
                if start == pet_behaviour.reactions.drag {
                    continue;
                }
                let mut rng = PetRng::from_seed(Seed(11));
                let mut brain = PetBrain::new(start, pet_behaviour, &mut rng);
                let input = BrainInput {
                    interrupt: None,
                    played: true,
                    arrived: true,
                };
                let mut seen = HashSet::new();
                for _ in 0..5_000 {
                    let dt = Duration::from_millis(50);
                    if let BrainStep::Enter(next) =
                        step_brain(&mut brain, pet_behaviour, input, dt, &mut rng)
                    {
                        seen.insert(next);
                    }
                }
                assert!(
                    seen.len() >= 3,
                    "{} from {start:?} reached only {seen:?}",
                    pet.name
                );
            }
        }
    }

    #[test]
    fn different_pets_load_together_and_equal_pets_share_one_kind() {
        let names = [name("koala"), name("finn"), name("finn")];
        let pets = roster(&names, &no_pets());
        assert_eq!(pets.len(), 3);
        assert_ne!(pets[0].frame_size(), pets[1].frame_size());
        assert!(Arc::ptr_eq(&pets[1], &pets[2]));
    }

    #[test]
    fn a_broken_pet_does_not_stop_the_others() {
        let pets = roster(&[name("ghost"), name("finn")], &no_pets());
        let names: Vec<_> = pets.iter().map(|kind| kind.name.to_string()).collect();
        assert_eq!(names, ["finn"]);
    }

    #[test]
    fn the_koala_steps_in_when_nothing_loads() {
        let pets = roster(&[name("ghost")], &no_pets());
        assert_eq!(pets.len(), 1);
        assert_eq!(pets[0].name, name("koala"));
    }

    /// A folder without the two files is an error even for a built-in name,
    /// which shows that the folder was preferred.
    #[test]
    fn a_user_folder_wins_over_a_builtin_pet() {
        let dir = std::env::temp_dir().join(format!("batates-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("koala")).expect("the temp dir is writable");
        let result = load(
            &name("koala"),
            &dir,
            &mut Assets::default(),
            &mut Assets::default(),
        );
        std::fs::remove_dir_all(&dir).expect("the test created this folder");
        assert!(matches!(result, Err(LoadError::Read { .. })), "{result:?}");
    }

    #[test]
    fn a_user_folder_loads_from_disk() {
        let result = load(
            &name("panda"),
            &repo_pets(),
            &mut Assets::default(),
            &mut Assets::default(),
        );
        assert_eq!(result.expect("the repo's panda is valid").grid.columns, 49);
    }

    #[test]
    fn a_damaged_image_is_reported_as_an_image() {
        assert!(matches!(
            try_build(KOALA.manifest, b"not a png"),
            Err(LoadError::Image(_))
        ));
    }
}
