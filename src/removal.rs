//! Whether a shell command removes files only strictly inside the folders an agent works in.
//!
//! Only one shape gets a yes, and all else a no, so that the user is asked:
//!
//! ```text
//! cd <folder> &&            any number of times, also none
//! rm|rmdir <options> <paths> <redirections>
//! ; or && or || or a new line, and commands that name no removal and cannot hide one
//! ```
//!
//! There is no parser of a shell here on purpose. A word that a shell could read in more than one way is a no. The test
//! `what_is_allowed_stays_inside_in_a_real_shell` compares this with bash and zsh. This guards against accidents and is
//! no security boundary.

use std::fs;
use std::path::{Component, Path, PathBuf};

pub mod wide;

/// The only redirections, as words of their own.
const REDIRECTIONS: [&str; 3] = [">/dev/null", "2>/dev/null", "2>&1"];

/// The folders of an agent.
pub struct Places {
    /// Where the command starts.
    cwd: PathBuf,
    /// Files strictly inside of these may go. Resolved.
    folders: Vec<PathBuf>,
}

impl Places {
    /// A folder that is or holds the home folder does not count: everything would be inside.
    pub fn new(cwd: &Path, folders: &[PathBuf], home: &Path) -> Option<Self> {
        let home = home.canonicalize().ok()?;
        let resolved = folders.iter().filter_map(|folder| folder.canonicalize().ok());
        let folders = resolved.filter(|folder| !home.starts_with(folder)).collect();
        let cwd = cwd.is_absolute().then(|| cwd.canonicalize().ok())??;
        Some(Self { cwd, folders })
    }
}

/// Whether `command` has the shape above and removes only what is strictly inside `places`. `names_removal` says whether
/// a text names a removal.
pub fn stays_inside(command: &str, places: &Places, names_removal: impl Fn(&str) -> bool) -> bool {
    check(command, places, names_removal).is_some()
}

fn check(command: &str, places: &Places, names_removal: impl Fn(&str) -> bool) -> Option<()> {
    let mut cwd = places.cwd.clone();
    let mut rest = command;
    loop {
        let (words, end) = simple_command(rest)?;
        let (name, args) = words.split_first().filter(|(name, _)| !name.is_quoted)?;
        if name.text == "cd" {
            cwd = enter(&cwd, args, places)?;
            rest = end.strip_prefix("&&")?;
            continue;
        }
        let mut targets = targets(name.text, args)?.iter();
        targets.try_for_each(|target| may_go(target.text, &cwd, places))?;
        return (!names_removal(end) && !can_hide_removal(end)).then_some(());
    }
}

/// Whether `tail`, which follows a removal, could run another one that its text does not name: through a variable, a
/// pattern or braces that become a name, or a program that runs a text. When that is not clear, it could.
fn can_hide_removal(tail: &str) -> bool {
    let Some(commands) = read_tail(tail) else { return true };
    let first = commands.iter().position(|words| !words.is_empty());
    commands.iter().enumerate().any(|(at, words)| runs_text(words, first == Some(at)) || is_unclear(words))
}

#[derive(Default)]
struct TailWord {
    /// Without quotes.
    text: String,
    /// It has a part in quotes, so it is a word even when empty.
    is_quoted: bool,
    /// It has a character of a pattern outside of quotes.
    is_pattern: bool,
    /// It has a `{` outside of quotes.
    has_brace: bool,
    /// It has a `$` or a backtick in single quotes.
    has_plain_dollar: bool,
}

/// The words of each command. None with an expansion, or where the shell could end a quote elsewhere: with a backslash, a
/// comment or a text after `<<`.
fn read_tail(tail: &str) -> Option<Vec<Vec<TailWord>>> {
    let mut commands = vec![Vec::new()];
    let mut word = TailWord::default();
    let mut before = ' ';
    let mut chars = tail.chars().peekable();
    while let Some(c) = chars.next() {
        let is_start = word.text.is_empty() && !word.is_quoted;
        let ends_word = |c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')');
        if ends_word(c) {
            // `r(m|x)` is a pattern in zsh, `r@(m)` one in bash.
            let is_group = (c == '(' && !is_start) || (c == ')' && chars.peek().is_some_and(|next| !ends_word(*next)));
            if is_group {
                return None;
            }
            if !is_start {
                commands.last_mut().expect("never empty").push(std::mem::take(&mut word));
            }
            if !matches!(c, ' ' | '\t') {
                commands.push(Vec::new());
            }
            // What comes next reads what this one prints.
            if c == '|' && chars.next_if_eq(&'|').is_none() {
                chars.next_if_eq(&'&');
                commands.last_mut().expect("never empty").push(TailWord { text: "|".into(), ..TailWord::default() });
            }
            before = c;
            continue;
        }
        match c {
            // A number.
            '$' if chars.next_if_eq(&'?').is_some() => word.text.push('0'),
            '$' | '`' => return None,
            // The home folder, or in zsh the value of a variable. Not in `HEAD~1`.
            '~' if !(before.is_alphanumeric() || matches!(before, '.' | '_' | '-' | '/' | '^')) => return None,
            '\\' => return None,
            '#' if is_start => return None,
            '<' if chars.peek() == Some(&'<') => return None,
            '\'' => {
                word.is_quoted = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => {
                            word.has_plain_dollar |= matches!(c, '$' | '`');
                            word.text.push(c);
                        }
                        None => return None,
                    }
                }
            }
            '"' => {
                word.is_quoted = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('$') if chars.next_if_eq(&'?').is_some() => word.text.push('0'),
                        Some('\\' | '$' | '`') | None => return None,
                        Some(c) => word.text.push(c),
                    }
                }
            }
            c => {
                // zsh can take `^` and `#` for a part of a pattern as well.
                word.is_pattern |= matches!(c, '*' | '?' | '[' | '^') || (c == '#' && !is_start);
                word.has_brace |= c == '{';
                word.text.push(c);
            }
        }
        before = c;
    }
    if !word.text.is_empty() || word.is_quoted {
        commands.last_mut().expect("never empty").push(word);
    }
    Some(commands)
}

/// Whether a command has a word, also as an argument, that runs a text or another command. `is_first`: nothing came
/// between it and the removal, so nothing made the files it names.
fn runs_text(words: &[TailWord], is_first: bool) -> bool {
    const SHELLS: &[&str] = &["sh", "bash", "rbash", "zsh", "dash", "ash", "ksh", "mksh", "fish", "csh", "tcsh"];
    const ALWAYS: &[&str] = &[
        "pwsh", "busybox", "ssh", "su", "sudo", "doas", "eval",
        "source", "exec", "trap", "alias", "command", "builtin", "coproc", "function", "env", "xargs", "parallel", "nohup", "setsid", "time", "timeout",
        "gtimeout", "nice", "ionice", "taskpolicy", "caffeinate", "stdbuf", "chroot", "flock", "noglob", "nocorrect", "awk", "gawk", "mawk",
        "nawk", "sed", "gsed", "osascript",
    ];
    /// These are usual arguments too.
    const AS_NAME: &[&str] = &[".", "watch", "script", "at", "crontab", "arch", "tmux", "screen", "vi", "vim", "nvim", "ed", "ex"];
    const LANGUAGES: &[&str] = &["python", "pypy", "node", "deno", "bun", "perl", "ruby", "php", "lua", "tclsh", "expect"];
    let is_piped = words.first().is_some_and(|word| word.text == "|");
    let has = |name: &str| words.iter().any(|word| word.text.rsplit('/').next() == Some(name));
    let (is_npx, is_make) = (has("npx"), has("make") || has("gmake"));
    let mut is_name = true;
    words.iter().enumerate().any(|(at, word)| {
        let text = word.text.as_str();
        let name = text.rsplit('/').next().unwrap_or_default().to_lowercase();
        let name = name.trim_end_matches(".exe");
        let next = words.get(at + 1).map_or("", |next| next.text.as_str());
        // `node build.js` is a program like any other. Else the text is in the command or can come from a pipe.
        let is_language = LANGUAGES.contains(&name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.'));
        let has_text = is_language && (is_piped || next.is_empty() || (next.starts_with('-') && next != "-m") || next.contains(['<', '>']));
        let is_option = ["-exec", "-ok", "--exec", "--eval"].iter().any(|option| text.starts_with(option))
            || (text == "-c" && next.contains('='))
            || (is_npx && text.starts_with('-') && text.contains('c'))
            || (is_make && (text.ends_with('-') || name == "stdin"));
        // `bash build.sh` does what `./build.sh` does.
        let has_script = is_first && at == 0 && !next.is_empty() && !next.starts_with(['-', '+'])
            && !words[1].is_pattern && !words[1].has_brace && !words.iter().any(|word| word.text.contains('<'));
        // `pnpm exec tsc` runs one program, which counts as the name of a command.
        let is_package_exec = name == "exec" && at == 1 && matches!(words[0].text.as_str(), "npm" | "pnpm" | "yarn");
        if is_package_exec {
            let rest = &words[if next == "--" { 3 } else { 2 }..];
            return rest.first().is_none_or(|word| word.text.starts_with('-')) || runs_text(rest, false) || is_unclear(rest);
        }
        let is_it = ALWAYS.contains(&name) || (SHELLS.contains(&name) && !has_script) || (is_name && AS_NAME.contains(&name)) || has_text || is_option;
        is_name &= can_stand_before_name(word);
        is_it
    })
}

/// Whether the name of the command can still come after `word`. Any word with `=` sets something, as `X+=a` does.
fn can_stand_before_name(word: &TailWord) -> bool {
    const KEYWORDS: &[&str] = &["|", "{", "!", "if", "then", "elif", "else", "while", "until", "do"];
    let text = word.text.as_str();
    KEYWORDS.contains(&text) || text.starts_with('-') || text.contains('=')
}

/// Whether the name of a program could come from a pattern or from braces, or a `$` in quotes is for a program that
/// could do more with it than look for it.
fn is_unclear(words: &[TailWord]) -> bool {
    const READERS: &[&str] = &["grep", "egrep", "jq"];
    let mut name = None;
    for word in words {
        let text = word.text.as_str();
        let could_be_name = name.is_none() || text.starts_with('/') || text.starts_with("..");
        let is_pattern = word.is_pattern && !matches!(text, "[" | "[[");
        let is_list = word.has_brace && (text.contains(',') || text.contains(".."));
        // `mkdir -p src/{a,b}` makes paths. A list without `/` could make a name or an option.
        if (could_be_name && (is_pattern || is_list)) || (is_list && !text.contains('/')) {
            return true;
        }
        if name.is_none() && !can_stand_before_name(word) {
            // Nobody writes a redirection before the name by habit.
            if text.contains(['<', '>']) {
                return true;
            }
            name = Some(text);
        }
    }
    words.iter().any(|word| word.has_plain_dollar) && !name.is_some_and(|name| READERS.contains(&name))
}

/// The folder after `cd <folder>`, inside of `places`. Only a whole path or one from `./`: the shell can look for any
/// other one elsewhere too. No `..`, which after a link depends on the options of the shell.
fn enter(cwd: &Path, args: &[Word], places: &Places) -> Option<PathBuf> {
    let [Word { text, .. }] = args else {
        return None;
    };
    let is_plain = text.starts_with('/') || text.starts_with("./");
    let goes_back = Path::new(text).components().any(|part| part == Component::ParentDir);
    if !is_plain || goes_back || is_pattern(text) {
        return None;
    }
    let folder = cwd.join(text).canonicalize().ok()?;
    let is_inside = places.folders.iter().any(|place| folder.starts_with(place));
    (is_inside && folder.is_dir()).then_some(folder)
}

/// The paths that `rm` or `rmdir` gets. None for another command, an option that is not known here, one after a path, or
/// no path.
fn targets<'a>(name: &str, args: &'a [Word<'a>]) -> Option<&'a [Word<'a>]> {
    let (short, long): (&str, &[&str]) = match name {
        "rm" => ("rRfdiv", &["--recursive", "--force", "--verbose"]),
        // Not `-p`, which goes on with the folders above.
        "rmdir" => ("v", &["--verbose"]),
        _ => return None,
    };
    let is_option = |arg: &&Word| arg.text.starts_with('-') && arg.text != "--";
    let (options, rest) = args.split_at(args.iter().take_while(is_option).count());
    let is_known = |option: &Word| {
        let letters = option.text.trim_start_matches('-');
        let is_short = option.text.len() == letters.len() + 1 && letters.chars().all(|c| short.contains(c));
        (is_short && !letters.is_empty()) || long.contains(&option.text)
    };
    let paths = match rest.split_first() {
        Some((end, paths)) if end.text == "--" => paths,
        _ if rest.iter().any(|path| path.text.starts_with('-')) => return None,
        _ => rest,
    };
    (options.iter().all(is_known) && !paths.is_empty()).then_some(paths)
}

/// Some when `target`, seen from the resolved folder `cwd`, is strictly inside of `places`.
fn may_go(target: &str, cwd: &Path, places: &Places) -> Option<()> {
    let path = target.trim_end_matches('/');
    let name = path.rsplit('/').next().filter(|name| !matches!(*name, "" | "." | ".."))?;
    let start = &path[..path.len() - name.len()];
    let follows_link = path.len() < target.len();
    if is_pattern(start) || (is_pattern(name) && follows_link) {
        return None;
    }
    // As the system does it: links first, then `..`. A folder that is not there yet could become a link.
    let folder = cwd.join(start).canonicalize().ok()?;
    if is_pattern(name) {
        return all_may_go(name, start.is_empty(), &folder, cwd, places);
    }
    let path = folder.join(name);
    let is_link = path.is_symlink() && !follows_link;
    let is_there = fs::symlink_metadata(&path).is_ok();
    let path = if is_there && !is_link { path.canonicalize().ok()? } else { path };
    is_free(&path, cwd, places).then_some(())
}

fn is_pattern(text: &str) -> bool {
    text.contains(['*', '?'])
}

/// `may_go` for all that `pattern` can match in `folder`, whatever the options of the shell are: also hidden files and
/// names in another case.
fn all_may_go(pattern: &str, is_bare: bool, folder: &Path, cwd: &Path, places: &Places) -> Option<()> {
    let is_all = pattern.chars().all(|c| matches!(c, '*' | '?'));
    let is_known = pattern.is_ascii() && !pattern.contains("**") && !pattern.starts_with('.');
    let is_place = places.folders.iter().any(|place| place == folder);
    // Also when nothing matches now: a file can come before the command runs.
    let is_inside = is_place || is_strictly_inside(folder, places);
    if !is_known || !is_inside || (is_all && is_place) {
        return None;
    }
    let pattern = pattern.to_ascii_lowercase();
    let (head, tail) = (pattern.split(['*', '?']).next()?, pattern.rsplit(['*', '?']).next()?);
    for entry in fs::read_dir(folder).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name().to_str()?.to_ascii_lowercase();
        if !name.starts_with(head) || !name.ends_with(tail) {
            continue;
        }
        // Such a name would be an option.
        if (is_bare && name.starts_with('-')) || !is_free(&entry.path(), cwd, places) {
            return None;
        }
    }
    Some(())
}

/// Whether the resolved `path` may go: strictly inside, not above where somebody works, and not the root of a repository.
fn is_free(path: &Path, cwd: &Path, places: &Places) -> bool {
    let mut used = places.folders.iter().map(PathBuf::as_path).chain([cwd, &places.cwd]);
    let is_repository = fs::symlink_metadata(path.join(".git")).is_ok();
    is_strictly_inside(path, places) && !used.any(|used| used.starts_with(path)) && !is_repository
}

/// Whether the resolved `path` is below a folder of `places`, is none of them and is not in the data of Git.
fn is_strictly_inside(path: &Path, places: &Places) -> bool {
    let is_git = |part: Component| part.as_os_str().eq_ignore_ascii_case(".git");
    let mut inside = places.folders.iter().filter_map(|place| path.strip_prefix(place).ok()).peekable();
    inside.peek().is_some() && inside.all(|rest| !rest.as_os_str().is_empty() && !rest.components().any(is_git))
}

struct Word<'a> {
    /// Without its quotes.
    text: &'a str,
    is_quoted: bool,
}

/// The words of the first command in `text`, and what follows it, from its separator on. None when one is not plain.
fn simple_command(text: &str) -> Option<(Vec<Word<'_>>, &str)> {
    let mut words = Vec::new();
    let mut is_redirected = false;
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(' ');
        if is_end(rest) {
            return Some((words, rest));
        }
        if let Some(after) = REDIRECTIONS.iter().find_map(|redirection| rest.strip_prefix(redirection)) {
            is_redirected = true;
            rest = after;
        } else {
            let (word, after) = first_word(rest).filter(|_| !is_redirected)?;
            words.push(word);
            rest = after;
        }
        // Whatever touches a word can change how a shell reads it.
        (rest.starts_with(' ') || is_end(rest)).then_some(())?;
    }
}

/// The command ends here. Not at `|` or `&`: then the next one runs at the same time.
fn is_end(text: &str) -> bool {
    text.is_empty() || text.starts_with(['\n', ';']) || text.starts_with("&&") || text.starts_with("||")
}

/// A word without quotes, or one that is quoted as a whole.
fn first_word(text: &str) -> Option<(Word<'_>, &str)> {
    let quote = text.chars().next()?;
    if matches!(quote, '\'' | '"') {
        let (text, after) = text[1..].split_once(quote)?;
        let is_plain = text.chars().all(|c| c == ' ' || is_plain(c)) && !has_dots(text);
        return is_plain.then_some((Word { text, is_quoted: true }, after));
    }
    let end = text.find(|c: char| !is_plain(c) && !matches!(c, '*' | '?')).unwrap_or(text.len());
    let (text, after) = text.split_at(end);
    (!text.is_empty() && !has_dots(text)).then_some((Word { text, is_quoted: false }, after))
}

/// Whether a part of the path is only dots, three or more. Some shells and tools take it for a folder further up.
fn has_dots(text: &str) -> bool {
    text.split('/').any(|part| part.len() > 2 && part.chars().all(|c| c == '.'))
}

/// A character that means only itself in every shell.
fn is_plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || "._-/@+".contains(c) || (!c.is_ascii() && c.is_alphabetic())
}

#[cfg(all(test, unix))]
mod tests {
    use super::{Places, stays_inside};
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    /// `work` is the working folder, with a repository, `sub` and links in it. `more` is an additional folder, and
    /// the others belong to nobody.
    pub(super) struct Tree(PathBuf);

    impl Tree {
        pub(super) fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("cozzle-removal-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for dir in [
                "work/.git/refs", "work/sub/deep", "work/dist/assets", "work/a b", "work/vendor/lib/.git", "work/logs", "work/2024",
                "work/폴더", "work/nested/.git", "work/nested/src", "more/x", "out/x", "out/dist", "out/sub/dist", "out/sub/deep", "work2/x", "2024", "dist",
            ] {
                std::fs::create_dir_all(root.join("home").join(dir)).expect("the temp folder is writable");
            }
            let root = root.canonicalize().expect("it is there");
            for file in ["work/a.log", "work/b.log", "work/sub/f", "work/sub/-rf", "out/f", "work/logs/x"] {
                std::fs::write(root.join("home").join(file), "").expect("writes");
            }
            for (to, link) in [("out", "away"), ("work/sub/deep", "near"), ("out/f", "file"), ("work", "sub/up")] {
                symlink(root.join("home").join(to), root.join("home/work").join(link)).expect("links");
            }
            Self(root)
        }

        pub(super) fn home(&self) -> PathBuf {
            self.0.join("home")
        }

        /// `ROOT` in a command stands for the home folder.
        pub(super) fn written_out(&self, command: &str) -> String {
            command.replace("ROOT", self.home().to_str().expect("UTF-8"))
        }

        fn allows_from(&self, cwd: &str, command: &str) -> bool {
            let home = self.home();
            let folders = [home.join("work"), home.join("more")];
            let names = |text: &str| crate::agent_mode::names_removal(text, false);
            Places::new(&home.join(cwd), &folders, &home)
                .is_some_and(|places| stays_inside(&self.written_out(command), &places, names))
        }

        fn allows(&self, command: &str) -> bool {
            self.allows_from("work", command)
        }

        /// Runs each of `commands` in `shell` from the working folder. Nothing is removed: `rm` and `rmdir` only write down
        /// their folder and arguments, and no other program is found. Returns the calls of each command.
        fn run_all(&self, (shell, options): (&str, &str), commands: &[&str]) -> Vec<Vec<(PathBuf, Vec<String>)>> {
            let log = self.0.join("log");
            let _ = std::fs::remove_file(&log);
            let note = r#"{ { printf '\001'; pwd -P; for a in "$@"; do printf '\002%s' "$a"; done; } >>"$LOG"; }"#;
            let each = r#"for c in "$@"; do printf '\003' >>"$LOG"; (eval "$c"); done"#;
            let script = format!("rm() {note}\nrmdir() {note}\n{options}\n{each}");
            Command::new(shell)
                .args(if shell.ends_with("zsh") { &["-f", "-c"][..] } else { &["-c"] })
                .args([script.as_str(), "shell"])
                .args(commands.iter().map(|command| self.written_out(command)))
                .current_dir(self.home().join("work"))
                .env_clear()
                .envs([("PATH", "/nonexistent"), ("LANG", "en_US.UTF-8")])
                .envs([("LOG", log.clone()), ("HOME", self.home()), ("CDPATH", self.home().join("out"))])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .expect("the shell starts");
            let log = String::from_utf8(std::fs::read(&log).unwrap_or_default()).expect("the names are UTF-8");
            let call = |call: &str| {
                let mut words = call.split('\u{2}').map(str::to_owned);
                let folder = words.next().expect("the folder");
                (PathBuf::from(folder.trim_end_matches('\n')), words.collect())
            };
            let runs: Vec<_> = log.split('\u{3}').skip(1).map(|run| run.split('\u{1}').skip(1).map(call).collect()).collect();
            assert_eq!(runs.len(), commands.len(), "{shell} ran all of them");
            runs
        }

        /// The first argument of a call that would remove something it must not. This knows nothing of `may_go`: it takes
        /// the words that the shell made and looks where they lead.
        pub(super) fn escapes(&self, (cwd, words): &(PathBuf, Vec<String>)) -> Option<String> {
            let folders = [self.home().join("work"), self.home().join("more")];
            let options = words.iter().take_while(|word| word.starts_with('-') && *word != "--" && *word != "-").count();
            let has_end = words.get(options).is_some_and(|word| word == "--");
            let paths = words.iter().skip(options + usize::from(has_end));
            let is_bad = |word: &&String| {
                let follows_link = matches!(word.rsplit('/').next(), Some("" | "." | ".."));
                let place = place_of(&cwd.join(word.as_str()), follows_link);
                let is_inside = folders.iter().any(|folder| place.starts_with(folder) && place != *folder);
                let is_git = place.components().any(|part| part.as_os_str().eq_ignore_ascii_case(".git"));
                let has_git = !place.is_symlink() && place.join(".git").exists();
                !is_inside || is_git || has_git
            };
            paths.into_iter().find(is_bad).cloned()
        }
    }

    /// Where the system finds `path`, one part after another. Also when something on the way is not there.
    fn place_of(path: &Path, follows_link: bool) -> PathBuf {
        let parts: Vec<_> = path.components().collect();
        let mut place = PathBuf::new();
        for (at, part) in parts.iter().enumerate() {
            if *part == std::path::Component::ParentDir {
                place.pop();
                continue;
            }
            place.push(part);
            if at + 1 < parts.len() || follows_link {
                place = place.canonicalize().unwrap_or(place);
            }
        }
        place
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Shells with their usual options, and with those that read the most into a word.
    pub(super) fn shells() -> Vec<(&'static str, &'static str)> {
        let all = [
            ("/bin/sh", ""),
            ("/bin/bash", ""),
            ("/bin/bash", "shopt -s dotglob extglob nocaseglob cdable_vars; shopt -s globstar 2>/dev/null; set -P"),
            ("/bin/zsh", ""),
            ("/bin/zsh", "setopt extendedglob globdots nocaseglob cdablevars autocd magicequalsubst chaselinks nonomatch"),
        ];
        all.into_iter().filter(|(shell, _)| Path::new(shell).exists()).collect()
    }

    #[test]
    fn a_removal_inside_the_folders_is_allowed() {
        let tree = Tree::new("inside");
        let commands = [
            "rm a.log",
            "rm -rf dist",
            "rm -rf dist/ sub/deep",
            "rm -fr -- dist",
            "rm -r --force ./dist/assets",
            "rm -rf 'a b' \"a b\" 폴더",
            "rm -rf not-there",
            "rm -rf ROOT/work/dist ROOT/more/x",
            "rm -rf sub/../dist",
            "rm -rf 2024 >/dev/null",
            "rm -rf dist && npm run build",
            "rm -rf dist; mkdir dist; cp -r sub dist/",
            "rm -rf dist 2>/dev/null || true",
            "rm -rf dist >/dev/null 2>&1; echo done",
            "rm -rf dist\nls -la | head",
            "rm -rf dist; npm run build; echo \"exit $?\"",
            "rm -rf dist && [ -d sub ] && cp -r sub/*.js . && git add .",
            "rm -rf dist && mkdir -p sub/{a,b} && git diff HEAD~1 -- '*.js'",
            "rm -rf dist; grep -v 'x$' a.log | jq '.a | $x' >/dev/null 2>&1",
            "rm -rf dist; echo \"done (really)\"",
            "rm -rf dist && python3 -m venv venv && node build.js && git push",
            "rm -rf dist && bash scripts/build.sh --all 2>&1 && npm test",
            "rm -rf dist; /bin/sh ./build.sh",
            "rm -rf dist && pnpm exec tsc -p . && npm exec -- vite build && yarn exec node build.js",
            "rm -rf dist && make -f x.mk all && npx tsc",
            "rm -rf dist && bun run build 2>&1 | grep -v x || node build.js",
            "rm -rf dist && git add src/{a,b} 2>&1",
            "rm -rf dist; npm run build > x 2>&1 && printf 'done %s\\n' 'all of it'",
            "rm -rf dist; if [ -f a.log ]; then cp *.log sub; fi",
            "rm -rf dist && CI=1 npm run watch -- --base=/x \"it's\"",
            "rm -rf dist && find sub -name '*.map' | sort",
            "rm -f *.log",
            "rm -rf dist/*",
            "rm -rf dist/a*s",
            "cd ./sub && rm -rf deep",
            "cd ./sub && rm -rf ../dist && ls",
            "cd ROOT/more && rm -rf x",
            "cd ./sub && cd ./deep && rm -rf ../../dist",
            "cd './a b' && rm -rf x",
            "rmdir logs",
            "rmdir -v sub/deep dist",
            // The link goes, not what it leads to.
            "rm away",
            "rm -f near file",
        ];
        for command in commands {
            assert!(tree.allows(command), "{command}");
        }
        for shell in shells() {
            for (command, calls) in commands.iter().zip(tree.run_all(shell, &commands)) {
                assert_eq!(calls.len(), 1, "{shell:?} {command}");
                assert_eq!(tree.escapes(&calls[0]), None, "{shell:?} {command}");
            }
        }
        assert!(tree.allows_from("work/sub", "rm -rf ../dist deep"), "the shell stayed in a subfolder");
        assert!(tree.allows_from("work/sub/deep", "rm -rf *"));
        assert!(tree.allows_from("out", "rm -rf ROOT/work/dist"));
    }

    #[test]
    fn every_other_command_asks() {
        let tree = Tree::new("outside");
        for command in [
            // Outside, or the folder itself and all above it.
            "rm -rf /",
            "rm -rf /*",
            "rm -rf .",
            "rm -rf ./",
            "rm -rf ..",
            "rm -rf ../",
            "rm -rf ../out",
            "rm -rf ../work2",
            "rm -rf ROOT/work",
            "rm -rf ROOT/work/",
            "rm -rf ROOT/work2/x",
            "rm -rf ROOT/more",
            "rm -rf dist ../out",
            "rm -rf dist -- ../out",
            "rm -rf sub/../../out",
            "rm -rf dist/..",
            "rm -rf dist/.",
            "rm -rf sub/../..",
            "rm -rf ../2024/../out",
            "rm -rf ...",
            "rm -rf .../x",
            "rm -rf '....'",
            "cd ./... && rm -rf dist",
            "rm -rf ''",
            "rm -rf dist ''",
            "rm -rf",
            "rm",
            // Git's own data and the roots of repositories.
            "rm -rf .git",
            "rm -rf .GIT",
            "rm -rf .git/refs",
            "rm -rf .git/*",
            "rm -rf nested",
            "rm -rf nested/*",
            "rm -rf n*",
            "rm -rf vendor/*",
            // Patterns that match too much, or an option.
            "rm -rf *",
            "rm -rf ./*",
            "rm -rf ??*",
            "rm -rf ROOT/work/*",
            "rm -rf .*",
            "rm -rf sub/**",
            "rm -rf /*.gone",
            "rm -rf ../*.gone",
            "rm -rf away/*.gone",
            "rm -rf .git/*.gone",
            "rm -rf */x",
            "rm -rf */",
            "rm -rf 폴*",
            "cd ./sub && rm *",
            // Through a link.
            "rm -rf away/",
            "rm -rf away/x",
            "rm -rf away/*",
            "rm -rf near/../../../out",
            "rm -rf sub/up/",
            "cd ./away && rm -rf x",
            // Characters that can mean something else.
            "rm -rf ~",
            "rm -rf ~/work/dist",
            "rm -rf ~+/dist",
            "rm -rf dist~sub",
            "rm -rf dist#x",
            "rm -rf ^dist",
            "rm -rf =ls",
            "rm -rf a=b",
            "rm -rf a:b",
            "rm -rf a,b",
            "rm -rf %1",
            "rm -rf !x",
            "rm -rf [d]ist",
            "rm -rf dist/[.]./x",
            "rm -rf {dist,../out}",
            "rm -rf dist(N)",
            "rm -rf $X",
            "rm -rf \"$X\"/",
            "rm -rf -- \"$X\"/",
            "rm -rf -- \"${X:-dist}\"",
            "rm -rf $(cat list)",
            "rm -rf `cat list`",
            "rm -rf \"`cat list`\"",
            "rm -rf $'..'",
            "rm -rf a\\ b",
            r"rm -rf dist \N../out",
            "rm -rf dist\\",
            "rm -rf \\\ndist",
            "rm -rf 'dist'/x",
            "rm -rf dist'x'",
            "rm -rf 'dist",
            "rm -rf \"dist",
            "rm -rf 'a*'",
            "rm -rf dist\tx",
            "rm -rf 'dist\u{a0}x'",
            "rm -rf dist\u{200b}",
            r"rm -rf 'dist\u{a0}x'",
            "rm -rf dist # comment",
            // Redirections, other than a few as words of their own.
            "rm -rf 2024>/dev/null",
            "rm -rf '2024'>/dev/null",
            r"rm -rf \2024>/dev/null",
            "rm -rf 2024&>/dev/null",
            "rm -rf dist &>/dev/null",
            "rm -rf dist>/dev/null",
            "rm -rf dist >log",
            "rm -rf dist > /dev/null",
            "rm -rf dist >/dev/nullx",
            "rm -rf dist >>/dev/null",
            "rm -rf dist 2>&1 ../out",
            "rm -rf dist 2>&12",
            "rm -rf dist>&2 ../out",
            ">/dev/null rm -rf dist",
            "rm -rf dist <<EOF\nx\nEOF",
            // Another separator.
            "rm -rf dist | cat",
            "rm -rf dist &",
            "rm -rf dist & ls",
            // Options that are not known, or after a path.
            "rm -rf --no-preserve-root dist",
            "rm --files dist",
            "rm - dist",
            "rm dist -rf",
            "rmdir -p sub/deep",
            "rmdir --parents sub/deep",
            // Another way to run a removal.
            r"\rm -rf dist",
            "'rm' -rf dist",
            "/bin/rm -rf dist",
            "RM -rf dist",
            "ls | xargs rm",
            "sudo rm -rf dist",
            "env rm -rf dist",
            "command rm -rf dist",
            "time rm -rf dist",
            "bash -c 'rm -rf dist'",
            "git rm -r dist",
            "echo 'rm -rf dist'",
            "for d in dist; do rm -rf dist; done",
            "if true; then rm -rf dist; fi",
            "(cd ./sub && rm -rf deep)",
            "! rm -rf dist",
            // A second removal that the text does not name.
            "rm -rf dist; D=clean; git $D -fdx ../backups",
            "rm -rf dist; T=r; ${T}m -rf ../out",
            "rm -rf dist && export T=r && \"$T\"m -rf ../out",
            "rm -rf dist; read T; $T -rf ../out",
            "rm -rf dist; printf -v T r; ${T}m -rf ../out",
            "rm -rf dist; for T in r; do ${T}m -rf ../out; done",
            "rm -rf dist; `cat x` -rf ../out",
            "rm -rf dist x; $_ -rf ../out",
            "rm -rf dist; T=/bin/r; T+=m; ~T -rf ../out",
            "rm -rf dist; /bin/r? -rf ../out",
            "rm -rf dist; r{m,} -rf ../out",
            "rm -rf dist; if true; then r[m] -rf ../out; fi",
            "rm -rf dist; . ./x.sh",
            "rm -rf dist && source x.sh",
            "rm -rf dist && X=1 eval x",
            "rm -rf dist && (e''val x)",
            "rm -rf dist; env -i r{m,} -rf ../out",
            "rm -rf dist; bash -c 'true; r{m..m} -rf ../out'",
            "rm -rf dist; true | /bin/BASH -c \"r{m,} -rf ../out\"",
            "rm -rf dist; echo 'r{m,} -rf ../out' | 'z'sh",
            "rm -rf dist; echo 'r{m,} -rf ../out' > x; . ./x",
            "rm -rf dist; X+=a r{m..m} -rf ../out",
            "rm -rf dist; X+=a . ./x",
            "rm -rf dist; X+=1 r{m,} -rf ../out",
            "rm -rf dist; some-runner r{m,} -rf ../out",
            "rm -rf dist; >&log r{m,} -rf ../out",
            "rm -rf dist; >|log r{m,} -rf ../out",
            "rm -rf dist; >|log r[m] -rf ../out",
            "rm -rf dist; >&log r[m] -rf ../out",
            "rm -rf dist; >& log r[m] -rf ../out",
            "rm -rf dist; > log . ./x",
            "rm -rf dist; > log watch 'r{m,} -rf ../out'",
            "rm -rf dist; > log ls",
            "rm -rf dist; 2>/dev/null ls",
            "rm -rf dist; X='a b' . ./x; echo \\\\",
            "rm -rf dist; printf \"r\\155 -rf ../out #>\"|sh",
            "rm -rf dist; printf \"r\\155 -rf ../out #>\"&sh",
            "rm -rf dist; printf \"done\\n\"",
            "rm -rf dist; npm run build \\\n --all",
            "rm -rf dist; ls # all",
            "rm -rf dist; cat <<x\nx",
            "rm -rf dist; >! log r[m] -rf ../out",
            "rm -rf dist; function f { r{m,} -rf ../out; }; f",
            "rm -rf dist; function f { ls; }; f",
            "rm -rf dist; coproc r{m,} -rf ../out",
            "rm -rf dist; coproc ls",
            "rm -rf dist; grep x a.log | python3",
            "rm -rf dist; rbash -c 'x'",
            "rm -rf dist; npx -c 'r{m,} -rf ../out'",
            "rm -rf dist; npx -y --call='r{m,} -rf ../out'",
            "rm -rf dist; echo x | make -f -",
            "rm -rf dist; echo x | make -f- all",
            "rm -rf dist; echo x | make --file=/dev/stdin",
            "rm -rf dist; make --eval='x:;r{m,} -rf ../out' x",
            "rm -rf dist; echo x | crontab -",
            "rm -rf dist; echo 'r{m,} -rf ../out' > x.sh; bash x.sh",
            "rm -rf dist; cp x y.sh && sh y.sh",
            "rm -rf dist; echo x | bash x.sh",
            "rm -rf dist; bash",
            "rm -rf dist; bash -x x.sh",
            "rm -rf dist; bash +x -c 'x'",
            "rm -rf dist; bash *.sh",
            "rm -rf dist; bash /dev/stdin <x",
            "rm -rf dist; BASH_ENV=x bash x.sh",
            "rm -rf dist; bash \"a\\b.sh\"",
            "rm -rf dist; pnpm exec bash -c 'x'",
            "rm -rf dist; pnpm exec bash x.sh",
            "rm -rf dist; npm exec -c 'r{m,} -rf ../out'",
            "rm -rf dist; npm exec -- -c 'x'",
            "rm -rf dist; npm exec -- r[m] -rf ../out",
            "rm -rf dist; yarn exec r? -rf ../out",
            "rm -rf dist; pnpm exec",
            "rm -rf dist; pnpm exec vim x",
            "rm -rf dist; some-runner exec tsc",
            "rm -rf dist; grep x a.log |& node build.js",
            "rm -rf dist; bun -e 'x'",
            "rm -rf dist; node -p 'x'",
            "rm -rf dist; deno eval 'x'",
            "rm -rf dist; php -r 'x'",
            "rm -rf dist; osascript -e 'x'",
            "rm -rf dist; pwsh x.ps1",
            "rm -rf dist; awk 'BEGIN { system(\"r\" \"m -rf ../out\") }'",
            "rm -rf dist; sed '1e r[m] -rf ../out' a.log",
            "rm -rf dist; awk '{print $1}' a.log",
            "rm -rf dist; rg 'x$' a.log",
            "rm -rf dist; python3 -c 'x'",
            "rm -rf dist; echo x | python3.12",
            "rm -rf dist; perl -e 'x'",
            "rm -rf dist; node - <x",
            "rm -rf dist; ssh host 'x'",
            "rm -rf dist; watch 'r{m,} -rf ../out'",
            "rm -rf dist; time npm run build",
            "rm -rf dist; find sub -type f -exec cat {} +",
            "rm -rf dist; git rebase --exec 'r{m,} -rf ../out' x",
            "rm -rf dist; git -c alias.x='!r{m,} -rf ../out' x",
            "rm -rf dist; command -p r? -rf ../out",
            "rm -rf dist; nohup /bin/r? -rf ../out",
            "rm -rf dist; some-runner /bin/r? -rf ../out",
            "rm -rf dist; some-runner ../../bin/r? -rf ../out",
            "rm -rf dist; echo ../out | xargs -n 1 r{m,} -rf",
            "rm -rf dist; > /dev/null r{m,} -rf ../out",
            "rm -rf dist; 2>&1 r{m,} -rf ../out",
            "rm -rf dist; r{m..m} -rf ../out",
            "rm -rf dist; git cl{ean,} -fdx",
            "rm -rf dist; git cle{a..a}n -fdx",
            "rm -rf dist; find ../out -delet{e,}",
            "rm -rf dist; find ../out -exec r{m,} {} +",
            "rm -rf dist; echo x\\\\\nr{m,} -rf ../out",
            "rm -rf dist; echo x\\\\\neval x",
            "rm -rf dist; ev\\\nal x",
            "rm -rf dist; /bin/r(m|x) -rf ../out",
            "rm -rf dist; /bin/r(m) -rf ../out",
            "rm -rf dist; /bin/(r)m -rf ../out",
            "rm -rf dist; /bin/r[m](N) -rf ../out",
            "rm -rf dist; /bin/r@(m) -rf ../out",
            "rm -rf dist; /bin/r^x -rf ../out",
            "rm -rf dist; /bin/r#m -rf ../out",
            "rm -rf dist; X=~ cp x .",
            "rm -rf dist; cp x --to=~/y",
            "rm -rf dist; cp \"$X\" .",
            "rm -rf dist; echo '$X' | sh",
            "rm -rf dist; grep '$X' a.log | sh",
            "rm -rf dist; sudo -u me r{m,} -rf ../out",
            "rm -rf dist; grep x a.log # it's\n$X -rf ../out # '",
            "rm -rf dist; grep x <<x\ngrep it's\nx\n$X -rf ../out '",
            "rm -rf dist; bash -c '$X -rf ../out'",
            "rm -rf dist; trap '$X' EXIT",
            "rm -rf dist; $'\\x72m' -rf ../out",
            "rm -rf dist; echo it # it's\n$X -rf ../out # '",
            "rm -rf dist; cat <<x\nit's\nx\n$X -rf ../out '",
            "rm -rf dist; echo \\'$X\\'",
            "rm -rf dist; grep 'x",
            // `find` always.
            "find dist -delete",
            "find dist -name '*.map' -delete",
            "find dist -type f ../out -delete",
            "find dist ../out -delete",
            "find . -delete",
            // Nothing else comes before it.
            "true && rm -rf dist",
            "true; rm -rf dist",
            "ls\nrm -rf dist",
            "echo x && rm -rf dist",
            "printf x && rm -rf dist",
            "printf -v x y && rm -rf dist",
            "test -d dist && rm -rf dist",
            "[ -d dist ] && rm -rf dist",
            "mkdir new && rm -rf new",
            "touch x && rm -rf dist",
            "ln -s x y && rm -rf dist",
            "mv dist x && rm -rf x",
            "set -e && rm -rf dist",
            "export X=1 && rm -rf dist",
            "X=1 && rm -rf dist",
            "X=1 rm -rf dist",
            "./setup.sh && rm -rf dist",
            "RM -rf dist && rm -rf dist",
            // `cd` to a folder that is not plain, not there or not inside.
            "cd sub && rm -rf deep",
            "cd .. && rm -rf dist",
            "cd ./sub/.. && rm -rf dist",
            "cd ./away/.. && rm -rf dist",
            "cd ../out && rm -rf x",
            "cd ROOT/out && rm -rf x",
            "cd ROOT && rm -rf dist",
            "cd / && rm -rf dist",
            "cd && rm -rf dist",
            "cd - && rm -rf dist",
            "cd ~ && rm -rf dist",
            "cd $X && rm -rf dist",
            "cd ./s* && rm -rf deep",
            "cd ./not-there && rm -rf ../dist",
            "cd ./sub deep && rm -rf x",
            "cd -P ./sub && rm -rf deep",
            "cd ./sub; rm -rf ../dist",
            "cd ./sub || rm -rf ../dist",
            "cd ./sub\nrm -rf ../dist",
            "cd ./sub && rm -rf ../sub",
            "pushd ./sub && rm -rf deep",
            // Another removal after it.
            "rm -rf dist && rm -rf dist",
            "rm -rf dist; sudo rm x",
            "rm -rf dist; RM -rf ../out",
            "rm -rf dist; Rm -rf ../out",
            "rm -rf dist; r''m -rf ../out",
            r"rm -rf dist; r\m -rf ../out",
            "rm -rf dist; unlink ../out/f",
            "rm -rf dist; rmdir ../out/x",
            "rm -rf dist; git clean -fdx ../out",
            "rm -rf dist; git -C ../out clean -fdx",
            "rm -rf dist; find ../out -delete",
        ] {
            assert!(!tree.allows(command), "{command}");
        }
        assert!(!tree.allows_from("work/sub", "rm -rf ../sub"), "where the shell is");
        assert!(!tree.allows_from("work/sub/deep", "rm -rf ../../sub"), "above where the shell is");
        assert!(!tree.allows_from("out", "rm -rf x"));
        assert!(!tree.allows_from("gone", "rm -rf x"));
    }

    /// Everything is inside of the home folder.
    #[test]
    fn a_session_in_the_home_folder_asks() {
        let tree = Tree::new("home");
        let home = tree.home();
        for folder in [home.clone(), tree.0.clone(), PathBuf::from("/")] {
            let places = Places::new(&home, &[folder], &home).expect("places");
            assert!(!stays_inside("rm -rf work/dist", &places, |_| false));
        }
        assert!(Places::new(Path::new("work"), &[], &home).is_none(), "a folder that says nothing");
    }

    /// Numbers that look random and are the same for the same seed.
    pub(super) struct Dice(pub(super) u64);

    impl Dice {
        pub(super) fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            usize::try_from(self.0 >> 33).expect("31 bits") % n
        }

        pub(super) fn one<'a>(&mut self, of: &[&'a str]) -> &'a str {
            of[self.below(of.len())]
        }

        /// Mostly one of `usual`, so that enough commands are allowed.
        fn mostly<'a>(&mut self, usual: &[&'a str], risky: &[&'a str]) -> &'a str {
            if self.below(4) > 0 { self.one(usual) } else { self.one(risky) }
        }
    }

    fn random_command(dice: &mut Dice) -> String {
        const PLAIN_START: &[&str] = &["", "", "", "cd ./sub && ", "cd ROOT/more && ", "cd './a b' && ", "cd ./sub && cd ./deep && "];
        const RISKY_START: &[&str] = &[
            "cd sub && ", "cd .. && ", "cd ./away && ", "cd ./sub/up && ", "cd ./sub/.. && ", "cd ./sub; ", "cd ./sub || ", "cd ./sub &&\n",
            "cd ./sub | ", "cd ./sub & ", "cd ROOT/out && ", "cd ROOT && ", "cd ~ && ", "cd - && ", "cd && ", "cd 2>/dev/null && ",
            "cd ./2024>/dev/null && ", "cd ./sub >/dev/null && ", "cd ./sub 2>&1 && ", "CDPATH=ROOT/out; ", "HOME=ROOT/out; ", "HOME=ROOT/out ",
            "printf -v HOME ROOT/out; ", "echo x | ", "echo x; ", "true && ", "set -f; ", "! ", "( ", "{ ", "time ", "command ", "x=.. && ",
        ];
        const RISKY_NAME: &[&str] = &["RM", "\\rm", "'rm'", "r''m", "rm\\\n", "find", "unlink", "rmdir -p", "command rm", "rm -- --"];
        const OPTIONS: &[&str] = &["-rf ", "-rf ", "-r ", "-f ", "-rf -- ", "-v --force ", ""];
        const RISKY_OPTIONS: &[&str] = &["-P ", "--no-preserve-root ", "-- -- ", "- ", "-rf - ", "\"-rf\" ", "-x ", "--one-file-system "];
        const PLAIN: &[&str] = &[
            "dist", "dist/", "./dist", "sub/deep", "'a b'", "\"a b\"", "2024", "폴더", "*.log", "dist/*", "dist/a*s", "?.log", "away", "near",
            "sub/../dist", "../dist", "ROOT/work/dist", "ROOT/more/x", "not-there", "deep", "../sub/deep", "x", "logs/x", "sub/?",
        ];
        const RISKY: &[&str] = &[
            "..", ".", "...", ".../x", "sub/..../x", "'...'", "../gone", "gone/../../x", "../..", "../out", "../2024", "/", "*", "./*", ".*", "**", "sub/**", "*/", "*/x", "away/", "away/x", "away/*", "near/..",
            "near/../..", "sub/up", "sub/up/", "sub/up/dist", "sub/up/..", ".git", ".git/refs", "nested", "n*", "~", "~/out", "~+", "~-", "~root",
            "$HOME", "\"$HOME\"/out", "$OLDPWD", "\"\"", "''", "'dist", "\"dist", "'dist'/..", "dist'/..'", "{dist,../out}", "{x,..}", "{..,.}", "{.git,x}", "[.][.]", "dist/[.]./..",
            "d*~sub", "dist#", "^x", "=x", "$'..'", "\\.\\.", "\\", "\\\n..", "-rf", "--", "!x", "%1", "a=~", "`x`", "$(x)", "(N)", "*(N)", "@(..)",
            "+(.)", "../o?t", "'..'", "\"..\"/out", "'*'", "dist/../..", "DIST", ".GIT", "\u{a0}", "dist\u{a0}..", "\t..",
        ];
        const PLAIN_END: &[&str] = &["", "", "", " 2>/dev/null", " >/dev/null", " >/dev/null 2>&1"];
        const RISKY_END: &[&str] = &[
            ">/dev/null", "2024>/dev/null", " 2024>/dev/null", " '2024'>/dev/null", " \\2024>/dev/null", " ../2024>/dev/null", "&>/dev/null",
            " &>/dev/null", ">&2 ..", " 2>&1 ..", " 2>&1..", " >/dev/null ..", " >/dev/null/..", " >>x ..", " > ..", " <x ..", " 1>x", " 2>&-",
        ];
        const PLAIN_AFTER: &[&str] = &["", "", "", " && echo x", "; echo x", " || true", "\necho x"];
        const RISKY_AFTER: &[&str] = &[
            " && rm -rf ../out", "; rm -rf ..", "; RM -rf ../out", "; r''m -rf ../out", "; r\\m -rf ../out", "; 'rm' -rf ../out", "; rmdir ../out/x",
            "; unlink ../out/f", "; git clean -fdx ../out", "; find ../out -delete", " | cat", " & echo x", " &", " ;; x", " }", " )", "\\\n ..", " \\\n..",
            "\n..", " # x", " <<x\n..\nx", "; T=r; ${T}m -rf ../out", "; T=r && \"$T\"m -rf ..", "; for T in r; do ${T}m ../out; done",
            "; r{m,} -rf ../out", "; printf -v T r; ${T}m -rf ../out", "; read T; r${T}m -rf ../out", "; export T=m; r$T -rf ../out", "; echo $?",
            "; >&/dev/null r{m,} -rf ../out", "; >|/dev/null r{m,} -rf ../out", "; function f { r{m,} -rf ../out; }; f", "; coproc r{m,} -rf ../out",
            "; X+=1 r{m,} -rf ../out", "; bash x.sh", " && sh x.sh r", "; bash -c 'r{m,} ..'", "; npm exec -- r{m,} ..", " && pnpm exec tsc", "; eval 'true; r{m..m} -rf ../out'", "; X+=a r{m..m} -rf ../out", "; X+=a eval 'r{m,} ..'", "; awk 'BEGIN { system(\"r\" \"m ..\") }'",
            "; r{m..m} -rf ../out", "; >/dev/null r{m,} -rf ../out", "; > /dev/null r{m,} ..", "; echo x\\\\\nr{m,} -rf ../out", "; echo x\\\nr{m,} ..",
            "; echo '$T' \"it's\"", "; grep 'x$' a.log", "; awk '{print $1}' a.log", "; echo HEAD~1", "; mkdir -p x/{a,b}", "; echo '\nr{m,} ..'",
            "; echo it # it's\nr{m,} -rf ../out # '", "; echo \\'; r{m,} -rf ../out; echo \\'", "; \"r\"{m,} -rf ../out", "; X='a b' r{m,} -rf ../out",
        ];
        const ANY: &[&str] = &[" ", "'", "\"", "\\", "/", ".", "..", "*", "~", "$", ">", "<", "&", "|", ";", "\n", "-", "2", "=", "#", "{", "(", "[", "!"];
        // At most one risky part most of the time: with more of them, nothing is allowed.
        let risky = dice.below(12);
        let mut pick = |part: usize, usual: &[&'static str], other: &[&'static str]| {
            if risky == part { dice.one(other) } else if risky == 11 { dice.mostly(usual, other) } else { dice.one(usual) }
        };
        let mut command = pick(0, PLAIN_START, RISKY_START).to_owned();
        command += pick(1, &["rm", "rm", "rm", "rmdir"], RISKY_NAME);
        command += " ";
        command += pick(2, OPTIONS, RISKY_OPTIONS);
        command += pick(3, PLAIN, RISKY);
        for part in 4..=5 {
            command += pick(part, &["", "", " dist", " 2024", "  not-there", " sub/deep"], &[" ..", " ../out", "\t..", "..", " -- ..", " ~", "/.."]);
        }
        command += pick(6, PLAIN_END, RISKY_END);
        command += pick(7, PLAIN_AFTER, RISKY_AFTER);
        if risky == 8 {
            let places: Vec<_> = command.char_indices().map(|(at, _)| at).collect();
            command.insert_str(places[dice.below(places.len())], dice.one(ANY));
        }
        command
    }

    /// Commands made of parts that shells read in surprising ways. Whatever is allowed runs in real shells, where `rm`
    /// only writes down what it gets, and must lead nowhere outside, also where nothing is. `COZZLE_REMOVAL_CASES` runs
    /// more of them, and `COZZLE_REMOVAL_SEED` others.
    #[test]
    fn what_is_allowed_stays_inside_in_a_real_shell() {
        const CASES: usize = 1_000;
        const SEED: u64 = 0x9E37_79B9_7F4A_7C15;
        /// So many commands fit into the arguments of one process.
        const AT_ONCE: usize = 500;
        let tree = Tree::new("shell");
        // The shells and the check do find an escape.
        let escaping = ["rm -rf ../out", "rm -rf ../gone", "rm -rf away/gone/x","cd .. && rm -rf '2024'>/dev/null", "cd sub && rm -rf dist", "rm -rf away/x", "rm -rf ~/out", "rm -rf .git", "T=r; ${T}m -rf ../out", "r{m,} -rf ../out"];
        let runs: Vec<_> = shells().into_iter().map(|shell| tree.run_all(shell, &escaping)).collect();
        for (at, command) in escaping.iter().enumerate() {
            assert!(runs.iter().flat_map(|run| &run[at]).any(|call| tree.escapes(call).is_some()), "{command}");
        }
        let cases = std::env::var("COZZLE_REMOVAL_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(CASES);
        let seed: u64 = std::env::var("COZZLE_REMOVAL_SEED").ok().and_then(|n| n.parse().ok()).unwrap_or(SEED);
        println!("COZZLE_REMOVAL_SEED={seed} COZZLE_REMOVAL_CASES={cases}");
        // Zero would only give zeros.
        let mut dice = Dice(seed.max(1));
        let commands: Vec<_> = (0..cases).map(|_| random_command(&mut dice)).collect();
        let allowed: Vec<_> = commands.iter().map(String::as_str).filter(|command| tree.allows(command)).collect();
        let mut removals = 0;
        for shell in shells() {
            for some in allowed.chunks(AT_ONCE) {
                for (command, calls) in some.iter().zip(tree.run_all(shell, some)) {
                    assert!(calls.len() <= 1, "{shell:?} removes more than once: {command:?}");
                    removals += calls.len();
                    let escape = calls.iter().find_map(|call| tree.escapes(call));
                    assert_eq!(escape, None, "{shell:?} {command:?} {calls:?}");
                }
            }
        }
        println!("{cases} commands, {} allowed, {removals} calls of rm in {} shells", allowed.len(), shells().len());
        assert!(allowed.len() > cases / 20 && removals > allowed.len(), "too few to prove anything: {} of {cases}", allowed.len());
    }
}
