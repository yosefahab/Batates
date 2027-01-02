//! What a pet can do: its animations, how each one ends, and what starts them.
//!
//! A pet cannot get stuck. [`Exit`] gives every animation either an ending with
//! a non-empty choice of what follows, or a landing after a fall.

use std::num::NonZeroU16;
use std::time::Duration;

use super::animation::Fps;
use super::movement::Speed;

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

    /// The same choice without the entries that `keep` rejects, or `None` when
    /// nothing is left.
    fn filter(&self, keep: impl Fn(T) -> bool) -> Option<Self> {
        let kept = self.entries.iter().filter(|(value, _)| keep(*value));
        Self::new(kept.copied().collect())
    }

    /// Everything that can be picked.
    pub fn values(&self) -> impl Iterator<Item = T> {
        self.entries.iter().map(|(value, _)| *value)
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

/// Where a walk goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    /// A random place on the floor.
    Anywhere,
    /// The left or the right edge of the screen, until the drawing touches it.
    Edge,
}

/// What ends an animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ending {
    /// A time drawn from this inclusive range has passed.
    Timed { min: Duration, max: Duration },
    /// The last frame has played.
    Played,
    /// The pet has walked to its destination.
    Arrived { speed: Speed, to: Destination },
    /// The pet has gone straight up to a random height.
    Risen { speed: Speed },
}

/// How a pet leaves an animation.
#[derive(Debug, Clone, PartialEq)]
pub enum Exit {
    /// The pet is held or falling. It leaves when it lands.
    Release,
    /// The animation ends by itself, then one of `next` starts.
    Next {
        ending: Ending,
        next: WeightedTable<AnimationId>,
    },
}

/// How one animation plays and how it ends.
#[derive(Debug, Clone, PartialEq)]
pub struct Animation {
    /// At least 1.
    pub frames: u32,
    pub fps: Fps,
    /// Whether it can play above the floor. Any other animation makes a pet that
    /// is up there fall first.
    pub airborne: bool,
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

    /// What ends the animation, unless it is the one for drags and falls.
    pub fn ending(&self) -> Option<Ending> {
        match self.exit {
            Exit::Next { ending, .. } => Some(ending),
            Exit::Release => None,
        }
    }

    /// How fast the pet walks or rises during this animation, if it moves at all.
    pub fn speed(&self) -> Option<Speed> {
        match self.ending()? {
            Ending::Arrived { speed, .. } | Ending::Risen { speed } => Some(speed),
            Ending::Timed { .. } | Ending::Played => None,
        }
    }

    /// Everything that can follow this animation by itself.
    fn successors(&self) -> impl Iterator<Item = AnimationId> {
        let next = match &self.exit {
            Exit::Next { next, .. } => Some(next),
            Exit::Release => None,
        };
        next.into_iter().flat_map(WeightedTable::values)
    }
}

/// Which animation each event starts. `None` means the pet does not react.
#[derive(Debug, Clone, PartialEq)]
pub struct Reactions {
    pub start: AnimationId,
    /// Plays while the pet is held and while it falls.
    pub drag: AnimationId,
    /// Plays while a thrown pet flies. Without it, a throw is a drop.
    pub throw: Option<AnimationId>,
    /// Plays in place of `drag` after the user shook the pet.
    pub shake: Option<AnimationId>,
    /// Plays when a dropped pet lands.
    pub drop: AnimationId,
    /// Plays in place of `drop` when the pet was let go high up.
    pub crash: Option<AnimationId>,
    /// Plays when a pet lands that the user threw, or hit the edge of the screen with.
    pub slam: Option<AnimationId>,
    /// Plays when a pet lands that the user shook.
    pub shake_drop: Option<AnimationId>,
    /// Plays when another pet falls on this one.
    pub squash: Option<AnimationId>,
    pub click: Option<AnimationId>,
    pub double_click: Option<AnimationId>,
    /// One of these plays after many clicks in a row. Until it ends, the pet ignores
    /// the user.
    pub annoy: Option<WeightedTable<AnimationId>>,
    pub summon: Option<AnimationId>,
    pub double_summon: Option<AnimationId>,
    /// Plays when two pets come face to face.
    pub meet: Option<AnimationId>,
}

impl Reactions {
    /// Plays when a pet lands that was thrown.
    pub fn after_throw(&self) -> AnimationId {
        self.slam.or(self.crash).unwrap_or(self.drop)
    }

    fn all(&self) -> impl Iterator<Item = AnimationId> {
        let optional = [
            self.crash,
            self.slam,
            self.throw,
            self.shake,
            self.shake_drop,
            self.squash,
            self.click,
            self.double_click,
            self.summon,
            self.double_summon,
            self.meet,
        ];
        [self.start, self.drag, self.drop]
            .into_iter()
            .chain(optional.into_iter().flatten())
            .chain(self.annoy.iter().flat_map(WeightedTable::values))
    }
}

/// Everything one kind of pet can do.
#[derive(Debug, Clone, PartialEq)]
pub struct Behaviour {
    animations: Vec<Animation>,
    pub reactions: Reactions,
    /// For each animation, whether a pet can go on from it without moving.
    calm: Vec<bool>,
}

impl Behaviour {
    /// Every [`AnimationId`] in the arguments must be an index in `animations`.
    pub fn new(animations: Vec<Animation>, reactions: Reactions) -> Self {
        let mut calm: Vec<bool> = animations.iter().map(|a| a.speed().is_none()).collect();
        // An animation that only leads to moving ones is not calm either, such
        // as a jump that always ends in a run.
        loop {
            let is_calm = |(animation, calm_so_far): (&Animation, &bool)| {
                let mut next = animation.successors().peekable();
                *calm_so_far && (next.peek().is_none() || next.any(|id| calm[id.0]))
            };
            let narrowed: Vec<bool> = animations.iter().zip(&calm).map(is_calm).collect();
            if narrowed == calm {
                break;
            }
            calm = narrowed;
        }
        Self {
            animations,
            reactions,
            calm,
        }
    }

    /// The animation behind `id`, which must come from this same behaviour.
    pub fn get(&self, id: AnimationId) -> &Animation {
        &self.animations[id.0]
    }

    /// Every animation, in the order of their ids.
    #[cfg(test)]
    pub fn animations(&self) -> &[Animation] {
        &self.animations
    }

    /// The choices in `next` that keep the pet in its place, or `None` when all
    /// of them make it move.
    pub fn calm_choices(
        &self,
        next: &WeightedTable<AnimationId>,
    ) -> Option<WeightedTable<AnimationId>> {
        next.filter(|id| self.calm[id.0])
    }

    /// Whether a pet in this animation could go for a walk right after it.
    pub fn may_stroll_after(&self, id: AnimationId) -> bool {
        self.get(id).successors().any(|next| {
            matches!(
                self.get(next).ending(),
                Some(Ending::Arrived {
                    to: Destination::Anywhere,
                    ..
                })
            )
        })
    }

    /// For each animation, whether anything can start it.
    pub fn used(&self) -> Vec<bool> {
        let mut used = vec![false; self.animations.len()];
        let mut open: Vec<AnimationId> = self.reactions.all().collect();
        while let Some(id) = open.pop() {
            if !std::mem::replace(&mut used[id.0], true) {
                open.extend(self.get(id).successors());
            }
        }
        used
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

    /// An animation that `ending` ends, followed by one of `next`.
    fn animation(ending: Ending, next: &[usize]) -> Animation {
        let next = next.iter().map(|id| (AnimationId(*id), NonZeroU16::MIN));
        Animation {
            frames: 1,
            fps: Fps::new(10).expect("10 is a valid frame rate"),
            airborne: false,
            exit: Exit::Next {
                ending,
                next: WeightedTable::new(next.collect()).expect("the table has an entry"),
            },
        }
    }

    /// 0 stands, 1 walks, 2 crouches and then always rises, 3 rises, 4 falls and
    /// 5 is started by nothing.
    fn behaviour() -> Behaviour {
        let speed = Speed::new(10.0).expect("10 is a valid speed");
        let to = Destination::Anywhere;
        let stand = AnimationId(0);
        Behaviour::new(
            vec![
                animation(Ending::Played, &[0, 1, 2]),
                animation(Ending::Arrived { speed, to }, &[0]),
                animation(Ending::Played, &[3]),
                animation(Ending::Risen { speed }, &[0]),
                Animation {
                    exit: Exit::Release,
                    ..animation(Ending::Played, &[0])
                },
                animation(Ending::Played, &[0]),
            ],
            Reactions {
                start: stand,
                drag: AnimationId(4),
                drop: stand,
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

    #[test]
    fn calm_choices_leave_out_everything_that_ends_in_a_move() {
        let behaviour = behaviour();
        let choices = |id| match &behaviour.get(AnimationId(id)).exit {
            Exit::Next { next, .. } => behaviour
                .calm_choices(next)
                .map(|calm| calm.values().collect::<Vec<_>>()),
            Exit::Release => panic!("nothing follows a fall by itself"),
        };
        assert_eq!(choices(0), Some(vec![AnimationId(0)]));
        assert_eq!(choices(2), None, "a crouch can only go up");
    }

    #[test]
    fn an_animation_that_nothing_starts_is_unused() {
        let used = [true, true, true, true, true, false];
        assert_eq!(behaviour().used(), used);
    }
}
