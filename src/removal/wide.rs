//! The wider step of what `super` allows: `unlink`, `find … -delete`, `git clean`, checks and variables before the
//! removal, and Windows.
//!
//! It reads one simple command after the other, up to the removal. Paths are judged by the files that are there now, so
//! nothing before the removal may change a file, not even another removal: with `.gitignore` gone, `git clean` takes
//! more. Any other command may follow. As in `super`, a word that a shell could read in more than one way is a no.

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use super::{Places, REDIRECTIONS, has_dots, is_end, is_free, is_pattern, is_plain, is_strictly_inside, may_go, targets};

/// Entries of a folder tree to look at before the user is asked instead.
const MOST_ENTRIES: usize = if cfg!(test) { 500 } else { 50_000 };

/// What the command can use besides the folders.
pub struct Tools<'a> {
    /// Whether a text names a removal.
    pub names_removal: &'a dyn Fn(&str) -> bool,
    /// The top folder of the repository that Git uses in a folder.
    pub git_top: &'a dyn Fn(&Path) -> Option<PathBuf>,
}

/// Whether all that `command`, for bash or zsh, removes is strictly inside `places`, and it removes something.
pub fn stays_inside(command: &str, places: &Places, tools: &Tools, on_windows: bool) -> bool {
    Reader { places, tools, on_windows, vars: HashMap::new(), unsure: Vec::new(), has_assigned: false }.check(command).is_some()
}

struct Word {
    /// Without quotes, and with the values of variables.
    text: String,
    /// Only characters that mean themselves everywhere, and unquoted `*` and `?`. Otherwise a quoted text to print or to
    /// compare with, never a path.
    is_path: bool,
    /// It has a `*` or `?` that the shell replaces.
    is_replaced: bool,
}

enum Known {
    /// It only removes what may go.
    Removal,
    /// It changes nothing.
    Harmless,
    /// The shell is in one of these folders after it.
    Moves(Vec<PathBuf>),
}

struct Reader<'a> {
    places: &'a Places,
    tools: &'a Tools<'a>,
    on_windows: bool,
    vars: HashMap<String, String>,
    /// Variables that are set only when an earlier command of the same `&&` chain worked.
    unsure: Vec<String>,
    /// It has set a variable, also one that `vars` no longer knows.
    has_assigned: bool,
}

impl Reader<'_> {
    fn check(&mut self, command: &str) -> Option<()> {
        let mut rest = command;
        // Where the shell can be now, and all the folders it was in. After `cd ./a && b; c` nobody knows which of them.
        let mut here = vec![self.places.cwd.clone()];
        let mut all = here.clone();
        let mut is_sure = true;
        // After `||` a command can be left out and the next one run all the same, until the chain ends.
        let mut is_after_or = false;
        loop {
            rest = rest.trim_start_matches([' ', '\n']);
            let end = if let Some((name, value, end)) = self.assignment(rest).filter(|_| !is_after_or) {
                if !is_sure {
                    self.unsure.push(name.clone());
                }
                self.vars.insert(name, value);
                self.has_assigned = true;
                end
            } else {
                let (words, end) = self.simple_command(rest)?;
                match self.know(&words, &here)? {
                    Known::Removal => {
                        // `T=rm; rm -rf dist; $T -rf ../x`: a variable can hide a second removal. zsh also takes `~T`.
                        let can_hide = self.has_assigned && end.contains(['$', '~']);
                        return (!can_hide && !(self.tools.names_removal)(end)).then_some(());
                    }
                    Known::Harmless => {}
                    Known::Moves(_) if is_after_or => return None,
                    Known::Moves(to) => {
                        all.extend(to.iter().cloned());
                        here = to;
                    }
                }
                end
            };
            if let Some(next) = end.strip_prefix("&&") {
                (rest, is_sure) = (next, false);
                continue;
            }
            // The chain ends, and nobody knows how far it came.
            here.clone_from(&all);
            for name in self.unsure.drain(..) {
                self.vars.remove(&name);
            }
            is_after_or = end.starts_with("||");
            is_sure = !is_after_or;
            rest = end.strip_prefix("||").or(end.strip_prefix([';', '\n'])).unwrap_or(end);
        }
    }

    /// None: a removal that is not for sure inside, or a command that is not known here.
    fn know(&self, words: &[Word], here: &[PathBuf]) -> Option<Known> {
        let (name, args) = words.split_first()?;
        let is_removal = match (name.text.as_str(), args.first().map(|arg| arg.text.as_str())) {
            ("rm" | "rmdir", _) => here.iter().all(|cwd| self.removes(&name.text, args, cwd).is_some()),
            ("unlink", _) if !self.on_windows => here.iter().all(|cwd| self.unlinks(args, cwd).is_some()),
            ("find", _) if !self.on_windows && args.iter().any(|arg| arg.text == "-delete") => {
                here.iter().all(|cwd| self.finds(args, cwd).is_some())
            }
            ("git", Some("clean")) if !self.on_windows => here.iter().all(|cwd| self.cleans(&args[1..], cwd).is_some()),
            _ => return self.prepare(&name.text, args, here),
        };
        is_removal.then_some(Known::Removal)
    }

    /// A command that may come before a removal, because it changes no file.
    fn prepare(&self, name: &str, args: &[Word], here: &[PathBuf]) -> Option<Known> {
        let is_check = |what: &Word| matches!(what.text.as_str(), "-d" | "-e" | "-f");
        let is_file = |arg: &Word| arg.is_path && !arg.text.starts_with('-') && !is_pattern(&arg.text);
        let is_test = |args: &[Word]| matches!(args, [what, path] if is_check(what) && is_file(path));
        let is_harmless = match name {
            "echo" | "ls" | "pwd" | "true" => true,
            "test" => is_test(args),
            "[" => args.split_last().is_some_and(|(last, args)| last.text == "]" && is_test(args)),
            "cd" => return here.iter().map(|cwd| self.enter(cwd, args)).collect::<Option<_>>().map(Known::Moves),
            _ => false,
        };
        is_harmless.then_some(Known::Harmless)
    }

    /// `super::enter`. On Windows a path from `/` starts with a drive that only the shell knows.
    fn enter(&self, cwd: &Path, args: &[Word]) -> Option<PathBuf> {
        let args = self.paths(args)?;
        super::enter(cwd, &args, self.places)
    }

    fn removes(&self, name: &str, args: &[Word], cwd: &Path) -> Option<()> {
        let args = self.paths(args)?;
        targets(name, &args)?.iter().try_for_each(|target| self.may_go(target.text, cwd))
    }

    fn unlinks(&self, args: &[Word], cwd: &Path) -> Option<()> {
        let args = self.paths(args)?;
        let [path] = without_end(&args, |arg| arg.text) else {
            return None;
        };
        (!path.text.starts_with('-') && !is_pattern(path.text)).then_some(())?;
        self.may_go(path.text, cwd)
    }

    fn may_go(&self, target: &str, cwd: &Path) -> Option<()> {
        if self.on_windows {
            (!is_pattern(target) && !target.split('/').any(|part| part == "..")).then_some(())?;
            no_links(&cwd.join(target))?;
        }
        may_go(target, cwd, self.places)
    }

    /// The words when all of them can be paths or options.
    fn paths<'a>(&self, words: &'a [Word]) -> Option<Vec<super::Word<'a>>> {
        let is_known = |word: &Word| word.is_path && !(self.on_windows && word.text.starts_with('/'));
        let words = words.iter().map(|word| is_known(word).then_some(super::Word { text: &word.text, is_quoted: false }));
        words.collect()
    }

    /// `find <folders> <tests> -delete`. Of the tests only the names count: without the others more could go, never less.
    fn finds(&self, args: &[Word], cwd: &Path) -> Option<()> {
        let (folders, tests) = args.split_at(args.iter().position(|arg| arg.text.starts_with('-'))?);
        let (last, tests) = tests.split_last()?;
        if folders.is_empty() || last.text != "-delete" {
            return None;
        }
        let mut names = Vec::new();
        let mut tests = tests.iter();
        while let Some(test) = tests.next() {
            match test.text.as_str() {
                "-name" | "-iname" => names.push(pattern(tests.next()?)?),
                "-type" => tests.next().filter(|kind| matches!(kind.text.as_str(), "f" | "d" | "l")).map(|_| ())?,
                "-mtime" | "-mmin" | "-size" | "-maxdepth" | "-mindepth" => {
                    tests.next().filter(|number| is_number(&number.text)).map(|_| ())?;
                }
                "-empty" => {}
                "-not" => {
                    tests.next().filter(|test| matches!(test.text.as_str(), "-name" | "-iname" | "-path" | "-ipath"))?;
                    pattern(tests.next()?)?;
                }
                _ => return None,
            }
        }
        let can_match = |name: &str| names.iter().all(|pattern| can_match(pattern, name));
        folders.iter().try_for_each(|folder| self.finds_in(folder, cwd, &can_match))
    }

    /// Whether all that `can_match` in the tree of `folder` may go. The folder can be a whole folder of `places`.
    fn finds_in(&self, folder: &Word, cwd: &Path, can_match: &dyn Fn(&str) -> bool) -> Option<()> {
        /// Files and folders that Git makes for a while, so they may not be there now.
        const GIT_FILES: &[&str] = &[
            "index.lock", "HEAD.lock", "config.lock", "packed-refs.lock", "shallow.lock", "gc.pid", "gc.log", "FETCH_HEAD", "ORIG_HEAD",
            "MERGE_HEAD", "MERGE_MSG", "MERGE_MODE", "MERGE_RR", "AUTO_MERGE", "SQUASH_MSG", "COMMIT_EDITMSG", "CHERRY_PICK_HEAD",
            "REVERT_HEAD", "REBASE_HEAD", "BISECT_LOG", "BISECT_START", "rebase-merge", "rebase-apply", "sequencer", "tmp_pack_x",
            "tmp_idx_x", "tmp_rev_x", "tmp_obj_x", "pack-x.pack", "pack-x.idx", "pack-x.rev",
        ];
        let text = folder.text.as_str();
        if !folder.is_path || is_pattern(text) || cwd.join(text.trim_end_matches('/')).is_symlink() {
            return None;
        }
        let top = cwd.join(text).canonicalize().ok()?;
        let is_place = self.places.folders.contains(&top);
        (is_place || is_strictly_inside(&top, self.places)).then_some(())?;
        let may_go = |path: &Path| is_free(path, cwd, self.places);
        let last = text.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let own_name = top.file_name()?.to_str()?;
        if (can_match(last) || can_match(own_name)) && !may_go(&top) {
            return None;
        }
        let mut seen = 0;
        let mut folders = vec![top];
        while let Some(folder) = folders.pop() {
            if !folder.is_dir() {
                continue;
            }
            for entry in fs::read_dir(&folder).ok()? {
                seen += 1;
                let entry = entry.ok().filter(|_| seen <= MOST_ENTRIES)?;
                let name = entry.file_name();
                let name = name.to_str()?;
                let is_git = name.eq_ignore_ascii_case(".git");
                if (can_match(name) && !may_go(&entry.path())) || (is_git && GIT_FILES.iter().any(|file| can_match(file))) {
                    return None;
                }
                if entry.file_type().ok()?.is_dir() {
                    folders.push(entry.path());
                }
            }
        }
        Some(())
    }

    /// `git clean` in a folder of `places`. It removes only below the folder it runs in. Never with `-x` or `-X`: nobody
    /// gets ignored files back, such as `.env`. Nor with two `-f`, which would remove repositories in it as well.
    fn cleans(&self, args: &[Word], cwd: &Path) -> Option<()> {
        let mut forced = 0;
        let options = args.iter().take_while(|arg| arg.text.starts_with('-') && arg.text != "--").count();
        let (options, paths) = args.split_at(options);
        for option in options {
            match option.text.as_str() {
                "--force" => forced += 1,
                "--quiet" | "--dry-run" => {}
                short => {
                    let letters = short.strip_prefix('-').filter(|letters| !letters.is_empty())?;
                    letters.chars().all(|c| "dfnq".contains(c)).then_some(())?;
                    forced += letters.matches('f').count();
                }
            }
        }
        let paths = without_end(paths, |path| &path.text);
        // Git takes them from the text alone, so nothing leads out without `..`.
        let is_below = |path: &Word| {
            let parts = Path::new(&path.text).components();
            path.is_path && !is_pattern(&path.text) && !path.text.starts_with('-') && parts.clone().next().is_some()
                && parts.into_iter().all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        };
        let is_place = self.places.folders.iter().any(|place| place == cwd);
        let is_inside = is_place || is_strictly_inside(cwd, self.places);
        // The settings of a repository can name another folder for its files.
        let is_its_own = (self.tools.git_top)(cwd).is_some_and(|top| cwd.starts_with(top));
        // Another folder that somebody works in could be one that Git doesn't know.
        let is_used = |used: &PathBuf| used != cwd && used.starts_with(cwd);
        let used = self.places.folders.iter().chain([&self.places.cwd]).any(is_used);
        (forced <= 1 && is_inside && is_its_own && !used && paths.iter().all(is_below)).then_some(())
    }

    /// `NAME=value` as a command of its own.
    fn assignment<'t>(&self, text: &'t str) -> Option<(String, String, &'t str)> {
        let (name, rest) = text.split_once('=').filter(|(name, _)| is_ordinary(name))?;
        let (value, end) = self.word(rest)?;
        let end = end.trim_start_matches(' ');
        let is_plain = value.is_path && !is_pattern(&value.text) && !value.text.is_empty();
        (is_plain && is_end(end)).then(|| (name.to_owned(), value.text, end))
    }

    /// The words of the first command in `text`, and what follows it. None when one can be read in more than one way.
    fn simple_command<'t>(&self, text: &'t str) -> Option<(Vec<Word>, &'t str)> {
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
                let (word, after) = self.word(rest).filter(|_| !is_redirected)?;
                words.push(word);
                rest = after;
            }
            (rest.starts_with(' ') || is_end(rest)).then_some(())?;
        }
    }

    /// One word: parts without quotes, in quotes, and variables from `vars`. It ends at a space or a separator.
    fn word<'t>(&self, text: &'t str) -> Option<(Word, &'t str)> {
        // The two words of a test. Anywhere else `[` starts a pattern.
        for bracket in ["[", "]"] {
            if let Some(rest) = text.strip_prefix(bracket).filter(|rest| rest.starts_with(' ') || is_end(rest)) {
                return Some((Word { text: bracket.into(), is_path: false, is_replaced: false }, rest));
            }
        }
        let mut word = Word { text: String::new(), is_path: true, is_replaced: false };
        let mut rest = text;
        while !(rest.starts_with(' ') || is_end(rest)) {
            let c = rest.chars().next()?;
            let after = &rest[c.len_utf8()..];
            rest = match c {
                '\'' => {
                    let (inside, after) = after.split_once('\'')?;
                    word.quote(inside)?;
                    after
                }
                '"' => self.double_quoted(after, &mut word)?,
                '$' => {
                    let (value, after) = self.variable(after)?;
                    // Without quotes some shells would split it.
                    (!value.contains(' ')).then_some(())?;
                    word.text.push_str(value);
                    after
                }
                c if is_plain(c) || matches!(c, '*' | '?') => {
                    word.is_replaced |= !is_plain(c);
                    word.text.push(c);
                    after
                }
                _ => return None,
            };
        }
        word.is_path &= !has_dots(&word.text);
        Some((word, rest))
    }

    fn double_quoted<'t>(&self, text: &'t str, word: &mut Word) -> Option<&'t str> {
        let mut rest = text;
        loop {
            let at = rest.find(['"', '$', '`', '\\', '!'])?;
            word.quote(&rest[..at])?;
            let after = &rest[at + 1..];
            match rest.as_bytes()[at] {
                b'"' => return Some(after),
                b'$' => {
                    let (value, after) = self.variable(after)?;
                    word.text.push_str(value);
                    rest = after;
                }
                _ => return None,
            }
        }
    }

    /// The value of `NAME` or `{NAME}` at the start of `text`, when this command has set it for sure.
    fn variable<'t>(&self, text: &'t str) -> Option<(&str, &'t str)> {
        let (name, rest) = match text.strip_prefix('{') {
            Some(inside) => inside.split_once('}')?,
            None => text.split_at(text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(text.len())),
        };
        // `$NAME[1]` and `$NAME:h` are a part of the value in zsh. A letter such as `é` can belong to the name.
        (!rest.starts_with(|c: char| matches!(c, '[' | ':') || !c.is_ascii())).then_some(())?;
        Some((self.vars.get(name)?, rest))
    }
}

impl Word {
    /// Adds a quoted text. It stays a path only while each character could stand without quotes, or is a space.
    fn quote(&mut self, text: &str) -> Option<()> {
        (!text.chars().any(char::is_control)).then_some(())?;
        self.is_path &= text.chars().all(|c| c == ' ' || is_plain(c));
        self.text.push_str(text);
        Some(())
    }
}

/// A name that no shell gives a meaning of its own.
fn is_ordinary(name: &str) -> bool {
    const NAMES: &[&str] = &[
        "APP", "BASE", "BUILD", "CACHE", "D", "DEST", "DIR", "DIST", "F", "FILE", "FOLDER", "NAME", "OUT", "OUTPUT", "P",
        "PROJECT", "ROOT", "SRC", "T", "TARGET", "TMP", "WORK",
    ];
    let is_one = |name: &str| NAMES.iter().any(|known| *known == name || known.to_ascii_lowercase() == name);
    let kind = name.strip_suffix("_DIR").or(name.strip_suffix("_dir"));
    is_one(name) || kind.is_some_and(is_one)
}

/// The pattern of a test on names. In quotes, or the shell would replace it.
fn pattern(word: &Word) -> Option<&str> {
    (!word.is_replaced && !word.text.is_empty()).then_some(word.text.as_str())
}

/// The words after a leading `--`.
fn without_end<T>(words: &[T], text: impl Fn(&T) -> &str) -> &[T] {
    match words.split_first() {
        Some((end, rest)) if text(end) == "--" => rest,
        _ => words,
    }
}

/// Whether `name` can match `pattern`, in any letter case. True when that is not clear.
fn can_match(pattern: &str, name: &str) -> bool {
    if !pattern.is_ascii() || pattern.contains(['[', '\\']) {
        return true;
    }
    let (pattern, name) = (pattern.to_ascii_lowercase(), name.to_ascii_lowercase());
    let (head, tail) = (pattern.split(['*', '?']).next(), pattern.rsplit(['*', '?']).next());
    name.starts_with(head.unwrap_or_default()) && name.ends_with(tail.unwrap_or_default())
}

/// A number of a test, as in `+7` or `-10k`.
fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text).trim_end_matches(['c', 'k', 'M', 'G']);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// Some when neither `path` nor anything in it is a link. What the programs of Windows do with one depends on their
/// version.
fn no_links(path: &Path) -> Option<()> {
    let mut left = vec![path.to_path_buf()];
    let mut seen = 0;
    while let Some(path) = left.pop() {
        let Ok(info) = fs::symlink_metadata(&path) else {
            continue;
        };
        seen += 1;
        (!info.is_symlink() && seen <= MOST_ENTRIES).then_some(())?;
        if info.is_dir() {
            for entry in fs::read_dir(&path).ok()? {
                left.push(entry.ok()?.path());
            }
        }
    }
    Some(())
}

/// Whether `command`, for PowerShell, is one removal of what is strictly inside `places`: `Remove-Item` or one of its
/// other names, after `cd` to a folder inside. Its path has no pattern, no variable and no list.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn powershell_stays_inside(command: &str, places: &Places) -> bool {
    powershell(command, places).is_some()
}

fn powershell(command: &str, places: &Places) -> Option<()> {
    const REMOVALS: &[&str] = &["remove-item", "ri", "rm", "rmdir", "rd", "del", "erase"];
    const MOVES: &[&str] = &["cd", "chdir", "sl", "set-location"];
    let mut here = vec![places.cwd.clone()];
    let mut has_removed = false;
    for command in command.split([';', '\n']).map(str::trim).filter(|command| !command.is_empty()) {
        // Nothing else is known there, and paths are judged by the files that are there now.
        (!has_removed).then_some(())?;
        let words = powershell_words(command)?;
        let (name, args) = words.split_first().filter(|(name, _)| !name.is_quoted)?;
        let name = name.text.to_ascii_lowercase();
        if MOVES.contains(&name.as_str()) {
            let [to] = args else { return None };
            let to: Option<Vec<_>> = here.iter().map(|cwd| powershell_enter(cwd, to.text, places)).collect();
            // It goes on after an error.
            here.extend(to?);
            continue;
        }
        REMOVALS.contains(&name.as_str()).then_some(())?;
        let mut paths = 0;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            if arg.is_quoted || !arg.text.starts_with('-') {
                here.iter().try_for_each(|cwd| powershell_may_go(arg.text, cwd, places))?;
                paths += 1;
                continue;
            }
            match arg.text.to_ascii_lowercase().as_str() {
                "-recurse" | "-r" | "-force" | "-verbose" | "-path" | "-literalpath" => {}
                "-erroraction" | "-ea" => {
                    let what = args.next()?.text.to_ascii_lowercase();
                    matches!(what.as_str(), "silentlycontinue" | "ignore" | "stop" | "continue").then_some(())?;
                }
                _ => return None,
            }
        }
        // A second path without a comma is an error there.
        (paths == 1).then_some(())?;
        has_removed = true;
    }
    has_removed.then_some(())
}

fn powershell_words(text: &str) -> Option<Vec<super::Word<'_>>> {
    let is_known = |c: char| (is_plain(c) && c != '@') || matches!(c, '\\' | ':');
    let mut words = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(' ');
        let Some(first) = rest.chars().next() else {
            return Some(words);
        };
        let is_quoted = matches!(first, '\'' | '"');
        let (text, after) = if is_quoted {
            rest[1..].split_once(first)?
        } else {
            rest.split_at(rest.find(' ').unwrap_or(rest.len()))
        };
        (text.chars().all(|c| is_known(c) || (is_quoted && c == ' ')) && (after.is_empty() || after.starts_with(' '))).then_some(())?;
        words.push(super::Word { text, is_quoted });
        rest = after;
    }
}

/// `text` with `/`, when it is a whole path with its drive or starts from the folder. No part may end in a dot or a
/// space, which Windows drops, and `:` can also name a stream or another kind of drive.
fn powershell_path(text: &str) -> Option<String> {
    let text = text.replace('\\', "/");
    let (drive, path) = match text.split_once(':') {
        Some((drive, path)) => (drive, path),
        None => ("", text.as_str()),
    };
    let is_drive = drive.len() == 1 && drive.chars().all(|c| c.is_ascii_alphabetic()) && path.starts_with('/');
    let is_from_here = drive.is_empty() && !text.contains(':') && !path.starts_with('/');
    let is_known = |part: &str| matches!(part, "." | "..") || !part.ends_with(['.', ' ']);
    let is_whole = (is_drive || is_from_here) && !path.contains(':') && !path.contains("//") && !path.is_empty();
    (is_whole && path.split('/').all(is_known)).then_some(text)
}

fn powershell_enter(cwd: &Path, to: &str, places: &Places) -> Option<PathBuf> {
    let to = powershell_path(to)?;
    let folder = cwd.join(&to).canonicalize().ok()?;
    let is_inside = places.folders.iter().any(|place| folder.starts_with(place));
    (is_inside && folder.is_dir() && !to.split('/').any(|part| part == "..")).then_some(folder)
}

fn powershell_may_go(target: &str, cwd: &Path, places: &Places) -> Option<()> {
    // It takes `..` from the text alone, whatever the folder before it is.
    let target = powershell_path(target).filter(|target| !target.split('/').any(|part| part == ".."))?;
    no_links(&cwd.join(&target))?;
    may_go(&target, cwd, places)
}

#[cfg(test)]
mod tests;
