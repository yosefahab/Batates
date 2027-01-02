//! `pet.toml`: the on-disk description of one kind of pet.
//!
//! [`parse`] is the boundary where untrusted file contents become a validated
//! [`Behaviour`]. Nothing behind it has to check a pet again.

use bevy::math::UVec2;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::num::NonZeroU16;
use std::time::Duration;
use thiserror::Error;

use crate::core::animation::Fps;
use crate::core::behaviour::{
    Animation, AnimationId, Behaviour, Ending, Exit, Reactions, WeightedTable,
};
use crate::core::movement::WalkSpeed;

const DEFAULT_FPS: u32 = 12;

/// How long an animation loops when it names no ending, in seconds.
const DEFAULT_DURATION: (f32, f32) = (3.0, 10.0);

/// The longest sheet side that every supported GPU can hold as one texture.
const MAX_SHEET_SIDE: u32 = 8192;

/// A rule of `pet.toml` that a file breaks.
#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("{0}")]
    Parse(#[from] Box<toml::de::Error>),
    #[error("the sheet is {}x{} pixels, but a side can be at most {MAX_SHEET_SIDE}", .sheet.x, .sheet.y)]
    SheetTooLarge { sheet: UVec2 },
    #[error(
        "the sheet is {}x{} pixels, which does not divide evenly into frames of {}x{}",
        .sheet.x, .sheet.y, .frame.x, .frame.y
    )]
    SheetGrid { sheet: UVec2, frame: UVec2 },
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
    #[error("row is {row}, but the sheet's last row is {last}")]
    Row { row: u32, last: u32 },
    #[error("frames must be from 1 to the sheet's {columns} columns, got {frames}")]
    Frames { frames: u32, columns: u32 },
    #[error("fps must be from 1 to {}, got {fps}", Fps::MAX)]
    Fps { fps: u32 },
    #[error("use only one of `duration`, `once` and `speed`")]
    SeveralEndings,
    #[error(
        "duration must be [shortest, longest] in seconds, each from 0.1 to 3600, got [{min}, {max}]"
    )]
    Duration { min: f32, max: f32 },
    #[error(
        "speed must be from {} to {}, got {speed}",
        WalkSpeed::RANGE.start(),
        WalkSpeed::RANGE.end()
    )]
    Speed { speed: f32 },
    #[error("`next` must name at least one animation")]
    NoNext,
    #[error("`next` names `{0}`, which does not exist")]
    UnknownNext(String),
    #[error("`next` names `{0}`, which only a drag can start")]
    NextIsDrag(String),
    #[error(
        "this is the drag animation, which lasts until the pet is dropped, \
         so it cannot use `duration`, `once`, `speed` or `next`"
    )]
    DragEnds,
}

/// What is wrong with one entry of `[on]`.
#[derive(Debug, Error, PartialEq)]
pub enum EventFault {
    #[error("this animation does not exist")]
    Unknown,
    #[error("only a drag can start the drag animation")]
    IsDrag,
    #[error("a summoned pet must walk, so this animation needs `speed`")]
    NotAWalk,
}

/// `pet.toml` as written on disk.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPet {
    frame_size: [u32; 2],
    fps: Option<u32>,
    animations: BTreeMap<String, RawAnimation>,
    on: RawReactions,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAnimation {
    row: u32,
    frames: u32,
    fps: Option<u32>,
    duration: Option<(f32, f32)>,
    #[serde(default)]
    once: bool,
    speed: Option<f32>,
    next: Option<BTreeMap<String, NonZeroU16>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawReactions {
    start: String,
    drag: String,
    drop: Option<String>,
    click: Option<String>,
    double_click: Option<String>,
    summon: Option<String>,
}

/// The frame grid of a sprite sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SheetGrid {
    pub frame_size: UVec2,
    pub columns: u32,
    pub rows: u32,
}

impl SheetGrid {
    fn new(sheet: UVec2, frame: UVec2) -> Result<Self, ManifestError> {
        if sheet.max_element() > MAX_SHEET_SIDE {
            return Err(ManifestError::SheetTooLarge { sheet });
        }
        if frame.min_element() == 0 || sheet % frame != UVec2::ZERO {
            return Err(ManifestError::SheetGrid { sheet, frame });
        }
        let cells = sheet / frame;
        Ok(Self {
            frame_size: frame,
            columns: cells.x,
            rows: cells.y,
        })
    }
}

/// Validates the text of a `pet.toml` against the pixel size of its sheet.
pub fn parse(text: &str, sheet: UVec2) -> Result<(SheetGrid, Behaviour), ManifestError> {
    let raw: RawPet = toml::from_str(text).map_err(Box::new)?;
    let grid = SheetGrid::new(sheet, UVec2::from_array(raw.frame_size))?;
    let default_fps = raw.fps.unwrap_or(DEFAULT_FPS);
    if fps(default_fps).is_none() {
        return Err(ManifestError::Fps { fps: default_fps });
    }

    let names = Names {
        animations: &raw.animations,
        drag: &raw.on.drag,
    };
    let reactions = names.reactions(&raw.on)?;
    let animations = raw
        .animations
        .iter()
        .map(|(name, animation)| {
            names
                .animation(name, animation, default_fps, grid)
                .map_err(|fault| ManifestError::Animation {
                    animation: name.clone(),
                    fault,
                })
        })
        .collect::<Result<_, _>>()?;

    Ok((
        grid,
        Behaviour {
            animations,
            reactions,
        },
    ))
}

fn fps(fps: u32) -> Option<Fps> {
    u8::try_from(fps).ok().and_then(Fps::new)
}

/// Resolves the names a file uses. An animation's id is its position in the
/// sorted map.
struct Names<'a> {
    animations: &'a BTreeMap<String, RawAnimation>,
    drag: &'a str,
}

impl Names<'_> {
    fn id(&self, name: &str) -> Option<AnimationId> {
        self.animations
            .keys()
            .position(|key| key == name)
            .map(AnimationId)
    }

    fn reactions(&self, on: &RawReactions) -> Result<Reactions, ManifestError> {
        let resolve = |event, name: &str| {
            let error = |fault| ManifestError::Event {
                event,
                animation: name.to_string(),
                fault,
            };
            let id = self.id(name).ok_or_else(|| error(EventFault::Unknown))?;
            if name == self.drag && event != "drag" {
                return Err(error(EventFault::IsDrag));
            }
            if event == "summon" && self.animations[name].speed.is_none() {
                return Err(error(EventFault::NotAWalk));
            }
            Ok(id)
        };
        let optional = |event, name: &Option<String>| {
            name.as_deref().map(|name| resolve(event, name)).transpose()
        };

        let start = resolve("start", &on.start)?;
        Ok(Reactions {
            start,
            drag: resolve("drag", &on.drag)?,
            drop: optional("drop", &on.drop)?.unwrap_or(start),
            click: optional("click", &on.click)?,
            double_click: optional("double_click", &on.double_click)?,
            summon: optional("summon", &on.summon)?,
        })
    }

    fn animation(
        &self,
        name: &str,
        raw: &RawAnimation,
        default_fps: u32,
        grid: SheetGrid,
    ) -> Result<Animation, AnimationFault> {
        let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        if name.is_empty() || !name.chars().all(allowed) {
            return Err(AnimationFault::Name);
        }
        if raw.row >= grid.rows {
            return Err(AnimationFault::Row {
                row: raw.row,
                last: grid.rows - 1,
            });
        }
        if !(1..=grid.columns).contains(&raw.frames) {
            return Err(AnimationFault::Frames {
                frames: raw.frames,
                columns: grid.columns,
            });
        }
        let rate = raw.fps.unwrap_or(default_fps);

        Ok(Animation {
            row: raw.row,
            frames: raw.frames,
            fps: fps(rate).ok_or(AnimationFault::Fps { fps: rate })?,
            exit: if name == self.drag {
                release(raw)?
            } else {
                Exit::Next {
                    ending: ending(raw)?,
                    next: self.next(raw)?,
                }
            },
        })
    }

    fn next(&self, raw: &RawAnimation) -> Result<WeightedTable<AnimationId>, AnimationFault> {
        let entries = raw
            .next
            .iter()
            .flatten()
            .map(|(name, weight)| {
                if name == self.drag {
                    return Err(AnimationFault::NextIsDrag(name.clone()));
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
    if raw.duration.is_some() || raw.once || raw.speed.is_some() || raw.next.is_some() {
        return Err(AnimationFault::DragEnds);
    }
    Ok(Exit::Release)
}

fn ending(raw: &RawAnimation) -> Result<Ending, AnimationFault> {
    match (raw.duration, raw.once, raw.speed) {
        (duration, false, None) => {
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
        (None, true, None) => Ok(Ending::Played),
        (None, false, Some(speed)) => Ok(Ending::Arrived {
            speed: WalkSpeed::new(speed).ok_or(AnimationFault::Speed { speed })?,
        }),
        _ => Err(AnimationFault::SeveralEndings),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 8 columns and 4 rows of 64x64 frames.
    const SHEET: UVec2 = UVec2::new(512, 256);

    const VALID: &str = r#"
        frame_size = [64, 64]

        [animations.idle]
        row = 0
        frames = 8
        next = { stroll = 3, wave = 1 }

        [animations.stroll]
        row = 1
        frames = 8
        speed = 96
        next = { idle = 1 }

        [animations.wave]
        row = 2
        frames = 4
        fps = 6
        once = true
        next = { idle = 1 }

        [animations.panic]
        row = 3
        frames = 2

        [on]
        start = "idle"
        drag = "panic"
    "#;

    /// Parses [`VALID`] after replacing the first `from` with `to`.
    fn edited(from: &str, to: &str) -> Result<(SheetGrid, Behaviour), ManifestError> {
        assert!(VALID.contains(from), "{from:?} must occur in VALID");
        parse(&VALID.replacen(from, to, 1), SHEET)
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
        let (grid, pet) = parse(VALID, SHEET).expect("the example is valid");
        assert_eq!((grid.columns, grid.rows), (8, 4));

        let on = pet.reactions;
        assert_eq!(on.drop, on.start, "drop falls back to start");
        assert_eq!((on.click, on.double_click, on.summon), (None, None, None));

        let idle = pet.get(on.start);
        assert_eq!(Some(idle.fps), Fps::new(12));
        assert!(matches!(
            idle.exit,
            Exit::Next { ending: Ending::Timed { min, max }, .. }
                if min == Duration::from_secs(3) && max == Duration::from_secs(10)
        ));
        assert!(pet.get(on.drag).is_held());
    }

    #[test]
    fn an_animation_can_replace_the_frame_rate_of_its_pet() {
        let (_, pet) = edited("[64, 64]", "[64, 64]\nfps = 8").expect("fps is valid");
        let rates: Vec<_> = pet.animations.iter().map(|a| Some(a.fps)).collect();
        // Sorted by name: idle, panic, stroll, wave.
        assert_eq!(rates, [8, 8, 8, 6].map(Fps::new));
    }

    #[test]
    fn unknown_settings_are_rejected_everywhere() {
        for (from, to) in [
            ("frame_size", "colour = 1\nframe_size"),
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
    fn the_sheet_must_divide_into_frames() {
        for bad in ["[60, 64]", "[64, 60]", "[0, 64]", "[1024, 64]"] {
            assert!(
                matches!(
                    edited("[64, 64]", bad),
                    Err(ManifestError::SheetGrid { .. })
                ),
                "{bad}"
            );
        }
        assert!(matches!(
            parse(VALID, UVec2::new(8256, 256)),
            Err(ManifestError::SheetTooLarge { .. })
        ));
    }

    #[test]
    fn rows_and_frames_must_be_on_the_sheet() {
        assert_eq!(
            animation_fault("row = 3", "row = 4"),
            AnimationFault::Row { row: 4, last: 3 }
        );
        for bad in [0, 9] {
            assert_eq!(
                animation_fault("frames = 4", &format!("frames = {bad}")),
                AnimationFault::Frames {
                    frames: bad,
                    columns: 8
                }
            );
        }
    }

    #[test]
    fn frame_rates_must_be_in_range() {
        for bad in [0, 31, 300] {
            assert_eq!(
                animation_fault("fps = 6", &format!("fps = {bad}")),
                AnimationFault::Fps { fps: bad }
            );
            assert!(matches!(
                edited("[64, 64]", &format!("[64, 64]\nfps = {bad}")),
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
        for extra in ["duration = [1, 2]", "speed = 96"] {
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
                    &format!("[animations.{bad}]\nrow = 2\nframes = 4\n[animations.wave]")
                ),
                AnimationFault::Name,
                "{bad}"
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
            AnimationFault::NextIsDrag("panic".into())
        );
        assert_eq!(event_fault("start = \"panic\""), EventFault::IsDrag);
        for event in ["drop", "click", "double_click", "summon"] {
            assert_eq!(
                event_fault(&format!("start = \"idle\"\n{event} = \"panic\"")),
                EventFault::IsDrag,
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
            "next = { idle = 1 }",
        ] {
            assert_eq!(
                animation_fault("frames = 2", &format!("frames = 2\n{extra}")),
                AnimationFault::DragEnds,
                "{extra}"
            );
        }
    }

    #[test]
    fn events_need_a_suitable_animation() {
        assert_eq!(event_fault("start = \"fly\""), EventFault::Unknown);
        assert_eq!(
            event_fault("start = \"idle\"\nsummon = \"wave\""),
            EventFault::NotAWalk
        );
        assert!(
            edited("start = \"idle\"", "start = \"idle\"\nsummon = \"stroll\"").is_ok(),
            "a walk can answer a summon"
        );
    }
}
