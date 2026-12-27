//! What a `cozzle` command line holds: splits it, answers `--help`, refuses options nothing reads.
//!
//! Shared by the `cozzle` command, which answers before it contacts the app, and by the app, which
//! also hears from older copies of the command.

use std::collections::HashMap;

/// Options followed by a value.
const VALUE_FLAGS: &[&str] = &[
    "--tab",
    "--kind",
    "--cwd",
    "--name",
    "--run",
    "--timeout",
    "--lines",
    "--max",
    "--limit",
    "--search",
    "--color",
    "--label",
    "--line",
    "--direction",
    "--repo",
    "--url",
    "--gone",
    "--selector",
    "--account",
    "--text",
    "--site",
    "--username",
    "--agent",
    "--prompt",
    "--count",
    "--until",
    "--pane",
    "--index",
    "--file",
    "--severity",
    "--session",
    "--scope",
    "--host",
    "--port",
    "--user",
    "--key",
    "--jump",
    "--message",
    "--mode",
    "--remote",
    "--at",
    "--with",
    "--title",
    "--body",
    "--base",
    "--if",
    "--include",
    "--exclude",
    "--new-username",
    "--note",
    "--container",
    "--sub",
    "--reason",
    "--window",
    "--ask",
    "--choices",
    "--links",
    "--from",
];

/// What `ssh add` and `ssh edit` change of a login. The secret comes on stdin only.
const SSH_LOGIN: &[&str] =
    &["--name", "--host", "--port", "--user", "--jump", "--key", "--agent-key", "--password-stdin"];

/// Options of each command. The longest entry that starts the command decides, and a command without an
/// entry takes none. `BROWSER` is added to every browser command.
const OPTIONS: &[(&str, &[&str])] = &[
    ("open", &["--line", "--focus"]),
    ("diagnostics", &["--file", "--severity"]),
    ("settings", &["--scope"]),
    // The CLI puts the rules it read on standard input in `--text`.
    ("agent rules set", &["--all", "--text"]),
    ("agent rules clear", &["--all"]),
    ("media set", &["--replace-for-good"]),
    ("media remove", &["--replace-for-good", "--drop-hdr"]),
    ("git", &["--repo"]),
    ("git log", &["--repo", "--limit"]),
    ("git stage", &["--repo", "--all"]),
    ("git unstage", &["--repo", "--all"]),
    ("git discard", &["--repo", "--all"]),
    ("git commit", &["--repo", "--message", "--amend"]),
    ("git pull", &["--repo", "--mode"]),
    ("git push", &["--repo", "--force"]),
    ("git push-ref", &["--repo", "--remote", "--tag"]),
    ("git switch", &["--repo", "--create", "--detach", "--track"]),
    ("git branch", &["--repo", "--at"]),
    ("git tag", &["--repo", "--at", "--annotate"]),
    ("git delete-branch", &["--repo", "--force", "--remote"]),
    ("git delete-tag", &["--repo", "--remote"]),
    ("git cherry-pick", &["--repo", "--mainline"]),
    ("git revert", &["--repo", "--mainline"]),
    ("git reset", &["--repo", "--mode"]),
    ("git reword", &["--repo", "--message"]),
    ("git squash", &["--repo", "--message"]),
    ("git resolve", &["--repo", "--with"]),
    ("files new", &["--folder"]),
    ("files replace", &["--regex", "--case", "--word", "--include", "--exclude"]),
    ("pr create", &["--title", "--body", "--base", "--draft"]),
    ("debug break", &["--if", "--off"]),
    ("agents", &["--sub"]),
    ("notifications list", &["--sub", "--no-sub"]),
    ("notifications read", &["--all"]),
    ("issue list", &["--mine", "--search"]),
    ("tab list", &["--reusable", "--kind", "--url", "--sub", "--no-sub"]),
    (
        "tab new",
        &["--cwd", "--name", "--run", "--split", "--new", "--focus", "--direction", "--container", "--sub", "--no-sub"],
    ),
    ("tab split", &["--direction"]),
    ("tab run", &["--keys"]),
    ("tab send", &["--enter", "--keys"]),
    ("tab read", &["--lines", "--scrollback", "--until", "--timeout"]),
    ("tab move", &["--pane", "--index", "--sub", "--no-sub"]),
    ("ssh open", &["--sftp", "--remote-workspace", "--focus"]),
    ("ssh get", &["--replace", "--keep-both"]),
    ("ssh put", &["--replace", "--keep-both"]),
    ("ssh add", SSH_LOGIN),
    ("ssh edit", SSH_LOGIN),
    ("workspace move", &["--index"]),
    ("worktree new", &["--run", "--focus", "--agent", "--prompt", "--count"]),
    ("worktree diff", &["--stat"]),
    ("worktree merge", &["--close-others", "--yes"]),
    ("worktree remove", &["--yes"]),
    ("browser open", &["--split", "--new", "--focus", "--direction"]),
    ("browser goto", &["--split", "--focus", "--direction"]),
    ("browser snapshot", &["--max", "--limit", "--visible"]),
    ("browser screenshot", &["--full", "--selector"]),
    ("browser text", &["--max"]),
    ("browser html", &["--max"]),
    ("browser markdown", &["--main", "--links", "--refs", "--max", "--from"]),
    ("browser find", &["--max"]),
    ("browser extract", &["--max"]),
    ("browser changes", &["--max"]),
    ("browser read", &["--main", "--links", "--max"]),
    ("browser call", &["--max"]),
    ("browser wait", &["--gone", "--url", "--network-idle", "--stable"]),
    ("browser ask", &["--until", "--url", "--gone", "--network-idle", "--done", "--cancel"]),
    ("browser dialog", &["--text"]),
    ("browser login", &["--account", "--submit"]),
    ("browser login save", &["--site", "--username", "--password-stdin", "--totp-secret-stdin"]),
    (
        "browser login edit",
        &["--site", "--username", "--new-username", "--note", "--password-stdin", "--totp-secret-stdin"],
    ),
    ("browser login delete", &["--site", "--username"]),
    ("browser login never", &["--site", "--off"]),
    ("browser otp", &["--account", "--submit"]),
    ("browser draw", &["--label", "--color", "--ask", "--choices"]),
    ("computer use", &["--reason", "--control"]),
    ("computer snapshot", &["--max", "--limit"]),
    ("computer text", &["--max"]),
    ("computer screenshot", &["--window"]),
    ("computer wait", &["--gone", "--timeout"]),
    ("computer ask", &["--until", "--gone", "--timeout", "--done", "--cancel"]),
    ("computer draw", &["--label", "--color", "--ask", "--choices", "--timeout", "--window"]),
    ("browser console", &["--errors", "--summary", "--clear"]),
    ("browser network", &["--failed", "--summary", "--clear"]),
];

/// Options every browser command takes.
const BROWSER: &[&str] = &["--tab", "--name", "--timeout", "--session"];
/// Browser commands that are not about one tab. `clear-data --session qa` would look like it clears only
/// that session, and clears them all.
const NO_SESSION: &[&str] = &["browser clear-data", "browser session", "browser engine"];

/// Commands whose next word is the user's text, so a single `help` there is text too.
const TEXT_FIRST: &[&str] =
    &["search", "notify", "debug eval", "debug watch", "debug unwatch", "browser type", "browser eval", "browser ask", "browser find", "computer type", "computer ask"];

/// Commands of three words.
const THIRD_WORD: &[(&str, &[&str])] = &[
    ("browser login", &["save", "edit", "delete", "never"]),
    ("browser extensions", &["install", "enable", "disable", "remove"]),
    ("browser session", &["delete"]),
    ("browser engine", &["status", "use", "install", "remove"]),
    ("agent rules", &["set", "clear"]),
    ("workspace sub", &["list", "new", "rename", "remove", "select", "fold", "unfold"]),
];

/// Commands that take text which may start with one dash (`browser fill #n -x`).
const DASH_TEXT: &[&str] = &["browser fill", "browser select", "browser draw", "browser call", "settings set", "computer fill", "computer draw"];

/// Sent by cozzle's own shims, whose arguments are data.
const PASSED: &[&str] = &["agent-args", "open-url", "team", "ask", "ask-done", "hook", "checkpoint take"];

#[derive(Clone, Default)]
pub struct Args {
    pub words: Vec<String>,
    pub flags: HashMap<String, String>,
    /// How many of `words` came before `--` and before free text.
    plain: usize,
    /// `--help` or `-h` stood among the options.
    help: bool,
    /// An option that needs a value and is last.
    unfinished: Option<String>,
}

impl Args {
    pub fn parse(raw: &[String]) -> Self {
        let mut args = Self::default();
        let mut plain = None;
        let mut iter = raw.iter();
        while let Some(arg) = iter.next() {
            let words = &mut args.words;
            // `--` ends options, and so does the first word of free text, so `tab run self ls --color auto`
            // keeps the command's own options.
            let free = rest_start(words).is_some_and(|start| words.len() > start);
            if arg == "--" || free {
                plain = Some(words.len());
                if arg != "--" {
                    words.push(arg.clone());
                }
                words.extend(iter.by_ref().cloned());
                // `tab send <id> <text> --enter` is documented with the option last.
                if arg != "--" && words[..2] == ["tab", "send"] && words.last().is_some_and(|w| w == "--enter") {
                    words.pop();
                    args.flags.insert("--enter".to_owned(), String::new());
                }
                break;
            }
            if arg == "--help" || arg == "-h" {
                args.help = true;
            } else if VALUE_FLAGS.contains(&arg.as_str()) {
                match iter.next() {
                    Some(value) if value == "--help" => args.help = true,
                    Some(value) => {
                        args.flags.insert(arg.clone(), value.clone());
                    }
                    None => {
                        args.unfinished = Some(arg.clone());
                        args.flags.insert(arg.clone(), String::new());
                    }
                }
            } else if arg.starts_with("--") {
                args.flags.insert(arg.clone(), String::new());
            } else {
                words.push(arg.clone());
            }
        }
        args.plain = plain.unwrap_or(args.words.len());
        args
    }

    pub fn word(&self, i: usize) -> Option<&str> {
        self.words.get(i).map(String::as_str)
    }

    /// i번째부터 끝까지 이어 붙인 글. 따옴표 없이 쓴 문장도 받는다.
    pub fn rest(&self, i: usize) -> String {
        self.words.get(i..).map(|w| w.join(" ")).unwrap_or_default()
    }

    pub fn has(&self, flag: &str) -> bool {
        self.flags.contains_key(flag)
    }

    pub fn number(&self, flag: &str, default: u64) -> u64 {
        self.flags
            .get(flag)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    /// The usage text when the line asks for help, and an error when it holds an option its command does
    /// not take. `None`: the command may run.
    pub fn review(&self, guide: &str) -> Result<Option<String>, String> {
        if self.is(PASSED) {
            return Ok(None);
        }
        if self.help || self.ends_in_help(guide) {
            return Ok(Some(usage(guide, &self.words)));
        }
        let (name, options) = self.options();
        let dashed = self.words[..self.plain].iter().find(|w| {
            let mut chars = w.chars();
            chars.next() == Some('-') && chars.next().is_some_and(char::is_alphabetic)
        });
        let dashed = dashed.filter(|_| !self.is(TEXT_FIRST) && !self.is(DASH_TEXT));
        let mut unknown: Vec<&String> = self.flags.keys().filter(|f| !options.contains(&f.as_str())).collect();
        unknown.sort();
        if let Some(option) = unknown.first().copied().or(dashed) {
            // A value after `=` may be a secret.
            let option = option.split('=').next().unwrap_or_default();
            let takes = if options.is_empty() { "no options".to_owned() } else { options.join(", ") };
            return Err(format!(
                "unknown option {option}; nothing ran. `{name}` takes {takes}. Text that starts with - goes after --"
            ));
        }
        match &self.unfinished {
            Some(option) => Err(format!("{option} needs a value; nothing ran")),
            None => Ok(None),
        }
    }

    /// Whether the line starts with one of `commands`.
    fn is(&self, commands: &[&str]) -> bool {
        commands.iter().any(|c| starts(&self.words, c))
    }

    /// `help` as the only word after a command.
    fn ends_in_help(&self, guide: &str) -> bool {
        let words = &self.words;
        let Some((last, command)) = words.split_last() else { return false };
        last == "help"
            && self.plain == words.len()
            && !self.is(TEXT_FIRST)
            && match command {
                [_] => true,
                [group, sub] => {
                    lines(guide, group, Some(sub)).next().is_some()
                        || OPTIONS.iter().any(|(c, _)| *c == command.join(" "))
                }
                [..] => command.len() == 3 && THIRD_WORD.iter().any(|(c, subs)| starts(command, c) && subs.contains(&command[2].as_str())),
            }
    }

    /// The command's name and the options it takes.
    fn options(&self) -> (String, Vec<&'static str>) {
        let found = OPTIONS.iter().filter(|(c, _)| starts(&self.words, c)).max_by_key(|(c, _)| c.len());
        let mut options = found.map_or_else(Vec::new, |(_, o)| o.to_vec());
        if self.word(0) == Some("browser") {
            options.extend(BROWSER.iter().filter(|o| **o != "--session" || !self.is(NO_SESSION)));
        }
        let name = found.map_or_else(|| self.words[..self.plain.min(2)].join(" "), |(c, _)| (*c).to_owned());
        (name, options)
    }
}

fn starts(words: &[String], command: &str) -> bool {
    let mut words = words.iter();
    command.split(' ').all(|part| words.next().is_some_and(|w| w == part))
}

/// Index of the word where a command's free text (joined by `Args::rest`) starts.
fn rest_start(words: &[String]) -> Option<usize> {
    match words.first().map(String::as_str) {
        Some("tab") if matches!(words.get(1).map(String::as_str), Some("run" | "send" | "rename")) => {
            Some(3)
        }
        Some("notify") => Some(2),
        Some("search") => Some(1),
        Some("debug") if matches!(words.get(1).map(String::as_str), Some("eval" | "watch" | "unwatch")) => Some(2),
        _ => None,
    }
}

/// The guide's reference lines of a group (`tab`), or of one of its commands (`tab new`).
fn lines<'a>(guide: &'a str, group: &'a str, sub: Option<&'a str>) -> impl Iterator<Item = &'a str> {
    let reference = guide.split("<command_reference>").nth(1).unwrap_or_default();
    reference.lines().filter(move |line| {
        let Some(text) = line.split("cozzle ").nth(1) else { return false };
        let text = text.split(" #").next().unwrap_or_default();
        let mut words = text.splitn(2, ' ');
        if words.next() != Some(group) {
            return false;
        }
        // `status | log [--limit 20]`, `[list|get <key>]`, `check <target> | uncheck <target>`.
        let takes = |sub: &str| {
            let alternatives = words.next().unwrap_or_default().split(" | ");
            let names = alternatives.filter_map(|a| a.trim().trim_start_matches('[').split([' ', ']']).next());
            names.flat_map(|n| n.split('|')).any(|n| n == sub)
        };
        sub.is_none_or(takes)
    })
}

/// What `--help` prints for a command: its lines in the guide, or its group's when it has none.
fn usage(guide: &str, words: &[String]) -> String {
    let group = words.first().map(String::as_str).unwrap_or_default();
    let sub = words.get(1).map(String::as_str);
    let mut found: Vec<&str> = lines(guide, group, sub).collect();
    if found.is_empty() {
        found = lines(guide, group, None).collect();
    }
    if found.is_empty() {
        return guide.to_owned();
    }
    found.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::{Args, OPTIONS, VALUE_FLAGS};

    const GUIDE: &str = include_str!("agent_guide.md");

    fn review(line: &str) -> Result<Option<String>, String> {
        Args::parse(&line.split(' ').map(str::to_owned).collect::<Vec<_>>()).review(GUIDE)
    }

    /// `--remote` takes a value for git commands; `ssh open` needs a switch that takes none.
    #[test]
    fn ssh_open_takes_its_switches() {
        assert_eq!(review("ssh open pass --remote-workspace --focus"), Ok(None));
        assert_eq!(review("ssh open pass --sftp"), Ok(None));
    }

    #[test]
    fn help_shows_only_the_lines_of_its_command() {
        for line in ["tab close --help", "tab close 3 -h", "tab close help", "tab close --name --help"] {
            let text = review(line).unwrap().expect(line);
            assert!(text.contains("close <id>") && !text.contains("tab list"), "{line}: {text}");
        }
        assert!(review("browser uncheck --help").unwrap().unwrap().contains("uncheck <target>"));
        assert!(review("browser engine use help").unwrap().unwrap().contains("engine use <system|chromium>"));
        assert!(review("settings get --help").unwrap().unwrap().contains("get <key>"));
        // No line of its own: the whole group.
        assert!(review("browser goto --help").unwrap().unwrap().lines().count() > 20);
    }

    /// Text is never read as an option or as `help`.
    #[test]
    fn text_is_left_alone() {
        for line in [
            "tab run self ls --help",
            "tab run self git log -h --no-such",
            "tab run self help",
            "tab send self -- --help",
            "tab send self text --enter",
            "notify a b --help",
            "search help",
            "search -- --help",
            "browser type help",
            // Picks the tab of that session.
            "browser eval who() --session qa",
            "browser click #a --session qa",
            "browser type -- --help",
            "browser fill #n -x",
            "browser draw line -5 0 10 10",
            "worktree new -- help",
            "worktree new --agent claude --prompt -",
            "open-url --help",
            "agent-args claude --help",
            "team keys --text -h",
        ] {
            assert_eq!(review(line), Ok(None), "{line}");
        }
    }

    #[test]
    fn refuses_options_a_command_does_not_take() {
        for (line, option) in [
            ("tab close 3 --force", "--force"),
            ("tab run self --no-such ls", "--no-such"),
            ("worktree remove x -y", "-y"),
            ("worktree remove x --close-others", "--close-others"),
            ("browser screenshot --selector=#a", "--selector"),
            ("git status --limit 3", "--limit"),
            ("browser clear-data --session qa", "--session"),
            ("browser session delete --session qa", "--session"),
            ("--no-such", "--no-such"),
        ] {
            let error = review(line).unwrap_err();
            assert!(error.starts_with(&format!("unknown option {option};")), "{line}: {error}");
        }
        assert!(!review("browser login save --password=hunter2").unwrap_err().contains("hunter2"));
        assert!(review("tab new --run").unwrap_err().contains("--run needs a value"));
    }

    /// The guide and the wiki may show only options the table knows.
    #[test]
    fn every_documented_option_is_accepted() {
        let wiki = include_str!("../docs/wiki/Cozzle-CLI.md");
        let shown = |text: &str| -> Vec<(Args, Vec<String>)> {
            // Not prose, where text may hold options of other programs.
            let code = text.lines().filter(|l| l.starts_with("cozzle ") || l.starts_with("printf "));
            let lines = code.filter_map(|l| l.split_once("cozzle ").map(|(_, rest)| rest));
            let parts = lines.flat_map(|line| {
                let line = line.split(" #").next().unwrap_or_default().split(" && ").next().unwrap_or_default().replace("\\|", "|");
                let group = line.split(' ').next().unwrap_or_default().to_owned();
                let parts: Vec<String> = line.split(" | ").map(str::to_owned).collect();
                parts.into_iter().enumerate().map(move |(i, p)| if i == 0 { p } else { format!("{group} {p}") })
            });
            parts
                .map(|part| {
                    // `stage|unstage <path>`: both take the same options, so the first stands for both.
                    let part: Vec<&str> = part.split(' ').map(|w| if w.starts_with(char::is_lowercase) { w.split('|').next().unwrap() } else { w }).collect();
                    let part = part.join(" ");
                    let is_name = |w: &&str| w.chars().all(|c| c.is_ascii_lowercase() || c == '-') && !w.starts_with('-');
                    let name: Vec<String> = part.split(' ').take_while(is_name).take(3).map(str::to_owned).collect();
                    let options = part.split(['|', ' ', '[', ']', '(', ')', '`', '/']).filter(|w| w.starts_with("--") && w.len() > 2);
                    (Args::parse(&name), options.map(str::to_owned).collect())
                })
                .collect()
        };
        let reference = GUIDE.split("<command_reference>").nth(1).unwrap();
        let mut checked = 0;
        for (args, options) in shown(reference).into_iter().chain(shown(wiki)) {
            // `[--until <target> | --url <pattern>]` splits into parts without a command of their own.
            if args.words.len() < 2 && !OPTIONS.iter().any(|(c, _)| args.word(0) == Some(c)) {
                continue;
            }
            let (name, known) = args.options();
            for option in options {
                assert!(known.contains(&option.as_str()), "{name} is documented with {option}");
                checked += 1;
            }
        }
        assert!(checked > 50, "{checked}");
        for option in VALUE_FLAGS.iter().filter(|o| **o != "--prompt") {
            assert!(OPTIONS.iter().any(|(_, o)| o.contains(option)) || super::BROWSER.contains(option), "{option} is unused");
        }
    }
}
