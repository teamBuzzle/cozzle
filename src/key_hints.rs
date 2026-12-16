//! When the shortcut hints on buttons and tabs show: one modifier held alone for `HINT_DELAY` shows
//! them, and any use of it (a key, a click, a scroll, a second modifier, another window) takes them
//! away until it is released.

use std::time::Duration;

use gpui_kit::Modifiers;

use crate::shortcuts;

/// How long a modifier is held alone before the hints show.
pub const HINT_DELAY: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum KeyHints {
    #[default]
    Idle,
    /// Held alone, not yet for `HINT_DELAY`. Holds the modifier's name (`shortcuts::modifier_names`).
    Waiting(&'static str),
    Shown(&'static str),
    /// The held modifier was used; nothing shows until every modifier is released.
    Suppressed,
}

#[derive(Clone, Copy, Debug)]
pub enum HintEvent {
    /// The modifiers now held. May repeat while nothing changed.
    Modifiers(Modifiers),
    /// A normal key, click, drag or scroll, with the modifiers held during it.
    Input(Modifiers),
    /// `HINT_DELAY` passed since the wait began.
    Waited,
    /// The window became active or stopped being active.
    WindowActive(bool),
}

/// What to draw on the buttons: the held modifier and how opaque its hints still are.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ShownHints {
    pub modifier: &'static str,
    pub opacity: f32,
}

enum Held {
    Nothing,
    Alone(&'static str),
    Other,
}

fn held(m: Modifiers) -> Held {
    let (command_name, option_name) = shortcuts::modifier_names();
    let (command, other_command) = if cfg!(target_os = "macos") {
        (m.platform, m.control)
    } else {
        (m.control, m.platform)
    };
    match (command, m.alt, m.shift || other_command) {
        (false, false, false) => Held::Nothing,
        (true, false, false) => Held::Alone(command_name),
        (false, true, false) => Held::Alone(option_name),
        _ => Held::Other,
    }
}

impl KeyHints {
    pub fn next(self, event: HintEvent) -> Self {
        match event {
            HintEvent::Modifiers(m) => match (self, held(m)) {
                (_, Held::Nothing) => Self::Idle,
                (_, Held::Other) | (Self::Suppressed, _) => Self::Suppressed,
                (Self::Waiting(now) | Self::Shown(now), Held::Alone(name)) if now == name => self,
                (_, Held::Alone(name)) => Self::Waiting(name),
            },
            HintEvent::Input(m) => match (self, held(m)) {
                // Input without a modifier also ends a hold whose release went to another app or page.
                (Self::Idle, _) | (_, Held::Nothing) => Self::Idle,
                _ => Self::Suppressed,
            },
            HintEvent::Waited => match self {
                Self::Waiting(name) => Self::Shown(name),
                _ => self,
            },
            // The release goes to the other window.
            HintEvent::WindowActive(false) => Self::Idle,
            // Windows reports a modifier still held from switching windows just before this.
            HintEvent::WindowActive(true) => match self {
                Self::Idle => Self::Idle,
                _ => Self::Suppressed,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::HintEvent::{Input, Modifiers as Mods, Waited, WindowActive};
    use super::KeyHints::{self, Idle, Shown, Suppressed, Waiting};
    use gpui_kit::Modifiers;

    #[test]
    fn hints_follow_one_modifier_held_alone() {
        let (cmd, opt) = crate::shortcuts::modifier_names();
        let mac = cfg!(target_os = "macos");
        let none = Modifiers::default();
        let command = Modifiers { platform: mac, control: !mac, ..none };
        let option = Modifiers { alt: true, ..none };
        let shift = Modifiers { shift: true, ..none };
        let command_shift = Modifiers { shift: true, ..command };
        let command_option = Modifiers { alt: true, ..command };
        let both_commands = Modifiers { platform: true, control: true, ..none };
        let other_command = Modifiers { platform: !mac, control: mac, ..none };
        // (rule, events with the state after each)
        let cases: &[(&str, &[(super::HintEvent, KeyHints)])] = &[
            ("command held", &[(Mods(command), Waiting(cmd)), (Waited, Shown(cmd)), (Mods(none), Idle)]),
            ("option held", &[(Mods(option), Waiting(opt)), (Waited, Shown(opt)), (Mods(none), Idle)]),
            ("released early", &[(Mods(command), Waiting(cmd)), (Mods(none), Idle), (Waited, Idle)]),
            (
                "fast shortcut, modifier kept down",
                &[
                    (Mods(command), Waiting(cmd)),
                    (Input(command), Suppressed),
                    (Waited, Suppressed),
                    (Mods(command), Suppressed),
                    (Mods(none), Idle),
                    (Mods(command), Waiting(cmd)),
                ],
            ),
            (
                "key, click, drag or scroll while shown",
                &[
                    (Mods(command), Waiting(cmd)),
                    (Waited, Shown(cmd)),
                    (Input(command), Suppressed),
                    (Input(command), Suppressed),
                    (Mods(none), Idle),
                ],
            ),
            (
                "repeated events",
                &[
                    (Mods(command), Waiting(cmd)),
                    (Mods(command), Waiting(cmd)),
                    (Waited, Shown(cmd)),
                    (Mods(command), Shown(cmd)),
                ],
            ),
            (
                "second modifier while waiting",
                &[(Mods(command), Waiting(cmd)), (Mods(command_shift), Suppressed), (Mods(command), Suppressed)],
            ),
            (
                "second modifier while shown",
                &[(Mods(option), Waiting(opt)), (Waited, Shown(opt)), (Mods(command_option), Suppressed)],
            ),
            ("both commands", &[(Mods(both_commands), Suppressed)]),
            ("shift alone", &[(Mods(shift), Suppressed), (Waited, Suppressed), (Mods(none), Idle)]),
            ("the other command key", &[(Mods(other_command), Suppressed), (Mods(none), Idle)]),
            (
                "window left while shown",
                &[
                    (Mods(command), Waiting(cmd)),
                    (Waited, Shown(cmd)),
                    (WindowActive(false), Idle),
                    (Waited, Idle),
                    (WindowActive(true), Idle),
                    (Mods(none), Idle),
                ],
            ),
            (
                "back with the modifier still held",
                &[(Mods(option), Waiting(opt)), (WindowActive(true), Suppressed), (Mods(none), Idle)],
            ),
            (
                "missed release",
                &[
                    (Mods(command), Waiting(cmd)),
                    (Input(command), Suppressed),
                    (Input(none), Idle),
                    (Mods(command), Waiting(cmd)),
                ],
            ),
            ("typing", &[(Input(none), Idle), (Input(shift), Idle)]),
        ];
        for (rule, steps) in cases {
            let mut state = KeyHints::default();
            for (at, (event, want)) in steps.iter().enumerate() {
                state = state.next(*event);
                assert_eq!(state, *want, "{rule}, step {at}");
            }
        }
    }
}
