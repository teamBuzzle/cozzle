//! Computer use: an agent looks at one desktop app, marks it and uses it, after a person confirmed that.
//!
//! The permissions of macOS belong to a small app of their own inside `cozzle.app` (`src/bin/cozzle-computer.rs`).
//! Programs in cozzle's terminals inherit what cozzle itself may do, but nothing of the helper's. The helper decides
//! everything here: it asks the person, checks each command and shows the sign. cozzle only passes commands on
//! (`cli_computer`).

pub mod card;
pub mod engine;
#[cfg(target_os = "linux")]
pub mod linux_desktop;
#[cfg(target_os = "linux")]
pub mod linux_grant;
#[cfg(target_os = "linux")]
pub mod linux_helper;
#[cfg(target_os = "linux")]
pub mod linux_identity;
pub mod linux_rules;
#[cfg(target_os = "linux")]
pub mod linux_session;
#[cfg(target_os = "linux")]
pub mod linux_ui;
#[cfg(target_os = "linux")]
pub mod linux_x11;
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
pub mod win_grant;
#[cfg(windows)]
pub mod win_helper;
#[cfg(windows)]
pub mod win_identity;
#[cfg(windows)]
pub mod win_ui;

/// What cozzle's own settings ask about a press and their window.
/// The helper app has no settings, and tests ask made-up answers.
#[cfg(target_os = "macos")]
#[allow(unused_imports)]
pub use mac_ui as own_ui;
#[cfg(windows)]
#[allow(unused_imports)]
pub use win_ui as own_ui;

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub use crate::computer_mode::{Mode, STOP_TAKES_PERMISSION};
