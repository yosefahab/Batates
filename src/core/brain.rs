//! Decides which animation a pet plays next.

use std::time::Duration;

use super::behaviour::{AnimationId, Behaviour, Ending, Exit};
use super::rng::PetRng;

/// Which animation a pet is in, and how long a timed one has left.
#[derive(Debug, Clone)]
pub struct PetBrain {
    pub animation: AnimationId,
    /// Counts down during [`Ending::Timed`]. Zero for every other ending.
    remaining: Duration,
}

impl PetBrain {
    /// A brain that has just entered `animation`.
    pub fn new(animation: AnimationId, behaviour: &Behaviour, rng: &mut PetRng) -> Self {
        let remaining = match behaviour.get(animation).exit {
            Exit::Next {
                ending: Ending::Timed { min, max },
                ..
            } => rng.range_duration(min, max),
            _ => Duration::ZERO,
        };
        Self {
            animation,
            remaining,
        }
    }
}

/// Advances one pet's brain by `dt` and returns the animation that starts now,
/// if the current one ended.
///
/// `played` says that the last frame was shown, and `arrived` that the pet has
/// nowhere left to go. Only the current animation's own ending can end it.
/// Without `wander` the pet stays in its place, as long as there is such a choice.
pub fn step_brain(
    brain: &mut PetBrain,
    behaviour: &Behaviour,
    played: bool,
    arrived: bool,
    wander: bool,
    dt: Duration,
    rng: &mut PetRng,
) -> Option<AnimationId> {
    let Exit::Next { ending, next } = &behaviour.get(brain.animation).exit else {
        return None;
    };
    let ended = match ending {
        Ending::Timed { .. } => {
            brain.remaining = brain.remaining.saturating_sub(dt);
            brain.remaining.is_zero()
        }
        Ending::Played => played,
        Ending::Arrived { .. } | Ending::Risen { .. } => arrived,
    };
    ended.then(|| {
        let calm = if wander {
            None
        } else {
            behaviour.calm_choices(next)
        };
        let choices = calm.as_ref().unwrap_or(next);
        choices.pick(rng.roll(choices.total()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::animation::Fps;
    use crate::core::behaviour::{Animation, Destination, Reactions, WeightedTable};
    use crate::core::movement::Speed;
    use crate::core::rng::Seed;
    use std::num::NonZeroU16;

    const IDLE: AnimationId = AnimationId(0);
    const JUMP: AnimationId = AnimationId(1);
    const WALK: AnimationId = AnimationId(2);
    const HELD: AnimationId = AnimationId(3);
    const TICK: Duration = Duration::from_millis(50);

    fn behaviour() -> Behaviour {
        let animation = |exit| Animation {
            frames: 4,
            fps: Fps::new(12).expect("12 is a valid frame rate"),
            airborne: false,
            exit,
        };
        let then = |ending, next: AnimationId| {
            let next = WeightedTable::new(vec![(next, NonZeroU16::MIN)]);
            animation(Exit::Next {
                ending,
                next: next.expect("the table has an entry"),
            })
        };
        Behaviour::new(
            vec![
                then(
                    Ending::Timed {
                        min: Duration::from_secs(1),
                        max: Duration::from_secs(1),
                    },
                    WALK,
                ),
                then(Ending::Played, IDLE),
                then(
                    Ending::Arrived {
                        speed: Speed::new(60.0).expect("60 is a valid speed"),
                        to: Destination::Anywhere,
                    },
                    JUMP,
                ),
                animation(Exit::Release),
            ],
            Reactions {
                start: IDLE,
                drag: HELD,
                drop: IDLE,
                click: None,
                double_click: None,
                crash: None,
                slam: None,
                throw: None,
                shake: None,
                shake_drop: None,
                squash: None,
                annoy: None,
                summon: None,
                double_summon: None,
                meet: None,
            },
        )
    }

    /// Ticks a brain in `start` until it leaves, for at most 1000 ticks.
    fn leaves_after(start: AnimationId, played: bool, arrived: bool) -> Option<u32> {
        let behaviour = behaviour();
        let mut rng = PetRng::from_seed(Seed(1));
        let mut brain = PetBrain::new(start, &behaviour, &mut rng);
        (1..=1_000).find(|_| {
            step_brain(
                &mut brain, &behaviour, played, arrived, true, TICK, &mut rng,
            )
            .is_some()
        })
    }

    #[test]
    fn a_timed_animation_ends_on_time_only() {
        for (played, arrived) in [(false, false), (true, false), (false, true)] {
            assert_eq!(leaves_after(IDLE, played, arrived), Some(20));
        }
    }

    #[test]
    fn a_once_animation_ends_on_its_last_frame_only() {
        assert_eq!(leaves_after(JUMP, true, false), Some(1));
        assert_eq!(leaves_after(JUMP, false, true), None);
    }

    #[test]
    fn a_walk_ends_on_arrival_only() {
        assert_eq!(leaves_after(WALK, false, true), Some(1));
        assert_eq!(leaves_after(WALK, true, false), None);
    }

    #[test]
    fn a_held_pet_never_leaves_by_itself() {
        assert_eq!(leaves_after(HELD, true, true), None);
    }
}
