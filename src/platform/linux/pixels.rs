//! Drawing sprites into memory, and finding the pixels that take clicks.

use glam::IVec2;

use crate::core::kind::{CANVAS, Sprite};

/// A pixel in the overlay's buffer: premultiplied blue, green, red and alpha,
/// the byte order of `wl_shm`'s little-endian `Argb8888`.
pub type Pixel = [u8; 4];

/// A rectangle of whole pixels. `max` is outside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub min: IVec2,
    pub max: IVec2,
}

impl Rect {
    /// The square that holds a sprite's whole canvas.
    fn of(sprite: &Sprite) -> Self {
        Self {
            min: sprite.origin,
            max: sprite.origin + IVec2::splat((CANVAS * sprite.zoom) as i32),
        }
    }

    /// The part that both rectangles share, unless they only touch.
    pub fn intersection(self, other: Self) -> Option<Self> {
        let min = self.min.max(other.min);
        let max = self.max.min(other.max);
        min.cmplt(max).all().then_some(Self { min, max })
    }

    pub fn size(self) -> IVec2 {
        self.max - self.min
    }
}

/// The areas that look different after `old` is replaced by `new`.
pub fn changes(old: &[Sprite], new: &[Sprite]) -> Vec<Rect> {
    let gone = old.iter().filter(|sprite| !new.contains(sprite));
    let appeared = new.iter().filter(|sprite| !old.contains(sprite));
    gone.chain(appeared).map(Rect::of).collect()
}

/// Draws `sprites`, from back to front, over an empty background.
///
/// Only pixels inside `area` change. `area` must lie inside the buffer, which
/// is `width` pixels wide.
pub fn repaint(buffer: &mut [Pixel], width: usize, area: Rect, sprites: &[Sprite]) {
    for y in area.min.y..area.max.y {
        let start = y as usize * width;
        buffer[start + area.min.x as usize..start + area.max.x as usize].fill([0; 4]);
    }

    for sprite in sprites {
        let Some(visible) = Rect::of(sprite).intersection(area) else {
            continue;
        };
        let zoom = sprite.zoom as i32;
        for y in visible.min.y..visible.max.y {
            let start = y as usize * width;
            let row = (y - sprite.origin.y) / zoom;
            let first = (visible.min.x - sprite.origin.x) / zoom;
            let last = (visible.max.x - 1 - sprite.origin.x) / zoom;
            for column in first..=last {
                let color =
                    sprite
                        .strip
                        .pixel(sprite.frame, sprite.mirrored, column as u32, row as u32);
                if color[3] == 0 {
                    continue;
                }
                let color = premultiply(color);
                let left = (sprite.origin.x + column * zoom).max(visible.min.x);
                let right = (sprite.origin.x + (column + 1) * zoom).min(visible.max.x);
                let run = &mut buffer[start + left as usize..start + right as usize];
                if color[3] == 255 {
                    run.fill(color);
                } else {
                    for pixel in run {
                        *pixel = over(color, *pixel);
                    }
                }
            }
        }
    }
}

/// Turns RGBA with straight alpha into a [`Pixel`].
fn premultiply([r, g, b, a]: [u8; 4]) -> Pixel {
    [scale(b, a), scale(g, a), scale(r, a), a]
}

/// Puts one pixel in front of another.
fn over(front: Pixel, back: Pixel) -> Pixel {
    std::array::from_fn(|i| front[i] + scale(back[i], 255 - front[3]))
}

/// Multiplies two fractions of 255, rounded to the nearest.
fn scale(value: u8, by: u8) -> u8 {
    ((u16::from(value) * u16::from(by) + 127) / 255) as u8
}

/// The drawn pixels of a sprite as few rectangles: each run of drawn pixels in
/// a row, joined with equal runs in the rows below.
pub fn drawn_rects(sprite: &Sprite) -> Vec<Rect> {
    let mut done = Vec::new();
    let mut open: Vec<Rect> = Vec::new();
    for row in 0..CANVAS {
        let mut current = Vec::new();
        for (start, end) in runs(sprite, row) {
            let same = |rect: &Rect| (rect.min.x, rect.max.x) == (start as i32, end as i32);
            let top = match open.iter().position(same) {
                Some(index) => open.swap_remove(index).min.y,
                None => row as i32,
            };
            current.push(Rect {
                min: IVec2::new(start as i32, top),
                max: IVec2::new(end as i32, row as i32 + 1),
            });
        }
        done.append(&mut open);
        open = current;
    }
    done.append(&mut open);

    let to_screen = |cell: IVec2| sprite.origin + cell * sprite.zoom as i32;
    done.into_iter()
        .map(|rect| Rect {
            min: to_screen(rect.min),
            max: to_screen(rect.max),
        })
        .collect()
}

/// The runs of drawn pixels in one row of a sprite, as `start..end` columns.
fn runs(sprite: &Sprite, row: u32) -> Vec<(u32, u32)> {
    let drawn = |x: u32| sprite.strip.pixel(sprite.frame, sprite.mirrored, x, row)[3] > 0;
    let mut runs = Vec::new();
    let mut start = None;
    for x in 0..=CANVAS {
        match (start, x < CANVAS && drawn(x)) {
            (None, true) => start = Some(x),
            (Some(from), false) => {
                runs.push((from, x));
                start = None;
            }
            _ => {}
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::kind::Strip;
    use std::sync::Arc;

    const WIDTH: usize = 220;
    const HEIGHT: usize = 210;
    const SCREEN: Rect = Rect {
        min: IVec2::ZERO,
        max: IVec2::new(WIDTH as i32, HEIGHT as i32),
    };

    /// One frame on which `color` decides each pixel.
    fn sprite(origin: IVec2, zoom: u32, color: impl Fn(u32, u32) -> [u8; 4]) -> Sprite {
        let rgba = (0..CANVAS)
            .flat_map(|y| (0..CANVAS).map(move |x| (x, y)))
            .flat_map(|(x, y)| color(x, y))
            .collect();
        Sprite {
            strip: Arc::new(Strip::new(CANVAS, CANVAS, rgba).expect("the strip is one frame")),
            frame: 0,
            mirrored: false,
            origin,
            zoom,
        }
    }

    /// A shape with holes, slopes and single pixels.
    fn pattern(x: u32, y: u32) -> [u8; 4] {
        let drawn = (x * x + y * 3) % 7 < 3 || (10..20).contains(&x);
        [200, 100, 50, if drawn { 255 } else { 0 }]
    }

    fn draw(area: Rect, sprites: &[Sprite]) -> Vec<Pixel> {
        let mut buffer = vec![[9; 4]; WIDTH * HEIGHT];
        repaint(&mut buffer, WIDTH, area, sprites);
        buffer
    }

    fn positions() -> impl Iterator<Item = IVec2> {
        (0..HEIGHT as i32).flat_map(|y| (0..WIDTH as i32).map(move |x| IVec2::new(x, y)))
    }

    fn at(buffer: &[Pixel], point: IVec2) -> Pixel {
        buffer[point.y as usize * WIDTH + point.x as usize]
    }

    /// The rule that makes clicks correct: what is drawn, what the system
    /// treats as clickable and what the pets believe are the same pixels.
    #[test]
    fn drawn_clickable_and_covered_pixels_are_the_same() {
        for (zoom, mirrored) in [(1, false), (2, true), (2, false)] {
            let mut sprite = sprite(IVec2::new(-10, 30), zoom, pattern);
            sprite.mirrored = mirrored;
            let buffer = draw(SCREEN, std::slice::from_ref(&sprite));
            let mut clickable = vec![0; WIDTH * HEIGHT];
            for rect in drawn_rects(&sprite) {
                let Some(rect) = rect.intersection(SCREEN) else {
                    continue;
                };
                for y in rect.min.y..rect.max.y {
                    for x in rect.min.x..rect.max.x {
                        clickable[y as usize * WIDTH + x as usize] += 1;
                    }
                }
            }
            for point in positions() {
                let covered = sprite.covers(point);
                let index = point.y as usize * WIDTH + point.x as usize;
                assert_eq!(clickable[index], i32::from(covered), "{point} at {zoom}");
                assert_eq!(at(&buffer, point)[3] > 0, covered, "{point} at {zoom}");
            }
        }
    }

    #[test]
    fn equal_rows_become_one_rectangle() {
        let solid = sprite(IVec2::new(4, 6), 2, |_, _| [255; 4]);
        let expected = Rect {
            min: IVec2::new(4, 6),
            max: IVec2::new(4 + 192, 6 + 192),
        };
        assert_eq!(drawn_rects(&solid), [expected]);
        let empty = sprite(IVec2::ZERO, 1, |_, _| [0; 4]);
        assert_eq!(drawn_rects(&empty), []);
    }

    #[test]
    fn colours_become_premultiplied_bgra() {
        let half = sprite(IVec2::ZERO, 1, |_, _| [255, 100, 0, 128]);
        let buffer = draw(SCREEN, &[half]);
        assert_eq!(at(&buffer, IVec2::ZERO), [0, 50, 128, 128]);
        assert_eq!(at(&buffer, IVec2::new(96, 0)), [0; 4], "the rest is clear");
    }

    #[test]
    fn the_front_sprite_is_blended_over_the_back_one() {
        let red = sprite(IVec2::ZERO, 1, |_, _| [255, 0, 0, 255]);
        let blue = |alpha| sprite(IVec2::new(50, 0), 1, move |_, _| [0, 0, 255, alpha]);
        let point = IVec2::new(60, 5);
        let opaque = draw(SCREEN, &[red.clone(), blue(255)]);
        assert_eq!(at(&opaque, point), [255, 0, 0, 255]);
        let mixed = draw(SCREEN, &[red.clone(), blue(51)]);
        assert_eq!(at(&mixed, point), [51, 0, 204, 255]);
        let hidden = draw(SCREEN, &[red, blue(0)]);
        assert_eq!(at(&hidden, point), [0, 0, 255, 255]);
    }

    /// Repainting only what changed gives the same picture as starting over.
    #[test]
    fn repainting_the_changes_is_enough() {
        let glass = |x: i32| sprite(IVec2::new(x, 20), 1, |x, _| [10, 200, 30, (x * 2) as u8]);
        let still = glass(40);
        let old = [glass(-20), still.clone(), glass(70)];
        let new = [glass(0), still, glass(90)];
        let mut buffer = draw(SCREEN, &old);
        let areas = changes(&old, &new);
        assert_eq!(
            areas.len(),
            4,
            "the sprite that stands still is not changed"
        );
        for area in areas {
            if let Some(area) = area.intersection(SCREEN) {
                repaint(&mut buffer, WIDTH, area, &new);
            }
        }
        assert!(buffer == draw(SCREEN, &new));
    }
}
