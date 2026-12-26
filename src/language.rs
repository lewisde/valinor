use std::path::Path;

use freya::code_editor::EditorLanguage;

/// Tree-sitter grammar and highlight query for a file, by filename or extension.
///
/// Extension-less files (e.g. `Makefile`, `Dockerfile`, `LICENSE`) are matched
/// by filename first, mirroring AgentCode's `language::detect()`.
pub fn language_for_path(path: &Path) -> Option<EditorLanguage> {
    let filename = path.file_name()?.to_str()?.to_ascii_lowercase();
    let language = match filename.as_str() {
        "makefile" => EditorLanguage::new(
            tree_sitter_make::LANGUAGE,
            tree_sitter_make::HIGHLIGHTS_QUERY,
        ),
        "dockerfile" => EditorLanguage::new(
            tree_sitter_dockerfile_orchard::LANGUAGE,
            tree_sitter_dockerfile_orchard::HIGHLIGHTS_QUERY,
        ),
        _ => {
            let extension = path.extension()?.to_str()?.to_ascii_lowercase();
            match extension.as_str() {
                "rs" => EditorLanguage::new(
                    tree_sitter_rust::LANGUAGE,
                    tree_sitter_rust::HIGHLIGHTS_QUERY,
                ),
                "json" => EditorLanguage::new(
                    tree_sitter_json::LANGUAGE,
                    tree_sitter_json::HIGHLIGHTS_QUERY,
                ),
                "toml" => EditorLanguage::new(
                    tree_sitter_toml_ng::LANGUAGE,
                    tree_sitter_toml_ng::HIGHLIGHTS_QUERY,
                ),
                "md" | "markdown" => EditorLanguage::new(
                    tree_sitter_md::LANGUAGE,
                    tree_sitter_md::HIGHLIGHT_QUERY_BLOCK,
                ),
                "sql" => EditorLanguage::new(
                    tree_sitter_sequel::LANGUAGE,
                    tree_sitter_sequel::HIGHLIGHTS_QUERY,
                ),
                "py" | "pyi" => EditorLanguage::new(
                    tree_sitter_python::LANGUAGE,
                    tree_sitter_python::HIGHLIGHTS_QUERY,
                ),
                "js" | "mjs" | "cjs" | "jsx" => EditorLanguage::new(
                    tree_sitter_javascript::LANGUAGE,
                    tree_sitter_javascript::HIGHLIGHT_QUERY,
                ),
                "ts" => EditorLanguage::new(
                    tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
                    tree_sitter_typescript::HIGHLIGHTS_QUERY,
                ),
                "tsx" => EditorLanguage::new(
                    tree_sitter_typescript::LANGUAGE_TSX,
                    tree_sitter_typescript::HIGHLIGHTS_QUERY,
                ),
                "go" => {
                    EditorLanguage::new(tree_sitter_go::LANGUAGE, tree_sitter_go::HIGHLIGHTS_QUERY)
                }
                "c" | "h" => {
                    EditorLanguage::new(tree_sitter_c::LANGUAGE, tree_sitter_c::HIGHLIGHT_QUERY)
                }
                "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => {
                    EditorLanguage::new(tree_sitter_cpp::LANGUAGE, tree_sitter_cpp::HIGHLIGHT_QUERY)
                }
                "cs" => EditorLanguage::new(
                    tree_sitter_c_sharp::LANGUAGE,
                    tree_sitter_c_sharp::HIGHLIGHTS_QUERY,
                ),
                "java" => EditorLanguage::new(
                    tree_sitter_java::LANGUAGE,
                    tree_sitter_java::HIGHLIGHTS_QUERY,
                ),
                "rb" => EditorLanguage::new(
                    tree_sitter_ruby::LANGUAGE,
                    tree_sitter_ruby::HIGHLIGHTS_QUERY,
                ),
                "php" => EditorLanguage::new(
                    tree_sitter_php::LANGUAGE_PHP,
                    tree_sitter_php::HIGHLIGHTS_QUERY,
                ),
                "lua" => EditorLanguage::new(
                    tree_sitter_lua::LANGUAGE,
                    tree_sitter_lua::HIGHLIGHTS_QUERY,
                ),
                "sh" | "bash" | "zsh" => EditorLanguage::new(
                    tree_sitter_bash::LANGUAGE,
                    tree_sitter_bash::HIGHLIGHT_QUERY,
                ),
                "html" | "htm" => EditorLanguage::new(
                    tree_sitter_html::LANGUAGE,
                    tree_sitter_html::HIGHLIGHTS_QUERY,
                ),
                "css" => EditorLanguage::new(
                    tree_sitter_css::LANGUAGE,
                    tree_sitter_css::HIGHLIGHTS_QUERY,
                ),
                "yaml" | "yml" => EditorLanguage::new(
                    tree_sitter_yaml::LANGUAGE,
                    tree_sitter_yaml::HIGHLIGHTS_QUERY,
                ),
                "zig" => EditorLanguage::new(
                    tree_sitter_zig::LANGUAGE,
                    tree_sitter_zig::HIGHLIGHTS_QUERY,
                ),
                "swift" => EditorLanguage::new(
                    tree_sitter_swift::LANGUAGE,
                    tree_sitter_swift::HIGHLIGHTS_QUERY,
                ),
                "ex" | "exs" => EditorLanguage::new(
                    tree_sitter_elixir::LANGUAGE,
                    tree_sitter_elixir::HIGHLIGHTS_QUERY,
                ),
                "diff" | "patch" => EditorLanguage::new(
                    tree_sitter_diff::LANGUAGE,
                    tree_sitter_diff::HIGHLIGHTS_QUERY,
                ),
                _ => return None,
            }
        }
    };
    Some(language)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_sitter::Parser;

    #[test]
    fn maps_known_extensions_to_languages() {
        for file in ["main.rs", "script.py", "app.tsx", "index.html", "notes.md"] {
            assert!(
                language_for_path(Path::new(file)).is_some(),
                "{file} should have a language"
            );
        }
    }

    #[test]
    fn extensions_are_case_insensitive() {
        assert!(language_for_path(Path::new("MAIN.RS")).is_some());
    }

    #[test]
    fn unknown_files_have_no_language() {
        // LICENSE is plain text: no grammar, by design.
        assert!(language_for_path(Path::new("LICENSE")).is_none());
        assert!(language_for_path(Path::new("data.unknownext")).is_none());
    }

    #[test]
    fn extensionless_files_are_detected_by_filename() {
        assert!(language_for_path(Path::new("Makefile")).is_some());
        assert!(language_for_path(Path::new("Dockerfile")).is_some());
    }

    #[test]
    fn filename_detection_is_case_insensitive() {
        assert!(language_for_path(Path::new("MAKEFILE")).is_some());
        assert!(language_for_path(Path::new("dockerfile")).is_some());
    }

    /// Parses `source` with `path`'s grammar and returns the root node kind.
    fn root_kind(path: &str, source: &str) -> String {
        let lang = language_for_path(Path::new(path)).expect("no language");
        let mut parser = Parser::new();
        parser
            .set_language(&lang.language)
            .expect("grammar failed to load");
        let tree = parser.parse(source, None).expect("parse failed");
        assert!(
            !tree.root_node().has_error(),
            "{path}: sample did not parse cleanly with its grammar"
        );
        tree.root_node().kind().to_string()
    }

    #[test]
    fn makefile_uses_the_make_grammar() {
        // A Makefile recipe only parses cleanly under the make grammar; the
        // root node kind distinguishes it from any other grammar.
        assert_eq!(root_kind("Makefile", "all:\n\techo hi\n"), "makefile");
        // And the same sample must NOT parse under the dockerfile grammar,
        // proving the two grammars are genuinely different.
        let docker = language_for_path(Path::new("Dockerfile")).unwrap();
        let mut parser = Parser::new();
        parser.set_language(&docker.language).unwrap();
        let tree = parser.parse("all:\n\techo hi\n", None).unwrap();
        assert!(tree.root_node().has_error());
    }

    #[test]
    fn dockerfile_uses_the_dockerfile_grammar() {
        assert_eq!(
            root_kind("Dockerfile", "FROM alpine\nRUN echo hi\n"),
            "source_file"
        );
    }
}
