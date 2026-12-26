use std::path::Path;

use freya::prelude::spawn;
use smol::{fs::OpenOptions, io::AsyncWriteExt};

use crate::fs::FSTransport;
use crate::state::{
    AppStateUtils, Channel, CommandRunContext, EditorCommand, RadioAppState, TabId, command_matches,
};
use freya::code_editor::{BASE_FONT_SIZE, MAX_FONT_SIZE};
use freya::text_edit::TextEditor;
use tracing::info;

use crate::views::panels::tabs::editor::utils::AppStateEditorUtils;

/// Write `bytes` to `file_path` atomically.
///
/// The data goes to a sibling temp file first, so a crash or a full disk
/// mid-write cannot truncate the original file.
async fn write_file_atomic(
    transport: &FSTransport,
    file_path: &Path,
    bytes: &[u8],
) -> smol::io::Result<()> {
    // Resolve symlinks so the rename replaces the target, not the link itself.
    let target = smol::fs::canonicalize(file_path)
        .await
        .unwrap_or_else(|_| file_path.to_path_buf());

    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_owned());
    let tmp_path = target.with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));

    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);

    let write = async {
        let mut writer = transport.open(&tmp_path, &mut options).await?;
        writer.write_all(bytes).await?;
        writer.sync_all().await
    }
    .await;
    if let Err(err) = write {
        let _ = smol::fs::remove_file(&tmp_path).await;
        return Err(err);
    }

    // The temp file was created with the umask permissions; keep the original's.
    if let Ok(metadata) = smol::fs::metadata(&target).await {
        let _ = smol::fs::set_permissions(&tmp_path, metadata.permissions()).await;
    }

    if let Err(err) = smol::fs::rename(&tmp_path, &target).await {
        let _ = smol::fs::remove_file(&tmp_path).await;
        return Err(err);
    }
    Ok(())
}

/// Save a tab's buffer to disk and mark it as saved.
pub async fn save_editor_tab(mut radio: RadioAppState, tab_id: TabId) -> Result<(), String> {
    let (file_path, bytes, transport) = {
        let app_state = radio.read();
        let Some((file_path, slice, transport)) = app_state.editor_tab_data(tab_id) else {
            return Err(format!("tab {tab_id} is no longer an editor tab"));
        };
        // Materialize the bytes while the read guard is held (the RopeSlice
        // borrows the app state), then drop the guard before the async write.
        (file_path, slice.bytes().collect::<Vec<u8>>(), transport)
    };

    write_file_atomic(&transport, &file_path, &bytes)
        .await
        .map_err(|err| format!("{file_path:?}: {err}"))?;

    let mut app_state = radio.write_channel(Channel::follow_tab(tab_id));
    if let Some(tab) = app_state.tabs.get_mut(&tab_id)
        && let Some(editor_tab) = tab.as_text_editor_mut()
    {
        editor_tab.data.mark_as_saved();
    }
    Ok(())
}

#[derive(Clone)]
pub struct IncreaseFontSizeCommand(pub RadioAppState);

impl IncreaseFontSizeCommand {
    pub fn id() -> &'static str {
        "increase-editor-font-size"
    }
}

impl EditorCommand for IncreaseFontSizeCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Increase Font Size"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio = self.0;
        let mut app_state = radio.write_channel(Channel::AllTabs);
        let font_size = app_state.font_size();
        app_state.set_fontsize((font_size + 2.0).clamp(BASE_FONT_SIZE, MAX_FONT_SIZE));
    }
}

#[derive(Clone)]
pub struct DecreaseFontSizeCommand(pub RadioAppState);

impl DecreaseFontSizeCommand {
    pub fn id() -> &'static str {
        "decrease-editor-font-size"
    }
}

impl EditorCommand for DecreaseFontSizeCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Decrease Font Size"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio = self.0;
        let mut app_state = radio.write_channel(Channel::AllTabs);
        let font_size = app_state.font_size();
        app_state.set_fontsize((font_size - 2.0).clamp(BASE_FONT_SIZE, MAX_FONT_SIZE));
    }
}

#[derive(Clone)]
pub struct SaveFileCommand(pub RadioAppState);

impl SaveFileCommand {
    pub fn id() -> &'static str {
        "save-file"
    }
}

impl EditorCommand for SaveFileCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Save File"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let radio = self.0;
        let Some(active_tab) = radio.get_active_tab() else {
            return;
        };

        spawn(async move {
            // Report I/O failures (read-only file, deleted file, full disk, …)
            // instead of panicking: release builds use `panic = "abort"`.
            if let Err(err) = save_editor_tab(radio, active_tab).await {
                info!("Failed to save {err}");
            }
        });
    }
}

/// The comment syntax for a file, modeled after AgentCode's `Comment` enum.
///
/// `None` means the format has no comment syntax (plain text, JSON, Makefile, …)
/// and toggling comments is a no-op.
#[derive(PartialEq, Debug)]
pub enum Comment {
    /// A line prefix, e.g. `#`, `--`, `//`.
    Line(&'static str),
    /// A block pair, e.g. `/* */` or `<!-- -->`.
    Block(&'static str, &'static str),
}

fn comment_model_for_path(path: &Path) -> Option<Comment> {
    // Extension-less files are matched by name first.
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        match name.to_ascii_lowercase().as_str() {
            "makefile" | "dockerfile" => return Some(Comment::Line("#")),
            _ => {}
        }
    }
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "py" | "sh" | "bash" | "zsh" | "toml" | "yaml" | "yml" | "rb" | "pl" | "r" | "ex"
        | "exs" | "nix" => Some(Comment::Line("#")),
        "lua" | "sql" | "hs" => Some(Comment::Line("--")),
        "rs" | "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "go" | "c" | "h" | "cc" | "cpp"
        | "cxx" | "hpp" | "hh" | "hxx" | "cs" | "java" | "php" | "zig" | "swift" => {
            Some(Comment::Line("//"))
        }
        "css" => Some(Comment::Block("/*", "*/")),
        "html" | "htm" | "md" | "markdown" => Some(Comment::Block("<!--", "-->")),
        _ => None,
    }
}

/// Toggles line comments over a multi-line text block.
///
/// If every non-blank line is already commented, the prefix (plus one optional
/// space) is removed; otherwise the prefix is inserted after the indentation.
/// Blank lines are left untouched.
pub fn toggle_line_comments(text: &str, prefix: &str) -> String {
    let prefix_with_space = format!("{prefix} ");
    let all_commented = text.lines().filter(|l| !l.trim().is_empty()).all(|l| {
        let t = l.trim_start_matches([' ', '\t']);
        t.starts_with(&prefix_with_space) || t.starts_with(prefix)
    });
    text.lines()
        .map(|line| {
            let trimmed = line.trim_start_matches([' ', '\t']);
            if trimmed.is_empty() {
                return line.to_string();
            }
            let indent = &line[..line.len() - trimmed.len()];
            if all_commented {
                trimmed
                    .strip_prefix(&prefix_with_space)
                    .or_else(|| trimmed.strip_prefix(prefix))
                    .map_or_else(|| line.to_string(), |rest| format!("{indent}{rest}"))
            } else {
                format!("{indent}{prefix_with_space}{trimmed}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Toggles a block comment around a text block.
///
/// Returns `None` for empty text (no-op). If the trimmed text is fully wrapped
/// in `open`…`close`, the markers are removed; otherwise they are added around
/// the text. Surrounding whitespace is preserved.
pub fn toggle_block_comment(text: &str, open: &str, close: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let trimmed = text.trim();
    if trimmed.chars().count() >= open.chars().count() + close.chars().count()
        && trimmed.starts_with(open)
        && trimmed.ends_with(close)
    {
        let leading = &text[..text.len() - text.trim_start().len()];
        let trailing = &text[text.trim_end().len()..];
        let inner = &trimmed[open.len()..trimmed.len() - close.len()];
        Some(format!("{leading}{inner}{trailing}"))
    } else {
        Some(format!("{open}{text}{close}"))
    }
}

pub fn toggle_comment_editor_tab(mut radio: RadioAppState, tab_id: TabId) -> Result<(), String> {
    let mut app_state = radio.write_channel(Channel::follow_tab(tab_id));
    let font_size = app_state.font_size();
    let Some(tab) = app_state.editor_tab_mut(tab_id) else {
        return Err(format!("tab {tab_id} is no longer an editor tab"));
    };

    // `None` means the format has no comment syntax (plain text, JSON, LICENSE, …).
    let Some(comment) = comment_model_for_path(&tab.path) else {
        return Ok(());
    };

    let rope = tab.data.rope.clone();
    let selection = tab.data.selection().clone();
    let (start_utf16, end_utf16) = (
        selection.start().min(selection.end()),
        selection.start().max(selection.end()),
    );

    let start_char = rope.utf16_cu_to_char(start_utf16);
    let end_char = rope.utf16_cu_to_char(end_utf16);
    let start_line = rope.char_to_line(start_char);
    // If selection ends exactly at start of a line (and is not empty), don't include that next line.
    let mut end_line = rope.char_to_line(end_char);
    if end_utf16 > start_utf16 && end_char == rope.line_to_char(end_line) && end_line > start_line {
        end_line -= 1;
    }

    // The replaced range spans whole lines, excluding the final line's newline.
    let range_start = rope.line_to_char(start_line);
    let last_line_content_len = rope
        .line(end_line)
        .chars()
        .take_while(|c| *c != '\n' && *c != '\r')
        .count();
    let range_end = rope.line_to_char(end_line) + last_line_content_len;
    if range_start >= range_end {
        return Ok(());
    }

    let old_text: String = rope.slice(range_start..range_end).chars().collect();
    let new_text = match &comment {
        Comment::Line(prefix) => toggle_line_comments(&old_text, prefix),
        Comment::Block(open, close) => match toggle_block_comment(&old_text, open, close) {
            Some(text) => text,
            None => return Ok(()),
        },
    };
    if new_text == old_text {
        return Ok(());
    }

    let start_u16 = rope.char_to_utf16_cu(range_start);
    let end_u16 = rope.char_to_utf16_cu(range_end);
    tab.data.remove(start_u16..end_u16);
    tab.data.insert(&new_text, start_u16);

    tab.data.parse();
    tab.data.measure(font_size, "Jetbrains Mono");
    Ok(())
}

#[derive(Clone)]
pub struct ToggleCommentCommand(pub RadioAppState);

impl ToggleCommentCommand {
    pub fn id() -> &'static str {
        "toggle-comment"
    }
}

impl EditorCommand for ToggleCommentCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Toggle Comment"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let radio = self.0;
        let Some(active_tab) = radio.get_active_tab() else {
            return;
        };

        if let Err(err) = toggle_comment_editor_tab(radio, active_tab) {
            info!("Failed to toggle comment: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn line_comments_use_correct_prefix() {
        assert_eq!(
            comment_model_for_path(Path::new("main.py")),
            Some(Comment::Line("#"))
        );
        assert_eq!(
            comment_model_for_path(Path::new("main.rs")),
            Some(Comment::Line("//"))
        );
        assert_eq!(
            comment_model_for_path(Path::new("script.lua")),
            Some(Comment::Line("--"))
        );
    }

    #[test]
    fn block_comments_use_correct_pairs() {
        assert_eq!(
            comment_model_for_path(Path::new("style.css")),
            Some(Comment::Block("/*", "*/"))
        );
        assert_eq!(
            comment_model_for_path(Path::new("index.html")),
            Some(Comment::Block("<!--", "-->"))
        );
        assert_eq!(
            comment_model_for_path(Path::new("notes.md")),
            Some(Comment::Block("<!--", "-->"))
        );
    }

    #[test]
    fn extensionless_files_use_their_own_comment_model() {
        assert_eq!(
            comment_model_for_path(Path::new("Makefile")),
            Some(Comment::Line("#"))
        );
        assert_eq!(
            comment_model_for_path(Path::new("makefile")),
            Some(Comment::Line("#"))
        );
        assert_eq!(
            comment_model_for_path(Path::new("Dockerfile")),
            Some(Comment::Line("#"))
        );
    }

    #[test]
    fn formats_without_comment_syntax_are_none() {
        assert_eq!(comment_model_for_path(Path::new("notes.txt")), None);
        assert_eq!(comment_model_for_path(Path::new("data.json")), None);
        assert_eq!(comment_model_for_path(Path::new("LICENSE")), None);
        assert_eq!(comment_model_for_path(Path::new("README")), None);
    }

    #[test]
    fn unknown_extensions_fall_back_to_none() {
        assert_eq!(comment_model_for_path(Path::new("file.unknownext")), None);
    }

    #[test]
    fn line_toggle_adds_then_removes_prefix() {
        let text = "use std::io;\nfn main() {}";
        let commented = toggle_line_comments(text, "//");
        assert_eq!(commented, "// use std::io;\n// fn main() {}");
        assert_eq!(toggle_line_comments(&commented, "//"), text);
    }

    #[test]
    fn line_toggle_preserves_indentation() {
        let text = "fn a() {\n\tlet x = 1;\n}";
        let commented = toggle_line_comments(text, "//");
        assert_eq!(commented, "// fn a() {\n\t// let x = 1;\n// }");
        assert_eq!(toggle_line_comments(&commented, "//"), text);
    }

    #[test]
    fn line_toggle_leaves_blank_lines_untouched() {
        let text = "a\n\nb";
        let commented = toggle_line_comments(text, "//");
        assert_eq!(commented, "// a\n\n// b");
    }

    #[test]
    fn line_toggle_only_uncomments_when_all_lines_are_commented() {
        // One uncommented line means we comment everything, not uncomment.
        let mixed = "// a\nb";
        assert_eq!(toggle_line_comments(mixed, "//"), "// // a\n// b");
        let all = "// a\n// b";
        assert_eq!(toggle_line_comments(all, "//"), "a\nb");
    }

    #[test]
    fn line_toggle_handles_prefix_without_space() {
        let text = "//a";
        assert_eq!(toggle_line_comments(text, "//"), "a");
        assert_eq!(toggle_line_comments("a", "//"), "// a");
    }

    #[test]
    fn block_toggle_wraps_then_unwraps() {
        let text = "color: red;";
        let wrapped = toggle_block_comment(text, "/*", "*/").unwrap();
        assert_eq!(wrapped, "/*color: red;*/");
        assert_eq!(toggle_block_comment(&wrapped, "/*", "*/").unwrap(), text);
    }

    #[test]
    fn block_toggle_handles_multiline_and_whitespace() {
        // The markers wrap the whole selection verbatim; whitespace is kept.
        let text = "  a\n  b  ";
        let wrapped = toggle_block_comment(text, "<!--", "-->").unwrap();
        assert_eq!(wrapped, "<!--  a\n  b  -->");
        // Unwrapping strips exactly the markers, restoring the original.
        assert_eq!(toggle_block_comment(&wrapped, "<!--", "-->").unwrap(), text);
    }

    #[test]
    fn block_toggle_does_not_unwrap_partial_markers() {
        // Selection only touches the opening marker: must wrap, not mangle.
        let text = "/* half";
        let result = toggle_block_comment(text, "/*", "*/").unwrap();
        assert_eq!(result, "/*/* half*/");
    }

    #[test]
    fn block_toggle_on_empty_text_is_a_noop() {
        assert_eq!(toggle_block_comment("", "/*", "*/"), None);
    }

    #[test]
    fn toggles_round_trip_over_multibyte_text() {
        // UTF-8 text where char and byte counts differ.
        let text = "café → // naïve";
        let commented = toggle_line_comments(text, "//");
        assert_eq!(commented, "// café → // naïve");
        assert_eq!(toggle_line_comments(&commented, "//"), text);
    }
}
