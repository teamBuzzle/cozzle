//! Grammars gpui-kit does not ship. They are registered once at startup under the names
//! `code_editor::grammar` returns, so the editor highlights them like the built-in ones.

use gpui_kit::component::highlighter::{LanguageConfig, LanguageRegistry};

/// (name, grammar, highlights, injections, languages the injections may ask for).
fn extra() -> Vec<(&'static str, tree_sitter::Language, &'static str, &'static str, Vec<&'static str>)> {
    vec![
        (
            "dart",
            tree_sitter_dart::LANGUAGE.into(),
            tree_sitter_dart::HIGHLIGHTS_QUERY,
            "",
            vec![],
        ),
        (
            "scss",
            tree_sitter_scss::language(),
            tree_sitter_scss::HIGHLIGHTS_QUERY,
            "",
            vec![],
        ),
        (
            "dockerfile",
            tree_sitter_containerfile::LANGUAGE.into(),
            tree_sitter_containerfile::HIGHLIGHTS_QUERY,
            tree_sitter_containerfile::INJECTIONS_QUERY,
            vec!["bash"],
        ),
        (
            "vue",
            tree_sitter_vue_next::LANGUAGE.into(),
            // The crate keeps its queries in folders that inherit from each other, so the joined
            // copies live here.
            include_str!("queries/vue-highlights.scm"),
            include_str!("queries/vue-injections.scm"),
            vec!["javascript", "typescript", "tsx", "css", "scss", "json"],
        ),
    ]
}

pub fn register() {
    let registry = LanguageRegistry::singleton();
    for (name, language, highlights, injections, injected) in extra() {
        let config = LanguageConfig::new(
            name,
            language,
            injected.into_iter().map(Into::into).collect(),
            highlights,
            injections,
            "",
        );
        registry.register(name, &config);
    }
}

/// Parses `text` with the highlighting grammar `name`. `None` for plain text.
pub fn parse(name: &str, text: &str) -> Option<tree_sitter::Tree> {
    let language = LanguageRegistry::singleton().language(name)?.language?;
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&language).ok()?;
    parser.parse(text, None)
}

/// The smallest syntax node that holds `range` and is larger than it: a word, then the
/// expression, the statement, the block, the function and so on.
pub fn larger(tree: &tree_sitter::Tree, range: std::ops::Range<usize>) -> Option<std::ops::Range<usize>> {
    let mut node = tree
        .root_node()
        .descendant_for_byte_range(range.start, range.end)?;
    loop {
        let r = node.byte_range();
        if r.start <= range.start && r.end >= range.end && r.len() > range.len() {
            return Some(r);
        }
        node = node.parent()?;
    }
}

/// How far from the cursor a bracket's partner is looked for, in bytes.
pub const BRACKET_REACH: usize = 64 * 1024;

/// The bracket next to `offset` (after it first, then before it) and its partner, as byte
/// offsets of the two bracket characters.
// ponytail: plain scan that does not skip brackets inside strings or comments, bounded to
// `BRACKET_REACH` bytes so a huge file stays fast; parse with tree-sitter if that misleads.
pub fn matching_bracket(text: &str, offset: usize) -> Option<(usize, usize)> {
    const MAX_SCAN: usize = BRACKET_REACH;
    const PAIRS: [(u8, u8); 3] = [(b'(', b')'), (b'[', b']'), (b'{', b'}')];
    let bytes = text.as_bytes();
    let at = [Some(offset), offset.checked_sub(1)];
    for i in at.into_iter().flatten().filter(|&i| i < bytes.len()) {
        let b = bytes[i];
        if let Some(&(open, close)) = PAIRS.iter().find(|(o, _)| *o == b) {
            let mut depth = 0usize;
            let end = bytes.len().min(i + MAX_SCAN);
            for (j, &c) in bytes.iter().enumerate().take(end).skip(i) {
                if c == open {
                    depth += 1;
                } else if c == close {
                    depth -= 1;
                    if depth == 0 {
                        return Some((i, j));
                    }
                }
            }
            return None;
        }
        if let Some(&(open, close)) = PAIRS.iter().find(|(_, c)| *c == b) {
            let mut depth = 0usize;
            let start = i.saturating_sub(MAX_SCAN);
            for j in (start..=i).rev() {
                if bytes[j] == close {
                    depth += 1;
                } else if bytes[j] == open {
                    depth -= 1;
                    if depth == 0 {
                        return Some((j, i));
                    }
                }
            }
            return None;
        }
    }
    None
}

/// One entry of a file outline.
#[derive(Clone, Debug, PartialEq)]
pub struct Symbol {
    pub name: String,
    /// How many outline entries hold this one.
    pub depth: usize,
    /// Byte offset of the name.
    pub offset: usize,
}

/// Node kinds that name a definition, across grammars.
fn is_definition(kind: &str) -> bool {
    const WORDS: [&str; 14] = [
        "function", "method", "class", "struct", "enum", "trait", "impl", "interface",
        "module", "mod_item", "type_alias", "type_declaration", "object", "protocol",
    ];
    const ENDS: [&str; 6] = ["_definition", "_declaration", "_item", "_spec", "_specifier", "_statement"];
    WORDS.iter().any(|w| kind.contains(w))
        && (ENDS.iter().any(|e| kind.ends_with(e)) || kind == "method" || kind == "function")
}

/// Functions, types and other definitions in `tree`, in order, without a language server.
pub fn outline(tree: &tree_sitter::Tree, text: &str) -> Vec<Symbol> {
    let mut out = Vec::new();
    let mut cursor = tree.walk();
    let mut depth = 0usize;
    // (node depth in the tree, outline depth) of the definitions we are inside.
    let mut open: Vec<usize> = Vec::new();
    loop {
        let node = cursor.node();
        while open.last().is_some_and(|&d| d >= depth) {
            open.pop();
        }
        if node.is_named() && is_definition(node.kind()) {
            let name = node
                .child_by_field_name("name")
                .or_else(|| node.child_by_field_name("type"))
                .or_else(|| node.child_by_field_name("declarator"));
            if let Some(name) = name {
                let mut inner = name;
                // C-style declarators wrap the name: `foo(int a)` → `foo`.
                while let Some(n) = inner.child_by_field_name("declarator") {
                    inner = n;
                }
                let label = text[inner.byte_range()].lines().next().unwrap_or_default().trim();
                if !label.is_empty() {
                    out.push(Symbol {
                        name: label.to_owned(),
                        depth: open.len(),
                        offset: inner.start_byte(),
                    });
                    open.push(depth);
                }
            }
        }
        if cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        loop {
            if cursor.goto_next_sibling() {
                break;
            }
            if !cursor.goto_parent() {
                return out;
            }
            depth -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code_editor::{grammar, language_id};
    use std::path::Path;

    /// A query that does not compile leaves the whole file unhighlighted, so check each one.
    #[test]
    fn extra_queries_compile() {
        for (name, language, highlights, injections, _) in extra() {
            tree_sitter::Query::new(&language, highlights)
                .unwrap_or_else(|e| panic!("{name} highlights: {e}"));
            if !injections.is_empty() {
                tree_sitter::Query::new(&language, injections)
                    .unwrap_or_else(|e| panic!("{name} injections: {e}"));
            }
        }
    }

    #[test]
    fn selection_grows_by_syntax() {
        let text = "fn main() {\n    let total = add(1, 2);\n}\n";
        let tree = parse("rust", text).unwrap();
        let at = text.find("add").unwrap();
        let word = larger(&tree, at..at).unwrap();
        assert_eq!(&text[word.clone()], "add");
        let call = larger(&tree, word).unwrap();
        assert_eq!(&text[call.clone()], "add(1, 2)");
        let mut range = call;
        while let Some(next) = larger(&tree, range.clone()) {
            range = next;
        }
        assert_eq!(range, 0..text.len());
        assert!(parse("text", text).is_none());
    }

    #[test]
    fn brackets_pair_up() {
        let text = "f(a[1], {b})";
        assert_eq!(matching_bracket(text, 1), Some((1, 11)));
        assert_eq!(matching_bracket(text, 12), Some((1, 11)));
        assert_eq!(matching_bracket(text, 3), Some((3, 5)));
        assert_eq!(matching_bracket(text, 9), Some((8, 10)));
        assert_eq!(matching_bracket(text, 0), None);
        assert_eq!(matching_bracket("(()", 0), None);
        assert_eq!(matching_bracket("", 0), None);
    }

    #[test]
    fn outline_lists_definitions_with_nesting() {
        let text = "struct A;\nimpl A {\n    fn one(&self) {}\n    fn two() {}\n}\nfn main() {}\n";
        let tree = parse("rust", text).unwrap();
        let names: Vec<(String, usize)> =
            outline(&tree, text).into_iter().map(|s| (s.name, s.depth)).collect();
        assert_eq!(
            names,
            [("A".into(), 0), ("A".into(), 0), ("one".into(), 1), ("two".into(), 1), ("main".into(), 0)]
        );
        let py = "class C:\n    def m(self):\n        pass\ndef f():\n    pass\n";
        let tree = parse("python", py).unwrap();
        let names: Vec<String> = outline(&tree, py).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["C", "m", "f"]);
    }

    #[test]
    fn every_mapped_file_has_a_grammar() {
        register();
        let registry = LanguageRegistry::singleton();
        let files = [
            "a.rs", "a.ts", "a.tsx", "a.js", "a.jsx", "a.py", "a.go", "A.java", "a.kt", "a.swift",
            "a.c", "a.cpp", "a.cs", "a.rb", "a.php", "a.sh", ".zshrc", "a.html", "a.css",
            "a.scss", "a.json", "a.yaml", "a.toml", "a.md", "a.sql", "Dockerfile",
            "api.dockerfile", "Containerfile", "a.lua", "a.dart", "a.scala", "a.ex", "a.exs",
            "a.zig", "a.vue", "a.svelte", "Makefile", "a.mk", "CMakeLists.txt", "a.cmake",
            "a.graphql", "a.proto", "a.diff", "a.patch",
        ];
        for file in files {
            let id = language_id(Path::new(file));
            assert_ne!(id, "text", "{file} has no language");
            let name = grammar(id);
            let config = registry
                .language(name)
                .unwrap_or_else(|| panic!("{file}: no grammar named {name}"));
            assert!(config.has_grammar(), "{file}: {name} cannot parse");
        }
    }

    /// Per-edit costs on a 10 MB file and a 10 MB line. Run with
    /// `cargo test --release large_file_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn large_file_costs() {
        use std::time::Instant;
        let line = "    let total = add(first, second) + compute(value, [1, 2, 3]);\n";
        let file: String = line.repeat(10 * 1024 * 1024 / line.len());
        let long_line: String = "f(a, [b, c]) + ".repeat(10 * 1024 * 1024 / 15);
        let time = |name: &str, f: &mut dyn FnMut()| {
            let start = Instant::now();
            f();
            eprintln!("{name}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.);
        };
        let rope = gpui_kit::component::input::Rope::from(file.as_str());
        time("rope to text (10 MB)", &mut || assert_eq!(rope.to_string().len(), file.len()));
        let mut edited = file.clone();
        edited.insert_str(file.len() / 2, "x");
        time("change bars diff (10 MB, one edit)", &mut || {
            assert_eq!(crate::git_gutter::hunks(&file, &edited).len(), 1)
        });
        let mid = long_line.len() / 2;
        let mid = (mid..).find(|&i| long_line.as_bytes()[i] == b'(').unwrap();
        time("bracket pair (10 MB line)", &mut || assert!(matching_bracket(&long_line, mid).is_some()));
        time("syntax parse for expand selection (10 MB)", &mut || assert!(parse("rust", &file).is_some()));
    }
}
