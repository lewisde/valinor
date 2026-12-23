use std::path::Path;

use freya::prelude::spawn;
use smol::{fs::OpenOptions, io::AsyncWriteExt};

use crate::fs::FSTransport;
use crate::state::{
    AppStateUtils, Channel, CommandRunContext, EditorCommand, RadioAppState, TabId, command_matches,
};
use freya::code_editor::{BASE_FONT_SIZE, MAX_FONT_SIZE};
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
    let data = radio.read().editor_tab_data(tab_id);
    let Some((file_path, bytes, transport)) = data else {
        return Err(format!("tab {tab_id} is no longer an editor tab"));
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
