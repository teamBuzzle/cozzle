//! Computer use: an agent looks at one desktop app, marks it and uses it, after a person confirmed that.
//!
//! The permissions of macOS belong to a small app of their own inside `cozzle.app` (`src/bin/cozzle-computer.rs`).
//! Programs in cozzle's terminals inherit what cozzle itself may do, but nothing of the helper's. The helper decides
//! everything here: it asks the person, checks each command and shows the sign. cozzle only passes commands on
//! (`cli_computer`).

pub mod engine;
#[cfg(target_os = "macos")]
pub mod mac_desktop;
#[cfg(target_os = "macos")]
pub mod mac_helper;
#[cfg(target_os = "macos")]
pub mod mac_identity;
#[cfg(target_os = "macos")]
pub mod mac_input;
#[cfg(target_os = "macos")]
pub mod mac_picture;
#[cfg(target_os = "macos")]
pub mod mac_ui;
pub mod marks;
pub mod rules;
pub mod serve;
#[cfg(windows)]
pub mod win_desktop;
#[cfg(windows)]
pub mod win_identity;

#[cfg(target_os = "macos")]
pub use crate::computer_mode::{Mode, STOP_TAKES_PERMISSION};
