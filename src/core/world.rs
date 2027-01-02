//! The pets on screen, and everything that happens to them.

use glam::Vec2;
use std::sync::Arc;
use std::time::Duration;

use super::animation::{AnimationCursor, step_animation};
use super::behaviour::{AnimationId, Destination, Ending};
use super::brain::{PetBrain, step_brain};
use super::kind::{CANVAS, PetKind, PetName, Sprite};
use super::movement::{Facing, step_fall, step_towards};
use super::rng::PetRng;
use super::screen::Screen;

/// How far the pointer moves before a press becomes a drag, in drawn pixels.
const DRAG_DISTANCE: f32 = 3.0;

/// From how high a drop hurts, in drawn pixels. It is twice the canvas.
const CRASH_HEIGHT: f32 = 2.0 * CANVAS as f32;

/// How fast a held pet must move to slam into the edge, in drawn pixels per second.
const SLAM_SPEED: f32 = 1000.0;

/// How long before the edge that speed still counts. People slow down for the edge.
const SLAM_MEMORY: Duration = Duration::from_millis(150);

/// The shortest time to measure a speed over. The system can report several moves
/// at once.
const SLAM_SAMPLE: Duration = Duration::from_millis(20);

/// How long a pet passes others by after it met one.
const MEET_PAUSE: Duration = Duration::from_secs(60);

/// Identifies one pet for as long as it lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PetId(u64);

/// Why a pet walks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Goal {
    Stroll,
    /// To the edge of the screen that it faces.
    Edge,
    /// To where the user clicked.
    Summon,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Walk {
    to: f32,
    goal: Goal,
}

/// Where a pet is, and what holds it there.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// On the floor.
    Floor { walk: Option<Walk> },
    /// Above the floor in an animation that can play there, rising to this y if
    /// there is one.
    Air { to: Option<f32> },
    /// On its way down, at `speed` screen pixels per second. `then` starts when
    /// it lands.
    Falling { speed: f32, then: AnimationId },
    /// In the user's hand, with its feet this far from the pointer.
    Held { feet_offset: Vec2 },
}

/// What [`Pet::tick`] needs to know about everything around the pet.
struct Surroundings<'a> {
    screen: &'a Screen,
    wander: bool,
    rng: &'a mut PetRng,
}

#[derive(Debug)]
struct Pet {
    id: PetId,
    kind: Arc<PetKind>,
    brain: PetBrain,
    cursor: AnimationCursor,
    facing: Facing,
    /// The middle of the canvas's bottom edge, in screen pixels.
    feet: Vec2,
    place: Place,
    /// How long until it meets another pet again.
    meet_pause: Duration,
}

impl Pet {
    /// Plays `animation` from its start, wherever the pet is.
    fn play(&mut self, animation: AnimationId, rng: &mut PetRng) {
        self.brain = PetBrain::new(animation, &self.kind.behaviour, rng);
        self.cursor = AnimationCursor::default();
    }

    /// Starts `animation`, and picks where to go if the pet moves in it. A pet
    /// that is too high up for it falls first.
    fn enter(&mut self, animation: AnimationId, screen: &Screen, rng: &mut PetRng) {
        let next = self.kind.behaviour.get(animation);
        let in_air = matches!(self.place, Place::Air { .. });
        if in_air && !next.airborne {
            self.fall(animation, rng);
            return;
        }
        self.place = match next.ending() {
            Some(Ending::Arrived { to, .. }) => Place::Floor {
                walk: Some(match to {
                    Destination::Anywhere => {
                        let (min, max) = screen.walkable();
                        Walk {
                            to: rng.range(min, max),
                            goal: Goal::Stroll,
                        }
                    }
                    Destination::Edge => {
                        self.facing = screen.pick_edge(self.feet.x, rng.range(0.0, 1.0));
                        Walk {
                            to: self.touching_edge(animation, screen),
                            goal: Goal::Edge,
                        }
                    }
                }),
            },
            Some(Ending::Risen { .. }) => {
                let (highest, lowest) = screen.heights(self.feet.y);
                Place::Air {
                    to: Some(rng.range(highest, lowest)),
                }
            }
            _ if in_air => Place::Air { to: None },
            _ => Place::Floor { walk: None },
        };
        self.play(animation, rng);
    }

    /// The x where this animation's drawing touches the edge the pet faces.
    fn touching_edge(&self, animation: AnimationId, screen: &Screen) -> f32 {
        screen.edge_x(self.facing, self.kind.strip(animation).reach())
    }

    /// Lets go of whatever holds the pet up. `then` starts when it lands.
    fn fall(&mut self, then: AnimationId, rng: &mut PetRng) {
        self.place = Place::Falling { speed: 0.0, then };
        let drag = self.kind.behaviour.reactions.drag;
        if self.brain.animation != drag {
            self.play(drag, rng);
        }
    }

    fn tick(&mut self, dt: Duration, around: &mut Surroundings) {
        let Surroundings {
            screen,
            wander,
            rng,
        } = around;
        self.meet_pause = self.meet_pause.saturating_sub(dt);
        let floor = screen.floor();
        match self.place {
            Place::Held { .. } => {}
            Place::Falling { speed, then } => {
                let (y, speed) = step_fall(self.feet.y, speed, screen.zoom(), dt);
                if y < floor {
                    self.feet.y = y;
                    self.place = Place::Falling { speed, then };
                } else {
                    self.feet.y = floor;
                    self.place = Place::Floor { walk: None };
                    self.enter(then, screen, rng);
                }
            }
            // The floor moved down, for example because a taskbar was hidden.
            Place::Floor { .. } if self.feet.y < floor => {
                self.fall(self.kind.behaviour.reactions.drop, rng);
            }
            Place::Floor { .. } | Place::Air { .. } => {
                let at_edge = self.go(dt, screen);
                let arrived = matches!(
                    self.place,
                    Place::Floor { walk: None } | Place::Air { to: None }
                );
                let played = self.cursor.finished;
                let behaviour = &self.kind.behaviour;
                if let Some(next) = step_brain(
                    &mut self.brain,
                    behaviour,
                    played,
                    arrived,
                    *wander,
                    dt,
                    rng,
                ) {
                    self.enter(next, screen, rng);
                    // Drawings differ in width, and this one must touch the edge
                    // as well.
                    let walks = matches!(self.place, Place::Floor { walk: Some(_) });
                    if at_edge && !walks {
                        self.feet.x = self.touching_edge(next, screen);
                    }
                    return;
                }
            }
        }
        let animation = self.kind.behaviour.get(self.brain.animation);
        step_animation(&mut self.cursor, animation, dt);
    }

    /// Moves a pet that walks or rises. Returns whether it reached the edge of
    /// the screen that it walked to.
    fn go(&mut self, dt: Duration, screen: &Screen) -> bool {
        let Some(speed) = self.kind.behaviour.get(self.brain.animation).speed() else {
            self.feet.y = self.feet.y.min(screen.floor());
            return false;
        };
        let speed = speed.on_screen(screen.zoom());
        match self.place {
            Place::Floor { walk: Some(walk) } => {
                self.feet.y = screen.floor();
                let from = self.feet.x;
                self.feet.x = step_towards(from, walk.to, speed, dt);
                if self.feet.x > from {
                    self.facing = Facing::Right;
                } else if self.feet.x < from {
                    self.facing = Facing::Left;
                }
                if self.feet.x == walk.to {
                    self.place = Place::Floor { walk: None };
                    return walk.goal == Goal::Edge;
                }
            }
            Place::Air { to: Some(y) } => {
                self.feet.y = step_towards(self.feet.y, y, speed, dt);
                if self.feet.y == y {
                    self.place = Place::Air { to: None };
                }
            }
            _ => {}
        }
        false
    }

    /// The animation for meeting another pet, if this one has one and is free.
    ///
    /// It is free while it strolls, and while it could do so next. Anything else,
    /// such as a nap or a trip, is not interrupted.
    fn greeting(&self) -> Option<AnimationId> {
        let free = match self.place {
            Place::Floor { walk: Some(walk) } => walk.goal == Goal::Stroll,
            Place::Floor { walk: None } => {
                let behaviour = &self.kind.behaviour;
                behaviour.may_stroll_after(self.brain.animation)
            }
            _ => false,
        };
        let greeting = self.kind.behaviour.reactions.meet;
        greeting.filter(|_| free && self.meet_pause.is_zero())
    }

    fn sprite(&self, screen: &Screen) -> Sprite {
        Sprite {
            strip: self.kind.strip(self.brain.animation).clone(),
            frame: self.cursor.frame,
            mirrored: self.facing == Facing::Left,
            origin: screen.canvas_origin(self.feet),
            zoom: screen.zoom(),
        }
    }
}

/// A press on a pet that has not ended yet.
#[derive(Debug, Clone)]
struct Press {
    pet: PetId,
    at: Vec2,
    /// Where the pet was in the last moments of a drag, oldest first.
    trail: Vec<(Duration, f32)>,
}

impl Press {
    /// Notes that the pet is at `x` now. Returns whether it just passed `edge` after
    /// it moved there at `speed` pixels per second or faster.
    fn slams(&mut self, x: f32, now: Duration, edge: f32, speed: f32) -> bool {
        self.trail
            .retain(|(at, _)| now.saturating_sub(*at) <= SLAM_MEMORY);
        let last = self.trail.last().map(|(_, x)| *x);
        self.trail.push((now, x));
        let passed = last.is_some_and(|last| (last < edge) != (x < edge));
        passed
            && self.trail.iter().enumerate().any(|(i, (from, start))| {
                self.trail[i..].iter().any(|(to, end)| {
                    let time = to.saturating_sub(*from);
                    let towards = (end - start) * (x - start).signum();
                    time >= SLAM_SAMPLE && towards >= speed * time.as_secs_f32()
                })
            })
    }
}

/// What a click was on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Pet(PetId),
    Elsewhere,
}

/// Every pet on screen. Later pets are drawn over earlier ones.
#[derive(Debug)]
pub struct World {
    screen: Screen,
    pets: Vec<Pet>,
    next_id: u64,
    rng: PetRng,
    /// Two clicks on one target closer together than this are a double click.
    double_click: Duration,
    /// Whether pets go anywhere by themselves.
    wander: bool,
    press: Option<Press>,
    last_click: Option<(Target, Duration)>,
}

impl World {
    pub fn new(screen: Screen, rng: PetRng, double_click: Duration, wander: bool) -> Self {
        Self {
            screen,
            pets: Vec::new(),
            next_id: 0,
            rng,
            double_click,
            wander,
            press: None,
            last_click: None,
        }
    }

    /// Adds a pet somewhere on the floor.
    pub fn add(&mut self, kind: Arc<PetKind>) {
        let (min, max) = self.screen.walkable();
        let start = kind.behaviour.reactions.start;
        let mut pet = Pet {
            id: PetId(self.next_id),
            brain: PetBrain::new(start, &kind.behaviour, &mut self.rng),
            kind,
            cursor: AnimationCursor::default(),
            facing: Facing::default(),
            feet: Vec2::new(self.rng.range(min, max), self.screen.floor()),
            place: Place::Floor { walk: None },
            meet_pause: Duration::ZERO,
        };
        pet.enter(start, &self.screen, &mut self.rng);
        self.next_id += 1;
        self.pets.push(pet);
    }

    /// Removes the newest pet with this name.
    pub fn remove(&mut self, name: &PetName) {
        if let Some(index) = self.pets.iter().rposition(|pet| pet.kind.name == *name) {
            self.pets.remove(index);
        }
    }

    /// The name of every pet on screen, oldest first.
    pub fn names(&self) -> impl Iterator<Item = &PetName> {
        self.pets.iter().map(|pet| &pet.kind.name)
    }

    /// The kind with this name, if a pet of that kind is on screen.
    pub fn kind(&self, name: &PetName) -> Option<&Arc<PetKind>> {
        self.pets
            .iter()
            .map(|pet| &pet.kind)
            .find(|kind| kind.name == *name)
    }

    /// Lets pets go where they want, or only where the user sends them. Turning
    /// it off also ends the strolls they are on.
    pub fn set_wander(&mut self, wander: bool) {
        self.wander = wander;
        if wander {
            return;
        }
        for pet in &mut self.pets {
            if let Place::Floor { walk } = &mut pet.place {
                *walk = walk.filter(|walk| walk.goal != Goal::Stroll);
            }
        }
    }

    /// Adapts to a new screen size, floor or scale.
    pub fn set_screen(&mut self, screen: Screen) {
        if screen == self.screen {
            return;
        }
        self.screen = screen;
        for pet in &mut self.pets {
            pet.feet.x = screen.clamp_x(pet.feet.x);
            match &mut pet.place {
                Place::Floor { walk: Some(walk) } => {
                    walk.to = match walk.goal {
                        Goal::Edge => {
                            let reach = pet.kind.strip(pet.brain.animation).reach();
                            screen.edge_x(pet.facing, reach)
                        }
                        Goal::Stroll | Goal::Summon => screen.clamp_x(walk.to),
                    };
                }
                // What it climbed may be somewhere else now.
                Place::Air { .. } => pet.fall(pet.kind.behaviour.reactions.drop, &mut self.rng),
                _ => {}
            }
        }
    }

    pub fn tick(&mut self, dt: Duration) {
        let before: Vec<f32> = self.pets.iter().map(|pet| pet.feet.x).collect();
        let mut around = Surroundings {
            screen: &self.screen,
            wander: self.wander,
            rng: &mut self.rng,
        };
        for pet in &mut self.pets {
            pet.tick(dt, &mut around);
        }
        for second in 1..self.pets.len() {
            for first in 0..second {
                self.meet(first, second, (before[first] - before[second]).abs());
            }
        }
    }

    /// Lets two pets greet each other if one just walked up to the other, whose
    /// distance was `before` until now. A third pet walks past them, because
    /// neither is free any more.
    fn meet(&mut self, first: usize, second: usize, before: f32) {
        let [a, b] = self
            .pets
            .get_disjoint_mut([first, second])
            .expect("the two pets are different");
        let (Some(greeting_a), Some(greeting_b)) = (a.greeting(), b.greeting()) else {
            return;
        };
        // At this distance the furthest points of both drawings touch.
        let reach = a.kind.strip(greeting_a).reach() + b.kind.strip(greeting_b).reach();
        let distance = (reach * self.screen.zoom() as i32) as f32;
        let now = (a.feet.x - b.feet.x).abs();
        if !(now <= distance && distance < before) {
            return;
        }

        let (a, b) = ((a, greeting_a), (b, greeting_b));
        let ((left, greeting_left), (right, greeting_right)) = if a.0.feet.x < b.0.feet.x {
            (a, b)
        } else {
            (b, a)
        };
        let strolls_right = |pet: &Pet| matches!(pet.place, Place::Floor { walk: Some(walk) } if walk.to > pet.feet.x);
        // The one that walked up to the other steps back to the exact distance,
        // measured from where the other is drawn.
        let drawn_x = |pet: &Pet| {
            let half = (CANVAS * self.screen.zoom()) as f32 / 2.0;
            self.screen.canvas_origin(pet.feet).x as f32 + half
        };
        if strolls_right(left) {
            left.feet.x = drawn_x(right) - distance;
        } else {
            right.feet.x = drawn_x(left) + distance;
        }
        left.facing = Facing::Right;
        right.facing = Facing::Left;
        for (pet, greeting) in [(left, greeting_left), (right, greeting_right)] {
            pet.meet_pause = MEET_PAUSE;
            pet.enter(greeting, &self.screen, &mut self.rng);
        }
    }

    /// What to draw now, from back to front.
    pub fn sprites(&self) -> Vec<Sprite> {
        self.pets
            .iter()
            .map(|pet| pet.sprite(&self.screen))
            .collect()
    }

    /// The main button or a finger went down at `at`.
    pub fn press(&mut self, at: Vec2) {
        let point = at.floor().as_ivec2();
        self.press = self
            .pets
            .iter()
            .rfind(|pet| pet.sprite(&self.screen).covers(point))
            .map(|pet| Press {
                pet: pet.id,
                at,
                trail: Vec::new(),
            });
    }

    /// The pointer moved to `to` while it was down. `now` is the time since the app
    /// started.
    pub fn drag(&mut self, to: Vec2, now: Duration) {
        let Some(press) = &mut self.press else { return };
        let Some(pet) = self.pets.iter_mut().find(|pet| pet.id == press.pet) else {
            return;
        };
        let zoom = self.screen.zoom() as f32;
        let from = pet.feet.x;
        if let Place::Held { feet_offset } = pet.place {
            pet.feet = to + feet_offset;
        } else if to.distance(press.at) >= DRAG_DISTANCE * zoom {
            let feet_offset = pet.feet - press.at;
            pet.place = Place::Held { feet_offset };
            pet.feet = to + feet_offset;
            pet.play(pet.kind.behaviour.reactions.drag, &mut self.rng);
        } else {
            return;
        }

        let facing = if pet.feet.x < from {
            Facing::Left
        } else {
            Facing::Right
        };
        let edge = {
            let drawing = pet.kind.strip(pet.brain.animation);
            self.screen.edge_x(facing, drawing.reach())
        };
        let hard = press.slams(pet.feet.x, now, edge, SLAM_SPEED * zoom);
        if let Some(slam) = pet.kind.behaviour.reactions.slam.filter(|_| hard) {
            pet.facing = facing;
            pet.feet.x = edge;
            pet.fall(slam, &mut self.rng);
            self.press = None;
        }
    }

    /// The pointer went up. `now` is the time since the app started.
    pub fn release(&mut self, now: Duration) {
        let Some(press) = self.press.take() else {
            return;
        };
        let Some(index) = self.pets.iter().position(|pet| pet.id == press.pet) else {
            return;
        };
        match self.pets[index].place {
            Place::Held { .. } => {
                let pet = &mut self.pets[index];
                pet.feet.x = self.screen.clamp_x(pet.feet.x);
                let height = self.screen.floor() - pet.feet.y;
                let on = &pet.kind.behaviour.reactions;
                let high = height > CRASH_HEIGHT * self.screen.zoom() as f32;
                let landing = on.crash.filter(|_| high).unwrap_or(on.drop);
                pet.fall(landing, &mut self.rng);
            }
            Place::Falling { .. } => {}
            Place::Floor { .. } | Place::Air { .. } => {
                let double = self.is_double_click(Target::Pet(press.pet), now);
                let pet = &mut self.pets[index];
                let on = &pet.kind.behaviour.reactions;
                let reaction = if double { on.double_click } else { on.click };
                if let Some(animation) = reaction {
                    pet.enter(animation, &self.screen, &mut self.rng);
                }
            }
        }
    }

    /// Notes a click, and returns whether it is the second one of a double click.
    fn is_double_click(&mut self, target: Target, now: Duration) -> bool {
        let double = self
            .last_click
            .is_some_and(|(last, at)| last == target && now.saturating_sub(at) < self.double_click);
        self.last_click = (!double).then_some((target, now));
        double
    }

    /// Calls the nearest free pet that answers a summon to `x`, for a click at
    /// `now`. The first click of a double click calls it, and the second one
    /// hurries it. `now` is the time since the app started.
    pub fn summon(&mut self, x: f32, now: Duration) {
        let double = self.is_double_click(Target::Elsewhere, now);
        let nearest = self
            .pets
            .iter_mut()
            .filter(|pet| matches!(pet.place, Place::Floor { .. }))
            .filter_map(|pet| {
                let on = &pet.kind.behaviour.reactions;
                let hurry = on.double_summon.filter(|_| double);
                Some((hurry.or(on.summon)?, pet))
            })
            .min_by(|(_, a), (_, b)| (a.feet.x - x).abs().total_cmp(&(b.feet.x - x).abs()));
        if let Some((walk, pet)) = nearest {
            pet.enter(walk, &self.screen, &mut self.rng);
            pet.place = Place::Floor {
                walk: Some(Walk {
                    to: self.screen.clamp_x(x),
                    goal: Goal::Summon,
                }),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::animation::Fps;
    use crate::core::behaviour::{Animation, Behaviour, Exit, Reactions, WeightedTable};
    use crate::core::kind::Strip;
    use crate::core::movement::Speed;
    use crate::core::rng::Seed;
    use crate::core::screen::{PetScale, Surface};
    use glam::UVec2;
    use std::num::NonZeroU16;

    const IDLE: AnimationId = AnimationId(0);
    const WALK: AnimationId = AnimationId(1);
    const WAVE: AnimationId = AnimationId(2);
    const HELD: AnimationId = AnimationId(3);
    const HOP: AnimationId = AnimationId(4);
    const RUN: AnimationId = AnimationId(5);
    const BONK: AnimationId = AnimationId(6);
    const RISE: AnimationId = AnimationId(7);
    const POP: AnimationId = AnimationId(8);
    /// Like [`IDLE`], but a walk follows it.
    const WAIT: AnimationId = AnimationId(9);
    const GREET: AnimationId = AnimationId(10);
    const CRASH: AnimationId = AnimationId(11);
    const SLAM: AnimationId = AnimationId(12);
    const TICK: Duration = Duration::from_millis(33);

    /// A drawing that fills the canvas up to `reach` pixels in front of its middle.
    fn strip(reach: u32) -> Arc<Strip> {
        let row = (0..CANVAS).flat_map(|x| [if x < CANVAS / 2 + reach { 255 } else { 0 }; 4]);
        let rgba = row.collect::<Vec<u8>>().repeat(CANVAS as usize);
        Arc::new(Strip::new(CANVAS, CANVAS, rgba).expect("the strip is one frame"))
    }

    /// A pet that idles for an hour unless something happens.
    fn kind(name: &str) -> Arc<PetKind> {
        let hour = Duration::from_secs(3600);
        let speed = Speed::new(100.0).expect("100 is a valid speed");
        let animation = |ending, next| Animation {
            frames: 1,
            fps: Fps::new(10).expect("10 is a valid frame rate"),
            airborne: false,
            exit: Exit::Next {
                ending,
                next: WeightedTable::new(vec![(next, NonZeroU16::MIN)])
                    .expect("the table has an entry"),
            },
        };
        let in_air = |ending, next| Animation {
            airborne: true,
            ..animation(ending, next)
        };
        let idle = Ending::Timed {
            min: hour,
            max: hour,
        };
        let walk = |to| Ending::Arrived { speed, to };
        let animations = vec![
            (animation(idle, IDLE), strip(48)),
            (animation(walk(Destination::Anywhere), IDLE), strip(48)),
            (animation(Ending::Played, IDLE), strip(48)),
            (
                Animation {
                    exit: Exit::Release,
                    ..animation(idle, IDLE)
                },
                strip(48),
            ),
            (animation(Ending::Played, IDLE), strip(48)),
            (animation(walk(Destination::Edge), BONK), strip(30)),
            (animation(Ending::Played, WAIT), strip(20)),
            (in_air(Ending::Risen { speed }, POP), strip(48)),
            (in_air(Ending::Played, BONK), strip(48)),
            (animation(idle, WALK), strip(48)),
            (animation(Ending::Played, WAIT), strip(24)),
            (animation(Ending::Played, WAIT), strip(48)),
            (animation(Ending::Played, WAIT), strip(48)),
        ];
        let (animations, strips) = animations.into_iter().unzip();
        let reactions = Reactions {
            start: IDLE,
            drag: HELD,
            drop: IDLE,
            click: Some(WAVE),
            double_click: Some(HOP),
            crash: Some(CRASH),
            slam: Some(SLAM),
            summon: Some(WALK),
            double_summon: Some(RUN),
            meet: Some(GREET),
        };
        Arc::new(PetKind {
            name: PetName::new(name).expect("test names are valid"),
            behaviour: Behaviour::new(animations, reactions),
            strips,
        })
    }

    fn screen(floor: u32) -> Screen {
        let surface = Surface {
            size: UVec2::new(2000, 1000),
            top: 0,
            floor,
            scale: 1.0,
            grid: 1,
        };
        Screen::new(surface, PetScale::new(1).expect("1 is a valid scale"))
    }

    /// A world with pets standing at these x positions.
    fn world(xs: &[f32]) -> World {
        let rng = PetRng::from_seed(Seed(1));
        let mut world = World::new(screen(1000), rng, Duration::from_millis(250), true);
        for x in xs {
            world.add(kind("pet"));
            let pet = world.pets.last_mut().expect("a pet was just added");
            pet.feet.x = *x;
        }
        world
    }

    fn body(x: f32) -> Vec2 {
        Vec2::new(x, 950.0)
    }

    fn click(world: &mut World, x: f32, millis: u64) {
        world.press(body(x));
        world.release(Duration::from_millis(millis));
    }

    /// Starts an animation of one pet, as if the pet had picked it.
    fn start(world: &mut World, pet: usize, animation: AnimationId) {
        world.pets[pet].enter(animation, &world.screen, &mut world.rng);
    }

    /// Sends a pet for a walk to `to`.
    fn stroll(world: &mut World, pet: usize, to: f32) {
        start(world, pet, WALK);
        let goal = Goal::Stroll;
        world.pets[pet].place = Place::Floor {
            walk: Some(Walk { to, goal }),
        };
    }

    /// Updates the world until a pet plays `animation`.
    fn tick_until(world: &mut World, pet: usize, animation: AnimationId) {
        for _ in 0..2_000 {
            if world.pets[pet].brain.animation == animation {
                return;
            }
            world.tick(TICK);
        }
        panic!(
            "pet {pet} never reached {animation:?}: {:?}",
            world.pets[pet]
        );
    }

    fn animations(world: &World) -> Vec<AnimationId> {
        world.pets.iter().map(|pet| pet.brain.animation).collect()
    }

    #[test]
    fn a_click_reaches_only_the_pet_under_it() {
        let mut world = world(&[500.0, 1000.0]);
        click(&mut world, 1000.0, 10);
        assert_eq!(animations(&world), [IDLE, WAVE]);
        click(&mut world, 750.0, 1_000);
        assert_eq!(animations(&world), [IDLE, WAVE]);
    }

    #[test]
    fn the_front_pet_gets_the_click() {
        let mut world = world(&[500.0, 510.0]);
        click(&mut world, 505.0, 10);
        assert_eq!(animations(&world), [IDLE, WAVE]);
    }

    #[test]
    fn a_slow_press_is_still_a_click() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.drag(body(501.0), Duration::ZERO);
        for _ in 0..100 {
            world.tick(TICK);
        }
        world.release(Duration::from_secs(4));
        assert_eq!(animations(&world), [WAVE]);
    }

    #[test]
    fn two_quick_clicks_on_one_pet_are_a_double_click() {
        let mut world = world(&[500.0]);
        click(&mut world, 500.0, 10);
        click(&mut world, 500.0, 200);
        assert_eq!(animations(&world), [HOP]);
        click(&mut world, 500.0, 300);
        assert_eq!(animations(&world), [WAVE], "a third click starts over");
    }

    #[test]
    fn clicks_on_two_pets_are_two_single_clicks() {
        let mut world = world(&[500.0, 1000.0]);
        click(&mut world, 500.0, 10);
        click(&mut world, 1000.0, 100);
        assert_eq!(animations(&world), [WAVE, WAVE]);
    }

    #[test]
    fn a_drag_keeps_the_grabbed_point_under_the_pointer() {
        let mut world = world(&[500.0]);
        world.press(Vec2::new(520.0, 930.0));
        world.drag(Vec2::new(620.0, 430.0), Duration::ZERO);
        assert_eq!(world.pets[0].feet, Vec2::new(600.0, 500.0));
        assert_eq!(animations(&world), [HELD]);
        world.drag(Vec2::new(621.0, 431.0), Duration::ZERO);
        assert_eq!(world.pets[0].feet, Vec2::new(601.0, 501.0));
    }

    #[test]
    fn a_dropped_pet_falls_and_lands() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.drag(Vec2::new(500.0, 800.0), Duration::ZERO);
        world.release(Duration::from_secs(1));
        world.tick(TICK);
        assert_eq!(animations(&world), [HELD], "it falls in its drag animation");
        for _ in 0..200 {
            world.tick(TICK);
        }
        assert_eq!(world.pets[0].feet.y, 1000.0);
        assert_eq!(animations(&world), [IDLE]);
    }

    #[test]
    fn a_falling_pet_can_be_caught() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.drag(Vec2::new(500.0, 300.0), Duration::ZERO);
        world.release(Duration::from_secs(1));
        world.tick(TICK);
        let feet = world.pets[0].feet;
        world.press(feet - Vec2::Y * 40.0);
        world.drag(feet - Vec2::Y * 140.0, Duration::ZERO);
        assert_eq!(world.pets[0].feet, feet - Vec2::Y * 100.0);
    }

    #[test]
    fn a_pet_dropped_outside_the_screen_comes_back() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.drag(Vec2::new(-900.0, 5_000.0), Duration::ZERO);
        world.release(Duration::from_secs(1));
        world.tick(TICK);
        assert_eq!(world.pets[0].feet, Vec2::new(48.0, 1000.0));
    }

    #[test]
    fn pets_follow_the_floor() {
        let mut world = world(&[500.0]);
        world.set_screen(screen(900));
        world.tick(TICK);
        assert_eq!(world.pets[0].feet.y, 900.0, "a raised floor lifts them");
        world.set_screen(screen(1000));
        for _ in 0..100 {
            world.tick(TICK);
        }
        assert_eq!(world.pets[0].feet.y, 1000.0, "a lowered floor drops them");
    }

    #[test]
    fn the_nearest_pet_answers_a_summon() {
        let mut world = world(&[500.0, 1000.0]);
        world.summon(800.0, Duration::from_secs(1));
        assert_eq!(animations(&world), [IDLE, WALK]);
        world.tick(TICK);
        assert_eq!(world.pets[1].facing, Facing::Left);
        for _ in 0..200 {
            world.tick(TICK);
        }
        assert_eq!(world.pets[1].feet.x, 800.0);
        assert_eq!(animations(&world), [IDLE, IDLE]);
    }

    #[test]
    fn a_double_click_elsewhere_hurries_the_pet() {
        let mut world = world(&[500.0]);
        world.summon(800.0, Duration::from_millis(1_000));
        assert_eq!(animations(&world), [WALK]);
        world.tick(TICK);
        world.summon(800.0, Duration::from_millis(1_200));
        assert_eq!(animations(&world), [RUN]);
        tick_until(&mut world, 0, BONK);
        assert_eq!(world.pets[0].feet.x, 800.0, "it runs to the click");
        world.summon(600.0, Duration::from_millis(1_300));
        assert_eq!(animations(&world), [WALK], "a third click starts over");
    }

    #[test]
    fn a_click_elsewhere_and_one_on_a_pet_are_two_single_clicks() {
        let mut world = world(&[500.0]);
        world.summon(800.0, Duration::from_millis(100));
        click(&mut world, 500.0, 200);
        assert_eq!(animations(&world), [WAVE]);
    }

    #[test]
    fn a_held_pet_ignores_a_summon() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.drag(Vec2::new(500.0, 300.0), Duration::ZERO);
        world.summon(900.0, Duration::from_secs(1));
        assert_eq!(animations(&world), [HELD]);
    }

    /// Lets go of a pet whose feet are this far above the floor, and returns what it
    /// does when it lands.
    fn landing(height: f32) -> AnimationId {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.drag(body(500.0) - Vec2::new(0.0, height), Duration::ZERO);
        world.release(Duration::from_secs(1));
        while world.pets[0].brain.animation == HELD {
            world.tick(TICK);
        }
        world.pets[0].brain.animation
    }

    #[test]
    fn only_a_drop_from_high_up_is_a_crash() {
        assert_eq!(landing(100.0), IDLE);
        assert_eq!(landing(CRASH_HEIGHT + 1.0), CRASH);
    }

    /// Drags a pet from the middle of the screen towards an edge, by these steps
    /// every 8 ms, until the pointer is at the edge.
    fn swing(steps: impl Iterator<Item = f32>) -> World {
        let mut world = world(&[1_000.0]);
        let mut x = 1_000.0;
        world.press(body(x));
        for (step, now) in steps.zip((0..).map(|i| Duration::from_millis(8 * i))) {
            x = (x + step).clamp(0.0, 1_999.0);
            world.drag(body(x), now);
        }
        world
    }

    #[test]
    fn a_fast_swing_into_the_edge_is_a_slam() {
        let steady = vec![12.0; 100];
        // It slows down from 1500 to 300 pixels per second just before the edge.
        let braking = [vec![12.0; 78], vec![2.4; 60]].concat();
        for steps in [steady, braking] {
            for (side, x, facing) in [(1.0, 1_952.0, Facing::Right), (-1.0, 48.0, Facing::Left)] {
                let mut world = swing(steps.iter().map(|step| side * step));
                // It fell out of the hand, so the pointer does nothing any more.
                world.drag(body(1_000.0), Duration::from_secs(2));
                world.release(Duration::from_secs(2));
                tick_until(&mut world, 0, SLAM);
                assert_eq!(world.pets[0].feet, Vec2::new(x, 1_000.0));
                assert_eq!(world.pets[0].facing, facing);
            }
        }
    }

    #[test]
    fn a_slow_drag_to_the_edge_keeps_the_pet_in_hand() {
        // 750 pixels per second, and a fast swing that stops for a while first.
        let slow = vec![6.0; 200];
        let stopped = [vec![12.0; 75], vec![0.0; 25], vec![2.4; 60]].concat();
        for steps in [slow, stopped] {
            for side in [1.0, -1.0] {
                let world = swing(steps.iter().map(|step| side * step));
                assert!(matches!(world.pets[0].place, Place::Held { .. }));
            }
        }
    }

    #[test]
    fn moves_that_are_reported_at_once_are_not_fast() {
        let mut world = world(&[1_900.0]);
        world.press(body(1_900.0));
        for x in [1_910.0, 1_930.0, 1_990.0] {
            world.drag(body(x), Duration::from_secs(1));
        }
        assert!(matches!(world.pets[0].place, Place::Held { .. }));
    }

    #[test]
    fn a_removed_pet_cannot_be_dragged() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.remove(&PetName::new("pet").expect("the name is valid"));
        world.drag(Vec2::new(500.0, 300.0), Duration::ZERO);
        world.release(Duration::from_secs(1));
        assert!(world.sprites().is_empty());
    }

    #[test]
    fn remove_takes_the_newest_pet_of_that_name() {
        let mut world = world(&[]);
        for name in ["a", "b", "a"] {
            world.add(kind(name));
        }
        world.remove(&PetName::new("a").expect("the name is valid"));
        let names: Vec<_> = world.names().map(ToString::to_string).collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn a_run_ends_where_the_drawing_touches_the_edge() {
        for (from, facing, hit, after) in [
            (30.0, Facing::Right, 1970.0, 1980.0),
            (1970.0, Facing::Left, 30.0, 20.0),
        ] {
            let mut world = world(&[from]);
            start(&mut world, 0, RUN);
            let Place::Floor { walk: Some(walk) } = world.pets[0].place else {
                panic!("a run is a walk");
            };
            assert_eq!(walk.to, hit);
            tick_until(&mut world, 0, BONK);
            assert_eq!(world.pets[0].facing, facing);
            assert_eq!(
                world.pets[0].feet.x, after,
                "the next drawing touches it too"
            );
        }
    }

    #[test]
    fn a_rising_pet_stays_up_until_something_else_starts() {
        let mut world = world(&[500.0]);
        start(&mut world, 0, RISE);
        tick_until(&mut world, 0, POP);
        let height = world.pets[0].feet;
        assert!((96.0..=904.0).contains(&height.y), "{height}");
        world.tick(TICK);
        assert_eq!(
            world.pets[0].feet, height,
            "it stays there for the next one"
        );
        tick_until(&mut world, 0, HELD);
        tick_until(&mut world, 0, BONK);
        assert_eq!(world.pets[0].feet, Vec2::new(500.0, 1000.0));
    }

    #[test]
    fn a_click_brings_a_rising_pet_down() {
        let mut world = world(&[500.0]);
        start(&mut world, 0, RISE);
        for _ in 0..20 {
            world.tick(TICK);
        }
        let feet = world.pets[0].feet;
        world.press(feet - Vec2::Y * 40.0);
        world.release(Duration::from_secs(1));
        assert_eq!(animations(&world), [HELD]);
        tick_until(&mut world, 0, WAVE);
        assert_eq!(world.pets[0].feet.y, 1000.0, "it reacts when it has landed");
    }

    #[test]
    fn a_new_screen_brings_a_climbing_pet_down() {
        let mut world = world(&[500.0]);
        start(&mut world, 0, RISE);
        world.tick(TICK);
        world.set_screen(screen(1000));
        assert_eq!(animations(&world), [RISE], "it is still the same screen");
        world.set_screen(screen(990));
        assert_eq!(animations(&world), [HELD]);
    }

    #[test]
    fn pets_stay_in_their_place_without_wander() {
        let mut world = world(&[500.0]);
        stroll(&mut world, 0, 1500.0);
        world.tick(TICK);
        world.set_wander(false);
        let x = world.pets[0].feet.x;
        for _ in 0..100 {
            world.tick(TICK);
        }
        assert_eq!(world.pets[0].feet.x, x, "its walk ends at once");
        world.summon(900.0, Duration::from_secs(1));
        for _ in 0..200 {
            world.tick(TICK);
        }
        assert_eq!(world.pets[0].feet.x, 900.0, "a summon still works");
    }

    #[test]
    fn two_pets_that_meet_touch_and_face_each_other() {
        for (walker, other, facing) in [
            (500.0, 800.0, [Facing::Right, Facing::Left]),
            (800.0, 500.0, [Facing::Left, Facing::Right]),
        ] {
            let mut world = world(&[walker, other]);
            start(&mut world, 1, WAIT);
            stroll(&mut world, 0, if walker < other { 1500.0 } else { 100.0 });
            tick_until(&mut world, 0, GREET);
            assert_eq!(animations(&world), [GREET, GREET]);
            let [a, b] = &world.pets[..] else {
                panic!("there are two pets");
            };
            assert_eq!((a.feet.x - b.feet.x).abs(), 48.0, "24 pixels each");
            assert_eq!([a.facing, b.facing], facing);
        }
    }

    #[test]
    fn a_third_pet_walks_past_two_that_meet() {
        // The third one arrives while the other two are greeting.
        let mut world = world(&[500.0, 800.0, 1100.0]);
        start(&mut world, 1, WAIT);
        stroll(&mut world, 0, 1500.0);
        stroll(&mut world, 2, 600.0);
        tick_until(&mut world, 0, GREET);
        assert_eq!(animations(&world), [GREET, GREET, WALK]);
        tick_until(&mut world, 2, IDLE);
        assert_eq!(world.pets[2].feet.x, 600.0);
    }

    #[test]
    fn pets_that_met_pass_each_other_for_a_while() {
        let mut world = world(&[500.0, 800.0]);
        start(&mut world, 1, WAIT);
        world.pets[1].meet_pause = MEET_PAUSE;
        stroll(&mut world, 0, 1500.0);
        tick_until(&mut world, 0, IDLE);
        assert_eq!(animations(&world), [IDLE, WAIT]);
    }

    #[test]
    fn a_busy_or_summoned_pet_is_not_stopped() {
        let mut world = world(&[500.0, 800.0]);
        stroll(&mut world, 0, 1500.0);
        tick_until(&mut world, 0, IDLE);
        assert_eq!(animations(&world), [IDLE, IDLE], "nothing follows its idle");

        start(&mut world, 1, WAIT);
        world.summon(1_600.0, Duration::from_secs(1));
        world.pets[0].feet.x = 500.0;
        start(&mut world, 0, WALK);
        world.pets[0].place = Place::Floor {
            walk: Some(Walk {
                to: 1500.0,
                goal: Goal::Summon,
            }),
        };
        tick_until(&mut world, 0, IDLE);
        assert_eq!(world.pets[1].brain.animation, WAIT);
    }
}
