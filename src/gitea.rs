//! Gitea and Forgejo pull requests, commit statuses and issues through the user's own `tea`. The
//! login whose URL or SSH host is the remote's host is picked from `tea logins list` (name, URL and
//! user only; tea never prints tokens there), then every call is `tea api -l <login>` on the REST
//! API, run from a neutral folder like `gh`.
//!
//! Review comments and job logs are not read here: the panel shows the checks and the merge button.

use serde_json::Value;

use crate::forge::encode;
use crate::github::{Check, CheckState, Issue, Merge, Pr, PrState, Slug, Status};
use crate::i18n::{tr, tr_args};

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// The host of a login URL: `https://user@host:3000/path` -> `host`.
fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split('/').next().unwrap_or_default();
    let authority = authority.rsplit('@').next().unwrap_or_default();
    authority.split(':').next().unwrap_or_default()
}

/// The `tea logins list -o json` entry for `host`: (login name, user name).
pub fn parse_logins(text: &str, host: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(text).ok()?;
    list(&v)
        .iter()
        .find(|l| {
            url_host(l["url"].as_str().unwrap_or_default()).eq_ignore_ascii_case(host)
                || url_host(l["ssh_host"].as_str().unwrap_or_default()).eq_ignore_ascii_case(host)
        })
        .map(|l| (s(&l["name"]), s(&l["user"])))
}

/// A login name goes after `-l`, so it never starts with `-`.
fn login(slug: &Slug) -> Result<(String, String), String> {
    let missing = || tr_args("github.no_cli", &[("cli", &"tea")]);
    let out = crate::github::run("tea", &["logins", "list", "-o", "json"], None)?;
    parse_logins(&out, &slug.host)
        .filter(|(name, _)| !name.is_empty() && !name.starts_with('-'))
        .ok_or_else(missing)
}

struct Api<'a> {
    slug: &'a Slug,
    login: String,
}

impl Api<'_> {
    fn call(&self, method: &str, path: &str, fields: &[String]) -> Result<Value, String> {
        let endpoint = format!("/api/v1/repos/{}/{}{path}", encode(&self.slug.owner, b""), encode(&self.slug.name, b""));
        let mut args = vec!["api", "-l", &self.login, "-X", method];
        for f in fields {
            args.extend(["-f", f]);
        }
        args.push(&endpoint);
        let out = crate::github::run("tea", &args, None)?;
        if out.trim().is_empty() {
            return Ok(Value::Null);
        }
        json(&out)
    }
}

/// A Gitea error answer is `{"message": …, "url": …}` with no id or number.
fn json(text: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    match v["message"].as_str() {
        Some(msg) if v.get("id").is_none() && v.get("number").is_none() => Err(msg.to_owned()),
        _ => Ok(v),
    }
}

fn api(slug: &Slug) -> Result<Api<'_>, String> {
    Ok(Api { slug, login: login(slug)?.0 })
}

/// `GET /repos/{owner}/{repo}`: (default branch, merge style).
pub fn parse_repo(v: &Value) -> (Option<String>, Merge) {
    let allowed = |k: &str| v[k].as_bool().unwrap_or(true);
    let merge = match v["default_merge_style"].as_str() {
        Some("squash") if allowed("allow_squash_merge") => Merge::Squash,
        Some("rebase" | "rebase-merge" | "fast-forward-only") if allowed("allow_rebase") => Merge::Rebase,
        _ if allowed("allow_merge_commits") => Merge::Merge,
        _ if allowed("allow_squash_merge") => Merge::Squash,
        _ => Merge::Rebase,
    };
    (v["default_branch"].as_str().map(str::to_owned), merge)
}

/// `GET /repos/{owner}/{repo}/pulls`: the branch's newest pull request, preferring one from this
/// repository's owner over a fork's branch with the same name.
pub fn parse_pulls(v: &Value, branch: &str, owner: &str) -> Option<Pr> {
    let all: Vec<&Value> = list(v).iter().filter(|p| p["head"]["ref"].as_str() == Some(branch)).collect();
    let n = all
        .iter()
        .find(|p| p["head"]["repo"]["owner"]["login"].as_str().is_some_and(|l| l.eq_ignore_ascii_case(owner)))
        .or(all.first())?;
    let title = s(&n["title"]);
    let draft = n["draft"].as_bool() == Some(true) || title.starts_with("WIP:") || title.starts_with("[WIP]");
    let state = match (n["merged"].as_bool(), n["state"].as_str()) {
        (Some(true), _) => PrState::Merged,
        (_, Some("closed")) => PrState::Closed,
        _ if draft => PrState::Draft,
        _ => PrState::Open,
    };
    Some(Pr {
        number: n["number"].as_u64().unwrap_or_default(),
        title,
        url: s(&n["html_url"]),
        state,
        base: s(&n["base"]["ref"]),
        head_oid: s(&n["head"]["sha"]),
        review: None,
        checks: Vec::new(),
        threads: Vec::new(),
    })
}

/// `GET /repos/{owner}/{repo}/commits/{ref}/status`: the commit statuses (Actions report here too).
pub fn parse_status(v: &Value) -> Vec<Check> {
    list(&v["statuses"])
        .iter()
        .map(|c| Check {
            name: s(&c["context"]),
            state: match c["status"].as_str() {
                Some("success" | "warning" | "skipped") => CheckState::Pass,
                Some("pending") => CheckState::Pending,
                _ => CheckState::Fail,
            },
            run: None,
            status: false,
        })
        .collect()
}

pub fn parse_issues(v: &Value) -> Vec<Issue> {
    let one = [v.clone()];
    let all = if v.is_array() { list(v) } else { &one };
    all.iter()
        .filter(|i| i["pull_request"].is_null())
        .filter_map(|i| {
            Some(Issue {
                number: i["number"].as_u64()?,
                title: s(&i["title"]),
                body: s(&i["body"]),
                url: s(&i["html_url"]),
                origin: Default::default(),
            })
        })
        .collect()
}

fn sha_ok(sha: &str) -> Result<(), String> {
    (!sha.is_empty() && sha.chars().all(|c| c.is_ascii_hexdigit()))
        .then_some(())
        .ok_or_else(|| tr("github.failed").to_owned())
}

pub fn fetch_status(slug: &Slug, branch: &str) -> Result<Status, String> {
    let api = api(slug)?;
    let (default_branch, merge) = parse_repo(&api.call("GET", "", &[])?);
    let pulls = api.call("GET", "/pulls?state=all&sort=recentupdate&limit=50", &[])?;
    let mut pr = parse_pulls(&pulls, branch, &slug.owner);
    if let Some(pr) = &mut pr
        && sha_ok(&pr.head_oid).is_ok()
    {
        pr.checks = parse_status(&api.call("GET", &format!("/commits/{}/status", pr.head_oid), &[])?);
    }
    Ok(Status { default_branch, merge, pr })
}

pub fn checks(slug: &Slug, sha: &str) -> Result<Vec<Check>, String> {
    sha_ok(sha)?;
    Ok(parse_status(&api(slug)?.call("GET", &format!("/commits/{sha}/status"), &[])?))
}

pub fn list_issues(slug: &Slug, mine: bool, search: &str) -> Result<Vec<Issue>, String> {
    let (login, user) = login(slug)?;
    let api = Api { slug, login };
    let mut path = "/issues?state=open&type=issues&limit=50".to_owned();
    if mine {
        if user.is_empty() {
            return Err(tr_args("github.no_cli", &[("cli", &"tea")]));
        }
        path.push_str(&format!("&assigned_by={}", encode(&user, b"")));
    }
    if !search.is_empty() {
        path.push_str(&format!("&q={}", encode(search, b"")));
    }
    Ok(parse_issues(&api.call("GET", &path, &[])?))
}

pub fn view_issue(slug: &Slug, number: u64) -> Result<Issue, String> {
    parse_issues(&api(slug)?.call("GET", &format!("/issues/{number}"), &[])?)
        .pop()
        .ok_or_else(|| tr("github.failed").to_owned())
}

/// Opens the pull request (`WIP: ` marks a draft). Returns its URL.
pub fn create_pr(slug: &Slug, head: &str, base: &str, title: &str, body: &str, draft: bool) -> Result<String, String> {
    let fields = [
        format!("head={head}"),
        format!("base={base}"),
        format!("title={}{title}", if draft { "WIP: " } else { "" }),
        format!("body={body}"),
    ];
    Ok(s(&api(slug)?.call("POST", "/pulls", &fields)?["html_url"]))
}

/// Merges only if the head is still `head_oid`.
pub fn merge_pr(slug: &Slug, number: u64, method: Merge, head_oid: &str) -> Result<String, String> {
    let style = match method {
        Merge::Squash => "squash",
        Merge::Merge => "merge",
        Merge::Rebase => "rebase",
    };
    let mut fields = vec![format!("Do={style}")];
    if !head_oid.is_empty() {
        fields.push(format!("head_commit_id={head_oid}"));
    }
    api(slug)?.call("POST", &format!("/pulls/{number}/merge"), &fields)?;
    Ok(format!("#{number}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let path = format!("{}/tests/fixtures/gitea/{name}", env!("CARGO_MANIFEST_DIR"));
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn picks_the_login_for_the_host() {
        let text = std::fs::read_to_string(format!("{}/tests/fixtures/gitea/logins.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert_eq!(parse_logins(&text, "gitea.example.com"), Some(("work".into(), "kim".into())));
        assert_eq!(parse_logins(&text, "codeberg.org"), Some(("codeberg".into(), "kim-lee".into())));
        // By SSH host when it differs from the web host.
        assert_eq!(parse_logins(&text, "ssh.forge.example.com").map(|l| l.0), Some("forge".into()));
        assert_eq!(parse_logins(&text, "other.example.com"), None);
        assert_eq!(parse_logins("not json", "gitea.example.com"), None);
    }

    #[test]
    fn merge_style_falls_back_to_an_allowed_one() {
        let merge = |v: Value| parse_repo(&v).1;
        assert_eq!(merge(serde_json::json!({"default_merge_style": "rebase-merge"})), Merge::Rebase);
        assert_eq!(merge(serde_json::json!({"default_merge_style": "merge"})), Merge::Merge);
        // The default style is turned off: merge commits, then squash, then rebase.
        assert_eq!(merge(serde_json::json!({"default_merge_style": "squash", "allow_squash_merge": false})), Merge::Merge);
        assert_eq!(merge(serde_json::json!({"default_merge_style": "rebase", "allow_rebase": false, "allow_merge_commits": false})), Merge::Squash);
        assert_eq!(
            merge(serde_json::json!({"allow_merge_commits": false, "allow_squash_merge": false})),
            Merge::Rebase
        );
        assert_eq!(parse_repo(&serde_json::json!({})).0, None);
    }

    #[test]
    fn pull_request_states() {
        let pulls = |n: Value| {
            let mut p = serde_json::json!({"number": 5, "head": {"ref": "b"}});
            p.as_object_mut().unwrap().extend(n.as_object().unwrap().clone());
            parse_pulls(&Value::Array(vec![p]), "b", "acme").unwrap()
        };
        assert_eq!(pulls(serde_json::json!({"merged": true, "state": "closed"})).state, PrState::Merged);
        assert_eq!(pulls(serde_json::json!({"state": "closed"})).state, PrState::Closed);
        assert_eq!(pulls(serde_json::json!({"title": "[WIP] x", "state": "open"})).state, PrState::Draft);
        assert_eq!(pulls(serde_json::json!({"draft": true})).state, PrState::Draft);
        // No owner match: the first pull request of the branch.
        assert_eq!(pulls(serde_json::json!({"title": "x"})).number, 5);
    }

    #[test]
    fn helpers_for_hosts_and_commits() {
        assert_eq!(url_host("https://kim@gitea.example.com:3000/x"), "gitea.example.com");
        assert_eq!(url_host("ssh.example.com"), "ssh.example.com");
        assert!(sha_ok("abc123").is_ok());
        for bad in ["", "HEAD", "abc;x"] {
            assert_eq!(sha_ok(bad).unwrap_err(), tr("github.failed"));
        }
        // An answer that carries an id or number is data even with a message field.
        assert!(json(r#"{"message": "x", "number": 3}"#).is_ok());
        assert!(json("nope").is_err());
        let one = parse_issues(&serde_json::json!({"number": 9, "title": "t"}));
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn parses_tea_api_answers() {
        assert_eq!(parse_repo(&fixture("repo.json")), (Some("main".into()), Merge::Squash));
        let pr = parse_pulls(&fixture("pulls.json"), "fix-login", "acme").unwrap();
        assert_eq!((pr.number, pr.state, pr.base.as_str(), pr.head_oid.as_str()), (12, PrState::Open, "main", "8888888888888888888888888888888888888888"));
        assert_eq!(pr.url, "https://gitea.example.com/acme/demo/pulls/12");
        assert_eq!(parse_pulls(&fixture("pulls.json"), "wip", "acme").unwrap().state, PrState::Draft);
        assert_eq!(parse_pulls(&fixture("pulls.json"), "none", "acme"), None);

        let checks = parse_status(&fixture("status.json"));
        assert_eq!(checks.iter().map(|c| c.state).collect::<Vec<_>>(), vec![CheckState::Pass, CheckState::Fail, CheckState::Pending]);
        assert_eq!(checks[1].name, "ci / test (push)");

        let issues = parse_issues(&fixture("issues.json"));
        assert_eq!(issues.len(), 2, "pull requests are not issues");
        assert_eq!((issues[0].number, issues[0].url.as_str()), (7, "https://gitea.example.com/acme/demo/issues/7"));
        assert!(json(r#"{"message":"repository does not exist","url":"https://gitea.example.com/api/swagger"}"#).unwrap_err().contains("does not exist"));
    }

    fn slug() -> Slug {
        Slug {
            kind: crate::forge::Kind::Gitea,
            host: "gitea.example.com".into(),
            web: "https://gitea.example.com".into(),
            owner: "acme".into(),
            name: "demo".into(),
        }
    }

    fn rule(has: &[&str], out: &str) -> Value {
        serde_json::json!({"cli": "tea", "has": has, "out": out})
    }

    fn fixture_text(name: &str) -> String {
        fixture(name).to_string()
    }

    #[test]
    fn every_call_goes_through_tea_with_the_host_login() {
        const REPO: &str = "/api/v1/repos/acme/demo";
        let fake = crate::app::test_ui::FakeCli::new(
            "gitea",
            serde_json::json!({"rules": [
                rule(&["logins", "list"], &fixture_text("logins.json")),
                rule(&[&format!("{REPO}/pulls?state=all&sort=recentupdate&limit=50")], &fixture_text("pulls.json")),
                rule(&[&format!("{REPO}/commits/8888888888888888888888888888888888888888/status")], &fixture_text("status.json")),
                rule(&[&format!("{REPO}/issues?state=open&type=issues&limit=50&assigned_by=kim&q=login")], &fixture_text("issues.json")),
                rule(&[&format!("{REPO}/issues/7")], r#"{"number": 7, "title": "Login fails"}"#),
                rule(&["POST", &format!("{REPO}/pulls")], r#"{"number": 14, "html_url": "https://gitea.example.com/acme/demo/pulls/14"}"#),
                rule(&["POST", &format!("{REPO}/pulls/12/merge")], ""),
                rule(&[REPO], &fixture_text("repo.json")),
            ]}),
        );
        let slug = slug();
        let status = fetch_status(&slug, "fix-login").unwrap();
        assert_eq!((status.default_branch.as_deref(), status.merge), (Some("main"), Merge::Squash));
        let pr = status.pr.unwrap();
        assert_eq!((pr.number, pr.checks.len()), (12, 3));
        assert_eq!(checks(&slug, "8888888888888888888888888888888888888888").unwrap().len(), 3);
        assert_eq!(checks(&slug, "HEAD").unwrap_err(), tr("github.failed"));
        assert_eq!(list_issues(&slug, true, "login").unwrap().len(), 2);
        assert_eq!(view_issue(&slug, 7).unwrap().title, "Login fails");
        let url = create_pr(&slug, "fix-login", "main", "Fix", "body", true).unwrap();
        assert!(url.ends_with("/pulls/14"));
        assert_eq!(merge_pr(&slug, 12, Merge::Squash, "abc").unwrap(), "#12");
        // Every call names the login picked for the host.
        let api = fake.calls_with("tea", &["api"]);
        assert!(api.iter().all(|a| a.windows(2).any(|w| w == ["-l", "work"])), "{api:?}");
        assert_eq!(fake.calls_with("tea", &["title=WIP: Fix"]).len(), 1);
        assert_eq!(fake.calls_with("tea", &["Do=squash", "head_commit_id=abc"]).len(), 1);
        // An error answer from the server is the call's error.
        fake.script(serde_json::json!({"rules": [
            rule(&["logins", "list"], &fixture_text("logins.json")),
            rule(&[REPO], r#"{"message": "repository does not exist"}"#),
        ]}));
        assert_eq!(fetch_status(&slug, "x").err().as_deref(), Some("repository does not exist"));
    }

    #[test]
    fn a_host_without_a_tea_login_asks_for_one() {
        let _fake = crate::app::test_ui::FakeCli::new(
            "gitea-nologin",
            serde_json::json!({"rules": [rule(&["logins", "list"], r#"[{"name": "-x", "url": "https://gitea.example.com", "user": ""}]"#)]}),
        );
        let missing = tr_args("github.no_cli", &[("cli", &"tea")]);
        assert_eq!(fetch_status(&slug(), "x").err(), Some(missing.clone()));
        assert_eq!(list_issues(&slug(), false, "").err(), Some(missing));
    }
}
