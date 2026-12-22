use freya::prelude::spawn;
use smol::{fs::OpenOptions, io::AsyncWriteExt};

use crate::state::{
    AppStateUtils, Channel, CommandRunContext, EditorCommand, RadioAppState, command_matches,
};
use freya::code_editor::{BASE_FONT_SIZE, MAX_FONT_SIZE};
use tracing::info;

use crate::views::panels::tabs::editor::utils::AppStateEditorUtils;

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
        let mut radio = self.0;
        let active_tab = radio.get_active_tab();

        if let Some(active_tab) = active_tab {
            let editor_data = radio.read().editor_tab_data(active_tab);

            if let Some((file_path, rope, transport)) = editor_data {
                spawn(async move {
                    let bytes: Vec<u8> = rope.bytes().collect();
                    let new_file_size = bytes.len() as u64;
                    let mut options = OpenOptions::new();
                    options.write(true).create(true);

                    // Report I/O failures (read-only file, deleted file, full
                    // disk, …) instead of panicking: release builds use
                    // `panic = "abort"`.
                    let write_result = async {
                        let mut writer = transport.open(&file_path, &mut options).await?;
                        writer.write_all(&bytes).await?;
                        writer.set_len(new_file_size).await?;
                        writer.sync_all().await?;
                        Ok::<(), smol::io::Error>(())
                    }
                    .await;

                    if let Err(err) = write_result {
                        info!("Failed to save {file_path:?}: {err}");
                        return;
                    }

                    let mut app_state = radio.write_channel(Channel::follow_tab(active_tab));
                    // The tab may have been closed while the file was written.
                    if let Some(tab) = app_state.tabs.get_mut(&active_tab)
                        && let Some(editor_tab) = tab.as_text_editor_mut()
                    {
                        editor_tab.data.mark_as_saved();
                    }
                });
            }
        }
    }
}
