//! `cozzle Computer Use.app`: the small app inside `cozzle.app` that holds the macOS permissions for computer use
//! (`src/computer`). Only the cozzle it is a part of can use it. On other systems it does nothing and is not shipped.

// It shares files with cozzle and uses a part of each; other systems use none of it.
#![allow(dead_code)]
#![cfg_attr(test, allow(clippy::disallowed_methods))]

#[path = "../background.rs"]
mod background;
#[path = "../computer/mod.rs"]
mod computer;
#[path = "../computer_mode.rs"]
mod computer_mode;
#[path = "../ghostty.rs"]
mod ghostty;
#[path = "../i18n.rs"]
mod i18n;
#[path = "../marks_rules.rs"]
mod marks_rules;
#[path = "../policy.rs"]
mod policy;
#[path = "../settings.rs"]
mod settings;
#[cfg(test)]
#[path = "../test_home.rs"]
mod test_home;

fn main() {
    #[cfg(target_os = "macos")]
    {
        // cozzle says which language its window has. The helper reads no file of the user.
        if let Some(language) = std::env::args().nth(2) {
            i18n::set(&language);
        }
        // For looking at its windows without showing them: `cozzle-computer --draw <folder> [language]`.
        #[cfg(debug_assertions)]
        if let [flag, folder, more @ ..] = std::env::args().skip(1).collect::<Vec<_>>().as_slice()
            && flag == "--draw"
        {
            if let [language] = more {
                i18n::set(language);
            }
            return computer::mac_ui::draw_samples(std::path::Path::new(folder));
        }
        computer::mac_helper::run();
    }
}
