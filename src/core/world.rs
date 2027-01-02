//! The pets on screen, and everything that happens to them.

use glam::Vec2;
use std::sync::Arc;
use std::time::Duration;

use super::animation::{AnimationCursor, step_animation};
use super::behaviour::AnimationId;
use super::brain::{PetBrain, step_brain};
use super::kind::{PetKind, PetName, Sprite};
use super::movement::{Facing, step_fall, step_towards};
use super::rng::PetRng;
use super::screen::Screen;

/// How far the pointer moves before a press becomes a drag, in drawn pixels.
const DRAG_DISTANCE: f32 = 3.0;

/// Identifies one pet for as long as it lives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PetId(u64);

/// Where a pet is, and what holds it there.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// On the floor, walking to `target` if there is one.
    Floor { target: Option<f32> },
    /// On its way down, at `speed` screen pixels per second.
    Falling { speed: f32 },
    /// In the user's hand, with its feet this far from the pointer.
    Held { feet_offset: Vec2 },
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
}

impl Pet {
    /// Starts `animation`, and picks somewhere to go if it is a walk.
    fn enter(&mut self, animation: AnimationId, screen: &Screen, rng: &mut PetRng) {
        self.brain = PetBrain::new(animation, &self.kind.behaviour, rng);
        self.cursor = AnimationCursor::default();
        if let Place::Floor { target } = &mut self.place {
            let walks = self.kind.behaviour.get(animation).walk_speed().is_some();
            *target = walks.then(|| {
                let (min, max) = screen.walkable();
                rng.range(min, max)
            });
        }
    }

    fn tick(&mut self, dt: Duration, screen: &Screen, rng: &mut PetRng) {
        let floor = screen.floor();
        match self.place {
            Place::Held { .. } => {}
            Place::Falling { speed } => {
                let (y, speed) = step_fall(self.feet.y, speed, screen.zoom(), dt);
                if y < floor {
                    self.feet.y = y;
                    self.place = Place::Falling { speed };
                } else {
                    self.feet.y = floor;
                    self.place = Place::Floor { target: None };
                    self.enter(self.kind.behaviour.reactions.drop, screen, rng);
                }
            }
            // The floor moved down, for example because a taskbar was hidden.
            Place::Floor { .. } if self.feet.y < floor => self.fall(screen, rng),
            Place::Floor { target } => {
                self.feet.y = floor;
                self.walk(target, dt, screen);
                let arrived = self.place == Place::Floor { target: None };
                let played = self.cursor.finished;
                let behaviour = &self.kind.behaviour;
                if let Some(next) = step_brain(&mut self.brain, behaviour, played, arrived, dt, rng)
                {
                    self.enter(next, screen, rng);
                    return;
                }
            }
        }
        let animation = self.kind.behaviour.get(self.brain.animation);
        step_animation(&mut self.cursor, animation, dt);
    }

    fn walk(&mut self, target: Option<f32>, dt: Duration, screen: &Screen) {
        let animation = self.kind.behaviour.get(self.brain.animation);
        let (Some(target), Some(speed)) = (target, animation.walk_speed()) else {
            return;
        };
        let from = self.feet.x;
        self.feet.x = step_towards(from, target, speed.on_screen(screen.zoom()), dt);
        if self.feet.x > from {
            self.facing = Facing::Right;
        } else if self.feet.x < from {
            self.facing = Facing::Left;
        }
        if self.feet.x == target {
            self.place = Place::Floor { target: None };
        }
    }

    fn fall(&mut self, screen: &Screen, rng: &mut PetRng) {
        self.place = Place::Falling { speed: 0.0 };
        let drag = self.kind.behaviour.reactions.drag;
        if self.brain.animation != drag {
            self.enter(drag, screen, rng);
        }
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
#[derive(Debug, Clone, Copy)]
struct Press {
    pet: PetId,
    at: Vec2,
}

/// Every pet on screen. Later pets are drawn over earlier ones.
#[derive(Debug)]
pub struct World {
    screen: Screen,
    pets: Vec<Pet>,
    next_id: u64,
    rng: PetRng,
    /// Two clicks on one pet closer together than this are a double click.
    double_click: Duration,
    press: Option<Press>,
    last_click: Option<(PetId, Duration)>,
}

impl World {
    pub fn new(screen: Screen, rng: PetRng, double_click: Duration) -> Self {
        Self {
            screen,
            pets: Vec::new(),
            next_id: 0,
            rng,
            double_click,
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
            place: Place::Floor { target: None },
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

    /// Adapts to a new screen size, floor or scale.
    pub fn set_screen(&mut self, screen: Screen) {
        self.screen = screen;
        for pet in &mut self.pets {
            pet.feet.x = screen.clamp_x(pet.feet.x);
            if let Place::Floor { target: Some(x) } = &mut pet.place {
                *x = screen.clamp_x(*x);
            }
        }
    }

    pub fn tick(&mut self, dt: Duration) {
        for pet in &mut self.pets {
            pet.tick(dt, &self.screen, &mut self.rng);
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
            .map(|pet| Press { pet: pet.id, at });
    }

    /// The pointer moved to `to` while it was down.
    pub fn drag(&mut self, to: Vec2) {
        let Some(press) = self.press else { return };
        let Some(pet) = self.pets.iter_mut().find(|pet| pet.id == press.pet) else {
            return;
        };
        if let Place::Held { feet_offset } = pet.place {
            pet.feet = to + feet_offset;
        } else if to.distance(press.at) >= DRAG_DISTANCE * self.screen.zoom() as f32 {
            let feet_offset = pet.feet - press.at;
            pet.place = Place::Held { feet_offset };
            pet.feet = to + feet_offset;
            pet.enter(
                pet.kind.behaviour.reactions.drag,
                &self.screen,
                &mut self.rng,
            );
        }
    }

    /// The pointer went up. `now` is the time since the app started.
    pub fn release(&mut self, now: Duration) {
        let Some(press) = self.press.take() else {
            return;
        };
        let Some(pet) = self.pets.iter_mut().find(|pet| pet.id == press.pet) else {
            return;
        };
        match pet.place {
            Place::Held { .. } => {
                pet.feet.x = self.screen.clamp_x(pet.feet.x);
                pet.fall(&self.screen, &mut self.rng);
            }
            Place::Falling { .. } => {}
            Place::Floor { .. } => {
                let double = self.last_click.is_some_and(|(id, at)| {
                    id == pet.id && now.saturating_sub(at) < self.double_click
                });
                self.last_click = (!double).then_some((pet.id, now));
                let on = &pet.kind.behaviour.reactions;
                let reaction = if double { on.double_click } else { on.click };
                if let Some(animation) = reaction {
                    pet.enter(animation, &self.screen, &mut self.rng);
                }
            }
        }
    }

    /// Calls the nearest free pet that answers a summon to `x`.
    pub fn summon(&mut self, x: f32) {
        let nearest = self
            .pets
            .iter_mut()
            .filter(|pet| matches!(pet.place, Place::Floor { .. }))
            .filter_map(|pet| Some((pet.kind.behaviour.reactions.summon?, pet)))
            .min_by(|(_, a), (_, b)| (a.feet.x - x).abs().total_cmp(&(b.feet.x - x).abs()));
        if let Some((walk, pet)) = nearest {
            pet.enter(walk, &self.screen, &mut self.rng);
            pet.place = Place::Floor {
                target: Some(self.screen.clamp_x(x)),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::animation::Fps;
    use crate::core::behaviour::{Animation, Behaviour, Ending, Exit, Reactions, WeightedTable};
    use crate::core::kind::{CANVAS, Strip};
    use crate::core::movement::WalkSpeed;
    use crate::core::rng::Seed;
    use crate::core::screen::{PetScale, Surface};
    use glam::UVec2;
    use std::num::NonZeroU16;

    const IDLE: AnimationId = AnimationId(0);
    const WALK: AnimationId = AnimationId(1);
    const WAVE: AnimationId = AnimationId(2);
    const HELD: AnimationId = AnimationId(3);
    const HOP: AnimationId = AnimationId(4);
    const TICK: Duration = Duration::from_millis(33);

    /// A fully drawn pet that idles for an hour unless something happens.
    fn kind(name: &str) -> Arc<PetKind> {
        let hour = Duration::from_secs(3600);
        let animation = |ending: Option<Ending>| Animation {
            frames: 1,
            fps: Fps::new(10).expect("10 is a valid frame rate"),
            exit: match ending {
                None => Exit::Release,
                Some(ending) => Exit::Next {
                    ending,
                    next: WeightedTable::new(vec![(IDLE, NonZeroU16::MIN)])
                        .expect("the table has an entry"),
                },
            },
        };
        let walk = Ending::Arrived {
            speed: WalkSpeed::new(100.0).expect("100 is a valid speed"),
        };
        let strip = Strip::new(CANVAS, CANVAS, vec![255; (CANVAS * CANVAS * 4) as usize]);
        let strip = Arc::new(strip.expect("the strip is one frame"));
        Arc::new(PetKind {
            name: PetName::new(name).expect("test names are valid"),
            behaviour: Behaviour {
                animations: vec![
                    animation(Some(Ending::Timed {
                        min: hour,
                        max: hour,
                    })),
                    animation(Some(walk)),
                    animation(Some(Ending::Played)),
                    animation(None),
                    animation(Some(Ending::Played)),
                ],
                reactions: Reactions {
                    start: IDLE,
                    drag: HELD,
                    drop: IDLE,
                    click: Some(WAVE),
                    double_click: Some(HOP),
                    summon: Some(WALK),
                },
            },
            strips: vec![strip; 5],
        })
    }

    fn screen(floor: u32) -> Screen {
        let surface = Surface {
            size: UVec2::new(2000, 1000),
            floor,
            scale: 1.0,
            grid: 1,
        };
        Screen::new(surface, PetScale::new(1).expect("1 is a valid scale"))
    }

    /// A world with pets standing at these x positions.
    fn world(xs: &[f32]) -> World {
        let rng = PetRng::from_seed(Seed(1));
        let mut world = World::new(screen(1000), rng, Duration::from_millis(250));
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
        world.drag(body(501.0));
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
        world.drag(Vec2::new(620.0, 430.0));
        assert_eq!(world.pets[0].feet, Vec2::new(600.0, 500.0));
        assert_eq!(animations(&world), [HELD]);
        world.drag(Vec2::new(621.0, 431.0));
        assert_eq!(world.pets[0].feet, Vec2::new(601.0, 501.0));
    }

    #[test]
    fn a_dropped_pet_falls_and_lands() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.drag(Vec2::new(500.0, 300.0));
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
        world.drag(Vec2::new(500.0, 300.0));
        world.release(Duration::from_secs(1));
        world.tick(TICK);
        let feet = world.pets[0].feet;
        world.press(feet - Vec2::Y * 40.0);
        world.drag(feet - Vec2::Y * 140.0);
        assert_eq!(world.pets[0].feet, feet - Vec2::Y * 100.0);
    }

    #[test]
    fn a_pet_dropped_outside_the_screen_comes_back() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.drag(Vec2::new(-900.0, 5_000.0));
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
        world.summon(800.0);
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
    fn a_held_pet_ignores_a_summon() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.drag(Vec2::new(500.0, 300.0));
        world.summon(900.0);
        assert_eq!(animations(&world), [HELD]);
    }

    #[test]
    fn a_removed_pet_cannot_be_dragged() {
        let mut world = world(&[500.0]);
        world.press(body(500.0));
        world.remove(&PetName::new("pet").expect("the name is valid"));
        world.drag(Vec2::new(500.0, 300.0));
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
}
