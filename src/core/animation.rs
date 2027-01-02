//! Sprite-sheet frame stepping.
//!
//! The sheet is a strict `rows x columns` grid, and each animation owns one row.

use bevy::prelude::*;
use std::time::Duration;

use super::behaviour::Animation;

/// How many frames of an animation play per second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fps(u8);

impl Fps {
    /// The fastest rate a pet may ask for.
    pub const MAX: u8 = 30;

    /// Returns `None` outside `1..=MAX`.
    pub fn new(fps: u8) -> Option<Self> {
        (1..=Self::MAX).contains(&fps).then_some(Self(fps))
    }

    /// How long one frame stays on screen.
    fn frame_time(self) -> Duration {
        Duration::from_secs(1) / u32::from(self.0)
    }
}

/// Per-pet animation cursor.
#[derive(Component, Debug, Clone, Default)]
pub struct AnimationCursor {
    /// Frame within the current animation, 0-based.
    pub frame: u32,
    pub elapsed: Duration,
    /// Set once an animation that plays once has shown its last frame.
    pub finished: bool,
}

impl AnimationCursor {
    /// Resets to the first frame. Called on every animation entry so the cursor
    /// can never lag behind the brain.
    pub fn restart(&mut self) {
        *self = Self::default();
    }
}

/// Atlas index of the frame that `cursor` points at.
pub fn atlas_index(animation: &Animation, columns: u32, cursor: &AnimationCursor) -> usize {
    (animation.row * columns + cursor.frame) as usize
}

/// Advances the cursor by `dt`.
///
/// Every due frame is stepped, so a stall skips frames and does not slow the
/// animation down.
pub fn step_animation(cursor: &mut AnimationCursor, animation: &Animation, dt: Duration) {
    if cursor.finished {
        return;
    }

    let frame_time = animation.fps.frame_time();
    cursor.elapsed += dt;
    while cursor.elapsed >= frame_time {
        cursor.elapsed -= frame_time;
        if cursor.frame + 1 < animation.frames {
            cursor.frame += 1;
        } else if animation.plays_once() {
            cursor.finished = true;
            return;
        } else {
            cursor.frame = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::behaviour::{AnimationId, Ending, Exit, WeightedTable};
    use std::num::NonZeroU16;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    /// An animation at 10 fps, so one frame lasts exactly 100 ms.
    fn animation(row: u32, frames: u32, ending: Ending) -> Animation {
        Animation {
            row,
            frames,
            fps: Fps::new(10).expect("10 is a valid frame rate"),
            exit: Exit::Next {
                ending,
                next: WeightedTable::new(vec![(AnimationId(0), NonZeroU16::MIN)])
                    .expect("the table has an entry"),
            },
        }
    }

    const LOOP: Ending = Ending::Timed {
        min: Duration::ZERO,
        max: Duration::ZERO,
    };

    #[test]
    fn frame_rates_outside_the_range_are_rejected() {
        assert_eq!(Fps::new(0), None);
        assert!(Fps::new(1).is_some());
        assert!(Fps::new(30).is_some());
        assert_eq!(Fps::new(31), None);
    }

    #[test]
    fn index_follows_the_row_and_the_column_count() {
        let cursor = AnimationCursor {
            frame: 7,
            ..default()
        };
        assert_eq!(atlas_index(&animation(0, 8, LOOP), 61, &cursor), 7);
        assert_eq!(atlas_index(&animation(7, 8, LOOP), 61, &cursor), 434);
        assert_eq!(atlas_index(&animation(7, 8, LOOP), 49, &cursor), 350);
    }

    #[test]
    fn a_loop_wraps_to_the_start() {
        let mut cursor = AnimationCursor::default();
        let animation = animation(0, 8, LOOP);
        for _ in 0..8 {
            step_animation(&mut cursor, &animation, ms(100));
        }
        assert_eq!(cursor.frame, 0);
        assert!(!cursor.finished, "looping animations never finish");
    }

    #[test]
    fn once_finishes_after_its_last_frame_was_shown() {
        let mut cursor = AnimationCursor::default();
        let animation = animation(0, 3, Ending::Played);
        step_animation(&mut cursor, &animation, ms(299));
        assert_eq!((cursor.frame, cursor.finished), (2, false));
        step_animation(&mut cursor, &animation, ms(1));
        assert_eq!((cursor.frame, cursor.finished), (2, true));
    }

    #[test]
    fn a_single_frame_played_once_is_shown_for_its_full_time() {
        let mut cursor = AnimationCursor::default();
        let animation = animation(0, 1, Ending::Played);
        step_animation(&mut cursor, &animation, ms(99));
        assert!(!cursor.finished);
        step_animation(&mut cursor, &animation, ms(1));
        assert!(cursor.finished);
    }

    #[test]
    fn a_long_stall_catches_up() {
        let animation = animation(0, 61, LOOP);
        let mut one_tick = AnimationCursor::default();
        step_animation(&mut one_tick, &animation, ms(500));
        let mut many_ticks = AnimationCursor::default();
        for _ in 0..10 {
            step_animation(&mut many_ticks, &animation, ms(50));
        }
        assert_eq!(one_tick.frame, 5);
        assert_eq!(many_ticks.frame, 5);
    }

    #[test]
    fn restart_clears_finished() {
        let mut cursor = AnimationCursor::default();
        step_animation(&mut cursor, &animation(0, 2, Ending::Played), ms(500));
        assert!(cursor.finished);
        cursor.restart();
        assert_eq!((cursor.frame, cursor.finished), (0, false));
    }
}
