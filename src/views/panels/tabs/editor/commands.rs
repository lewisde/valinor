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

fn line_comment_prefix_for_path(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "py" | "sh" | "bash" | "zsh" | "toml" | "yaml" | "yml" | "rb" | "pl" | "r" | "ex"
        | "exs" | "nix" => "#",
        "lua" | "sql" | "hs" => "--",
        _ => "//",
    }
}

pub fn toggle_comment_editor_tab(mut radio: RadioAppState, tab_id: TabId) -> Result<(), String> {
    let mut app_state = radio.write_channel(Channel::follow_tab(tab_id));
    let font_size = app_state.font_size();
    let Some(tab) = app_state.editor_tab_mut(tab_id) else {
        return Err(format!("tab {tab_id} is no longer an editor tab"));
    };

    let prefix = line_comment_prefix_for_path(&tab.path);
    let prefix_with_space = format!("{prefix} ");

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

    let mut lines: Vec<usize> = (start_line..=end_line).collect();
    if lines.is_empty() {
        return Ok(());
    }

    // Determine whether to uncomment: all non-empty/whitespace-only lines must be commented.
    let mut all_commented = true;
    for &line_idx in &lines {
        let line_slice = rope.line(line_idx);
        let line_str: String = line_slice.chars().collect();
        let trimmed = line_str.trim_start_matches([' ', '\t']);
        if trimmed.is_empty() || trimmed == "\n" || trimmed == "\r\n" {
            continue;
        }
        if !(trimmed.starts_with(&prefix_with_space) || trimmed.starts_with(prefix)) {
            all_commented = false;
            break;
        }
    }

    // Apply from bottom to top to keep earlier offsets stable.
    lines.reverse();
    for line_idx in lines {
        let line_start_char = rope.line_to_char(line_idx);
        let line_slice = rope.line(line_idx);
        let line_str: String = line_slice.chars().collect();

        // find first non-whitespace column
        let mut indent_chars = 0usize;
        for ch in line_str.chars() {
            if ch == ' ' || ch == '\t' {
                indent_chars += 1;
            } else {
                break;
            }
        }
        let indent_utf16 = rope.char_to_utf16_cu(line_start_char + indent_chars);

        let trimmed = line_str.trim_start_matches([' ', '\t']);
        if trimmed.is_empty() || trimmed == "\n" || trimmed == "\r\n" {
            continue;
        }

        if all_commented {
            // remove prefix + optional single space
            if trimmed.starts_with(&prefix_with_space) {
                let remove_len = prefix_with_space.encode_utf16().count();
                tab.data.remove(indent_utf16..indent_utf16 + remove_len);
            } else if trimmed.starts_with(prefix) {
                let remove_len = prefix.encode_utf16().count();
                tab.data.remove(indent_utf16..indent_utf16 + remove_len);
            }
        } else {
            tab.data.insert(&prefix_with_space, indent_utf16);
        }
    }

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
