use std::path::Path;

use freya::code_editor::EditorLanguage;

/// Tree-sitter grammar and highlight query for a file, by extension.
pub fn language_for_path(path: &Path) -> Option<EditorLanguage> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let language = match extension.as_str() {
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
        "go" => EditorLanguage::new(tree_sitter_go::LANGUAGE, tree_sitter_go::HIGHLIGHTS_QUERY),
        "c" | "h" => EditorLanguage::new(tree_sitter_c::LANGUAGE, tree_sitter_c::HIGHLIGHT_QUERY),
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
        "lua" => EditorLanguage::new(tree_sitter_lua::LANGUAGE, tree_sitter_lua::HIGHLIGHTS_QUERY),
        "sh" | "bash" | "zsh" => EditorLanguage::new(
            tree_sitter_bash::LANGUAGE,
            tree_sitter_bash::HIGHLIGHT_QUERY,
        ),
        "html" | "htm" => EditorLanguage::new(
            tree_sitter_html::LANGUAGE,
            tree_sitter_html::HIGHLIGHTS_QUERY,
        ),
        "css" => EditorLanguage::new(tree_sitter_css::LANGUAGE, tree_sitter_css::HIGHLIGHTS_QUERY),
        "yaml" | "yml" => EditorLanguage::new(
            tree_sitter_yaml::LANGUAGE,
            tree_sitter_yaml::HIGHLIGHTS_QUERY,
        ),
        "zig" => EditorLanguage::new(tree_sitter_zig::LANGUAGE, tree_sitter_zig::HIGHLIGHTS_QUERY),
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
    };
    Some(language)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(language_for_path(Path::new("LICENSE")).is_none());
        assert!(language_for_path(Path::new("data.unknownext")).is_none());
    }
}
