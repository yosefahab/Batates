//! The screen area that pets live in.
//!
//! All positions in `core` are screen pixels from the top-left corner of the
//! overlay, with y growing downwards. Backends convert from and to their own
//! units at the edge.

use glam::{IVec2, UVec2, Vec2};

use super::kind::CANVAS;

/// How large the user wants the pets, in logical pixels per drawn pixel.
///
/// It is a whole number because macOS and Wayland decide clicks in whole
/// logical pixels. Any other size would put the edges of a pet between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetScale(u32);

impl PetScale {
    /// The largest scale a config may ask for.
    pub const MAX: u32 = 8;

    /// Returns `None` outside `1..=MAX`.
    pub fn new(scale: u32) -> Option<Self> {
        (1..=Self::MAX).contains(&scale).then_some(Self(scale))
    }
}

/// What a backend knows about the overlay it draws on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surface {
    /// Size of the overlay in screen pixels.
    pub size: UVec2,
    /// The y coordinate that pets stand on, such as the top of a taskbar.
    pub floor: u32,
    /// Screen pixels per logical pixel.
    pub scale: f32,
    /// Pets are placed and sized in multiples of this many screen pixels, so
    /// that the system can tell exactly which clicks are on them.
    pub grid: u32,
}

/// A [`Surface`] together with the size pets have on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    surface: Surface,
    zoom: u32,
}

impl Screen {
    /// Every drawn pixel covers a whole number of screen pixels, so art is never
    /// stretched unevenly.
    pub fn new(surface: Surface, scale: PetScale) -> Self {
        let grid = surface.grid as f32;
        let steps = (scale.0 as f32 * surface.scale / grid).round().max(1.0);
        Self {
            surface,
            zoom: steps as u32 * surface.grid,
        }
    }

    /// Screen pixels per drawn pixel.
    pub fn zoom(&self) -> u32 {
        self.zoom
    }

    /// Where pets stand.
    pub fn floor(&self) -> f32 {
        self.surface.floor as f32
    }

    /// The nearest x where a whole pet fits on the screen.
    pub fn clamp_x(&self, x: f32) -> f32 {
        let (min, max) = self.walkable();
        x.clamp(min, max)
    }

    /// The range of x positions where a whole pet fits on the screen. Collapses
    /// to the middle when the screen is narrower than a pet.
    pub fn walkable(&self) -> (f32, f32) {
        let width = self.surface.size.x as f32;
        let half = (CANVAS * self.zoom) as f32 / 2.0;
        if width <= half * 2.0 {
            (width / 2.0, width / 2.0)
        } else {
            (half, width - half)
        }
    }

    /// The top-left pixel of the canvas of a pet whose feet are at `feet`.
    pub fn canvas_origin(&self, feet: Vec2) -> IVec2 {
        let side = (CANVAS * self.zoom) as f32;
        let grid = self.surface.grid as f32;
        let corner = feet - Vec2::new(side / 2.0, side);
        ((corner / grid).round() * grid).as_ivec2()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(scale: f32, pets: u32, grid: u32) -> Screen {
        let surface = Surface {
            size: UVec2::new(2000, 1000),
            floor: 900,
            scale,
            grid,
        };
        Screen::new(surface, PetScale::new(pets).expect("the scale is valid"))
    }

    #[test]
    fn unusable_scales_are_rejected() {
        for bad in [0, 9] {
            assert_eq!(PetScale::new(bad), None, "{bad}");
        }
    }

    #[test]
    fn zoom_is_a_whole_number_of_pixels() {
        assert_eq!(screen(1.0, 2, 1).zoom(), 2);
        assert_eq!(screen(1.25, 2, 1).zoom(), 3);
        assert_eq!(screen(2.0, 3, 2).zoom(), 6);
    }

    #[test]
    fn positions_follow_the_grid() {
        let screen = screen(2.0, 2, 2);
        let corner = screen.canvas_origin(Vec2::new(501.3, 900.0));
        assert_eq!(corner % 2, IVec2::ZERO, "{corner}");
    }

    #[test]
    fn a_pet_stands_with_its_feet_on_the_floor() {
        let screen = screen(1.0, 1, 1);
        let corner = screen.canvas_origin(Vec2::new(500.0, screen.floor()));
        assert_eq!(corner, IVec2::new(500 - 48, 900 - 96));
    }

    #[test]
    fn a_narrow_screen_keeps_pets_in_the_middle() {
        let surface = Surface {
            size: UVec2::new(50, 50),
            floor: 50,
            scale: 1.0,
            grid: 1,
        };
        let screen = Screen::new(surface, PetScale(1));
        assert_eq!(screen.clamp_x(1000.0), 25.0);
    }
}
