//! What a pet can do: its animations, how each one ends, and what starts them.
//!
//! A pet cannot get stuck. [`Exit`] gives every animation either an ending with
//! a non-empty choice of what follows, or a release by the pointer.

use std::num::NonZeroU16;
use std::time::Duration;

use super::animation::Fps;
use super::movement::WalkSpeed;

/// One animation of one pet: its index in [`Behaviour::animations`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnimationId(pub usize);

/// A non-empty weighted choice, so picking from it always gives an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeightedTable<T> {
    entries: Vec<(T, NonZeroU16)>,
    total: u32,
}

impl<T: Copy> WeightedTable<T> {
    /// Returns `None` when there is nothing to choose from.
    pub fn new(entries: Vec<(T, NonZeroU16)>) -> Option<Self> {
        if entries.is_empty() {
            return None;
        }
        let total = entries.iter().map(|(_, w)| u32::from(w.get())).sum();
        Some(Self { entries, total })
    }

    /// The sum of all weights: the exclusive upper bound for [`Self::pick`].
    pub fn total(&self) -> u32 {
        self.total
    }

    /// Picks an entry from a roll in `[0, total())`.
    pub fn pick(&self, roll: u32) -> T {
        let mut upper = 0;
        for (value, weight) in &self.entries {
            upper += u32::from(weight.get());
            if roll < upper {
                return *value;
            }
        }
        panic!("a roll of {roll} must be below the total weight {upper}");
    }
}

/// What ends an animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ending {
    /// A time drawn from this inclusive range has passed.
    Timed { min: Duration, max: Duration },
    /// The last frame has played.
    Played,
    /// The pet has walked to its target.
    Arrived { speed: WalkSpeed },
}

/// How a pet leaves an animation.
#[derive(Debug, Clone, PartialEq)]
pub enum Exit {
    /// The pointer holds the pet. Only an event ends this.
    Release,
    /// The animation ends by itself, then one of `next` starts.
    Next {
        ending: Ending,
        next: WeightedTable<AnimationId>,
    },
}

/// One row of the sprite sheet and the rules for playing it.
#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    pub row: u32,
    /// At least 1.
    pub frames: u32,
    pub fps: Fps,
    pub exit: Exit,
}

impl Animation {
    /// Whether the animation stops on its last frame instead of looping.
    pub fn plays_once(&self) -> bool {
        matches!(
            self.exit,
            Exit::Next {
                ending: Ending::Played,
                ..
            }
        )
    }

    /// How fast the pet walks during this animation, if it walks at all.
    pub fn walk_speed(&self) -> Option<WalkSpeed> {
        match self.exit {
            Exit::Next {
                ending: Ending::Arrived { speed },
                ..
            } => Some(speed),
            _ => None,
        }
    }

    /// Whether the pointer owns the pet's position during this animation.
    pub fn is_held(&self) -> bool {
        self.exit == Exit::Release
    }
}

/// Something that happens to a pet from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetEvent {
    Drag,
    Drop,
    Click,
    DoubleClick,
    Summon,
}

/// Which animation each event starts. `None` means the pet does not react.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reactions {
    pub start: AnimationId,
    pub drag: AnimationId,
    pub drop: AnimationId,
    pub click: Option<AnimationId>,
    pub double_click: Option<AnimationId>,
    pub summon: Option<AnimationId>,
}

impl Reactions {
    /// The animation that answers `event`.
    pub fn to(&self, event: PetEvent) -> Option<AnimationId> {
        match event {
            PetEvent::Drag => Some(self.drag),
            PetEvent::Drop => Some(self.drop),
            PetEvent::Click => self.click,
            PetEvent::DoubleClick => self.double_click,
            PetEvent::Summon => self.summon,
        }
    }
}

/// Everything one kind of pet can do.
#[derive(Debug, Clone, PartialEq)]
pub struct Behaviour {
    pub animations: Vec<Animation>,
    pub reactions: Reactions,
}

impl Behaviour {
    /// The animation behind `id`, which must come from this same behaviour.
    pub fn get(&self, id: AnimationId) -> &Animation {
        &self.animations[id.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weight(w: u16) -> NonZeroU16 {
        NonZeroU16::new(w).expect("test weights are non-zero")
    }

    #[test]
    fn an_empty_table_cannot_be_built() {
        assert_eq!(WeightedTable::<AnimationId>::new(vec![]), None);
    }

    #[test]
    fn pick_respects_weight_boundaries() {
        let table = WeightedTable::new(vec![('a', weight(3)), ('b', weight(1))])
            .expect("the table has entries");
        assert_eq!(table.total(), 4);
        assert_eq!(table.pick(0), 'a');
        assert_eq!(table.pick(2), 'a');
        assert_eq!(table.pick(3), 'b');
    }
}
