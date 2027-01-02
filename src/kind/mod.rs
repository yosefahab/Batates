//! Finding and loading pets, from the pets folder or from the binary.
//!
//! A pet is a folder with a `pet.toml` and the PNG images of its animations.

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
    /// The PNG images, by name.
    strips: &'static [(&'static str, &'static [u8])],
}

macro_rules! builtin_pet {
    ($dir:literal, $name:literal, [$($image:literal),+ $(,)?]) => {
        BuiltinPet {
            name: $name,
            manifest: include_str!(concat!("../../assets/", $dir, "/pet.toml")),
            strips: &[$((
                $image,
                include_bytes!(concat!("../../assets/", $dir, "/", $image, ".png")),
            )),+],
        }
    };
}

const TATO: BuiltinPet = builtin_pet!(
    "pets/tato",
    "tato",
    [
        "angry",
        "blow",
        "bonk",
        "bubble",
        "climb",
        "copter",
        "crash",
        "drag",
        "guitar",
        "hello",
        "high_five",
        "hop",
        "idle",
        "limbo",
        "nap",
        "potato",
        "run",
        "shaken",
        "sign",
        "slam",
        "snack",
        "sneeze",
        "splat",
        "squash",
        "stagger",
        "stall",
        "trip",
        "tumble",
        "vibe",
        "walk",
    ]
);

const FINN: BuiltinPet = builtin_pet!(
    "pets/finn",
    "finn",
    [
        "chilling",
        "dragged",
        "eating",
        "idle",
        "jumping",
        "sending_love",
        "sitting",
        "squash",
        "tumble",
        "walking",
    ]
);

const BUILTIN_PETS: [BuiltinPet; 2] = [TATO, FINN];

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
    #[error("could not save it: {0}")]
    Save(#[source] std::io::Error),
}

/// A pet that loaded, and what its author may want to know about it.
#[derive(Debug)]
pub struct Checked {
    pub kind: PetKind,
    pub author: Option<String>,
    /// The images that it can show.
    pub used: BTreeSet<String>,
    /// The image files in its folder that it never shows.
    pub unused: Vec<String>,
}

/// Loads one pet. A folder in `pets_dir` wins over a built-in pet.
pub fn load(name: &PetName, pets_dir: &Path) -> Result<PetKind, LoadError> {
    find(name, pets_dir).map(|checked| checked.kind)
}

fn find(name: &PetName, pets_dir: &Path) -> Result<Checked, LoadError> {
    let dir = pets_dir.join(name.as_str());
    if dir.is_dir() {
        return check_folder(name, &dir);
    }
    BUILTIN_PETS
        .iter()
        .find(|pet| pet.name == name.as_str())
        .ok_or(LoadError::NotFound(dir))
        .and_then(|pet| load_builtin(name, pet))
}

/// Loads the pet in this folder.
pub fn check_folder(name: &PetName, dir: &Path) -> Result<Checked, LoadError> {
    let mut checked = read_pet(name, |file| std::fs::read(dir.join(file)))?;
    checked.unused = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|file| {
            let image = file.strip_suffix(".png").filter(|_| !file.starts_with('.'));
            image.is_some_and(|image| !checked.used.contains(image))
        })
        .collect();
    checked.unused.sort();
    Ok(checked)
}

/// Loads a pet whose files come from `read`, which gets their names.
fn read_pet(
    name: &PetName,
    mut read: impl FnMut(&str) -> std::io::Result<Vec<u8>>,
) -> Result<Checked, LoadError> {
    let mut read = |file: &str| {
        read(file).map_err(|source| LoadError::Read {
            file: file.to_string(),
            source,
        })
    };
    let manifest = String::from_utf8(read("pet.toml")?).map_err(|error| LoadError::Read {
        file: "pet.toml".to_string(),
        source: std::io::Error::new(std::io::ErrorKind::InvalidData, error),
    })?;
    build(name, &manifest, |image| {
        let file = format!("{image}.png");
        decode_strip(&file, &read(&file)?)
    })
}

/// Puts a shared pet into `pets_dir`. `fetch` gets its files by name.
///
/// The pet is loaded before anything is saved, so a broken one leaves no trace.
/// Only its `pet.toml`, its license and the images that it names are fetched. A
/// folder that is already there is never changed.
pub fn install(
    name: &PetName,
    pets_dir: &Path,
    mut fetch: impl FnMut(&str) -> std::io::Result<Vec<u8>>,
) -> Result<(), LoadError> {
    let mut files = Vec::new();
    let mut keep = |file: &str| {
        let bytes = fetch(file)?;
        files.push((file.to_string(), bytes.clone()));
        Ok(bytes)
    };
    read_pet(name, &mut keep)?;
    keep("LICENSE").map_err(|source| LoadError::Read {
        file: "LICENSE".to_string(),
        source,
    })?;
    save_folder(&pets_dir.join(name.as_str()), &files).map_err(LoadError::Save)
}

/// Writes a new folder, which appears only when it is complete.
fn save_folder(dir: &Path, files: &[(String, Vec<u8>)]) -> std::io::Result<()> {
    if dir.exists() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    // A name that starts with a dot is not a pet.
    let name = dir.file_name().expect("a pet folder has a name");
    let part = dir.with_file_name(format!(".{}.part", name.display()));
    if part.exists() {
        std::fs::remove_dir_all(&part)?;
    }
    std::fs::create_dir_all(&part)?;
    for (file, bytes) in files {
        std::fs::write(part.join(file), bytes)?;
    }
    std::fs::rename(&part, dir)
}

/// The pet that stands in when no other can be loaded.
pub fn tato() -> PetKind {
    let name = PetName::new(TATO.name).expect("tato is a folder name");
    load_builtin(&name, &TATO)
        .expect("the built-in Tato is valid")
        .kind
}

fn load_builtin(name: &PetName, pet: &BuiltinPet) -> Result<Checked, LoadError> {
    build(name, pet.manifest, |image| {
        let (_, png) = pet
            .strips
            .iter()
            .find(|(strip, _)| *strip == image)
            .expect("a built-in pet has an image for each of its animations");
        decode_strip(&format!("{image}.png"), png)
    })
}

fn build(
    name: &PetName,
    manifest: &str,
    load_strip: impl FnMut(&str) -> Result<Strip, LoadError>,
) -> Result<Checked, LoadError> {
    let Parsed {
        author,
        behaviour,
        strips,
        names,
        used,
    } = manifest::parse(manifest, load_strip)?;
    let kind = PetKind {
        name: name.clone(),
        behaviour,
        strips,
        names,
    };
    Ok(Checked {
        kind,
        author,
        used,
        unused: Vec::new(),
    })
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
            let result = find(&name, pets_dir).map(|checked| checked.unused);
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

    /// Every built-in pet must load, and each of its animations that ends must lead
    /// on to others.
    #[test]
    fn builtin_pets_are_valid_and_never_get_stuck() {
        for pet in BUILTIN_PETS.iter().chain([&STARTER]) {
            let Checked { kind, used, .. } = load_builtin(&name(pet.name), pet)
                .unwrap_or_else(|error| panic!("{}: {error}", pet.name));
            let behaviour = &kind.behaviour;
            let animations = behaviour.animations().len();
            assert_eq!(used.len(), pet.strips.len(), "{}: unused image", pet.name);
            for start in (0..animations).map(AnimationId) {
                if behaviour.get(start).ending().is_none() {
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
    /// the floor and the edges. Every minute something starts one of their animations.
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
            let loaded = load_builtin(&name(pet.name), pet);
            let kind = loaded.expect("built-in pets are valid").kind;
            let kind = std::sync::Arc::new(kind);
            let rng = PetRng::from_seed(Seed(3));
            let mut world = World::new(screen, rng, Duration::from_millis(250), true);
            world.add(kind.clone());
            world.add(kind.clone());
            let mut shown = HashSet::new();
            let minute = 60 * 20;
            for tick in 0..6 * 60 * minute {
                if tick % minute == 0 {
                    let names = kind.names.keys();
                    let name = names.cycle().nth(tick / minute);
                    world.play(name.expect("a pet has animations"));
                }
                world.tick(Duration::from_millis(50));
                for sprite in world.sprites() {
                    let (x, y) = (sprite.origin.x + canvas / 2, sprite.origin.y);
                    assert!((0..=1500).contains(&x), "{}: x is {x}", pet.name);
                    assert!((30..=950 - canvas).contains(&y), "{}: y is {y}", pet.name);
                    shown.insert(std::sync::Arc::as_ptr(&sprite.strip));
                }
            }
            let on = &kind.behaviour.reactions;
            let in_hand = [Some(on.drag), on.throw, on.shake];
            for (index, strip) in kind.strips.iter().enumerate() {
                assert!(
                    shown.contains(&std::sync::Arc::as_ptr(strip))
                        || in_hand.contains(&Some(AnimationId(index))),
                    "{} never showed the image of animation {index}",
                    pet.name
                );
            }
        }
    }

    /// A standing pet must touch the floor, which is the canvas's bottom edge.
    #[test]
    fn builtin_pets_stand_on_the_bottom_edge() {
        for pet in BUILTIN_PETS.iter().chain([&STARTER]) {
            let loaded = load_builtin(&name(pet.name), pet);
            let kind = loaded.expect("built-in pets are valid").kind;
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
        assert_eq!(names, ["broken", "finn", "tato"]);
        let broken: Vec<_> = list.iter().map(|(_, result)| result.is_err()).collect();
        assert_eq!(broken, [true, false, false]);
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

    /// The files of the starter pet, as if somebody shared it.
    fn shared(file: &str) -> std::io::Result<Vec<u8>> {
        match file {
            "pet.toml" => Ok(STARTER.manifest.into()),
            "LICENSE" => Ok(b"CC0".into()),
            _ => STARTER
                .strips
                .iter()
                .find(|(image, _)| file.strip_suffix(".png") == Some(image))
                .map(|(_, png)| png.to_vec())
                .ok_or(std::io::ErrorKind::NotFound.into()),
        }
    }

    fn files(dir: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(dir).expect("the folder exists");
        let mut names: Vec<_> = entries
            .map(|entry| entry.expect("the entry is readable").file_name())
            .map(|name| name.into_string().expect("the name is text"))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_shared_pet_is_installed_with_its_license() {
        let dir = TempDir::new("install");
        let pets = dir.0.join("pets");
        install(&name("bob"), &pets, shared).expect("the starter pet is valid");
        load(&name("bob"), &pets).expect("the installed pet loads");
        assert_eq!(files(&pets), ["bob"]);
        let expected = ["LICENSE", "drag.png", "idle.png", "pet.toml", "walk.png"];
        assert_eq!(files(&pets.join("bob")), expected);
    }

    #[test]
    fn a_shared_pet_that_is_broken_or_incomplete_leaves_no_trace() {
        let dir = TempDir::new("incomplete");
        for missing in ["pet.toml", "LICENSE", "walk.png"] {
            let result = install(&name("bob"), &dir.0, |file| match file {
                _ if file == missing => Err(std::io::ErrorKind::NotFound.into()),
                _ => shared(file),
            });
            assert!(
                matches!(&result, Err(LoadError::Read { file, .. }) if file == missing),
                "{result:?}"
            );
        }
        let result = install(&name("bob"), &dir.0, |file| match file {
            "idle.png" => Ok(b"not a png".into()),
            _ => shared(file),
        });
        assert!(matches!(result, Err(LoadError::Image { .. })), "{result:?}");
        assert!(files(&dir.0).is_empty());
    }

    #[test]
    fn a_shared_pet_never_replaces_a_folder() {
        let dir = TempDir::new("replace");
        let mine = dir.0.join("bob");
        std::fs::create_dir(&mine).expect("the temp dir is writable");
        let result = install(&name("bob"), &dir.0, shared);
        assert!(matches!(result, Err(LoadError::Save(_))), "{result:?}");
        assert!(files(&mine).is_empty());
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
