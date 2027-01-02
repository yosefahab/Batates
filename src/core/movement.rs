//! Walking, rising and falling, as pure functions.

use std::ops::RangeInclusive;
use std::time::Duration;

/// How fast a pet walks or rises, in drawn pixels per second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Speed(f32);

impl Speed {
    /// The slowest and the fastest speed a pet may ask for.
    pub const RANGE: RangeInclusive<f32> = 1.0..=1000.0;

    /// Returns `None` outside [`Self::RANGE`], which includes NaN.
    pub fn new(speed: f32) -> Option<Self> {
        Self::RANGE.contains(&speed).then_some(Self(speed))
    }

    /// The speed in screen pixels per second. A larger pet takes longer steps,
    /// so it also moves faster.
    pub fn on_screen(self, zoom: u32) -> f32 {
        self.0 * zoom as f32
    }
}

/// Which way a pet faces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Facing {
    /// The direction that pets are drawn in.
    #[default]
    Right,
    Left,
}

/// Moves `from` towards `target` without passing it.
pub fn step_towards(from: f32, target: f32, speed: f32, dt: Duration) -> f32 {
    let step = speed * dt.as_secs_f32();
    let distance = target - from;
    if distance.abs() <= step {
        target
    } else {
        from + step.copysign(distance)
    }
}

/// How fast falling pets speed up, in drawn pixels per second squared.
const GRAVITY: f32 = 1200.0;

/// One step of a fall. Returns the new height and the new speed.
pub fn step_fall(y: f32, speed: f32, zoom: u32, dt: Duration) -> (f32, f32) {
    let dt = dt.as_secs_f32();
    let speed = speed + GRAVITY * zoom as f32 * dt;
    (y + speed * dt, speed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TICK: Duration = Duration::from_millis(33);

    #[test]
    fn unusable_speeds_are_rejected() {
        for bad in [0.0, -5.0, 0.5, 1000.5, f32::INFINITY, f32::NAN] {
            assert_eq!(Speed::new(bad), None, "{bad}");
        }
        assert!(Speed::new(1.0).is_some());
        assert!(Speed::new(1000.0).is_some());
    }

    #[test]
    fn a_larger_pet_covers_more_ground() {
        let speed = Speed::new(30.0).expect("30 is a valid speed");
        assert_eq!(speed.on_screen(2), 60.0);
        assert_eq!(speed.on_screen(4), 120.0);
    }

    #[test]
    fn a_walk_ends_exactly_on_its_target() {
        for target in [-250.0, 3.0, 250.0] {
            let mut x = 0.0;
            for _ in 0..1_000 {
                x = step_towards(x, target, 140.0, TICK);
            }
            assert_eq!(x, target);
        }
    }

    #[test]
    fn a_walk_never_overshoots() {
        assert_eq!(step_towards(0.0, 5.0, 1_000.0, TICK), 5.0);
        assert_eq!(step_towards(0.0, -5.0, 1_000.0, TICK), -5.0);
    }

    #[test]
    fn a_fall_speeds_up() {
        let (y1, speed1) = step_fall(0.0, 0.0, 2, TICK);
        let (y2, speed2) = step_fall(y1, speed1, 2, TICK);
        assert!(y1 > 0.0);
        assert!(y2 - y1 > y1);
        assert!(speed2 > speed1);
    }
}
