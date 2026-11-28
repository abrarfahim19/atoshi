//! Atoshi Sensors for macOS: app focus (NSWorkspace), window title
//! (Accessibility), presence (idle time, display-awake assertions, input
//! counters) and, later, the pasteboard change count.
//! Design: docs/research/capture.md §2.
#![cfg(target_os = "macos")]

mod focus;
mod presence;

pub use focus::{FocusSensor, accessibility_trusted};
pub use presence::Presence;
