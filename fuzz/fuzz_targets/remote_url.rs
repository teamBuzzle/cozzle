//! Remote URLs from a repository's git config.
#![no_main]

#[allow(dead_code)]
#[path = "../../src/forge.rs"]
mod forge;

/// `forge::parse_remote` reads the user's hosts; the target passes its own.
#[allow(dead_code)]
mod settings {
    pub struct Settings {
        pub git_hosts: std::collections::BTreeMap<String, String>,
    }
    impl Settings {
        pub fn load() -> Self {
            Self { git_hosts: Default::default() }
        }
    }
}

use std::collections::BTreeMap;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|url: &str| {
    let hosts = BTreeMap::from([("git.example.com".to_owned(), "gitlab".to_owned())]);
    if let Some(slug) = forge::parse_remote_with(url, &hosts) {
        assert!(!slug.owner.is_empty() && !slug.name.is_empty());
        // The parts end up as CLI arguments and URL paths.
        assert!(!slug.name.starts_with(['-', '.']));
        assert!(slug.owner.split('/').all(|g| !g.is_empty() && !g.starts_with('-')));
        slug.home();
    }
});
