//! One backend per platform.
//!
//! A backend owns the overlay window and the event loop. It has one entry
//! point, `run`, which creates the [`App`](crate::app::App) through `start` and
//! returns when the app quits.
//!
//! Every backend lets the system decide which clicks belong to the overlay,
//! from the pixels that are drawn. No backend polls the pointer to find out.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::run;
#[cfg(target_os = "macos")]
pub use macos::run;
#[cfg(target_os = "windows")]
pub use windows::run;
