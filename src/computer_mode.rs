//! The setting of computer use. A file of its own, because `policy` needs it in every program of cozzle.
#![allow(dead_code)] // `cozzle-cli` only reads the policy.

/// What the person's stop, or their no to an app, costs with "On, without asking". True: the helper's macOS permission
/// is taken back, so it also holds after a restart, and going on takes the switch in System Settings again. False: it is
/// held in memory, until cozzle restarts. Nothing else decides this; the texts are `computer.set.stopped`,
/// docs/wiki/Computer-Use.md and docs/ASSURANCE_CASE.md.
pub const STOP_TAKES_PERMISSION: bool = true;

/// The setting, from the strictest up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mode {
    #[default]
    Off,
    /// A person confirms each app for each agent session.
    Ask,
    /// Agents start with an app at once. Everything else still holds.
    Bypass,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Off, Mode::Ask, Mode::Bypass];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Ask => "ask",
            Mode::Bypass => "bypass",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }

    /// The mode in force. `allowed`: the helpers macOS gave the permission to. With both, the one that asks counts.
    /// `limit`: the most the organization allows and, after a lowering that macOS did not carry out, the user.
    pub fn in_force(allowed: &[Mode], limit: Mode) -> Mode {
        let held = allowed.iter().copied().filter(|m| *m != Mode::Off).min().unwrap_or_default();
        // A permission above the limit is not used at a lower mode: that helper would not ask.
        if held <= limit { held } else { Mode::Off }
    }
}

#[cfg(test)]
mod tests {
    use super::Mode::{self, Ask, Bypass, Off};

    #[test]
    fn the_strictest_permission_counts_and_the_limit_wins() {
        for (allowed, limit, mode) in [
            (&[][..], Bypass, Off),
            (&[Ask], Bypass, Ask),
            (&[Bypass], Bypass, Bypass),
            (&[Ask, Bypass], Bypass, Ask),
            (&[Bypass, Ask], Ask, Ask),
            (&[Bypass], Ask, Off),
            (&[Ask], Off, Off),
            (&[Bypass], Off, Off),
            (&[Ask, Bypass], Off, Off),
        ] {
            assert_eq!(Mode::in_force(allowed, limit), mode, "{allowed:?} up to {limit:?}");
        }
        for mode in Mode::ALL {
            assert_eq!(Mode::parse(mode.name()), Some(mode));
        }
        assert_eq!(Mode::parse("on"), None);
        assert_eq!(Mode::default(), Off);
    }
}
