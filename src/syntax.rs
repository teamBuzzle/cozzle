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
}
