//! Which code host a remote points to, and web links on it. github.com, gitlab.com, bitbucket.org,
//! gitea.com and codeberg.org are known by name; a self-hosted server by the user setting `gitHosts`
//! (`{"git.example.com": "gitlab"}`). Only a self-hosted Bitbucket is also guessed from a host name
//! starting with `bitbucket.`, because it only gets links. A host that runs `gh`, `glab` or `tea` is
//! never guessed: the remote comes from the (untrusted) repository, and those tools may send the
//! user's token to whatever host they are pointed at. Anything else is plain git.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    GitHub,
    GitLab,
    /// bitbucket.org.
    Bitbucket,
    /// Self-hosted Bitbucket (Data Center).
    BitbucketServer,
    Gitea,
    Forgejo,
}

impl Kind {
    /// A `gitHosts` value. `Some(None)` for `"none"`, which turns a host into plain git.
    fn from_setting(value: &str) -> Option<Option<Kind>> {
        Some(Some(match value.trim().to_ascii_lowercase().as_str() {
            "github" => Kind::GitHub,
            "gitlab" => Kind::GitLab,
            "bitbucket" => Kind::BitbucketServer,
            "gitea" => Kind::Gitea,
            "forgejo" => Kind::Forgejo,
            "none" => return Some(None),
            _ => return None,
        }))
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::GitHub => "GitHub",
            Kind::GitLab => "GitLab",
            Kind::Bitbucket | Kind::BitbucketServer => "Bitbucket",
            Kind::Gitea => "Gitea",
            Kind::Forgejo => "Forgejo",
        }
    }

    /// The user's signed-in CLI cozzle uses for pull requests, checks and issues. None: links only.
    pub fn cli(self) -> Option<&'static str> {
        match self {
            Kind::GitHub => Some("gh"),
            Kind::GitLab => Some("glab"),
            Kind::Gitea | Kind::Forgejo => Some("tea"),
            Kind::Bitbucket | Kind::BitbucketServer => None,
        }
    }

    /// GitLab calls them merge requests and writes `!12`.
    pub fn merge_requests(self) -> bool {
        self == Kind::GitLab
    }
}

/// The host kind: the user's `gitHosts` first, then known names.
pub fn kind_of(host: &str, hosts: &BTreeMap<String, String>) -> Option<Kind> {
    if let Some(kind) = hosts.get(host).and_then(|v| Kind::from_setting(v)) {
        return kind;
    }
    match host {
        "github.com" => return Some(Kind::GitHub),
        "gitlab.com" => return Some(Kind::GitLab),
        "bitbucket.org" => return Some(Kind::Bitbucket),
        "gitea.com" => return Some(Kind::Gitea),
        "codeberg.org" => return Some(Kind::Forgejo),
        _ => {}
    }
    // Links only, no CLI, so a guess cannot leak a token.
    (host.split('.').next()? == "bitbucket").then_some(Kind::BitbucketServer)
}

/// A repository on a code host, from a remote URL.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Slug {
    pub kind: Kind,
    /// Host name without port, for the CLI.
    pub host: String,
    /// `https://host` (with the port and scheme of an HTTP remote), for web links.
    pub web: String,
    /// `owner`, or `group/subgroup` on GitLab.
    pub owner: String,
    pub name: String,
}

impl Slug {
    /// The `-R` value of `gh`: `owner/name`, with the host only for GitHub Enterprise.
    pub fn repo_arg(&self) -> String {
        if self.host == "github.com" {
            format!("{}/{}", self.owner, self.name)
        } else {
            format!("{}/{}/{}", self.host, self.owner, self.name)
        }
    }

    /// The repository's web page.
    pub fn home(&self) -> String {
        match (self.kind, self.owner.strip_prefix('~')) {
            (Kind::BitbucketServer, Some(user)) => format!("{}/users/{user}/repos/{}", self.web, self.name),
            (Kind::BitbucketServer, None) => format!("{}/projects/{}/repos/{}", self.web, self.owner, self.name),
            _ => format!("{}/{}/{}", self.web, self.owner, self.name),
        }
    }

    /// A page on the host, in its documented URL form.
    pub fn link(&self, link: Link) -> String {
        let home = self.home();
        let at = |r: &str| format!("{home}/browse?at={}", encode(r, b""));
        match (self.kind, link) {
            (Kind::GitHub, Link::Commit(h)) => format!("{home}/commit/{h}"),
            (Kind::GitHub, Link::Branch(b)) => format!("{home}/tree/{}", encode(b, b"/")),
            (Kind::GitHub, Link::Tag(t)) => format!("{home}/releases/tag/{}", encode(t, b"/")),
            (Kind::GitLab, Link::Commit(h)) => format!("{home}/-/commit/{h}"),
            (Kind::GitLab, Link::Branch(b)) => format!("{home}/-/tree/{}", encode(b, b"/")),
            (Kind::GitLab, Link::Tag(t)) => format!("{home}/-/tags/{}", encode(t, b"/")),
            (Kind::Bitbucket, Link::Commit(h)) => format!("{home}/commits/{h}"),
            (Kind::Bitbucket, Link::Branch(b)) => format!("{home}/branch/{}", encode(b, b"/")),
            (Kind::Bitbucket, Link::Tag(t)) => format!("{home}/src/{}", encode(t, b"/")),
            (Kind::BitbucketServer, Link::Commit(h)) => format!("{home}/commits/{h}"),
            (Kind::BitbucketServer, Link::Branch(b)) => at(&format!("refs/heads/{b}")),
            (Kind::BitbucketServer, Link::Tag(t)) => at(&format!("refs/tags/{t}")),
            (Kind::Gitea | Kind::Forgejo, Link::Commit(h)) => format!("{home}/commit/{h}"),
            (Kind::Gitea | Kind::Forgejo, Link::Branch(b)) => format!("{home}/src/branch/{}", encode(b, b"/")),
            (Kind::Gitea | Kind::Forgejo, Link::Tag(t)) => format!("{home}/src/tag/{}", encode(t, b"/")),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Link<'a> {
    Commit(&'a str),
    Branch(&'a str),
    Tag(&'a str),
}

/// Percent-encodes all but unreserved characters and `keep`.
pub fn encode(s: &str, keep: &[u8]) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-' | b'~' => (b as char).to_string(),
            b if keep.contains(&b) => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn plain(s: &str, extra: &[char]) -> bool {
    !s.is_empty()
        && !s.starts_with(['-', '.'])
        && s.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(&c))
}

/// The remote's repository with the user's `gitHosts`.
pub fn parse_remote(url: &str) -> Option<Slug> {
    parse_remote_with(url, &crate::settings::Settings::load().git_hosts)
}

/// `https://[user@]host[:port]/owner/name(.git)`, `ssh://[user@]host[:port]/owner/name`,
/// `git@host:owner/name`; GitLab also `group/sub/name`, self-hosted Bitbucket `scm/PROJ/name`.
/// None for local paths, unknown hosts and anything with characters a repository path cannot have,
/// because the value comes from the repository config and ends up as CLI arguments and URLs.
pub fn parse_remote_with(url: &str, hosts: &BTreeMap<String, String>) -> Option<Slug> {
    let url = url.trim();
    let (scheme, authority, path) = if let Some((scheme, rest)) = ["https://", "http://", "ssh://", "git://"]
        .iter()
        .find_map(|p| url.strip_prefix(p).map(|r| (*p, r)))
    {
        let (authority, path) = rest.split_once('/')?;
        (scheme, authority.rsplit('@').next()?, path)
    } else {
        let (left, path) = url.split_once(':')?;
        if left.contains('/') {
            return None;
        }
        ("ssh://", left.rsplit('@').next()?, path)
    };
    let (host, port) = match authority.split_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => (h, Some(p)),
        Some(_) => return None,
        None => (authority, None),
    };
    let host = match host.to_ascii_lowercase() {
        h if h == "ssh.github.com" => "github.com".to_owned(),
        h if h == "altssh.gitlab.com" => "gitlab.com".to_owned(),
        h => h,
    };
    if !(plain(&host, &['.', '-']) && host.contains('.')) {
        return None;
    }
    let kind = kind_of(&host, hosts)?;
    let web = match (scheme, port) {
        ("https://" | "http://", Some(p)) => format!("{scheme}{host}:{p}"),
        ("http://", None) => format!("http://{host}"),
        _ => format!("https://{host}"),
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let path = match kind {
        Kind::BitbucketServer => path.strip_prefix("scm/").unwrap_or(path),
        _ => path,
    };
    let (owner, name) = path.rsplit_once('/')?;
    let groups: Vec<&str> = owner.split('/').collect();
    let owner_ok = match kind {
        Kind::GitLab => groups.iter().all(|g| plain(g, &['-', '_', '.'])),
        Kind::BitbucketServer => {
            groups.len() == 1 && plain(owner.strip_prefix('~').unwrap_or(owner), &['-', '_', '.'])
        }
        _ => groups.len() == 1 && plain(owner, &['-', '_', '.']),
    };
    (owner_ok && plain(name, &['-', '_', '.'])).then(|| Slug {
        kind,
        host,
        web,
        owner: owner.to_owned(),
        name: name.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(url: &str) -> Option<Slug> {
        parse_remote_with(url, &BTreeMap::new())
    }

    #[test]
    fn parses_remotes_per_host() {
        let gh = p("https://github.com/acme/demo.git").unwrap();
        assert_eq!((gh.kind, gh.web.as_str(), gh.owner.as_str(), gh.name.as_str()), (Kind::GitHub, "https://github.com", "acme", "demo"));
        assert_eq!(p("https://user:secret@github.com/acme/demo/"), Some(gh.clone()));
        assert_eq!(p("git@github.com:acme/demo.git"), Some(gh.clone()));
        assert_eq!(p("ssh://git@ssh.github.com:443/acme/demo.git"), Some(gh.clone()));
        assert_eq!(gh.repo_arg(), "acme/demo");
        // Hosts that run a CLI are never guessed from the name: the remote comes from the repository.
        for guessed in ["https://github.example.com/team/app", "https://gitlab.evil.example/a/b", "https://gitea.x.example/a/b", "https://forgejo.x.example/a/b"] {
            assert_eq!(p(guessed), None, "{guessed}");
        }
        let gl_hosts = BTreeMap::from([("gitlab.example.com".to_owned(), "gitlab".to_owned()), ("gitea.lan.example".to_owned(), "gitea".to_owned())]);
        let p = |url: &str| parse_remote_with(url, &gl_hosts);

        // GitLab nested groups, SSH with a custom port, HTTPS with a port.
        let gl = p("git@gitlab.com:group/sub/repo.git").unwrap();
        assert_eq!((gl.kind, gl.owner.as_str(), gl.name.as_str()), (Kind::GitLab, "group/sub", "repo"));
        let own = p("ssh://git@gitlab.example.com:2222/a/b/c.git").unwrap();
        assert_eq!((own.kind, own.host.as_str(), own.web.as_str(), own.owner.as_str()), (Kind::GitLab, "gitlab.example.com", "https://gitlab.example.com", "a/b"));
        let port = p("https://gitlab.example.com:8443/team/app.git").unwrap();
        assert_eq!(port.web, "https://gitlab.example.com:8443");
        assert_eq!(port.home(), "https://gitlab.example.com:8443/team/app");

        // Bitbucket Cloud workspace/repo; Data Center scm/ and ssh port 7999.
        let bb = p("git@bitbucket.org:workspace/repo.git").unwrap();
        assert_eq!((bb.kind, bb.owner.as_str()), (Kind::Bitbucket, "workspace"));
        let dc = p("https://bitbucket.example.com/scm/PROJ/repo.git").unwrap();
        assert_eq!((dc.kind, dc.owner.as_str(), dc.name.as_str()), (Kind::BitbucketServer, "PROJ", "repo"));
        assert_eq!(p("ssh://git@bitbucket.example.com:7999/proj/repo.git").unwrap().home(), "https://bitbucket.example.com/projects/proj/repos/repo");
        assert_eq!(p("ssh://git@bitbucket.example.com:7999/~kim/repo.git").unwrap().home(), "https://bitbucket.example.com/users/kim/repos/repo");

        // Gitea and Forgejo; an http remote keeps its scheme.
        assert_eq!(p("https://codeberg.org/a/b").unwrap().kind, Kind::Forgejo);
        assert_eq!(p("http://gitea.lan.example:3000/a/b.git").unwrap().web, "http://gitea.lan.example:3000");

        // Only GitLab has nested groups.
        let p = |url: &str| parse_remote_with(url, &BTreeMap::new());
        assert_eq!(p("https://github.com/a/b/c"), None);
        // Plain git: unknown hosts, local paths, odd characters.
        for bad in ["https://git.example.com/a/b.git", "ssh://me@server.example:22/srv/repo.git", "/tmp/remote.git", "../remote", "file:///tmp/x.git", "https://github.com/acme/de mo", "https://github.com/-R/x", "git@github.com:acme/{owner}", "https://gitlab.com/a/../b", "https://github.com:x/a/b"] {
            assert_eq!(p(bad), None, "{bad}");
        }
    }

    #[test]
    fn user_hosts_decide_first() {
        let hosts = BTreeMap::from([
            ("git.example.com".to_owned(), "GitLab".to_owned()),
            ("forge.example.com".to_owned(), "forgejo".to_owned()),
            ("gitlab.example.com".to_owned(), "none".to_owned()),
            ("ghe.example.com".to_owned(), "github".to_owned()),
        ]);
        assert_eq!(kind_of("git.example.com", &hosts), Some(Kind::GitLab));
        assert_eq!(kind_of("forge.example.com", &hosts), Some(Kind::Forgejo));
        assert_eq!(kind_of("gitlab.example.com", &hosts), None);
        let slug = parse_remote_with("https://ghe.example.com/team/app", &hosts).unwrap();
        assert_eq!(slug.repo_arg(), "ghe.example.com/team/app");
        // A value cozzle does not know falls back to the name.
        let odd = BTreeMap::from([("gitlab.x.org".to_owned(), "svn".to_owned())]);
        assert_eq!(kind_of("gitlab.x.org", &odd), None);
        assert_eq!(kind_of("gitlab.com", &odd), Some(Kind::GitLab));
    }

    #[test]
    fn builds_links_per_host() {
        let h = "0123abc";
        let link = |url: &str, l: Link| p(url).unwrap().link(l);
        assert_eq!(link("git@github.com:a/b.git", Link::Commit(h)), "https://github.com/a/b/commit/0123abc");
        assert_eq!(link("git@github.com:a/b.git", Link::Branch("feat/x y")), "https://github.com/a/b/tree/feat/x%20y");
        assert_eq!(link("git@github.com:a/b.git", Link::Tag("v1.0")), "https://github.com/a/b/releases/tag/v1.0");
        assert_eq!(link("git@gitlab.com:g/s/r.git", Link::Commit(h)), "https://gitlab.com/g/s/r/-/commit/0123abc");
        assert_eq!(link("git@gitlab.com:g/s/r.git", Link::Branch("feat/x")), "https://gitlab.com/g/s/r/-/tree/feat/x");
        assert_eq!(link("git@gitlab.com:g/s/r.git", Link::Tag("v1")), "https://gitlab.com/g/s/r/-/tags/v1");
        assert_eq!(link("git@bitbucket.org:w/r.git", Link::Commit(h)), "https://bitbucket.org/w/r/commits/0123abc");
        assert_eq!(link("git@bitbucket.org:w/r.git", Link::Branch("feat/x")), "https://bitbucket.org/w/r/branch/feat/x");
        assert_eq!(link("git@bitbucket.org:w/r.git", Link::Tag("v1")), "https://bitbucket.org/w/r/src/v1");
        let dc = "https://bitbucket.example.com/scm/P/r.git";
        assert_eq!(link(dc, Link::Commit(h)), "https://bitbucket.example.com/projects/P/repos/r/commits/0123abc");
        assert_eq!(link(dc, Link::Branch("feat/x")), "https://bitbucket.example.com/projects/P/repos/r/browse?at=refs%2Fheads%2Ffeat%2Fx");
        assert_eq!(link(dc, Link::Tag("v1")), "https://bitbucket.example.com/projects/P/repos/r/browse?at=refs%2Ftags%2Fv1");
        assert_eq!(link("https://codeberg.org/a/b", Link::Commit(h)), "https://codeberg.org/a/b/commit/0123abc");
        assert_eq!(link("https://codeberg.org/a/b", Link::Branch("main")), "https://codeberg.org/a/b/src/branch/main");
        assert_eq!(link("https://gitea.com/a/b", Link::Tag("v1")), "https://gitea.com/a/b/src/tag/v1");
        assert_eq!(encode("a#b?c d%/x", b"/"), "a%23b%3Fc%20d%25/x");
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// A remote URL comes from the repository config; whatever it holds, a parsed slug only
        /// has plain owner and name parts.
        #[test]
        fn any_remote_parses_to_plain_parts(url in "[a-z가@:/.~_\\-0-9 ]{0,40}") {
            let hosts = BTreeMap::from([("git.example.com".to_owned(), "gitlab".to_owned())]);
            if let Some(slug) = parse_remote_with(&url, &hosts) {
                prop_assert!(!slug.name.is_empty() && !slug.owner.is_empty());
                prop_assert!(slug.owner.split('/').all(|g| plain(g.trim_start_matches('~'), &['-', '_', '.'])));
            }
        }

        #[test]
        fn remotes_round_trip(owner in "[a-z0-9][a-z0-9_.\\-]{0,10}", name in "[a-z0-9][a-z0-9_\\-]{0,10}") {
            for url in [
                format!("https://github.com/{owner}/{name}.git"),
                format!("git@github.com:{owner}/{name}"),
                format!("ssh://git@ssh.github.com:443/{owner}/{name}/"),
            ] {
                let slug = parse_remote_with(&url, &BTreeMap::new());
                prop_assert_eq!(slug.map(|s| (s.owner, s.name)), Some((owner.clone(), name.clone())), "{}", url);
            }
        }
    }
}
