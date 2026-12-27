//! Terminal output scanned for program status notices (OSC 7501). Any program in a terminal
//! writes it. The first byte picks where the output is split into two pieces, and both ways
//! must give the same events.
#![no_main]

#[allow(dead_code)]
#[path = "../../src/program_status.rs"]
mod program_status;

/// `program_status` checks ids with `sessions::safe_id`, but that module needs the rest of the app. The same rule.
mod sessions {
    pub fn safe_id(id: &str) -> bool {
        !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }
}

use libfuzzer_sys::fuzz_target;
use program_status::Scanner;

fuzz_target!(|data: &[u8]| {
    let Some((&cut, data)) = data.split_first() else {
        return;
    };
    let whole = Scanner::default().feed(data);
    let cut = usize::from(cut) % (data.len() + 1);
    let mut scanner = Scanner::default();
    let mut pieces = scanner.feed(&data[..cut]);
    pieces.extend(scanner.feed(&data[cut..]));
    assert_eq!(pieces, whole);
});
