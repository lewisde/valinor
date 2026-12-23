use std::path::Path;

use freya::code_editor::EditorLanguage;

/// Tree-sitter grammar and highlight query for a file, by extension.
pub fn language_for_path(path: &Path) -> Option<EditorLanguage> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "rs" => Some(EditorLanguage::new(
            tree_sitter_rust::LANGUAGE,
            tree_sitter_rust::HIGHLIGHTS_QUERY,
        )),
        "json" => Some(EditorLanguage::new(
            tree_sitter_json::LANGUAGE,
            tree_sitter_json::HIGHLIGHTS_QUERY,
        )),
        "toml" => Some(EditorLanguage::new(
            tree_sitter_toml_ng::LANGUAGE,
            tree_sitter_toml_ng::HIGHLIGHTS_QUERY,
        )),
        "md" => Some(EditorLanguage::new(
            tree_sitter_md::LANGUAGE,
            tree_sitter_md::HIGHLIGHT_QUERY_BLOCK,
        )),
        "sql" => Some(EditorLanguage::new(
            tree_sitter_sequel::LANGUAGE,
            tree_sitter_sequel::HIGHLIGHTS_QUERY,
        )),
        _ => None,
    }
}
