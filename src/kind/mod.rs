//! Finding and loading pets, from the pets folder or from the binary.
//!
//! A pet is a folder with a `pet.toml` and one PNG image per animation.

pub mod manifest;

use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use thiserror::Error;

use crate::core::kind::{CANVAS, PetKind, PetName, Strip};
use manifest::{ManifestError, Parsed};

/// A pet compiled into the binary, so the app runs with nothing installed.
struct BuiltinPet {
    name: &'static str,
    manifest: &'static str,
    /// The PNG image of each animation, by animation name.
    strips: &'static [(&'static str, &'static [u8])],
}

macro_rules! builtin_pet {
    ($dir:literal, $name:literal, [$($animation:literal),+ $(,)?]) => {
        BuiltinPet {
            name: $name,
            manifest: include_str!(concat!("../../assets/", $dir, "/pet.toml")),
            strips: &[$((
                $animation,
                include_bytes!(concat!("../../assets/", $dir, "/", $animation, ".png")),
            )),+],
        }
    };
}

macro_rules! frog {
    ($dir:literal, $name:literal) => {
        builtin_pet!(
            $dir,
            $name,
            [
                "chilling",
                "dragged",
                "eating",
                "idle",
                "jumping",
                "sending_love",
                "sitting",
                "walking",
            ]
        )
    };
}

const TATO: BuiltinPet = builtin_pet!(
    "pets/tato",
    "tato",
    [
        "approach",
        "blow",
        "bonk",
        "bubble",
        "chew",
        "climb",
        "copter",
        "dizzy",
        "drag",
        "guitar",
        "hello",
        "high_five",
        "hop",
        "hover",
        "idle",
        "limbo",
        "nap",
        "run",
        "snack",
        "sneeze",
        "splat",
        "stall",
        "trip",
        "vibe",
        "walk",
    ]
);

const BUILTIN_PETS: [BuiltinPet; 5] = [
    TATO,
    frog!("pets/felix", "felix"),
    frog!("pets/finn", "finn"),
    frog!("pets/floyd", "floyd"),
    frog!("pets/frank", "frank"),
];

/// The simple pet that authors copy and draw over.
const STARTER: BuiltinPet = builtin_pet!("starter", "my_pet", ["drag", "idle", "walk"]);

/// Why a pet could not be loaded.
#[derive(Debug, Error)]
pub enum LoadError {
    #[error("there is no built-in pet with this name, and no folder at {}", .0.display())]
    NotFound(PathBuf),
    #[error("could not read {file}: {source}")]
    Read {
        file: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{file} is not a readable PNG image: {reason}")]
    Image { file: String, reason: String },
    #[error(
        "{file} is {width}x{height} pixels; it must be a row of 1 to {} frames of {CANVAS}x{CANVAS}",
        Strip::MAX_FRAMES
    )]
    Size {
        file: String,
        width: u32,
        height: u32,
    },
    #[error("pet.toml: {0}")]
    Manifest(#[from] ManifestError),
}

/// Loads one pet. A folder in `pets_dir` wins over a built-in pet.
pub fn load(name: &PetName, pets_dir: &Path) -> Result<PetKind, LoadError> {
    check(name, pets_dir).map(|(kind, _)| kind)
}

/// Loads one pet, and lists the images in its folder that it never shows.
fn check(name: &PetName, pets_dir: &Path) -> Result<(PetKind, Vec<String>), LoadError> {
    let dir = pets_dir.join(name.as_str());
    if !dir.is_dir() {
        return BUILTIN_PETS
            .iter()
            .find(|pet| pet.name == name.as_str())
            .ok_or(LoadError::NotFound(dir))
            .and_then(|pet| load_builtin(name, pet))
            .map(|(kind, _)| (kind, Vec::new()));
    }

    let read = |file: &str| {
        std::fs::read(dir.join(file)).map_err(|source| LoadError::Read {
            file: file.to_string(),
            source,
        })
    };
    let manifest = String::from_utf8(read("pet.toml")?).map_err(|error| LoadError::Read {
        file: "pet.toml".to_string(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, error),
    })?;
    let (kind, used) = build(name, &manifest, |animation| {
        let file = format!("{animation}.png");
        decode_strip(&file, &read(&file)?)
    })?;
    let mut unused: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|file| {
            let image = file.strip_suffix(".png").filter(|_| !file.starts_with('.'));
            image.is_some_and(|animation| !used.contains(animation))
        })
        .collect();
    unused.sort();
    Ok((kind, unused))
}

/// The pet that stands in when no other can be loaded.
pub fn tato() -> PetKind {
    let name = PetName::new(TATO.name).expect("tato is a folder name");
    let (kind, _) = load_builtin(&name, &TATO).expect("the built-in Tato is valid");
    kind
}

fn load_builtin(
    name: &PetName,
    pet: &BuiltinPet,
) -> Result<(PetKind, BTreeSet<String>), LoadError> {
    build(name, pet.manifest, |animation| {
        let (_, png) = pet
            .strips
            .iter()
            .find(|(strip, _)| *strip == animation)
            .expect("a built-in pet has an image for each of its animations");
        decode_strip(&format!("{animation}.png"), png)
    })
}

/// Makes a pet, and lists the animations that something can start.
fn build(
    name: &PetName,
    manifest: &str,
    load_strip: impl FnMut(&str) -> Result<Strip, LoadError>,
) -> Result<(PetKind, BTreeSet<String>), LoadError> {
    let Parsed {
        behaviour,
        strips,
        used,
    } = manifest::parse(manifest, load_strip)?;
    let kind = PetKind {
        name: name.clone(),
        behaviour,
        strips,
    };
    Ok((kind, used))
}

/// Every pet that can be added, sorted by name, with the images it never shows,
/// and what is wrong with the broken ones.
pub fn available(pets_dir: &Path) -> Vec<(PetName, Result<Vec<String>, LoadError>)> {
    let folders = std::fs::read_dir(pets_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| PetName::new(entry.file_name().to_str()?))
        .filter(|name| !name.as_str().starts_with('.'));
    let builtin = BUILTIN_PETS
        .iter()
        .map(|pet| PetName::new(pet.name).expect("built-in names are folder names"));
    let names: BTreeSet<_> = folders.chain(builtin).collect();
    names
        .into_iter()
        .map(|name| {
            let result = check(&name, pets_dir).map(|(_, unused)| unused);
            (name, result)
        })
        .collect()
}

/// Copies the starter pet into `pets_dir` under a name that is still free, and
/// returns its new folder.
pub fn create_starter(pets_dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(pets_dir)?;
    let mut number = 1;
    let dir = loop {
        let name = match number {
            1 => STARTER.name.to_string(),
            n => format!("{}_{n}", STARTER.name),
        };
        let dir = pets_dir.join(name);
        match std::fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    };
    std::fs::write(dir.join("pet.toml"), STARTER.manifest)?;
    for (animation, png) in STARTER.strips {
        std::fs::write(dir.join(format!("{animation}.png")), png)?;
    }
    Ok(dir)
}

fn decode_strip(file: &str, png: &[u8]) -> Result<Strip, LoadError> {
    let image = decode_png(png, Strip::fits).map_err(|error| match error {
        PngError::Size { width, height } => LoadError::Size {
            file: file.to_string(),
            width,
            height,
        },
        PngError::Decode(error) => LoadError::Image {
            file: file.to_string(),
            reason: error.to_string(),
        },
    })?;
    Ok(Strip::new(image.width, image.height, image.rgba)
        .expect("the decoder checked the size and fills every pixel"))
}

/// An image as RGBA with straight alpha.
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Why [`decode_png`] gave no image.
#[derive(Debug, Error)]
pub enum PngError {
    #[error("a size of {width}x{height} is not allowed")]
    Size { width: u32, height: u32 },
    #[error(transparent)]
    Decode(#[from] png::DecodingError),
}

/// Decodes any kind of PNG, unless `allowed` rejects its width and height. The
/// size is checked before the pixels are unpacked.
pub fn decode_png(
    png: &[u8],
    allowed: impl FnOnce(u32, u32) -> bool,
) -> Result<RgbaImage, PngError> {
    let mut decoder = png::Decoder::new(Cursor::new(png));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let (width, height) = (reader.info().width, reader.info().height);
    if !allowed(width, height) {
        return Err(PngError::Size { width, height });
    }

    let size = reader
        .output_buffer_size()
        .ok_or(png::DecodingError::LimitsExceeded)?;
    let mut pixels = vec![0; size];
    let info = reader.next_frame(&mut pixels)?;
    pixels.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => pixels,
        png::ColorType::Rgb => expand(&pixels, |&[r, g, b]: &[u8; 3]| [r, g, b, 255]),
        png::ColorType::GrayscaleAlpha => expand(&pixels, |&[l, a]: &[u8; 2]| [l, l, l, a]),
        png::ColorType::Grayscale => expand(&pixels, |&[l]: &[u8; 1]| [l, l, l, 255]),
        png::ColorType::Indexed => unreachable!("the decoder expands palettes to colours"),
    };
    Ok(RgbaImage {
        width,
        height,
        rgba,
    })
}

fn expand<const N: usize>(pixels: &[u8], to_rgba: impl Fn(&[u8; N]) -> [u8; 4]) -> Vec<u8> {
    let (pixels, _) = pixels.as_chunks::<N>();
    pixels.iter().flat_map(to_rgba).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::behaviour::AnimationId;
    use crate::core::brain::{PetBrain, step_brain};
    use crate::core::rng::{PetRng, Seed};
    use crate::core::screen::{PetScale, Screen, Surface};
    use crate::core::world::World;
    use glam::UVec2;
    use std::collections::HashSet;
    use std::time::Duration;

    fn name(name: &str) -> PetName {
        PetName::new(name).expect("test names are valid")
    }

    fn no_pets() -> &'static Path {
        Path::new("/nonexistent/pets")
    }

    /// An empty folder that is removed at the end of the test.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("batates-{}-{test}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("the temp dir is writable");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).expect("the test created this folder");
        }
    }

    fn png(width: u32, height: u32, color: png::ColorType, pixels: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(color);
        let mut writer = encoder.write_header().expect("the header is valid");
        writer
            .write_image_data(pixels)
            .expect("the pixels match the header");
        drop(writer);
        bytes
    }

    /// Every built-in pet must load, and each of its animations except the drag
    /// must lead on to others.
    #[test]
    fn builtin_pets_are_valid_and_never_get_stuck() {
        for pet in BUILTIN_PETS.iter().chain([&STARTER]) {
            let (kind, used) = load_builtin(&name(pet.name), pet)
                .unwrap_or_else(|error| panic!("{}: {error}", pet.name));
            let behaviour = &kind.behaviour;
            let animations = behaviour.animations().len();
            assert_eq!(used.len(), pet.strips.len(), "{}: unused image", pet.name);
            for start in (0..animations).map(AnimationId) {
                if start == behaviour.reactions.drag {
                    continue;
                }
                let mut rng = PetRng::from_seed(Seed(11));
                let mut brain = PetBrain::new(start, behaviour, &mut rng);
                let mut seen = HashSet::new();
                for _ in 0..5_000 {
                    let dt = Duration::from_millis(50);
                    if let Some(next) =
                        step_brain(&mut brain, behaviour, true, true, true, dt, &mut rng)
                    {
                        brain = PetBrain::new(next, behaviour, &mut rng);
                        seen.insert(next);
                    }
                }
                let reachable = 3.min(animations - 1);
                assert!(
                    seen.len() >= reachable,
                    "{} from {start:?} reached only {seen:?}",
                    pet.name
                );
            }
        }
    }

    /// For six hours, two of each built-in pet stay between the top of the screen,
    /// the floor and the edges, and show everything they can do by themselves.
    #[test]
    fn builtin_pets_live_on_the_screen() {
        let surface = Surface {
            size: UVec2::new(1500, 1000),
            top: 30,
            floor: 950,
            scale: 1.0,
            grid: 1,
        };
        let screen = Screen::new(surface, PetScale::new(2).expect("2 is a valid scale"));
        let canvas = (CANVAS * screen.zoom()) as i32;
        for pet in &BUILTIN_PETS {
            let (kind, _) = load_builtin(&name(pet.name), pet).expect("built-in pets are valid");
            let kind = std::sync::Arc::new(kind);
            let rng = PetRng::from_seed(Seed(3));
            let mut world = World::new(screen, rng, Duration::from_millis(250), true);
            world.add(kind.clone());
            world.add(kind.clone());
            let mut shown = HashSet::new();
            for _ in 0..6 * 3600 * 20 {
                world.tick(Duration::from_millis(50));
                for sprite in world.sprites() {
                    let (x, y) = (sprite.origin.x + canvas / 2, sprite.origin.y);
                    assert!((0..=1500).contains(&x), "{}: x is {x}", pet.name);
                    assert!((30..=950 - canvas).contains(&y), "{}: y is {y}", pet.name);
                    shown.insert(std::sync::Arc::as_ptr(&sprite.strip));
                }
            }
            let on = &kind.behaviour.reactions;
            let asked = [on.click, on.double_click, Some(on.drag)];
            for (index, strip) in kind.strips.iter().enumerate() {
                assert!(
                    shown.contains(&std::sync::Arc::as_ptr(strip))
                        || asked.contains(&Some(AnimationId(index))),
                    "{} never showed animation {index}",
                    pet.name
                );
            }
        }
    }

    /// A standing pet must touch the floor, which is the canvas's bottom edge.
    #[test]
    fn builtin_pets_stand_on_the_bottom_edge() {
        for pet in BUILTIN_PETS.iter().chain([&STARTER]) {
            let (kind, _) = load_builtin(&name(pet.name), pet).expect("built-in pets are valid");
            let start = kind.strip(kind.behaviour.reactions.start);
            let touches = (0..CANVAS).any(|x| start.pixel(0, false, x, CANVAS - 1)[3] > 0);
            assert!(touches, "{}", pet.name);
        }
    }

    #[test]
    fn an_unknown_pet_is_not_found() {
        let result = load(&name("ghost"), no_pets());
        assert!(matches!(result, Err(LoadError::NotFound(_))), "{result:?}");
    }

    /// An empty folder is an error even for a built-in name, which shows that
    /// the folder was preferred.
    #[test]
    fn a_user_folder_wins_over_a_builtin_pet() {
        let dir = TempDir::new("override");
        std::fs::create_dir(dir.0.join("finn")).expect("the temp dir is writable");
        let result = load(&name("finn"), &dir.0);
        assert!(matches!(result, Err(LoadError::Read { .. })), "{result:?}");
    }

    #[test]
    fn each_new_pet_gets_its_own_folder_and_loads() {
        let dir = TempDir::new("starter");
        for expected in ["my_pet", "my_pet_2", "my_pet_3"] {
            let created = create_starter(&dir.0).expect("the temp dir is writable");
            assert_eq!(created, dir.0.join(expected));
            load(&name(expected), &dir.0).expect("the starter pet is valid");
        }
    }

    #[test]
    fn broken_pets_are_listed_with_their_reason() {
        let dir = TempDir::new("list");
        std::fs::create_dir(dir.0.join("broken")).expect("the temp dir is writable");
        std::fs::create_dir(dir.0.join(".hidden")).expect("the temp dir is writable");
        let list = available(&dir.0);
        let names: Vec<_> = list.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["broken", "felix", "finn", "floyd", "frank", "tato"]);
        let broken: Vec<_> = list.iter().map(|(_, result)| result.is_err()).collect();
        assert_eq!(broken, [true, false, false, false, false, false]);
    }

    #[test]
    fn images_that_a_pet_never_shows_are_listed() {
        let dir = TempDir::new("unused");
        let pet = create_starter(&dir.0).expect("the temp dir is writable");
        for file in ["bonk.png", ".hidden.png", "notes.txt"] {
            std::fs::write(pet.join(file), "").expect("the temp dir is writable");
        }
        let list = available(&dir.0);
        let unused = list
            .iter()
            .find(|(name, _)| name.as_str() == "my_pet")
            .and_then(|(_, result)| result.as_ref().ok());
        assert_eq!(unused, Some(&vec!["bonk.png".to_string()]));
    }

    #[test]
    fn every_kind_of_png_becomes_rgba() {
        use png::ColorType::{Grayscale, GrayscaleAlpha, Rgb, Rgba};
        for (color, pixel, expected) in [
            (Rgba, &[1, 2, 3, 4][..], [1, 2, 3, 4]),
            (Rgb, &[1, 2, 3], [1, 2, 3, 255]),
            (GrayscaleAlpha, &[7, 8], [7, 7, 7, 8]),
            (Grayscale, &[7], [7, 7, 7, 255]),
        ] {
            let image =
                decode_png(&png(1, 1, color, pixel), |_, _| true).expect("the PNG is valid");
            assert_eq!(image.rgba, expected, "{color:?}");
        }
    }

    #[test]
    fn unusable_images_are_rejected() {
        let result = decode_strip("idle.png", b"not a png");
        assert!(matches!(result, Err(LoadError::Image { .. })), "{result:?}");
        let small = png(64, 64, png::ColorType::Grayscale, &[0; 64 * 64]);
        let result = decode_strip("idle.png", &small);
        assert!(matches!(
            result,
            Err(LoadError::Size {
                width: 64,
                height: 64,
                ..
            })
        ));
    }
}
