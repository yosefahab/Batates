//! A kind of pet: its name, its pictures and what it can do.

use glam::IVec2;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Component, Path};
use std::sync::Arc;

use super::behaviour::{AnimationId, Behaviour};

/// Every pet is drawn on square frames with sides of this many pixels.
pub const CANVAS: u32 = 96;

/// The name of a kind of pet, which is also the name of its folder.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PetName(String);

impl PetName {
    /// Returns `None` unless `name` is a single folder name, so a config cannot
    /// reach outside the pets folder.
    pub fn new(name: &str) -> Option<Self> {
        let mut parts = Path::new(name).components();
        let single = matches!(
            (parts.next(), parts.next()),
            (Some(Component::Normal(_)), None)
        );
        (single && !name.contains(['/', '\\'])).then(|| Self(name.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PetName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The pictures of one animation: square frames from left to right.
#[derive(Clone, PartialEq, Eq)]
pub struct Strip {
    frames: u32,
    /// See [`Strip::reach`].
    reach: i32,
    /// See [`Strip::height`].
    height: u32,
    /// RGBA with straight alpha, row by row across the whole strip.
    rgba: Vec<u8>,
}

impl Strip {
    /// The most frames that one animation can have.
    pub const MAX_FRAMES: u32 = 64;

    /// Whether an image of this size is one row of whole frames.
    pub fn fits(width: u32, height: u32) -> bool {
        height == CANVAS
            && width.is_multiple_of(CANVAS)
            && (1..=Self::MAX_FRAMES).contains(&(width / CANVAS))
    }

    /// Returns `None` unless the size [`fits`](Self::fits) and `rgba` is complete.
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let complete = || rgba.len() == (width * height * 4) as usize;
        if !(Self::fits(width, height) && complete()) {
            return None;
        }
        let alphas = rgba.iter().skip(3).step_by(4).enumerate();
        let drawn = alphas.filter(|(_, alpha)| **alpha > 0);
        let front = drawn
            .clone()
            .map(|(index, _)| index as i32 % CANVAS as i32 + 1)
            .max();
        // The pixels go row by row, so the first one is in the top row.
        let top = drawn.map(|(index, _)| index as u32 / width).next();
        let middle = CANVAS as i32 / 2;
        Some(Self {
            frames: width / CANVAS,
            reach: front.unwrap_or(middle) - middle,
            height: CANVAS - top.unwrap_or(CANVAS),
            rgba,
        })
    }

    /// How many pixels the drawing reaches in front of the middle of the canvas,
    /// in the frame where it reaches furthest.
    pub fn reach(&self) -> i32 {
        self.reach
    }

    /// How many pixels the drawing reaches above the bottom of the canvas, in the
    /// frame where it is the tallest.
    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn frames(&self) -> u32 {
        self.frames
    }

    /// Width of the whole strip in pixels.
    pub fn width(&self) -> u32 {
        self.frames * CANVAS
    }

    /// One pixel of one frame. Mirrored frames are read from right to left.
    pub fn pixel(&self, frame: u32, mirrored: bool, x: u32, y: u32) -> [u8; 4] {
        let x = if mirrored { CANVAS - 1 - x } else { x };
        let index = ((y * self.width() + frame * CANVAS + x) * 4) as usize;
        self.rgba[index..index + 4]
            .try_into()
            .expect("a pixel is four bytes")
    }
}

impl fmt::Debug for Strip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Strip({} frames)", self.frames)
    }
}

/// A loaded kind of pet, shared by every pet of that kind.
#[derive(Debug)]
pub struct PetKind {
    pub name: PetName,
    pub behaviour: Behaviour,
    /// One strip per animation, in the order of [`Behaviour::animations`].
    pub strips: Vec<Arc<Strip>>,
    /// The animations that a pet on the floor can start, by name.
    pub names: BTreeMap<String, AnimationId>,
}

impl PetKind {
    /// The pictures of one of this kind's own animations.
    pub fn strip(&self, id: AnimationId) -> &Arc<Strip> {
        &self.strips[id.0]
    }
}

/// One pet as it should appear on screen now.
#[derive(Debug, Clone)]
pub struct Sprite {
    pub strip: Arc<Strip>,
    pub frame: u32,
    pub mirrored: bool,
    /// The top-left corner of the canvas, in screen pixels.
    pub origin: IVec2,
    /// Screen pixels per drawn pixel.
    pub zoom: u32,
}

impl Sprite {
    /// Whether something is drawn at this screen pixel.
    pub fn covers(&self, point: IVec2) -> bool {
        let cell = (point - self.origin).div_euclid(IVec2::splat(self.zoom as i32));
        let inside = cell.cmpge(IVec2::ZERO).all() && cell.cmplt(IVec2::splat(CANVAS as i32)).all();
        inside
            && self
                .strip
                .pixel(self.frame, self.mirrored, cell.x as u32, cell.y as u32)[3]
                > 0
    }
}

/// Two sprites are equal when they look the same on screen.
impl PartialEq for Sprite {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.strip, &other.strip)
            && (self.frame, self.mirrored, self.origin, self.zoom)
                == (other.frame, other.mirrored, other.origin, other.zoom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two frames. Only the top-left pixel of the second one is drawn.
    fn strip() -> Arc<Strip> {
        let width = CANVAS * 2;
        let mut rgba = vec![0; (width * CANVAS * 4) as usize];
        rgba[(CANVAS * 4 + 3) as usize] = 255;
        Arc::new(Strip::new(width, CANVAS, rgba).expect("the strip has whole frames"))
    }

    #[test]
    fn a_name_is_never_a_path() {
        for bad in ["", ".", "..", "../etc", "a/b", "a/", "/", "a\\b"] {
            assert_eq!(PetName::new(bad), None, "{bad:?}");
        }
        for good in ["tato", "my_cat", "My Cat 2"] {
            assert!(PetName::new(good).is_some(), "{good:?}");
        }
    }

    #[test]
    fn a_strip_has_whole_frames() {
        let rgba = |width: u32, height: u32| vec![0; (width * height * 4) as usize];
        for (width, height) in [
            (0, 96),
            (95, 96),
            (96, 95),
            (100, 96),
            (96, 192),
            (96 * 65, 96),
        ] {
            assert_eq!(Strip::new(width, height, rgba(width, height)), None);
        }
        assert_eq!(Strip::new(96, 96, vec![0; 3]), None, "missing pixels");
        assert_eq!(strip().frames(), 2);
    }

    #[test]
    fn reach_is_measured_from_the_middle_to_the_front() {
        assert_eq!(strip().reach(), -47, "only its leftmost column is drawn");
        let full = Strip::new(96, 96, vec![255; 96 * 96 * 4]).expect("it is one frame");
        assert_eq!(full.reach(), 48);
    }

    #[test]
    fn height_is_measured_from_the_bottom_to_the_top() {
        let drawn_from = |top: usize| {
            let mut rgba = vec![0; 96 * 96 * 4];
            rgba[top * 96 * 4..].fill(255);
            Strip::new(96, 96, rgba).expect("it is one frame").height()
        };
        assert_eq!([0, 90, 96].map(drawn_from), [96, 6, 0]);
    }

    #[test]
    fn only_drawn_pixels_are_covered() {
        let sprite = Sprite {
            strip: strip(),
            frame: 1,
            mirrored: false,
            origin: IVec2::new(10, 20),
            zoom: 3,
        };
        for (x, y, covered) in [
            (10, 20, true),
            (12, 22, true),
            (13, 20, false),
            (10, 23, false),
            (9, 20, false),
            (10, 19, false),
            (5_000, 20, false),
        ] {
            assert_eq!(sprite.covers(IVec2::new(x, y)), covered, "({x}, {y})");
        }
    }

    #[test]
    fn a_mirrored_sprite_is_covered_on_the_other_side() {
        let sprite = Sprite {
            strip: strip(),
            frame: 1,
            mirrored: true,
            origin: IVec2::ZERO,
            zoom: 1,
        };
        assert!(!sprite.covers(IVec2::new(0, 0)));
        assert!(sprite.covers(IVec2::new(95, 0)));
    }
}
