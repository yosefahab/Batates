//! `pet.toml`: the on-disk description of one kind of pet.
//!
//! [`parse`] is the boundary where untrusted file contents become a validated
//! [`Behaviour`]. Nothing behind it has to check a pet again.

use serde::Deserialize;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::Duration;
use thiserror::Error;

use crate::core::animation::Fps;
use crate::core::behaviour::{
    Animation, AnimationId, Behaviour, Destination, Ending, Exit, Reactions, WeightedTable,
};
use crate::core::kind::Strip;
use crate::core::movement::Speed;

const DEFAULT_FPS: u32 = 12;

/// How long an animation loops when it names no ending, in seconds.
const DEFAULT_DURATION: (f32, f32) = (3.0, 10.0);

/// A rule of `pet.toml` that a file breaks.
#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("{0}")]
    Parse(#[from] Box<toml::de::Error>),
    #[error("fps must be from 1 to {}, got {fps}", Fps::MAX)]
    Fps { fps: u32 },
    #[error("animation `{animation}`: {fault}")]
    Animation {
        animation: String,
        fault: AnimationFault,
    },
    #[error("[on] {event} = \"{animation}\": {fault}")]
    Event {
        event: &'static str,
        animation: String,
        fault: EventFault,
    },
}

/// What is wrong with one `[animations.<name>]` table.
#[derive(Debug, Error, PartialEq)]
pub enum AnimationFault {
    #[error("a name can only use lowercase letters, digits and `_`")]
    Name,
    #[error("image `{0}`: a name can only use lowercase letters, digits and `_`")]
    Image(String),
    #[error("fps must be from 1 to {}, got {fps}", Fps::MAX)]
    Fps { fps: u32 },
    #[error("use only one of `duration`, `once`, `speed` and `rise`")]
    SeveralEndings,
    #[error(
        "duration must be [shortest, longest] in seconds, each from 0.1 to 3600, got [{min}, {max}]"
    )]
    Duration { min: f32, max: f32 },
    #[error("`to` says where a walk goes, so it needs `speed`")]
    ToWithoutWalk,
    #[error("a walking pet is on the floor, so `air` cannot be used with `speed`")]
    WalkInAir,
    #[error(
        "speed and rise must be from {} to {}, got {speed}",
        Speed::RANGE.start(),
        Speed::RANGE.end()
    )]
    Speed { speed: f32 },
    #[error("`next` must name at least one animation")]
    NoNext,
    #[error("`next` names `{0}`, which does not exist")]
    UnknownNext(String),
    #[error("`next` names `{0}`, which only plays in the hand or in flight")]
    NextIsUnending(String),
    #[error(
        "this plays until the pet is dropped or lands, \
         so it can only use `fps` and `image`"
    )]
    UnendingEnds,
}

/// What is wrong with one entry of `[on]`.
#[derive(Debug, Error, PartialEq)]
pub enum EventFault {
    #[error("this animation does not exist")]
    Unknown,
    #[error("this animation is for `drag`, `throw` or `shake`, so no other event can start it")]
    IsUnending,
    #[error("a summoned pet must walk, so this animation needs `speed`")]
    NotAWalk,
    #[error("two pets that meet stand still, so this animation cannot use `speed` or `rise`")]
    Moves,
}

/// `pet.toml` as written on disk.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPet {
    author: Option<String>,
    fps: Option<u32>,
    animations: BTreeMap<String, RawAnimation>,
    on: RawReactions,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAnimation {
    image: Option<String>,
    fps: Option<u32>,
    duration: Option<(f32, f32)>,
    #[serde(default)]
    once: bool,
    speed: Option<f32>,
    to: Option<RawDestination>,
    rise: Option<f32>,
    #[serde(default)]
    air: bool,
    next: Option<BTreeMap<String, NonZeroU16>>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum RawDestination {
    Edge,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReactions {
    start: String,
    drag: String,
    drop: Option<String>,
    crash: Option<String>,
    slam: Option<String>,
    throw: Option<String>,
    shake: Option<String>,
    shake_drop: Option<String>,
    squash: Option<String>,
    click: Option<String>,
    double_click: Option<String>,
    annoy: Option<BTreeMap<String, NonZeroU16>>,
    summon: Option<String>,
    double_summon: Option<String>,
    meet: Option<String>,
}

/// What [`parse`] makes of a valid file.
#[derive(Debug)]
pub struct Parsed {
    pub author: Option<String>,
    pub behaviour: Behaviour,
    /// In the order of [`Behaviour::animations`]. Animations with the same image
    /// share one strip.
    pub strips: Vec<Arc<Strip>>,
    /// The animations that can play on the floor, by name.
    pub names: BTreeMap<String, AnimationId>,
    /// The names of the images of the animations that something can start.
    pub used: BTreeSet<String>,
}

/// Validates the text of a `pet.toml`.
///
/// `load_strip` finds an image by its name. It is called once for each image, and
/// only with names that are safe to use as a file name.
pub fn parse<E: From<ManifestError>>(
    text: &str,
    mut load_strip: impl FnMut(&str) -> Result<Strip, E>,
) -> Result<Parsed, E> {
    let raw: RawPet = toml::from_str(text).map_err(|error| ManifestError::from(Box::new(error)))?;
    let default_fps = raw.fps.unwrap_or(DEFAULT_FPS);
    if fps(default_fps).is_none() {
        return Err(ManifestError::Fps { fps: default_fps }.into());
    }

    let names = Names {
        animations: &raw.animations,
        unending: [
            Some(&raw.on.drag),
            raw.on.throw.as_ref(),
            raw.on.shake.as_ref(),
        ],
    };
    let reactions = names.reactions(&raw.on)?;
    let mut animations = Vec::with_capacity(raw.animations.len());
    let mut strips = Vec::with_capacity(raw.animations.len());
    let mut images = BTreeMap::<&str, Arc<Strip>>::new();
    for (name, animation) in &raw.animations {
        let (fps, exit) = names.rules(name, animation, default_fps).map_err(|fault| {
            ManifestError::Animation {
                animation: name.clone(),
                fault,
            }
        })?;
        let strip = match images.entry(image(name, animation)) {
            Entry::Occupied(loaded) => loaded.get().clone(),
            Entry::Vacant(free) => {
                let strip = load_strip(free.key())?;
                free.insert(Arc::new(strip)).clone()
            }
        };
        animations.push(Animation {
            frames: strip.frames(),
            fps,
            airborne: animation.air || animation.rise.is_some(),
            exit,
        });
        strips.push(strip);
    }

    let behaviour = Behaviour::new(animations, reactions);
    let images = raw.animations.iter().zip(behaviour.used());
    let used = images
        .filter(|(_, used)| *used)
        .map(|((name, animation), _)| image(name, animation).to_string());
    Ok(Parsed {
        author: raw.author,
        used: used.collect(),
        names: names.on_the_floor().collect(),
        behaviour,
        strips,
    })
}

/// The name of the image that an animation shows.
fn image<'a>(name: &'a str, animation: &'a RawAnimation) -> &'a str {
    animation.image.as_deref().unwrap_or(name)
}

/// Whether an image or a shared pet can have this name. It is safe as a file name
/// on every system, and in a URL.
pub fn is_file_name(name: &str) -> bool {
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    !name.is_empty() && name.chars().all(allowed)
}

fn fps(fps: u32) -> Option<Fps> {
    u8::try_from(fps).ok().and_then(Fps::new)
}

/// Resolves the names a file uses. An animation's id is its position in the
/// sorted map.
struct Names<'a> {
    animations: &'a BTreeMap<String, RawAnimation>,
    /// What plays until the pet is dropped or lands.
    unending: [Option<&'a String>; 3],
}

impl Names<'_> {
    fn id(&self, name: &str) -> Option<AnimationId> {
        self.animations
            .keys()
            .position(|key| key == name)
            .map(AnimationId)
    }

    fn is_unending(&self, name: &str) -> bool {
        self.unending.iter().flatten().any(|other| *other == name)
    }

    fn on_the_floor(&self) -> impl Iterator<Item = (String, AnimationId)> {
        let names = self.animations.keys().enumerate();
        names
            .filter(|(_, name)| !self.is_unending(name))
            .map(|(id, name)| (name.clone(), AnimationId(id)))
    }

    fn reactions(&self, on: &RawReactions) -> Result<Reactions, ManifestError> {
        let resolve = |event, name: &str| {
            let error = |fault| ManifestError::Event {
                event,
                animation: name.to_string(),
                fault,
            };
            let id = self.id(name).ok_or_else(|| error(EventFault::Unknown))?;
            if self.is_unending(name) && !matches!(event, "drag" | "throw" | "shake") {
                return Err(error(EventFault::IsUnending));
            }
            if matches!(event, "summon" | "double_summon") && self.animations[name].speed.is_none()
            {
                return Err(error(EventFault::NotAWalk));
            }
            let animation = &self.animations[name];
            if event == "meet" && (animation.speed.is_some() || animation.rise.is_some()) {
                return Err(error(EventFault::Moves));
            }
            Ok(id)
        };
        let optional = |event, name: &Option<String>| {
            name.as_deref().map(|name| resolve(event, name)).transpose()
        };

        let annoy = on.annoy.iter().flatten();
        let annoy = annoy
            .map(|(name, weight)| Ok((resolve("annoy", name)?, *weight)))
            .collect::<Result<_, ManifestError>>()?;

        let start = resolve("start", &on.start)?;
        Ok(Reactions {
            start,
            drag: resolve("drag", &on.drag)?,
            drop: optional("drop", &on.drop)?.unwrap_or(start),
            crash: optional("crash", &on.crash)?,
            slam: optional("slam", &on.slam)?,
            throw: optional("throw", &on.throw)?,
            shake: optional("shake", &on.shake)?,
            shake_drop: optional("shake_drop", &on.shake_drop)?,
            squash: optional("squash", &on.squash)?,
            click: optional("click", &on.click)?,
            double_click: optional("double_click", &on.double_click)?,
            annoy: WeightedTable::new(annoy),
            summon: optional("summon", &on.summon)?,
            double_summon: optional("double_summon", &on.double_summon)?,
            meet: optional("meet", &on.meet)?,
        })
    }

    /// Validates everything about an animation except its pictures.
    fn rules(
        &self,
        name: &str,
        raw: &RawAnimation,
        default_fps: u32,
    ) -> Result<(Fps, Exit), AnimationFault> {
        if !is_file_name(name) {
            return Err(AnimationFault::Name);
        }
        if let Some(image) = raw.image.as_ref().filter(|image| !is_file_name(image)) {
            return Err(AnimationFault::Image(image.clone()));
        }
        let rate = raw.fps.unwrap_or(default_fps);
        let fps = fps(rate).ok_or(AnimationFault::Fps { fps: rate })?;
        let exit = if self.is_unending(name) {
            release(raw)?
        } else {
            Exit::Next {
                ending: ending(raw)?,
                next: self.next(raw)?,
            }
        };
        Ok((fps, exit))
    }

    fn next(&self, raw: &RawAnimation) -> Result<WeightedTable<AnimationId>, AnimationFault> {
        let entries = raw
            .next
            .iter()
            .flatten()
            .map(|(name, weight)| {
                if self.is_unending(name) {
                    return Err(AnimationFault::NextIsUnending(name.clone()));
                }
                let id = self
                    .id(name)
                    .ok_or_else(|| AnimationFault::UnknownNext(name.clone()))?;
                Ok((id, *weight))
            })
            .collect::<Result<_, _>>()?;
        WeightedTable::new(entries).ok_or(AnimationFault::NoNext)
    }
}

fn release(raw: &RawAnimation) -> Result<Exit, AnimationFault> {
    match raw {
        RawAnimation {
            image: _,
            fps: _,
            duration: None,
            once: false,
            speed: None,
            to: None,
            rise: None,
            air: false,
            next: None,
        } => Ok(Exit::Release),
        _ => Err(AnimationFault::UnendingEnds),
    }
}

fn ending(raw: &RawAnimation) -> Result<Ending, AnimationFault> {
    if raw.to.is_some() && raw.speed.is_none() {
        return Err(AnimationFault::ToWithoutWalk);
    }
    if raw.air && raw.speed.is_some() {
        return Err(AnimationFault::WalkInAir);
    }
    let speed = |speed| Speed::new(speed).ok_or(AnimationFault::Speed { speed });
    match (raw.duration, raw.once, raw.speed, raw.rise) {
        (duration, false, None, None) => {
            let (min, max) = duration.unwrap_or(DEFAULT_DURATION);
            let allowed = 0.1..=3600.0;
            if !(allowed.contains(&min) && allowed.contains(&max) && min <= max) {
                return Err(AnimationFault::Duration { min, max });
            }
            Ok(Ending::Timed {
                min: Duration::from_secs_f32(min),
                max: Duration::from_secs_f32(max),
            })
        }
        (None, true, None, None) => Ok(Ending::Played),
        (None, false, Some(walk), None) => Ok(Ending::Arrived {
            speed: speed(walk)?,
            to: match raw.to {
                None => Destination::Anywhere,
                Some(RawDestination::Edge) => Destination::Edge,
            },
        }),
        (None, false, None, Some(rise)) => Ok(Ending::Risen {
            speed: speed(rise)?,
        }),
        _ => Err(AnimationFault::SeveralEndings),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::kind::CANVAS;

    const VALID: &str = r#"
        fps = 12

        [animations.idle]
        next = { stroll = 3, wave = 1 }

        [animations.stroll]
        speed = 96
        next = { idle = 1 }

        [animations.wave]
        fps = 6
        once = true
        next = { idle = 1 }

        [animations.panic]

        [on]
        start = "idle"
        drag = "panic"
    "#;

    fn parse_text(text: &str) -> Result<Behaviour, ManifestError> {
        parse_all(text).map(|parsed| parsed.behaviour)
    }

    /// Every image has as many frames as its name has letters.
    fn parse_all(text: &str) -> Result<Parsed, ManifestError> {
        parse(text, |name| {
            let frames = name.len() as u32;
            let bytes = (frames * CANVAS * CANVAS * 4) as usize;
            let strip = Strip::new(frames * CANVAS, CANVAS, vec![0; bytes]);
            Ok::<_, ManifestError>(strip.expect("the strip has whole frames"))
        })
    }

    /// Parses [`VALID`] after replacing the first `from` with `to`.
    fn edited(from: &str, to: &str) -> Result<Behaviour, ManifestError> {
        assert!(VALID.contains(from), "{from:?} must occur in VALID");
        parse_text(&VALID.replacen(from, to, 1))
    }

    fn animation_fault(from: &str, to: &str) -> AnimationFault {
        match edited(from, to) {
            Err(ManifestError::Animation { fault, .. }) => fault,
            other => panic!("{to:?} must be an animation error, got {other:?}"),
        }
    }

    fn event_fault(to: &str) -> EventFault {
        match edited("start = \"idle\"", to) {
            Err(ManifestError::Event { fault, .. }) => fault,
            other => panic!("{to:?} must be an event error, got {other:?}"),
        }
    }

    #[test]
    fn a_valid_pet_gets_its_defaults() {
        let pet = parse_text(&VALID.replacen("fps = 12", "", 1)).expect("the example is valid");

        let on = &pet.reactions;
        assert_eq!(on.drop, on.start, "drop falls back to start");
        assert_eq!((on.click, on.double_click, on.summon), (None, None, None));
        assert_eq!(on.meet, None);

        let idle = pet.get(on.start);
        assert_eq!(Some(idle.fps), Fps::new(12));
        assert!(matches!(
            idle.exit,
            Exit::Next { ending: Ending::Timed { min, max }, .. }
                if min == Duration::from_secs(3) && max == Duration::from_secs(10)
        ));
        assert_eq!(pet.get(on.drag).exit, Exit::Release);
    }

    #[test]
    fn an_animation_can_replace_the_frame_rate_of_its_pet() {
        let pet = edited("fps = 12", "fps = 8").expect("fps is valid");
        let rates: Vec<_> = pet.animations().iter().map(|a| Some(a.fps)).collect();
        // Sorted by name: idle, panic, stroll, wave.
        assert_eq!(rates, [8, 8, 8, 6].map(Fps::new));
    }

    #[test]
    fn unknown_settings_are_rejected_everywhere() {
        for (from, to) in [
            ("fps = 12", "colour = 1"),
            ("speed = 96", "sped = 96"),
            ("start =", "strat = \"idle\"\nstart ="),
        ] {
            assert!(
                matches!(edited(from, to), Err(ManifestError::Parse(_))),
                "{to:?}"
            );
        }
    }

    #[test]
    fn weights_must_be_whole_numbers_from_one() {
        for bad in ["0", "-1", "1.5"] {
            let to = format!("stroll = {bad}");
            assert!(
                matches!(edited("stroll = 3", &to), Err(ManifestError::Parse(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn an_animation_has_the_frames_of_its_strip() {
        let pet = parse_text(VALID).expect("the example is valid");
        let frames: Vec<_> = pet.animations().iter().map(|a| a.frames).collect();
        // Sorted by name: idle, panic, stroll, wave.
        assert_eq!(frames, [4, 5, 6, 4]);
    }

    #[test]
    fn frame_rates_must_be_in_range() {
        for bad in [0, 31, 300] {
            assert_eq!(
                animation_fault("fps = 6", &format!("fps = {bad}")),
                AnimationFault::Fps { fps: bad }
            );
            assert!(matches!(
                edited("fps = 12", &format!("fps = {bad}")),
                Err(ManifestError::Fps { .. })
            ));
        }
    }

    #[test]
    fn unusable_durations_are_rejected() {
        for bad in ["[0, 2]", "[5, 2]", "[1, 3601]", "[1, inf]", "[nan, nan]"] {
            assert!(
                matches!(
                    animation_fault("once = true", &format!("duration = {bad}")),
                    AnimationFault::Duration { .. }
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn unusable_speeds_are_rejected() {
        for bad in ["0", "-96", "1001", "inf", "nan"] {
            assert!(
                matches!(
                    animation_fault("speed = 96", &format!("speed = {bad}")),
                    AnimationFault::Speed { .. }
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn an_animation_ends_in_one_way() {
        for extra in ["duration = [1, 2]", "speed = 96", "rise = 96"] {
            assert_eq!(
                animation_fault("once = true", &format!("once = true\n{extra}")),
                AnimationFault::SeveralEndings
            );
        }
    }

    #[test]
    fn names_use_a_small_alphabet() {
        for bad in ["Wave", "\"wave hi\"", "\"\""] {
            assert_eq!(
                animation_fault(
                    "[animations.wave]",
                    &format!("[animations.{bad}]\n[animations.wave]")
                ),
                AnimationFault::Name,
                "{bad}"
            );
        }
    }

    #[test]
    fn animations_can_share_an_image() {
        let text = VALID.replacen("speed = 96", "speed = 96\nimage = \"wave\"", 1);
        let parsed = parse_all(&text).expect("the image name is valid");
        // Sorted by name: idle, panic, stroll, wave.
        assert!(Arc::ptr_eq(&parsed.strips[2], &parsed.strips[3]));
        let animations = parsed.behaviour.animations();
        assert_eq!(animations[2].frames, animations[3].frames);
        let used: Vec<_> = parsed.used.iter().map(String::as_str).collect();
        assert_eq!(used, ["idle", "panic", "wave"]);
    }

    #[test]
    fn an_image_name_cannot_leave_the_folder_of_its_pet() {
        for bad in ["", "../wave", "/wave", "Wave", "wave.png"] {
            assert_eq!(
                animation_fault("speed = 96", &format!("speed = 96\nimage = \"{bad}\"")),
                AnimationFault::Image(bad.into())
            );
        }
    }

    /// Together with the two tests below: no file can describe a pet that gets
    /// stuck.
    #[test]
    fn every_animation_leads_to_one_that_exists() {
        let next = "next = { stroll = 3, wave = 1 }";
        assert_eq!(animation_fault(next, ""), AnimationFault::NoNext);
        assert_eq!(animation_fault(next, "next = {}"), AnimationFault::NoNext);
        assert_eq!(
            animation_fault("stroll = 3", "fly = 3"),
            AnimationFault::UnknownNext("fly".into())
        );
    }

    #[test]
    fn only_a_drag_starts_the_drag_animation() {
        assert_eq!(
            animation_fault("stroll = 3", "panic = 3"),
            AnimationFault::NextIsUnending("panic".into())
        );
        assert_eq!(event_fault("start = \"panic\""), EventFault::IsUnending);
        for event in [
            "drop",
            "crash",
            "slam",
            "shake_drop",
            "squash",
            "click",
            "double_click",
            "summon",
            "double_summon",
        ] {
            assert_eq!(
                event_fault(&format!("start = \"idle\"\n{event} = \"panic\"")),
                EventFault::IsUnending,
                "{event}"
            );
        }
    }

    #[test]
    fn the_drag_animation_has_no_ending() {
        for extra in [
            "duration = [1, 2]",
            "once = true",
            "speed = 96",
            "to = \"edge\"",
            "rise = 96",
            "air = true",
            "next = { idle = 1 }",
        ] {
            assert_eq!(
                animation_fault(
                    "[animations.panic]",
                    &format!("[animations.panic]\n{extra}")
                ),
                AnimationFault::UnendingEnds,
                "{extra}"
            );
        }
    }

    #[test]
    fn a_throw_and_a_shake_play_until_the_pet_lands() {
        for event in ["throw", "shake"] {
            let on = format!("start = \"idle\"\n{event} = ");
            let with = |animation: &str| {
                let table = format!("[animations.panic]\n\n{animation}");
                parse_all(
                    &VALID
                        .replace("[animations.panic]", &table)
                        .replace("start = \"idle\"", &format!("{on}\"spin\"")),
                )
            };
            let parsed = with("[animations.spin]").expect("it needs no settings");
            assert!(parsed.used.contains("spin"));
            let names: Vec<&str> = parsed.names.keys().map(String::as_str).collect();
            assert_eq!(
                names,
                ["idle", "stroll", "wave"],
                "nothing else can start it"
            );
            assert!(with("[animations.spin]\nonce = true").is_err());

            let shared = format!("{on}\"panic\"");
            assert!(
                edited("start = \"idle\"", &shared).is_ok(),
                "the drag fits too"
            );
            assert_eq!(
                event_fault(&format!("{on}\"panic\"\nclick = \"panic\"")),
                EventFault::IsUnending
            );
        }
    }

    #[test]
    fn events_need_a_suitable_animation() {
        assert_eq!(event_fault("start = \"fly\""), EventFault::Unknown);
        for event in ["summon", "double_summon"] {
            assert_eq!(
                event_fault(&format!("start = \"idle\"\n{event} = \"wave\"")),
                EventFault::NotAWalk
            );
        }
        assert!(
            edited("start = \"idle\"", "start = \"idle\"\nsummon = \"stroll\"").is_ok(),
            "a walk can answer a summon"
        );
        assert_eq!(
            event_fault("start = \"idle\"\nmeet = \"stroll\""),
            EventFault::Moves
        );
        assert!(edited("start = \"idle\"", "start = \"idle\"\nmeet = \"wave\"").is_ok());
        for (name, fault) in [
            ("fly", EventFault::Unknown),
            ("panic", EventFault::IsUnending),
        ] {
            let annoy = format!("start = \"idle\"\nannoy = {{ wave = 1, {name} = 1 }}");
            assert_eq!(event_fault(&annoy), fault);
        }
        let annoy = "start = \"idle\"\nannoy = { wave = 2, stroll = 1 }";
        assert!(edited("start = \"idle\"", annoy).is_ok());
    }

    #[test]
    fn a_walk_can_go_to_the_edge() {
        let ending = |to| {
            let pet = edited("speed = 96", to).expect("the walk is valid");
            pet.animations()[2].ending()
        };
        let speed = Speed::new(96.0).expect("96 is a valid speed");
        let to = Destination::Edge;
        assert_eq!(
            ending("speed = 96\nto = \"edge\""),
            Some(Ending::Arrived { speed, to })
        );
        assert_eq!(ending("rise = 96"), Some(Ending::Risen { speed }));
        assert!(matches!(
            edited("speed = 96", "speed = 96\nto = \"moon\""),
            Err(ManifestError::Parse(_))
        ));
        assert_eq!(
            animation_fault("once = true", "once = true\nto = \"edge\""),
            AnimationFault::ToWithoutWalk
        );
    }

    #[test]
    fn only_some_animations_can_play_in_the_air() {
        let airborne = |from, to| {
            let pet = edited(from, to).expect("the animation is valid");
            pet.animations()
                .iter()
                .map(|a| a.airborne)
                .collect::<Vec<_>>()
        };
        // Sorted by name: idle, panic, stroll, wave.
        assert_eq!(airborne("fps = 12", "fps = 12"), [false; 4]);
        let wave = airborne("once = true", "once = true\nair = true");
        assert_eq!(wave, [false, false, false, true]);
        let rise = airborne("once = true", "rise = 20");
        assert_eq!(rise, [false, false, false, true]);
        assert_eq!(
            animation_fault("speed = 96", "speed = 96\nair = true"),
            AnimationFault::WalkInAir
        );
    }
}
