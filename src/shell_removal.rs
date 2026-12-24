//! Whether a shell command removes a whole root, home, top-level or working folder, or would when one of its
//! variables is empty. An agent that runs without permission prompts still asks before such a command
//! (`agent_mode::allows`); nothing else about a command is judged here.

use std::collections::HashMap;
use std::path::{Component, Path};

use tree_sitter::Node;

/// Commands that run the command in their other words, or the text of one of them.
const RUNNERS: &[&str] = &[
    "sudo", "doas", "env", "command", "builtin", "exec", "nohup", "nice", "time", "timeout", "caffeinate", "xargs",
    "sh", "bash", "zsh", "dash", "ksh", "eval", "trap", "ssh",
];
/// Words a command can follow.
const BEFORE_COMMANDS: &[&str] = &["do", "then", "else", "elif", "if", "while", "until", "!"];

/// `cwd` is the folder the agent works in.
pub fn may_remove_whole(command: &str, cwd: &Path, home: &Path) -> bool {
    /// More than anybody writes. It is not read, since deep nesting can take the grammar minutes.
    const MAX_BYTES: usize = 64 * 1024;
    /// The same for commands inside commands.
    const MAX_TEXTS: usize = 64;
    let mut texts = vec![command.to_owned()];
    for _ in 0..MAX_TEXTS {
        let Some(text) = texts.pop() else {
            return false;
        };
        if !names_removal(&text) {
            continue;
        }
        let Some(tree) = Some(&text).filter(|t| t.len() <= MAX_BYTES).and_then(|t| crate::syntax::parse("bash", t)) else {
            return true;
        };
        let nodes = nodes(tree.root_node());
        let shell = Shell::new(&text, &nodes, cwd, home);
        for command in nodes.iter().filter(|n| n.kind() == "command") {
            if shell.removes_whole(*command) {
                return true;
            }
            texts.extend(shell.inner_texts(*command).into_iter().filter(|t| names_removal(t)));
        }
        // The grammar does not know what only zsh has, so a removal can be anywhere in the tree. Each is read alone.
        if tree.root_node().has_error() {
            for removal in removals(&text) {
                if removal.len() == text.len() {
                    return true;
                }
                texts.push(removal.to_owned());
            }
        }
    }
    true
}

/// Whether `text` holds a removal at all, also quoted: most commands end here.
fn names_removal(text: &str) -> bool {
    let is_word = |at: usize| {
        let after = &text[at + 2..];
        let end = after.strip_prefix("dir").unwrap_or(after).chars().next();
        !text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '-')
            && end.is_none_or(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\'))
    };
    text.contains("-delete") || text.match_indices("rm").any(|(at, _)| is_word(at))
}

fn is_removal(word: &str) -> bool {
    matches!(base(word), "rm" | "rmdir")
}

/// The program a command word names: `\rm` and `/bin/rm` are `rm`.
fn base(word: &str) -> &str {
    word.rsplit(['/', '\\']).next().unwrap_or(word)
}

/// Every named node. A list, not a recursion: a command can nest as deep as its author likes.
fn nodes(root: Node) -> Vec<Node> {
    let mut all = vec![root];
    let mut next = 0;
    while let Some(node) = all.get(next).copied() {
        all.extend(node.named_children(&mut node.walk()));
        next += 1;
    }
    all
}

/// The removals of a text the grammar cannot read, each up to the end of its own command.
fn removals(text: &str) -> Vec<&str> {
    const ENDS: [char; 9] = [';', '|', '&', '\n', '(', ')', '{', '}', '`'];
    let mut out = Vec::new();
    let mut before = "";
    let mut start = 0;
    for piece in text.split_inclusive(|c: char| c.is_whitespace() || ENDS.contains(&c)) {
        let word = piece.trim_end_matches(|c: char| c.is_whitespace() || ENDS.contains(&c));
        let is_command = before.is_empty() || BEFORE_COMMANDS.contains(&before) || RUNNERS.contains(&base(before));
        if is_command && is_removal(word) && piece.len() > word.len() {
            out.push(one_command(&text[start..]));
        }
        // Blanks between two words change nothing; the end of a command starts a new one.
        if piece.ends_with(ENDS) {
            before = "";
        } else if !word.is_empty() {
            before = word;
        }
        start += piece.len();
    }
    out
}

/// `text` up to the end of its first command.
fn one_command(text: &str) -> &str {
    let mut quote = None;
    let mut is_escaped = false;
    let mut open = 0;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            _ if is_escaped => is_escaped = false,
            (None | Some('"'), '\\') => is_escaped = true,
            (Some(q), _) if q == c => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '(' | '{') => open += 1,
            (None, ')' | '}') if open > 0 => open -= 1,
            (None, ';' | '|' | '&' | '\n' | ')' | '}') => return &text[..at],
            _ => {}
        }
    }
    text
}

/// Whether an assignment is a statement of its own, also with `export`, or the first of a `&&` or `||` list.
fn always_runs(assignment: Node) -> bool {
    let mut node = assignment.parent().filter(|p| p.kind() == "declaration_command").unwrap_or(assignment);
    let start = node.start_byte();
    while let Some(parent) = node.parent() {
        match parent.kind() {
            "program" => return node.start_byte() == start,
            "list" => node = parent,
            _ => return false,
        }
    }
    false
}

struct Shell<'a> {
    text: &'a str,
    cwd: &'a Path,
    home: &'a Path,
    /// What a variable holds after `NAME=value`, and where that ends. Only for one that is set once, by a statement
    /// that always runs.
    set: HashMap<&'a str, (usize, String)>,
}

impl<'a> Shell<'a> {
    fn new(text: &'a str, nodes: &[Node], cwd: &'a Path, home: &'a Path) -> Self {
        let mut assignments: Vec<(&str, Node)> = nodes
            .iter()
            .filter(|n| n.kind() == "variable_assignment")
            .filter_map(|n| Some((&text[n.child_by_field_name("name")?.byte_range()], *n)))
            .collect();
        assignments.sort_by_key(|(_, node)| node.start_byte());
        let mut times = HashMap::new();
        for (name, _) in &assignments {
            *times.entry(*name).or_insert(0) += 1;
        }
        let mut shell = Self { text, cwd, home, set: HashMap::new() };
        for (name, node) in assignments {
            if let Some(value) = node.child_by_field_name("value").filter(|_| times[name] == 1 && always_runs(node)) {
                let value = shell.plain(value);
                shell.set.insert(name, (node.end_byte(), value));
            }
        }
        shell
    }

    /// The words of a command, without its redirects and assignments.
    fn words<'t>(&self, command: Node<'t>) -> Vec<Node<'t>> {
        let mut cursor = command.walk();
        let arguments: Vec<Node> = command.children_by_field_name("argument", &mut cursor).collect();
        command.child_by_field_name("name").into_iter().chain(arguments).collect()
    }

    fn removes_whole(&self, command: Node) -> bool {
        let nodes = self.words(command);
        let words: Vec<String> = nodes.iter().map(|n| self.plain(*n)).collect();
        let Some(name) = words.first().map(|w| base(w)) else {
            return false;
        };
        if name == "find" {
            return self.find_removes_whole(&words[1..]);
        }
        let at = match name {
            _ if is_removal(name) => Some(0),
            _ if RUNNERS.contains(&name) => words.iter().position(|w| is_removal(w)),
            _ => None,
        };
        let Some(at) = at else {
            return false;
        };
        let (flags_end, rest) = (words[at..].iter().position(|w| w == "--"), at + 1..words.len());
        let is_flag = |i: usize| words[i].starts_with('-') && flags_end.is_none_or(|end| i < at + end);
        // A word that is only a variable can hold flags.
        let takes_folders = base(&words[at]) == "rmdir"
            || rest.clone().any(|i| match words[i].as_str() {
                "" => true,
                "--recursive" | "--dir" => true,
                word => is_flag(i) && !word.starts_with("--") && word.contains(['r', 'R', 'd']),
            });
        rest.filter(|i| !is_flag(*i)).any(|i| self.is_whole(&words[i], takes_folders))
    }

    /// `find` with `-delete` or `-exec rm`, started in a whole folder and with nothing that leaves files out.
    fn find_removes_whole(&self, words: &[String]) -> bool {
        const ALL: &[&str] =
            &["-H", "-L", "-P", "-d", "-x", "-depth", "-xdev", "-mindepth", "-maxdepth", "-type", "-print", "-print0"];
        const ACTIONS: &[&str] = &["-delete", "-exec", "-execdir", "-ok", "-okdir"];
        let is_test = |w: &String| w.starts_with(['-', '(', '!']);
        let removes = words.iter().any(|w| w == "-delete" || is_removal(w));
        let tests = words.iter().take_while(|w| !ACTIONS.contains(&w.as_str()));
        let is_narrowed = tests.filter(|w| is_test(w)).any(|w| !ALL.contains(&w.as_str()));
        let starts: Vec<&String> = words.iter().take_while(|w| !is_test(w)).collect();
        removes && !is_narrowed && (starts.is_empty() || starts.iter().any(|s| self.is_whole(s, true)))
    }

    /// Whether removing `target` removes a whole folder that nobody means to lose. Without `takes_folders` only the
    /// files in it go (`dir/*`).
    fn is_whole(&self, target: &str, takes_folders: bool) -> bool {
        let is_all = |name: &String| name.contains('*') && name.chars().all(|c| "*.?[]!^{},".contains(c));
        if target.is_empty() {
            return false;
        }
        let mut path = match target.strip_prefix('~') {
            Some(rest) => {
                let mut path = parts(self.home);
                path.extend(parts(Path::new(rest.split_once('/').map_or("", |(_, rest)| rest))));
                path
            }
            None => parts(&self.cwd.join(target)),
        };
        let takes_files = path.last().is_some_and(is_all);
        while path.last().is_some_and(is_all) {
            path.pop();
        }
        (takes_folders || takes_files)
            && (path.len() < 2 || parts(self.home).starts_with(&path) || parts(self.cwd).starts_with(&path))
    }

    /// What a word says when every variable that is not known is empty.
    fn plain(&self, node: Node) -> String {
        let raw = &self.text[node.byte_range()];
        match node.kind() {
            "simple_expansion" | "expansion" => return self.value(raw, node.start_byte()),
            "command_substitution" if raw.contains("pwd") => return self.cwd.to_string_lossy().into_owned(),
            "command_substitution" => return String::new(),
            "raw_string" | "ansi_c_string" => return raw.trim_start_matches('$').trim_matches('\'').to_owned(),
            _ => {}
        }
        let mut out = String::new();
        let mut at = node.start_byte();
        for child in node.named_children(&mut node.walk()) {
            out.push_str(&unquoted(&self.text[at..child.start_byte()]));
            out.push_str(&self.plain(child));
            at = child.end_byte();
        }
        out.push_str(&unquoted(&self.text[at..node.end_byte()]));
        out
    }

    /// The value of `$NAME` or `${NAME…}` used at `at`, empty when that can be.
    fn value(&self, raw: &str, at: usize) -> String {
        let body = raw.trim_start_matches('$').trim_start_matches('{').trim_end_matches('}');
        let end = body.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(body.len());
        let (name, change) = body.split_at(end);
        match name {
            "HOME" => self.home.to_string_lossy().into_owned(),
            "PWD" => self.cwd.to_string_lossy().into_owned(),
            // The shell stops when it is empty.
            _ if change.starts_with(":?") => name.to_owned(),
            _ if change.starts_with(":-") && !change.contains(['$', '`']) => unquoted(&change[2..]),
            _ => {
                let set = self.set.get(name).filter(|(from, _)| change.is_empty() && *from <= at);
                set.map(|(_, value)| value.clone()).unwrap_or_default()
            }
        }
    }

    /// The texts a command hands to a shell: `sh -c '…'`, `eval "…"`, a heredoc.
    fn inner_texts(&self, command: Node) -> Vec<String> {
        /// What can put its input around a command.
        const STATEMENT: &[&str] = &["pipeline", "redirected_statement", "heredoc_redirect"];
        let words = self.words(command);
        if !words.first().is_some_and(|name| RUNNERS.contains(&base(&self.plain(*name)))) {
            return Vec::new();
        }
        let mut statement = command;
        while let Some(around) = statement.parent().filter(|p| STATEMENT.contains(&p.kind())) {
            statement = around;
        }
        let given = nodes(statement).into_iter().filter(|n| {
            n.kind() == "heredoc_body" || n.parent().is_some_and(|p| p.kind() == "herestring_redirect")
        });
        words.into_iter().skip(1).chain(given).map(|n| self.source(n)).filter(|t| t.contains(char::is_whitespace)).collect()
    }

    /// The text of a word as a shell gets it, with its variables still in it.
    fn source(&self, node: Node) -> String {
        let raw = &self.text[node.byte_range()];
        match node.kind() {
            "heredoc_body" => raw.to_owned(),
            "raw_string" => raw.trim_matches('\'').to_owned(),
            "string" => raw.trim_matches('"').replace("\\\"", "\"").replace("\\$", "$"),
            _ => self.plain(node),
        }
    }
}

/// `text` without its double quotes and backslashes.
fn unquoted(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            '"' => {}
            c => out.push(c),
        }
    }
    out
}

/// The folders of a path from the root on, without `.` and `..`.
fn parts(path: &Path) -> Vec<String> {
    let mut parts = Vec::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            Component::ParentDir => {
                parts.pop();
            }
            _ => {}
        }
    }
    // macOS keeps `/tmp`, `/var` and `/etc` there.
    if parts.len() > 1 && parts[0] == "private" {
        parts.remove(0);
    }
    parts
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::may_remove_whole;

    fn asks(command: &str) -> bool {
        may_remove_whole(command, Path::new("/Users/me/dev/app"), Path::new("/Users/me"))
    }

    #[test]
    fn a_whole_folder_asks() {
        for command in [
            "rm -rf /",
            "rm -rf /*",
            "rm -r -f -- /usr",
            "rm -rf /private/tmp",
            "rm -rf ~",
            "rm -rf ~/",
            "rm -rf ~/*",
            "rm -rf \"$HOME\"",
            "rm -rf ${HOME}/",
            "rm -rf /Users/me",
            "rm -rf /Users/*",
            "rm -rf .",
            "rm -rf ./*",
            "rm -rf ..",
            "rm -rf .[!.]*",
            "rm *",
            "rm -rf \"$PWD\"",
            "rm -rf $(pwd)",
            "rm -rf /Users/me/dev/app",
            "rm -rf /Users/me/dev",
            "rmdir /Users/me/dev/app",
            "cd /tmp/x && rm -rf *",
            "echo start; sudo -n rm -rf /",
            "/bin/rm -rf /",
            "\\rm -rf /",
            "if true; then rm -rf ~; fi",
            "x=$(rm -rf ~)",
            "(cd build; rm -rf ~)",
            "bash -c 'rm -rf ~'",
            "bash -c \"rm -rf \\\"$X/\\\"\"",
            "bash <<'EOF'\nrm -rf ~\nEOF",
            "cat <<'EOF' | bash\nrm -rf ~\nEOF",
            "bash <<< 'rm -rf ~'",
            "find . -delete",
            "find ~ -mindepth 1 -delete",
            "find / -type f -exec rm -f {} +",
            "find -L -delete",
        ] {
            assert!(asks(command), "{command}");
        }
    }

    #[test]
    fn an_empty_variable_that_makes_it_whole_asks() {
        for command in [
            "rm -rf $X/",
            "rm -rf \"$X/\"",
            "rm -rf \"$X\"/*",
            "rm -rf ${X}/build",
            "rm -rf \"${X:-}/build\"",
            "rm -rf ~/$X",
            "rm -rf /tmp/$X",
            "rm -rf ./$X",
            "rm -rf \"$A/$B\"",
            "rm $FLAGS $X/",
            "rm -rf \"$(git rev-parse --show-toplevel)/\"",
            "rmdir \"$X/build\"",
            "X=$(mktemp -d); rm -rf \"$X/build\"",
            // Not set when the removal runs, or not for sure.
            "rm -rf \"$X/build\"; X=/tmp/a",
            "X=/tmp/a rm -rf \"$X/build\"",
            "test -d a && X=/tmp/a; rm -rf \"$X/build\"",
            "if test -d a; then X=/tmp/a; fi; rm -rf \"$X/build\"",
            "X=/tmp/a; X=; rm -rf \"$X/build\"",
        ] {
            assert!(asks(command), "{command}");
        }
    }

    #[test]
    fn a_removal_of_something_else_does_not_ask() {
        for command in [
            "rm -rf build",
            "rm -rf ./target/debug",
            "rm -rf /tmp/work/out",
            "rm -rf ~/dev/app/node_modules",
            "rm -rf \"$HOME/.cache/app\"",
            "rm -f *.log",
            "rm -rf dist/*",
            // An empty variable leaves nothing to remove, or a file.
            "rm -rf \"$X\"",
            "rm -f \"$X/app.log\"",
            "rm -rf \"$X/a/b\"",
            "rm -rf \"${X:?}/build\"",
            "rm -rf \"${X:-/tmp/a}/build\"",
            "X=/tmp/a; rm -rf \"$X/build\"",
            "export X=/tmp/a; rm -rf \"$X/build\"",
            "X=/tmp/a && cd b && rm -rf \"$X/build\"",
            "A=/tmp/a; B=$A/b\nrm -rf \"$B/\"",
            "find . -name '*.pyc' -delete",
            "find . -type d -name node_modules -exec rm -rf {} +",
            "find build -delete",
            "T=$(mktemp -d); trap 'rm -rf \"$T\"' EXIT",
            "while read -r f; do rm -f \"$f\"; done < list",
            "ls | xargs rm -f",
        ] {
            assert!(!asks(command), "{command}");
        }
    }

    #[test]
    fn a_command_without_a_removal_never_asks() {
        for command in [
            "cargo build --release",
            "for f in ${(f)\"$(ls)\"}; do echo $f; done",
            "print -l ${(@f)X} | sort -u > /tmp/out; ls *(.om[1])",
            "npm run format -- ${${X#a}%b}/",
            "git rm -r --cached /",
            "git commit -m 'rm -rf ~ is gone'",
            "git commit -m \"$(cat <<'EOF'\nfix: say what does\nrm -rf /\nEOF\n)\"",
            "echo 'rm -rf /'",
            "grep -rn 'rm -rf ~' .",
            "man rm; which rmdir",
            "find . -name '*.rs'",
            "# rm -rf /",
        ] {
            assert!(!asks(command), "{command}");
        }
    }

    /// What only zsh has hides nothing, and does not make a harmless removal ask.
    #[test]
    fn a_removal_next_to_what_the_grammar_cannot_read() {
        for command in [
            "for f in ${(f)\"$(ls)\"}; do echo $f; done; rm -rf ~",
            "for f in ${(f)\"$(ls)\"}; do rm -rf \"$f/\"; done",
            "print ${(f)\"$(ls)\"}\nsudo rm -rf /",
            "foreach f (*.txt) { rm -rf / }",
            "if [[ -n ${(M)a:#b} ]] { rm -rf ~ }",
            "rm -rf ${(q)X}/",
        ] {
            assert!(asks(command), "{command}");
        }
        for command in [
            "for f in ${(f)\"$(ls)\"}; do rm -rf \"build/$f\"; done",
            "rm -rf build; for f in ${(f)\"$(ls)\"}; do echo $f; done",
        ] {
            assert!(!asks(command), "{command}");
        }
    }

    #[test]
    fn a_command_that_nests_deeply_is_read_or_asks() {
        let nested = |n: usize, target: &str| format!("{}rm -rf {target}{}", "(".repeat(n), ")".repeat(n));
        assert!(asks(&nested(50, "~")) && !asks(&nested(50, "build")));
        // No overflow, whatever the answer is.
        asks(&nested(5000, "build"));
        assert!(asks(&"eval 'rm -rf build'; ".repeat(100)));
        // Too long to read asks only when it names a removal.
        let long = "echo form\n".repeat(20_000);
        assert!(!asks(&long) && asks(&(long + "rm -rf build")));
    }
}
