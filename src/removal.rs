//! Whether a shell command removes files only strictly inside the folders an agent works in.
//!
//! It says yes only to what it can read for sure: `rm`, `rmdir` and `find <path> … -delete` with literal paths, after
//! commands that cannot change what a path means. Variables, substitutions, `xargs`, `sudo`, other interpreters and all
//! that it does not know are a no, and the user is asked. This guards against accidents and is no security boundary.

use std::fs;
use std::path::{Component, Path, PathBuf};

/// Commands that may come before a removal: none of them can make a path lead elsewhere. After the last removal any
/// command may follow.
const HARMLESS: &[&str] = &["cat", "echo", "ls", "mkdir", "printf", "pwd", "sleep", "test", "touch", "true"];

/// The folders of an agent.
pub struct Places {
    /// Where the command starts.
    cwd: PathBuf,
    /// Files strictly inside of these may go. Resolved.
    folders: Vec<PathBuf>,
    home: PathBuf,
}

impl Places {
    /// A folder that is or holds the home folder does not count: everything would be inside.
    pub fn new(cwd: &Path, folders: &[PathBuf], home: &Path) -> Option<Self> {
        let home = home.canonicalize().ok()?;
        let resolved = folders.iter().filter_map(|folder| folder.canonicalize().ok());
        let folders = resolved.filter(|folder| !home.starts_with(folder)).collect();
        Some(Self { cwd: cwd.to_path_buf(), folders, home }).filter(|places| places.cwd.is_absolute())
    }
}

/// Whether every removal in `command` stays strictly inside `places`. `names_removal` says whether a text can remove
/// something: where that is not a removal this can read, the answer is no.
pub fn stays_inside(command: &str, places: &Places, names_removal: impl Fn(&str) -> bool) -> bool {
    check(command, places, names_removal).is_some()
}

fn check(command: &str, places: &Places, names_removal: impl Fn(&str) -> bool) -> Option<()> {
    let commands = parse(command, places.home.to_str()?)?;
    let last = commands.iter().rposition(|(words, _)| targets(words).is_some())?;
    // Where the shell can be. After `cd a && b; c` it is not known for `c` whether `cd` worked, so both count.
    let mut now = vec![places.cwd.clone()];
    let mut before = Vec::new();
    let mut previous = Next::Always;
    for (at, (words, next)) in commands.iter().enumerate() {
        let name = words.first().filter(|name| name.wild.is_none())?.text.as_str();
        if let Some(targets) = targets(words) {
            for target in targets? {
                now.iter().try_for_each(|from| may_go(target, from, &now, places))?;
            }
        } else if words.iter().any(|word| names_removal(&word.text)) {
            return None;
        } else if name == "cd" {
            let to = now.iter().map(|from| enter(from, words)).collect::<Option<Vec<_>>>()?;
            let is_certain = *next == Next::IfDone && matches!(previous, Next::Always | Next::IfDone);
            let left = std::mem::replace(&mut now, to);
            let or = if is_certain { &mut before } else { &mut now };
            or.extend(left);
        } else if at < last && !HARMLESS.contains(&name) {
            return None;
        }
        if *next != Next::IfDone {
            now.append(&mut before);
        }
        previous = *next;
    }
    Some(())
}

/// The folder after `cd <folder>`, as the shell counts it: `..` goes back over a link.
fn enter(from: &Path, words: &[Word]) -> Option<PathBuf> {
    let [_, to] = words else {
        return None;
    };
    if to.text.is_empty() || to.text.starts_with('-') || to.wild.is_some() {
        return None;
    }
    let mut out = PathBuf::new();
    for part in from.join(&to.text).components() {
        match part {
            Component::ParentDir => _ = out.pop(),
            Component::CurDir => {}
            part => out.push(part),
        }
    }
    out.is_dir().then_some(out)
}

/// What a command removes. None: it is no removal. Some(None): it has an option or a word that is not known here.
fn targets(words: &[Word]) -> Option<Option<Vec<&Word>>> {
    let (name, rest) = words.split_first()?;
    match name.text.strip_prefix("/usr").unwrap_or(&name.text).trim_start_matches("/bin/") {
        "rm" => {
            const LONG: &[&str] =
                &["--recursive", "--force", "--verbose", "--dir", "--one-file-system", "--preserve-root"];
            let is_known = |option: &str| LONG.contains(&option) || is_short(option, "rRfivdPxI");
            Some(operands(rest, is_known))
        }
        // `-p` goes on with the folders above.
        "rmdir" => Some(operands(rest, |option| option == "--verbose" || is_short(option, "v"))),
        "find" if rest.iter().any(|word| word.text == "-delete") => Some(find_paths(rest)),
        _ => None,
    }
}

fn is_short(option: &str, known: &str) -> bool {
    option.strip_prefix('-').is_some_and(|letters| !letters.is_empty() && letters.chars().all(|c| known.contains(c)))
}

fn operands(words: &[Word], is_known: impl Fn(&str) -> bool) -> Option<Vec<&Word>> {
    let mut out = Vec::new();
    let mut has_ended = false;
    for word in words {
        match word.text.as_str() {
            "--" if !has_ended => has_ended = true,
            option if !has_ended && option.starts_with('-') => is_known(option).then_some(())?,
            _ => out.push(word),
        }
    }
    Some(out)
}

/// The folders `find` starts from. It does not follow links on its way, except with options that are not known here.
fn find_paths(words: &[Word]) -> Option<Vec<&Word>> {
    const OPTIONS: &[&str] = &["-P", "-E", "-X", "-x", "-s", "-d"];
    const TESTS: &[&str] = &[
        "-a", "-amin", "-and", "-atime", "-cmin", "-ctime", "-delete", "-depth", "-empty", "-iname", "-ipath",
        "-maxdepth", "-mindepth", "-mmin", "-mtime", "-name", "-newer", "-not", "-o", "-or", "-path", "-print", "-prune",
        "-size", "-type",
    ];
    let words = &words[words.iter().take_while(|word| OPTIONS.contains(&word.text.as_str())).count()..];
    let is_test = |word: &Word| word.text.starts_with('-') || word.text == "!" || word.text == "(";
    let (paths, tests) = words.split_at(words.iter().position(is_test)?);
    let is_number = |text: &str| text[1..].starts_with(|c: char| c.is_ascii_digit());
    let is_known = |word: &Word| {
        let text = word.text.as_str();
        word.wild.is_none() && (!text.starts_with('-') || TESTS.contains(&text) || is_number(text))
    };
    (!paths.is_empty() && tests.iter().all(is_known)).then(|| paths.iter().collect())
}

/// Some when `target`, seen from `from`, is strictly inside the folders. `shells` are the folders the shell can be in.
fn may_go(target: &Word, from: &Path, shells: &[PathBuf], places: &Places) -> Option<()> {
    let path = target.text.trim_end_matches('/');
    let name = path.rsplit('/').next().filter(|name| !matches!(*name, "" | "." | ".."))?;
    let start = path.len() - name.len();
    let follows_link = path.len() < target.text.len();
    // As the system does it: links first, then `..`. A folder that is not there yet could become a link.
    let folder = from.canonicalize().ok()?.join(&path[..start]).canonicalize().ok()?;
    let is_free = |path: &Path| is_free(path, shells, places).then_some(());
    let Some((first, end)) = target.wild else {
        let path = folder.join(name);
        let is_link = path.is_symlink() && !follows_link;
        return is_free(&if is_link || fs::symlink_metadata(&path).is_err() { path } else { path.canonicalize().ok()? });
    };
    let is_only_wild = name.chars().all(|c| matches!(c, '*' | '?'));
    if first < start || follows_link || name.starts_with('.') || (is_only_wild && places.folders.contains(&folder)) {
        return None;
    }
    if !places.folders.contains(&folder) {
        is_free_inside(&folder, places).then_some(())?;
    }
    // At least all that the pattern matches.
    let (head, tail) = (&name[..first - start], &path[end..]);
    for entry in fs::read_dir(&folder).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let name = name.to_str()?;
        if !name.starts_with('.') && name.starts_with(head) && name.ends_with(tail) {
            is_free(&entry.path())?;
        }
    }
    Some(())
}

/// Whether the resolved `path` may go: inside, not above where somebody works, and not the root of a repository.
fn is_free(path: &Path, shells: &[PathBuf], places: &Places) -> bool {
    let shells = shells.iter().chain([&places.cwd]).filter_map(|shell| shell.canonicalize().ok());
    let is_above = shells.chain(places.folders.iter().cloned()).any(|used| used.starts_with(path));
    is_free_inside(path, places) && !is_above && fs::symlink_metadata(path.join(".git")).is_err()
}

/// Whether `path` is strictly inside a folder and not in the data of Git.
fn is_free_inside(path: &Path, places: &Places) -> bool {
    let is_git = |part: Component| part.as_os_str().eq_ignore_ascii_case(".git");
    let inside = places.folders.iter().filter_map(|folder| path.strip_prefix(folder).ok());
    let mut inside = inside.filter(|rest| !rest.as_os_str().is_empty()).peekable();
    inside.peek().is_some() && inside.all(|rest| !rest.components().any(is_git))
}

struct Word {
    /// Without its quotes.
    text: String,
    /// Where the first pattern character is, and where the last one ends.
    wild: Option<(usize, usize)>,
}

/// When the command after this one runs.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    /// `;`, a new line or the end.
    Always,
    /// `&&`
    IfDone,
    /// `||`, or `|`, where each side can be a shell of its own.
    Other,
}

/// The simple commands of a shell command and what is between them. None when it has anything that is not known here,
/// in bash or zsh.
fn parse(command: &str, home: &str) -> Option<Vec<(Vec<Word>, Next)>> {
    // What the card writes out, and how it does: a path with one of these may not be what the user sees.
    let is_unclear = |c: char| c == '\u{2423}' || (c != '\n' && c != ' ' && (c.is_control() || c.is_whitespace()));
    if command.contains("\\u{") || command.chars().any(is_unclear) {
        return None;
    }
    let mut parser = Parser::default();
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' => parser.end_word(),
            '\n' => parser.end_line()?,
            ';' => parser.end_command(Next::Always)?,
            '|' if chars.next_if_eq(&'|').is_some() => parser.end_command(Next::Other)?,
            '|' if chars.peek() != Some(&'&') => parser.end_command(Next::Other)?,
            '&' if chars.next_if_eq(&'&').is_some() => parser.end_command(Next::IfDone)?,
            '&' if chars.peek() == Some(&'>') => parser.end_word(),
            '>' => {
                parser.start_redirect()?;
                if chars.next_if_eq(&'>').is_none() && chars.next_if_eq(&'&').is_some() {
                    chars.next_if(|c| c.is_ascii_digit())?;
                    parser.is_redirect = false;
                }
            }
            '\'' => loop {
                match chars.next()? {
                    '\'' => break parser.push(""),
                    c => parser.push(c.encode_utf8(&mut [0; 4])),
                }
            },
            '"' => loop {
                match chars.next()? {
                    '"' => break parser.push(""),
                    '$' | '`' => return None,
                    '\\' => match chars.next()? {
                        '\n' => {}
                        c @ ('"' | '\\' | '$' | '`') => parser.push(c.encode_utf8(&mut [0; 4])),
                        c => parser.push(&format!("\\{c}")),
                    },
                    c => parser.push(c.encode_utf8(&mut [0; 4])),
                }
            },
            '\\' => match chars.next()? {
                '\n' => {}
                c => parser.push(c.encode_utf8(&mut [0; 4])),
            },
            '~' if parser.word.is_none() => match chars.peek() {
                None | Some('/' | ' ' | '\n' | ';') => parser.push(home),
                Some(_) => return None,
            },
            '#' | '=' if parser.word.is_none() => return None,
            '$' | '`' | '(' | ')' | '{' | '}' | '<' | '^' | '&' | '|' => return None,
            '*' | '?' | '[' | ']' => parser.push_wild(c),
            c => parser.push(c.encode_utf8(&mut [0; 4])),
        }
    }
    parser.end_line()?;
    // It ended with `&&` or `|`.
    let is_whole = parser.commands.last().is_none_or(|(_, next)| *next == Next::Always);
    is_whole.then_some(parser.commands)
}

#[derive(Default)]
struct Parser {
    commands: Vec<(Vec<Word>, Next)>,
    words: Vec<Word>,
    word: Option<Word>,
    /// The next word is the file of a redirection.
    is_redirect: bool,
}

impl Parser {
    fn push(&mut self, text: &str) {
        self.word.get_or_insert(Word { text: String::new(), wild: None }).text.push_str(text);
    }

    fn push_wild(&mut self, c: char) {
        self.push(c.encode_utf8(&mut [0; 4]));
        if let Some(word) = &mut self.word {
            let end = word.text.len();
            word.wild = Some((word.wild.map_or(end - 1, |(first, _)| first), end));
        }
    }

    fn end_word(&mut self) {
        let Some(word) = self.word.take() else {
            return;
        };
        if !std::mem::take(&mut self.is_redirect) {
            self.words.push(word);
        }
    }

    fn start_redirect(&mut self) -> Option<()> {
        // `2>` names a stream. In `a2>` it belongs to the word before.
        let is_stream = |word: &Word| !word.text.is_empty() && word.text.chars().all(|c| c.is_ascii_digit());
        if self.word.as_ref().is_some_and(is_stream) {
            self.word = None;
        }
        self.end_word();
        (!std::mem::replace(&mut self.is_redirect, true)).then_some(())
    }

    fn end_command(&mut self, next: Next) -> Option<()> {
        self.end_word();
        if self.is_redirect || self.words.is_empty() {
            return None;
        }
        self.commands.push((std::mem::take(&mut self.words), next));
        Some(())
    }

    /// An empty line ends nothing, also after `&&`.
    fn end_line(&mut self) -> Option<()> {
        self.end_word();
        if self.words.is_empty() && !self.is_redirect { Some(()) } else { self.end_command(Next::Always) }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::{Places, stays_inside};
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    /// `work` is the working folder, with a repository, `sub` and links in it. `more` is an additional folder, and
    /// `out` belongs to nobody.
    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("cozzle-removal-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            for dir in [
                "home/work/.git/refs", "home/work/sub/deep", "home/work/dist/assets", "home/work/a b", "home/work/vendor/lib/.git",
                "home/more/x", "home/out/x", "home/work2/x", "home/work/logs",
            ] {
                std::fs::create_dir_all(root.join(dir)).expect("the temp folder is writable");
            }
            let root = root.canonicalize().expect("it is there");
            for file in ["work/a.log", "work/b.log", "work/sub/f", "out/f", "work/logs/x"] {
                std::fs::write(root.join("home").join(file), "").expect("writes");
            }
            symlink(root.join("home/out"), root.join("home/work/away")).expect("links");
            symlink(root.join("home/work/sub/deep"), root.join("home/work/near")).expect("links");
            Self(root)
        }

        fn allows_from(&self, cwd: &str, command: &str) -> bool {
            let home = self.0.join("home");
            let places = Places::new(&home.join(cwd), &[home.join("work"), home.join("more")], &home).expect("places");
            let names = |text: &str| crate::agent_mode::names_removal(text, false);
            stays_inside(&command.replace("ROOT", home.to_str().expect("UTF-8")), &places, names)
        }

        fn allows(&self, command: &str) -> bool {
            self.allows_from("work", command)
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_removal_inside_the_folders_is_allowed() {
        let tree = Tree::new("inside");
        for command in [
            "rm a.log",
            "rm -rf dist",
            "rm -rf dist/ sub/deep",
            "rm -fr -- dist",
            "rm -r --force ./dist/assets",
            "/bin/rm -rf dist",
            r"\rm -rf dist",
            "rm -rf 'a b' \"a b\" a\\ b",
            "rm -rf not-there",
            "rm -rf ROOT/work/dist",
            "rm -rf ~/work/dist ~/more/x",
            "rm -rf sub/../dist",
            "rm -rf dist && npm run build",
            "rm -rf dist; mkdir dist; cp -r sub dist/",
            "rm -rf dist 2>/dev/null || true",
            "rm -rf dist >/dev/null 2>&1; echo done",
            "rm -rf dist &>/dev/null",
            "mkdir -p tmp && rm -rf dist &&\n  ls",
            "echo cleaning\n\nrm -rf dist\nls -la",
            "rm -f *.log",
            "rm -rf dist/*",
            "rm -rf dist/a*s",
            "rm -f sub/?",
            "cd sub && rm -rf deep",
            "cd sub && rm -rf ../dist && ls",
            "cd sub && rm -rf *",
            "cd ROOT/more && rm -rf x",
            "cd sub; rm -rf ROOT/work/sub/deep/../f 2>/dev/null; true",
            "rmdir logs",
            "rmdir -v sub/deep sub",
            "find dist -name '*.map' -delete",
            "find dist sub -type f -mtime +7 -size -10k -delete",
            r"find ./dist \( -name a -o -name b \) ! -empty -delete",
            // The link goes, not what it leads to.
            "rm away",
            "rm -f near",
        ] {
            assert!(tree.allows(command), "{command}");
        }
        assert!(tree.allows_from("work/sub", "rm -rf ../dist deep"), "the shell stayed in a subfolder");
        assert!(tree.allows_from("work/sub", "rm -rf *"));
        assert!(tree.allows_from("out", "rm -rf ROOT/work/dist"));
    }

    #[test]
    fn a_removal_that_can_reach_outside_asks() {
        let tree = Tree::new("outside");
        for command in [
            // Outside, or the folder itself and all above it.
            "rm -rf /",
            "rm -rf /*",
            "rm -rf ~",
            "rm -rf ~/",
            "rm -rf ~/*",
            "rm -rf ~root/x",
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
            "rm -rf sub/../../out",
            "rm -rf dist/..",
            "rm -rf dist/.",
            "rm -rf sub/../..",
            "rm -rf *",
            "rm -rf ./*",
            "rm -rf ROOT/work/*",
            "rm -rf .*",
            "rm -rf dist ''",
            // Git's own data and the roots of repositories.
            "rm -rf .git",
            "rm -rf .GIT",
            "rm -rf .git/refs",
            "rm -rf .git/*",
            "rm -rf vendor/lib",
            "rm -rf vendor/*",
            "find .git -name x -delete",
            // Through a link.
            "rm -rf away/",
            "rm -rf away/x",
            "rm -rf away/*",
            "rm -rf near/../../../out",
            "rm -rf */x",
            "rm -rf */",
            "cd away && rm -rf x",
            // Words that only the shell knows.
            "rm -rf $X",
            "rm -rf \"$X\"/",
            "rm -rf -- \"$X\"/",
            "rm -rf -- \"${X:-dist}\"",
            "rm -rf dist/$X",
            "rm -rf $(cat list)",
            "rm -rf `cat list`",
            "rm -rf \"`cat list`\"",
            "rm -rf {dist,../out}",
            "rm -rf $'..'",
            "rm -rf =ls",
            "rm -rf ^dist",
            "rm -rf dist(N)",
            "rm -rf 'dist",
            "rm -rf \"dist",
            "rm -rf dist\\",
            "rm -rf dist &&",
            "rm -rf dist >",
            "rm -rf dist ;; ls",
            "rm -rf dist &",
            "rm -rf a\u{2423}\u{2423}\u{2423}..",
            "rm -rf dist\t..",
            "rm -rf 'dist\u{a0}x'",
            r"rm -rf 'dist\u{a0}x'",
            r#"rm -rf "dist\u{202e}x""#,
            "rm -rf dist # comment",
            "rm -rf dist <<EOF\nx\nEOF",
            // Options that are not known.
            "rm -rf --no-preserve-root dist",
            "rm --files dist",
            "rmdir -p sub/deep",
            "rmdir --parents sub/deep",
            // The removal of another program, or in a text.
            "ls | xargs rm",
            "find dist -name x | xargs rm -rf",
            "find dist -exec rm -rf {} +",
            r"find dist -exec rm {} \; -delete",
            "sudo rm -rf dist",
            "env rm -rf dist",
            "command rm -rf dist",
            "X=1 rm -rf dist",
            "time rm -rf dist",
            "bash -c 'rm -rf dist'",
            "eval 'rm -rf dist'",
            "git rm -r dist",
            "echo 'rm -rf dist'",
            "ssh host rm -rf dist",
            "rm -rf dist; sudo rm x",
            "for d in dist; do rm -rf $d; done",
            "for d in dist; do rm -rf dist; done",
            "if true; then rm -rf dist; fi",
            "(cd sub && rm -rf deep)",
            "! rm -rf dist",
            "python3 -c \"import os; os.system('rm x')\"",
            // `find` from the folder itself, from nowhere, through links or with actions.
            "find . -name '*.pyc' -delete",
            "find -name x -delete",
            "find ROOT/work -name x -delete",
            "find / -name x -delete",
            "find ../out -delete",
            "find away/ -delete",
            "find -L dist -delete",
            "find -H away -delete",
            "find dist -follow -delete",
            "find dist -name *.map -delete",
            "find \"$X\" -delete",
            // The folder is another one, or not known.
            "cd .. && rm -rf dist",
            "cd ../out && rm -rf x",
            "cd ../out; rm -rf x",
            "cd / && rm -rf dist",
            "cd && rm -rf dist",
            "cd - && rm -rf dist",
            "cd $X && rm -rf dist",
            "cd not-there && rm -rf ../dist",
            "cd sub deep && rm -rf x",
            "cd sub; rm -rf ../dist",
            "cd sub || rm -rf ../dist",
            "true || cd sub && rm -rf ../dist",
            "cd sub | true && rm -rf ../dist",
            "cd sub && ls; rm -rf ../dist",
            "cd sub && rm -rf ../sub",
            "pushd ../out && rm -rf x",
            // What a path means can change before the removal.
            "ln -sfn / dist && rm -rf dist/etc",
            "mv ../out/x dist && rm -rf dist/x",
            "rm -rf dist; ln -s / dist; rm -rf dist/etc",
            "mkdir new && rm -rf new/x",
            "./setup.sh && rm -rf dist",
        ] {
            assert!(!tree.allows(command), "{command}");
        }
        assert!(!tree.allows_from("work/sub", "rm -rf ../sub"), "where the shell is");
        assert!(!tree.allows_from("out", "rm -rf x"));
        assert!(!tree.allows_from("gone", "rm -rf x"));
    }

    /// Everything is inside of the home folder.
    #[test]
    fn a_session_in_the_home_folder_asks() {
        let tree = Tree::new("home");
        let home = tree.0.join("home");
        for folder in [home.clone(), tree.0.clone(), PathBuf::from("/")] {
            let places = Places::new(&home, &[folder], &home).expect("places");
            assert!(!stays_inside("rm -rf work/dist", &places, |text| text.contains("rm")));
        }
        assert!(Places::new(Path::new("work"), &[], &home).is_none(), "a folder that says nothing");
    }
}
