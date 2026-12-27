//! `cozzle browser read <url>...`: several pages as Markdown in one call. It only sends commands the caller could
//! send itself, one after the other, so each one is checked as usual. The tab it opens is closed at the end.

use serde_json::Value;

use crate::cli_usage::Args;

const USAGE: &str = "browser read <url>... [--main] [--links inline|list|none] [--max 8000] [--session <name>] [--timeout <ms>]  (up to 10 pages)";
const MAX_PAGES: usize = 10;
/// Characters of each page, unless `--max` says otherwise.
const PAGE_TEXT: &str = "8000";
/// How long a page may go on changing after its load before it is read as it is, in ms.
const SETTLE: &str = "3000";

/// The text of the pages, or an error when none could be read. `send` runs one command in the app.
pub fn run(args: &Args, mut send: impl FnMut(&[String]) -> Result<Value, String>) -> Result<String, String> {
    let urls = args.words.get(2..).unwrap_or_default();
    let has_target = args.has("--tab") || args.has("--name");
    if urls.is_empty() || MAX_PAGES < urls.len() || has_target {
        return Err(USAGE.into());
    }
    let option = |name: &str| args.flags.get(name).map(|value| [name.to_owned(), value.clone()]).into_iter().flatten();
    let session: Vec<String> = option("--session").collect();
    let opening: Vec<String> = option("--session").chain(option("--timeout")).collect();
    let main = args.has("--main").then(|| "--main".to_owned());
    let reading: Vec<String> = option("--links").chain(main).collect();
    let max = args.flags.get("--max").map_or(PAGE_TEXT, String::as_str);

    // A name of its own finds the tab again when the first page fails to open.
    let name = format!("read-{}", std::process::id());
    let id_in = |answer: &Value| answer["tab"].as_u64().map(|id| id.to_string());
    let mut tab: Option<String> = None;
    let mut parts = Vec::new();
    let mut is_any_read = false;
    for url in urls {
        let opened = match &tab {
            Some(id) => send(&line(&["browser", "open", url, "--tab", id], &opening)),
            None => send(&line(&["browser", "open", url, "--new", "--name", &name], &opening)),
        };
        if tab.is_none() {
            tab = opened.as_ref().ok().and_then(id_in);
        }
        if tab.is_none() {
            tab = send(&line(&["browser", "info", "--name", &name], &session)).ok().as_ref().and_then(id_in);
        }
        let page = opened.and_then(|_| {
            let id = tab.as_deref().ok_or("the app named no tab")?;
            // A page that never rests is read as it is.
            send(&line(&["browser", "wait", "--stable", "--tab", id, "--timeout", SETTLE], &[])).ok();
            send(&line(&["browser", "markdown", "--tab", id, "--max", max], &reading))
        });
        parts.push(match page {
            Ok(Value::String(text)) => {
                is_any_read = true;
                text
            }
            Ok(other) => format!("not read: {url}: {other}"),
            Err(error) => format!("not read: {url}: {error}"),
        });
    }
    if let Some(id) = &tab
        && let Err(error) = send(&line(&["tab", "close", id], &[]))
    {
        parts.push(format!("tab {id} is still open: {error}"));
    }
    let out = parts.join("\n\n");
    if is_any_read { Ok(out) } else { Err(out) }
}

fn line(words: &[&str], more: &[String]) -> Vec<String> {
    words.iter().map(|w| (*w).to_owned()).chain(more.iter().cloned()).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Args, run};

    fn read(command: &str, app: impl Fn(&str) -> Result<Value, String>) -> (Result<String, String>, Vec<String>) {
        let args = Args::parse(&command.split(' ').map(str::to_owned).collect::<Vec<_>>());
        let mut sent = Vec::new();
        let out = run(&args, |line| {
            sent.push(line.join(" ").replace(&format!("read-{}", std::process::id()), "NAME"));
            app(sent.last().expect("just added"))
        });
        (out, sent)
    }

    #[test]
    fn pages_share_one_tab_that_is_closed() {
        let (out, sent) = read("browser read https://a.test https://b.test --main --session qa", |line| match line {
            l if l.starts_with("browser open https://b.test") => Err("refused".into()),
            l if l.starts_with("browser open") => Ok(json!({ "tab": 7, "ok": true })),
            l if l.starts_with("browser markdown") => Ok(json!("page a")),
            _ => Ok(Value::Null),
        });
        assert_eq!(out.unwrap(), "page a\n\nnot read: https://b.test: refused");
        assert_eq!(sent, [
            "browser open https://a.test --new --name NAME --session qa",
            "browser wait --stable --tab 7 --timeout 3000",
            "browser markdown --tab 7 --max 8000 --main",
            "browser open https://b.test --tab 7 --session qa",
            "tab close 7",
        ]);
    }

    /// A first page that fails still leaves a tab behind, which must be found and closed.
    #[test]
    fn a_failed_first_page_leaves_no_tab() {
        let (out, sent) = read("browser read https://gone.test", |line| match line {
            l if l.starts_with("browser open") => Err("no such host".into()),
            l if l.starts_with("browser info") => Ok(json!({ "tab": 9 })),
            _ => Ok(Value::Null),
        });
        assert_eq!(out.unwrap_err(), "not read: https://gone.test: no such host");
        assert_eq!(sent.last().unwrap(), "tab close 9");
    }

    #[test]
    fn wrong_lines_open_nothing() {
        let many = format!("browser read{}", " https://a.test".repeat(11));
        for wrong in ["browser read", "browser read https://a.test --tab 3", &many] {
            let (out, sent) = read(wrong, |_| Ok(Value::Null));
            assert!(out.is_err() && sent.is_empty(), "{wrong}");
        }
    }
}
