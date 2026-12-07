//! GitLab merge requests, pipeline jobs and issues through the user's own `glab` (gitlab.com or the
//! self-hosted host it is signed in to). Every call is `glab api --hostname <host>` on the REST API
//! with the project path in the URL, run from a neutral folder like `gh`.
//!
//! A refresh is four small requests (project, merge requests of the branch, commit statuses,
//! discussions); a checks poll is one.

use serde_json::Value;

use crate::forge::encode;
use crate::github::{Check, CheckState, Issue, Merge, Pr, PrState, Slug, Status, Thread};
use crate::i18n::tr;

fn api(slug: &Slug, args: &[&str]) -> Result<String, String> {
    let mut all = vec!["api", "--hostname", &slug.host];
    all.extend(args);
    crate::github::run("glab", &all, None)
}

/// `projects/group%2Fsub%2Frepo`.
fn project(slug: &Slug) -> String {
    format!("projects/{}", encode(&format!("{}/{}", slug.owner, slug.name), b""))
}

fn json(text: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    match v["message"].as_str().or(v["error"].as_str()) {
        Some(msg) if v.get("id").is_none() => Err(msg.to_owned()),
        _ => Ok(v),
    }
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// `GET projects/:id`: (project id, default branch, merge method).
pub fn parse_project(text: &str) -> Result<(u64, Option<String>, Merge), String> {
    let v = json(text)?;
    let id = v["id"].as_u64().ok_or_else(|| tr("github.no_repo").to_owned())?;
    let merge = match (v["squash_option"].as_str(), v["merge_method"].as_str()) {
        (Some("always" | "default_on"), _) => Merge::Squash,
        (_, Some("rebase_merge" | "ff")) => Merge::Rebase,
        _ => Merge::Merge,
    };
    Ok((id, v["default_branch"].as_str().map(str::to_owned), merge))
}

/// `GET projects/:id/merge_requests?source_branch=`: the newest from this project (not a fork),
/// without checks and threads.
pub fn parse_merge_requests(text: &str, project: u64) -> Result<Option<Pr>, String> {
    let v = json(text)?;
    let all = list(&v);
    let Some(n) = all.iter().find(|m| m["source_project_id"].as_u64() == Some(project)).or(all.first()) else {
        return Ok(None);
    };
    let state = match (n["state"].as_str(), n["draft"].as_bool()) {
        (Some("merged"), _) => PrState::Merged,
        (Some("closed" | "locked"), _) => PrState::Closed,
        (_, Some(true)) => PrState::Draft,
        _ => PrState::Open,
    };
    let review = match n["detailed_merge_status"].as_str() {
        Some("not_approved") => Some("REVIEW_REQUIRED".to_owned()),
        Some("requested_changes") => Some("CHANGES_REQUESTED".to_owned()),
        _ => None,
    };
    Ok(Some(Pr {
        number: n["iid"].as_u64().unwrap_or_default(),
        title: s(&n["title"]),
        url: s(&n["web_url"]),
        state,
        base: s(&n["target_branch"]),
        head_oid: s(&n["sha"]),
        review,
        checks: Vec::new(),
        threads: Vec::new(),
    }))
}

/// `GET projects/:id/repository/commits/:sha/statuses`: pipeline jobs and external statuses. The job
/// id (for its log) comes from the `/-/jobs/<id>` link, so an external status never names one.
pub fn parse_statuses(text: &str) -> Result<Vec<Check>, String> {
    let v = json(text)?;
    Ok(list(&v)
        .iter()
        .map(|c| {
            let state = match c["status"].as_str().unwrap_or_default() {
                "success" | "skipped" | "manual" => CheckState::Pass,
                "failed" if c["allow_failure"].as_bool() == Some(true) => CheckState::Pass,
                "failed" | "canceled" => CheckState::Fail,
                _ => CheckState::Pending,
            };
            let url = s(&c["target_url"]);
            let run = url
                .split("/-/jobs/")
                .nth(1)
                .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
            Check { name: s(&c["name"]), state, run, status: false }
        })
        .collect())
}

/// `GET projects/:id/merge_requests/:iid/discussions`: the unresolved resolvable threads.
pub fn parse_discussions(text: &str) -> Result<Vec<Thread>, String> {
    let v = json(text)?;
    Ok(list(&v)
        .iter()
        .filter_map(|d| {
            let notes = list(&d["notes"]);
            let first = notes.first()?;
            (first["resolvable"].as_bool() == Some(true) && first["resolved"].as_bool() != Some(true))
                .then_some(())?;
            let pos = &first["position"];
            let new_line = pos["new_line"].as_u64();
            let line = new_line.or(pos["old_line"].as_u64()).map(|n| n as usize);
            let path = pos["new_path"].as_str().or(pos["old_path"].as_str()).unwrap_or_default();
            Some(Thread {
                path: path.to_owned(),
                line,
                left: new_line.is_none() && line.is_some(),
                comments: notes
                    .iter()
                    .filter(|n| n["system"].as_bool() != Some(true))
                    .map(|n| (s(&n["author"]["username"]), s(&n["body"])))
                    .collect(),
            })
        })
        .collect())
}

/// Issues (`iid`, `description`, `web_url`).
pub fn parse_issues(text: &str) -> Result<Vec<Issue>, String> {
    let v = json(text)?;
    let one = [v.clone()];
    let all = if v.is_array() { list(&v) } else { &one };
    Ok(all
        .iter()
        .filter_map(|i| {
            Some(Issue {
                number: i["iid"].as_u64()?,
                title: s(&i["title"]),
                body: s(&i["description"]),
                url: s(&i["web_url"]),
                origin: Default::default(),
            })
        })
        .collect())
}

pub fn fetch_status(slug: &Slug, branch: &str) -> Result<Status, String> {
    let p = project(slug);
    let (id, default_branch, merge) = parse_project(&api(slug, &[&p])?)?;
    let mrs = format!(
        "{p}/merge_requests?source_branch={}&order_by=created_at&sort=desc&per_page=5",
        encode(branch, b"")
    );
    let mut pr = parse_merge_requests(&api(slug, &[&mrs])?, id)?;
    if let Some(pr) = &mut pr {
        if !pr.head_oid.is_empty() {
            pr.checks = checks(slug, &pr.head_oid)?;
        }
        let threads = format!("{p}/merge_requests/{}/discussions?per_page=100", pr.number);
        pr.threads = parse_discussions(&api(slug, &[&threads])?)?;
    }
    Ok(Status { default_branch, merge, pr })
}

pub fn checks(slug: &Slug, sha: &str) -> Result<Vec<Check>, String> {
    if sha.is_empty() || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(tr("github.failed").to_owned());
    }
    let path = format!("{}/repository/commits/{sha}/statuses?per_page=100", project(slug));
    parse_statuses(&api(slug, &[&path])?)
}

/// A job's log without the collapsible section markers (`section_start:…\r`).
pub fn clean_trace(text: &str) -> String {
    text.lines()
        .map(|l| crate::github::strip_ansi(l.rsplit('\r').next().unwrap_or(l)))
        .filter(|l| !l.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn job_log(slug: &Slug, job: u64) -> Result<String, String> {
    let path = format!("{}/jobs/{job}/trace", project(slug));
    api(slug, &[&path]).map(|t| clean_trace(&t))
}

pub fn list_issues(slug: &Slug, mine: bool, search: &str) -> Result<Vec<Issue>, String> {
    let mut path = format!(
        "{}/issues?state=opened&per_page=50&scope={}",
        project(slug),
        if mine { "assigned_to_me" } else { "all" }
    );
    if !search.is_empty() {
        path.push_str(&format!("&search={}", encode(search, b"")));
    }
    parse_issues(&api(slug, &[&path])?)
}

pub fn view_issue(slug: &Slug, number: u64) -> Result<Issue, String> {
    let path = format!("{}/issues/{number}", project(slug));
    parse_issues(&api(slug, &[&path])?)?
        .pop()
        .ok_or_else(|| tr("github.failed").to_owned())
}

/// Opens the merge request. Returns its URL. `-f` sends each value as a plain string.
pub fn create_mr(slug: &Slug, head: &str, base: &str, title: &str, body: &str, draft: bool) -> Result<String, String> {
    let path = format!("{}/merge_requests", project(slug));
    let fields = [
        format!("source_branch={head}"),
        format!("target_branch={base}"),
        format!("title={}{title}", if draft { "Draft: " } else { "" }),
        format!("description={body}"),
    ];
    let mut args = vec!["-X", "POST", &path];
    for f in &fields {
        args.extend(["-f", f]);
    }
    Ok(s(&json(&api(slug, &args)?)?["web_url"]))
}

/// Merges only if the head is still `head_oid` (`sha`), squashing for `Merge::Squash`.
pub fn merge_mr(slug: &Slug, number: u64, method: Merge, head_oid: &str) -> Result<String, String> {
    let path = format!("{}/merge_requests/{number}/merge", project(slug));
    let sha = format!("sha={head_oid}");
    let mut args = vec!["-X", "PUT", &path];
    if !head_oid.is_empty() {
        args.extend(["-f", &sha]);
    }
    if method == Merge::Squash {
        args.extend(["-F", "squash=true"]);
    }
    let v = json(&api(slug, &args)?)?;
    Ok(format!("!{number} {}", s(&v["state"])))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = include_str!("../tests/fixtures/gitlab/project.json");
    const MRS: &str = include_str!("../tests/fixtures/gitlab/merge_requests.json");
    const STATUSES: &str = include_str!("../tests/fixtures/gitlab/statuses.json");
    const DISCUSSIONS: &str = include_str!("../tests/fixtures/gitlab/discussions.json");
    const ISSUES: &str = include_str!("../tests/fixtures/gitlab/issues.json");

    #[test]
    fn parses_glab_answers() {
        let (id, default, merge) = parse_project(PROJECT).unwrap();
        assert_eq!((id, default.as_deref(), merge), (3, Some("main"), Merge::Squash));
        assert!(parse_project(r#"{"message":"404 Project Not Found"}"#).unwrap_err().contains("404"));

        // The fork's merge request from a branch with the same name is skipped.
        let pr = parse_merge_requests(MRS, 3).unwrap().unwrap();
        assert_eq!((pr.number, pr.state, pr.base.as_str()), (12, PrState::Open, "main"));
        assert_eq!(pr.url, "https://gitlab.example.com/group/sub/app/-/merge_requests/12");
        assert_eq!(pr.review.as_deref(), Some("REVIEW_REQUIRED"));
        assert_eq!(parse_merge_requests("[]", 3).unwrap(), None);

        let checks = parse_statuses(STATUSES).unwrap();
        let states: Vec<_> = checks.iter().map(|c| c.state).collect();
        assert_eq!(states, vec![CheckState::Pass, CheckState::Fail, CheckState::Pending, CheckState::Pass, CheckState::Fail]);
        assert_eq!(checks[1].run, Some(8002));
        assert_eq!(checks[4].run, None, "an external status has no job log");

        let threads = parse_discussions(DISCUSSIONS).unwrap();
        assert_eq!(threads.len(), 2);
        assert_eq!((threads[0].path.as_str(), threads[0].line, threads[0].left), ("src/lib.rs", Some(12), false));
        assert_eq!(threads[0].comments, vec![("reviewer".to_owned(), "Handle the None case.".to_owned())]);
        assert_eq!((threads[1].line, threads[1].left), (Some(4), true));

        let issues = parse_issues(ISSUES).unwrap();
        assert_eq!((issues[0].number, issues[0].body.as_str()), (7, "Login fails after the redirect."));
        let one = parse_issues(&serde_json::to_string(&serde_json::from_str::<Value>(ISSUES).unwrap()[0]).unwrap()).unwrap();
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn picks_the_project_merge_method() {
        let merge = |v: Value| parse_project(&v.to_string()).unwrap().2;
        assert_eq!(merge(serde_json::json!({"id": 1, "squash_option": "default_on"})), Merge::Squash);
        assert_eq!(merge(serde_json::json!({"id": 1, "merge_method": "ff"})), Merge::Rebase);
        assert_eq!(merge(serde_json::json!({"id": 1, "merge_method": "rebase_merge"})), Merge::Rebase);
        assert_eq!(merge(serde_json::json!({"id": 1, "merge_method": "merge"})), Merge::Merge);
        // An answer without a project id is no project.
        assert_eq!(parse_project("{}").unwrap_err(), tr("github.no_repo"));
        assert!(parse_project(r#"{"error":"insufficient_scope"}"#).unwrap_err().contains("insufficient_scope"));
        assert!(parse_project("<html>").is_err());
    }

    #[test]
    fn reads_merge_request_states_and_reviews() {
        let mr = |fields: Value| {
            let mut n = serde_json::json!({"iid": 4, "source_project_id": 3});
            n.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
            parse_merge_requests(&Value::Array(vec![n]).to_string(), 3).unwrap().unwrap()
        };
        assert_eq!(mr(serde_json::json!({"state": "merged", "draft": true})).state, PrState::Merged);
        assert_eq!(mr(serde_json::json!({"state": "locked"})).state, PrState::Closed);
        assert_eq!(mr(serde_json::json!({"state": "opened", "draft": true})).state, PrState::Draft);
        let changes = mr(serde_json::json!({"state": "opened", "detailed_merge_status": "requested_changes"}));
        assert_eq!((changes.state, changes.review.as_deref()), (PrState::Open, Some("CHANGES_REQUESTED")));
        assert_eq!(mr(serde_json::json!({"detailed_merge_status": "mergeable"})).review, None);
    }

    #[test]
    fn allowed_failures_do_not_fail_the_checks() {
        let text = r#"[
            {"name": "lint", "status": "failed", "allow_failure": true},
            {"name": "test", "status": "canceled", "target_url": "https://gitlab.example.com/g/a/-/jobs/91?x=1"},
            {"name": "deploy", "status": "manual"},
            {"name": "build", "status": "running"}
        ]"#;
        let checks = parse_statuses(text).unwrap();
        let states: Vec<_> = checks.iter().map(|c| (c.state, c.run)).collect();
        assert_eq!(
            states,
            [(CheckState::Pass, None), (CheckState::Fail, Some(91)), (CheckState::Pass, None), (CheckState::Pending, None)]
        );
    }

    #[test]
    fn skips_resolved_and_general_discussions() {
        let text = r#"[
            {"notes": [{"resolvable": true, "resolved": true, "position": {"new_path": "a.rs", "new_line": 1}}]},
            {"notes": [{"resolvable": false, "body": "Looks good"}]},
            {"notes": []},
            {"notes": [
                {"resolvable": true, "resolved": false, "author": {"username": "kim"}, "body": "Rename this",
                 "position": {"old_path": "old.rs", "new_path": null}},
                {"system": true, "body": "changed the description"},
                {"author": {"username": "lee"}, "body": "Agreed"}
            ]}
        ]"#;
        let threads = parse_discussions(text).unwrap();
        assert_eq!(threads.len(), 1);
        // A comment on the file without a line.
        assert_eq!((threads[0].path.as_str(), threads[0].line, threads[0].left), ("old.rs", None, false));
        assert_eq!(
            threads[0].comments,
            [("kim".to_owned(), "Rename this".to_owned()), ("lee".to_owned(), "Agreed".to_owned())]
        );
    }

    #[test]
    fn cleans_job_traces() {
        let raw = "\u{1b}[0Ksection_start:1700000000:step_script\r\u{1b}[0K\u{1b}[0K\u{1b}[36;1mExecuting step\u{1b}[0;m\nerror: test failed\r\n\nsection_end:1700000001:step_script\r\u{1b}[0K\n";
        let t = crate::github::trim_log(&clean_trace(raw), 10);
        assert_eq!(t, "Executing step\nerror: test failed\n");
    }

    #[test]
    fn encodes_project_paths() {
        let slug = crate::forge::parse_remote_with("git@gitlab.com:group/sub/app.git", &Default::default()).unwrap();
        assert_eq!(project(&slug), "projects/group%2Fsub%2Fapp");
    }

    fn slug() -> Slug {
        Slug {
            kind: crate::forge::Kind::GitLab,
            host: "gitlab.example.com".into(),
            web: "https://gitlab.example.com".into(),
            owner: "group/sub".into(),
            name: "app".into(),
        }
    }

    fn rule(has: &[&str], out: &str) -> Value {
        serde_json::json!({"cli": "glab", "has": has, "out": out})
    }

    #[test]
    fn every_call_goes_through_glab_on_the_remote_host() {
        const P: &str = "projects/group%2Fsub%2Fapp";
        let sha = "8888888888888888888888888888888888888888";
        let fake = crate::app::test_ui::FakeCli::new(
            "gitlab",
            serde_json::json!({"rules": [
                rule(&[&format!("{P}/merge_requests?source_branch=fix-login&order_by=created_at&sort=desc&per_page=5")], MRS),
                rule(&[&format!("{P}/repository/commits/{sha}/statuses?per_page=100")], STATUSES),
                rule(&[&format!("{P}/merge_requests/12/discussions?per_page=100")], DISCUSSIONS),
                rule(&[&format!("{P}/jobs/8002/trace")], "section_start:1:x\r\u{1b}[31mboom\u{1b}[0m\n\n"),
                rule(&[&format!("{P}/issues?state=opened&per_page=50&scope=assigned_to_me&search=login")], ISSUES),
                rule(&[&format!("{P}/issues/7")], r#"{"iid": 7, "title": "Login fails"}"#),
                rule(&["POST", &format!("{P}/merge_requests")], r#"{"id": 1, "web_url": "https://gitlab.example.com/group/sub/app/-/merge_requests/13"}"#),
                rule(&["PUT", &format!("{P}/merge_requests/12/merge")], r#"{"id": 1, "state": "merged"}"#),
                rule(&[P], PROJECT),
            ]}),
        );
        let slug = slug();
        let status = fetch_status(&slug, "fix-login").unwrap();
        let pr = status.pr.unwrap();
        assert_eq!((pr.number, pr.checks.len(), pr.threads.len()), (12, 5, 2));
        assert_eq!(checks(&slug, "nope!").unwrap_err(), tr("github.failed"));
        assert_eq!(job_log(&slug, 8002).unwrap(), "boom");
        assert_eq!(list_issues(&slug, true, "login").unwrap()[0].number, 7);
        assert_eq!(view_issue(&slug, 7).unwrap().title, "Login fails");
        let url = create_mr(&slug, "fix-login", "main", "Fix", "body", true).unwrap();
        assert!(url.ends_with("/merge_requests/13"));
        assert_eq!(merge_mr(&slug, 12, Merge::Squash, sha).unwrap(), "!12 merged");
        let calls = fake.calls_with("glab", &["api"]);
        assert!(calls.iter().all(|a| a.windows(2).any(|w| w == ["--hostname", "gitlab.example.com"])));
        assert_eq!(fake.calls_with("glab", &["title=Draft: Fix"]).len(), 1);
        assert_eq!(fake.calls_with("glab", &["squash=true", &format!("sha={sha}")]).len(), 1);
        // A failed call is the CLI's own error.
        fake.script(serde_json::json!({"rules": [{"cli": "glab", "has": [], "err": "401 Unauthorized", "code": 1}]}));
        assert!(fetch_status(&slug, "fix-login").unwrap_err().contains("401"));
    }
}
