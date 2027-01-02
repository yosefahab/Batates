//! Decides which animation a pet plays next.

use bevy::prelude::*;
use std::time::Duration;

use super::behaviour::{AnimationId, Behaviour, Ending, Exit};
use super::rng::PetRng;

/// Which animation a pet is in, and how long a timed one has left.
#[derive(Component, Debug, Clone)]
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

/// What the rest of the app reports to the brain each tick.
#[derive(Debug, Clone, Copy, Default)]
pub struct BrainInput {
    /// An animation that an event starts now, whatever the pet is doing.
    pub interrupt: Option<AnimationId>,
    /// The current animation has played its last frame.
    pub played: bool,
    /// The pet has no walk target left.
    pub arrived: bool,
}

/// Result of one brain tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrainStep {
    Stay,
    Enter(AnimationId),
}

/// Advances one pet's brain by `dt`.
///
/// An interrupt always wins. Otherwise only the current animation's own ending
/// can end it, and a held pet has none.
pub fn step_brain(
    brain: &mut PetBrain,
    behaviour: &Behaviour,
    input: BrainInput,
    dt: Duration,
    rng: &mut PetRng,
) -> BrainStep {
    let entered = match (input.interrupt, &behaviour.get(brain.animation).exit) {
        (Some(animation), _) => animation,
        (None, Exit::Release) => return BrainStep::Stay,
        (None, Exit::Next { ending, next }) => {
            let ended = match ending {
                Ending::Timed { .. } => {
                    brain.remaining = brain.remaining.saturating_sub(dt);
                    brain.remaining.is_zero()
                }
                Ending::Played => input.played,
                Ending::Arrived { .. } => input.arrived,
            };
            if !ended {
                return BrainStep::Stay;
            }
            next.pick(rng.roll(next.total()))
        }
    };

    *brain = PetBrain::new(entered, behaviour, rng);
    BrainStep::Enter(entered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::animation::Fps;
    use crate::core::behaviour::{Animation, Reactions, WeightedTable};
    use crate::core::movement::WalkSpeed;
    use crate::core::rng::Seed;
    use std::num::NonZeroU16;

    const IDLE: AnimationId = AnimationId(0);
    const JUMP: AnimationId = AnimationId(1);
    const WALK: AnimationId = AnimationId(2);
    const HELD: AnimationId = AnimationId(3);
    const TICK: Duration = Duration::from_millis(50);

    fn behaviour() -> Behaviour {
        let animation = |exit| Animation {
            row: 0,
            frames: 4,
            fps: Fps::new(12).expect("12 is a valid frame rate"),
            exit,
        };
        let then = |ending, next: AnimationId| {
            let next = WeightedTable::new(vec![(next, NonZeroU16::MIN)]);
            animation(Exit::Next {
                ending,
                next: next.expect("the table has an entry"),
            })
        };
        Behaviour {
            animations: vec![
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
                        speed: WalkSpeed::new(60.0).expect("60 is a valid speed"),
                    },
                    JUMP,
                ),
                animation(Exit::Release),
            ],
            reactions: Reactions {
                start: IDLE,
                drag: HELD,
                drop: IDLE,
                click: None,
                double_click: None,
                summon: None,
            },
        }
    }

    /// Ticks a brain in `start` until it leaves, for at most `ticks` ticks.
    fn leaves_after(start: AnimationId, input: BrainInput, ticks: u32) -> Option<u32> {
        let behaviour = behaviour();
        let mut rng = PetRng::from_seed(Seed(1));
        let mut brain = PetBrain::new(start, &behaviour, &mut rng);
        (1..=ticks)
            .find(|_| step_brain(&mut brain, &behaviour, input, TICK, &mut rng) != BrainStep::Stay)
    }

    const PLAYED: BrainInput = BrainInput {
        interrupt: None,
        played: true,
        arrived: false,
    };
    const ARRIVED: BrainInput = BrainInput {
        interrupt: None,
        played: false,
        arrived: true,
    };

    #[test]
    fn a_timed_animation_ends_on_time_only() {
        for input in [BrainInput::default(), PLAYED, ARRIVED] {
            assert_eq!(leaves_after(IDLE, input, 100), Some(20), "{input:?}");
        }
    }

    #[test]
    fn a_once_animation_ends_on_its_last_frame_only() {
        assert_eq!(leaves_after(JUMP, PLAYED, 100), Some(1));
        assert_eq!(leaves_after(JUMP, ARRIVED, 100), None);
    }

    #[test]
    fn a_walk_ends_on_arrival_only() {
        assert_eq!(leaves_after(WALK, ARRIVED, 100), Some(1));
        assert_eq!(leaves_after(WALK, PLAYED, 100), None);
    }

    #[test]
    fn a_held_pet_leaves_only_on_an_interrupt() {
        let everything = BrainInput {
            interrupt: None,
            played: true,
            arrived: true,
        };
        assert_eq!(leaves_after(HELD, everything, 1_000), None);
        let dropped = BrainInput {
            interrupt: Some(IDLE),
            ..default()
        };
        assert_eq!(leaves_after(HELD, dropped, 1), Some(1));
    }

    #[test]
    fn an_interrupt_wins_at_once() {
        let behaviour = behaviour();
        let mut rng = PetRng::from_seed(Seed(1));
        let mut brain = PetBrain::new(IDLE, &behaviour, &mut rng);
        let input = BrainInput {
            interrupt: Some(HELD),
            ..PLAYED
        };
        assert_eq!(
            step_brain(&mut brain, &behaviour, input, TICK, &mut rng),
            BrainStep::Enter(HELD)
        );
        assert_eq!(brain.animation, HELD);
    }
}
