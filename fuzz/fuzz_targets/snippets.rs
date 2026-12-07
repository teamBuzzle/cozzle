//! Snippet files, which a project can ship in `.cozzle/snippets/`. The input is a snippet file;
//! when it does not parse, it is taken as one snippet body.
#![no_main]

#[allow(dead_code)]
#[path = "../../src/snippets.rs"]
mod snippets;

use std::path::Path;

use libfuzzer_sys::fuzz_target;

fn check(body: &str) {
    let e = snippets::expand(body, "  ", "\t", Path::new("/w/x.rs"));
    for range in e.stops.iter().flatten() {
        assert!(e.text.get(range.clone()).is_some(), "{range:?} in {:?}", e.text);
    }
}

fuzz_target!(|source: &str| {
    let parsed = snippets::parse(source);
    if parsed.is_empty() {
        check(source);
    }
    for s in parsed {
        check(&s.body);
    }
});
