//! The pets and their world, as pure logic.
//!
//! Nothing in here may touch windowing, the OS, wall-clock time, ambient
//! randomness, or `cfg(target_os)`. Time, seeds and pointer positions arrive as
//! parameters, which is what makes the app testable.

pub mod animation;
pub mod behaviour;
pub mod brain;
pub mod kind;
pub mod movement;
pub mod rng;
pub mod screen;
pub mod world;
