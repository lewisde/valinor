use std::path::PathBuf;

use crate::{
    fs::{FSReadTransportInterface, FSTransport},
    state::{
        AppSettings, AppState, Channel, EditorCommands, KeyboardShortcuts, PanelTab, PanelTabData,
        RadioAppState, TabId, TabProps, is_alt, is_cmd, is_cmd_shift,
    },
    views::panels::tabs::editor::{
        AppStateEditorUtils,
        commands::{
            DecreaseFontSizeCommand, IncreaseFontSizeCommand, SaveFileCommand, ToggleCommentCommand,
        },
        find::{FindCommand, FindInFilesCommand, GoToLineCommand},
    },
};

use crate::language::language_for_path;
use crate::theme::GITHUB_DARK_SYNTAX_THEME;
use freya::code_editor::{CodeEditor, CodeEditorData, Rope};
use freya::prelude::*;
use freya::radio::use_radio;
use freya::text_edit::TextEditor;
use tracing::info;

/// A tab with an embedded Editor.
pub struct EditorTab {
    pub(crate) data: CodeEditorData,
    pub(crate) transport: FSTransport,
    pub(crate) id: TabId,
    pub(crate) focus_id: AccessibilityId,
    pub(crate) path: PathBuf,
    pub(crate) icon: freya::prelude::Bytes,
    pub(crate) scroll_controller: Option<freya::prelude::ScrollController>,
    pub(crate) needs_scroll_to_cursor: bool,
}

impl PanelTab for EditorTab {
    fn on_settings_changed(&mut self, app_settings: &AppSettings) {
        self.data
            .measure(app_settings.editor.font_size, "Jetbrains Mono");
    }

    fn get_data(&self) -> PanelTabData {
        PanelTabData {
            id: self.id,
            title: self.file_name(),
            edited: self.data.is_edited(),
            focus_id: self.focus_id,
            content_id: self.path.to_string_lossy().into_owned(),
            icon: Some(self.icon.clone()),
        }
    }
    fn render(&self) -> fn(&TabProps) -> Element {
        |props| {
            let tab_id = props.tab_id;
            let mut radio_app_state = use_radio(Channel::follow_tab(tab_id));
            let scroll_controller = use_scroll_controller(ScrollConfig::default);
            let (focus_id, needs_scroll_to_cursor) = {
                let app = radio_app_state.read();
                let tab = app.editor_tab(tab_id);
                (
                    tab.map(|tab| tab.focus_id),
                    tab.map(|t| t.needs_scroll_to_cursor).unwrap_or(false),
                )
            };
            let editor = radio_app_state.slice_mut_current(move |s| {
                &mut s
                    .editor_tab_mut(tab_id)
                    .expect("editor tab existence is checked before slicing")
                    .data
            });
            let Some(focus_id) = focus_id else {
                return rect().into_element();
            };

            let font_size = radio_app_state.read().font_size();
            let line_height = radio_app_state.read().line_height();

            // When the agent (or "open at line") moves the cursor/selection programmatically,
            // reveal it in the editor viewport.
            if needs_scroll_to_cursor {
                let viewport_ready = {
                    // Ensure metrics are available (measure needs render/root font context).
                    {
                        let mut app = radio_app_state.write_channel(Channel::follow_tab(tab_id));
                        if let Some(tab) = app.editor_tab_mut(tab_id) {
                            tab.data.measure(font_size, "Jetbrains Mono");
                        }
                    }
                    let app = radio_app_state.read();
                    if let Some(tab) = app.editor_tab(tab_id) {
                        let lh = (font_size * line_height).floor();
                        let _ = tab.data.scroll_to_cursor(scroll_controller, lh);
                        tab.data.viewport.width > 0.0 && tab.data.viewport.height > 0.0 && lh > 0.0
                    } else {
                        true
                    }
                };
                // Clear only once viewport+metrics are ready; otherwise retry on next render.
                let mut app = radio_app_state.write_channel(Channel::follow_tab(tab_id));
                if let Some(tab) = app.editor_tab_mut(tab_id) {
                    if tab.scroll_controller.is_none() {
                        tab.scroll_controller = Some(scroll_controller);
                    }
                    if viewport_ready {
                        tab.needs_scroll_to_cursor = false;
                    }
                }
            } else {
                // Keep controller available for programmatic scroll requests (agent highlight).
                // Avoid writing every render.
                let needs_store = radio_app_state
                    .read()
                    .editor_tab(tab_id)
                    .is_some_and(|tab| tab.scroll_controller.is_none());
                if needs_store {
                    let mut app = radio_app_state.write_channel(Channel::follow_tab(tab_id));
                    if let Some(tab) = app.editor_tab_mut(tab_id)
                        && tab.scroll_controller.is_none()
                    {
                        tab.scroll_controller = Some(scroll_controller);
                    }
                }
            }

            CodeEditor::new(editor.into_writable(), focus_id)
                .font_size(font_size)
                .line_height(line_height)
                .scroll_controller(scroll_controller)
                .on_pre_key_down(|e: Event<KeyboardEventData>| {
                    e.stop_propagation();
                    let alt = is_alt(e.modifiers);
                    let cmd = is_cmd(e.modifiers);
                    let cmd_shift = is_cmd_shift(e.modifiers);
                    let is_global_shortcut = alt
                        || matches!(
                            e.code,
                            Code::KeyS | Code::KeyW | Code::KeyP | Code::KeyO | Code::Tab
                            | Code::KeyB | Code::Backquote | Code::Slash
                                if cmd || cmd_shift
                        );
                    if is_global_shortcut {
                        // Skip editor processing and let GlobalKeyDown fire;
                        // calling `prevent_default()` here would cancel it.
                        return false;
                    }
                    if e.key == Key::Named(NamedKey::Tab) {
                        e.prevent_default();
                    }
                    true
                })
                .into()
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl EditorTab {
    pub fn new(
        id: TabId,
        data: CodeEditorData,
        transport: FSTransport,
        path: PathBuf,
        icon: freya::prelude::Bytes,
    ) -> Self {
        Self {
            id,
            focus_id: AccessibilityId::new_unique(),
            data,
            transport,
            path,
            icon,
            scroll_controller: None,
            needs_scroll_to_cursor: false,
        }
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.to_string_lossy().into_owned())
    }

    /// Open an EditorTab in the focused panel.
    pub fn open_with(
        radio: RadioAppState,
        app_state: &mut AppState,
        path: PathBuf,
        read_transport: Box<dyn FSReadTransportInterface + 'static>,
    ) {
        Self::open_with_line(radio, app_state, path, read_transport, None);
    }

    /// Open an EditorTab, optionally placing the cursor on a 1-based line once
    /// the file content has loaded.
    pub fn open_with_line(
        mut radio: RadioAppState,
        app_state: &mut AppState,
        path: PathBuf,
        read_transport: Box<dyn FSReadTransportInterface + 'static>,
        line: Option<usize>,
    ) {
        let tab_id = TabId::new();

        let icon = app_state.file_icons.get_file(&path).svg.clone();

        let mut code_data = CodeEditorData::new(Rope::new(), language_for_path(&path));
        code_data.set_theme(GITHUB_DARK_SYNTAX_THEME);

        let tab = Self::new(
            tab_id,
            code_data,
            app_state.default_transport.clone(),
            path.clone(),
            icon,
        );

        // Dont create the same tab twice
        if !app_state.push_tab(tab, app_state.focused_panel) {
            // Tab already exists: if a line was requested, jump to it.
            if let Some(line) = line {
                let content_id = path.to_string_lossy().into_owned();
                if let Some(existing_id) = app_state.tabs.iter().find_map(|(id, t)| {
                    if t.get_data().content_id == content_id {
                        Some(*id)
                    } else {
                        None
                    }
                }) {
                    let font_size = app_state.font_size();
                    if let Some(tab) = app_state.editor_tab_mut(existing_id) {
                        move_cursor_to_line(tab, line);
                        tab.data.measure(font_size, "Jetbrains Mono");
                        tab.needs_scroll_to_cursor = true;
                    }
                    // focus existing tab
                    if let Some((panel_id, _)) = app_state
                        .panel_tree
                        .as_ref()
                        .and_then(|tree| tree.find_tab(&existing_id))
                    {
                        app_state.focused_panel = Some(panel_id);
                        app_state.focus_tab(panel_id, Some(existing_id));
                    }
                    app_state.focused_view = crate::state::EditorView::Panels;
                }
            }
            return;
        }

        // Load file content asynchronously
        spawn_in_window({
            let path = path.clone();
            async move {
                match read_transport.read_to_string(&path).await {
                    Ok(content) => {
                        let mut app_state = radio.write_channel(Channel::follow_tab(tab_id));
                        let font_size = app_state.font_size();
                        // The tab may have been closed while loading; bail out quietly.
                        let Some(tab) = app_state.tabs.get_mut(&tab_id) else {
                            return;
                        };
                        let Some(editor_tab) = tab.as_text_editor_mut() else {
                            return;
                        };
                        // Only populate an untouched buffer: if the user typed
                        // while loading, keep their edits instead of prepending.
                        if editor_tab.data.rope.len_bytes() == 0 {
                            editor_tab.data.rope.insert(0, &content);
                            editor_tab.data.parse();
                            editor_tab.data.measure(font_size, "Jetbrains Mono");
                            if let Some(line) = line {
                                move_cursor_to_line(editor_tab, line);
                            }
                            info!("Loaded file content for {path:?}");
                        }
                    }
                    Err(err) => {
                        info!("Failed to load file content for {path:?}: {err}");
                    }
                }
            }
        });
    }

    /// Initialize the EditorTab module.
    pub fn init(
        keyboard_shorcuts: &mut KeyboardShortcuts,
        commands: &mut EditorCommands,
        radio_app_state: RadioAppState,
    ) {
        // Register Commands
        commands.register(IncreaseFontSizeCommand(radio_app_state));
        commands.register(DecreaseFontSizeCommand(radio_app_state));
        commands.register(SaveFileCommand(radio_app_state));
        commands.register(FindCommand(radio_app_state));
        commands.register(FindInFilesCommand(radio_app_state));
        commands.register(GoToLineCommand(radio_app_state));
        commands.register(ToggleCommentCommand(radio_app_state));

        // Register Shortcuts
        keyboard_shorcuts.register(
            |data: &KeyboardEventData,
             commands: &mut EditorCommands,
             _radio_app_state: RadioAppState| {
                let is_pressing_alt = is_alt(data.modifiers);
                let is_pressing_cmd = is_cmd(data.modifiers);
                let is_pressing_cmd_shift = is_cmd_shift(data.modifiers);
                match data.code {
                    // Pressing `Alt .`
                    Code::Period if is_pressing_alt => {
                        commands.trigger(IncreaseFontSizeCommand::id());
                    }
                    // Pressing `Alt ,`
                    Code::Comma if is_pressing_alt => {
                        commands.trigger(DecreaseFontSizeCommand::id());
                    }
                    // Pressing `Ctrl/Cmd Shift F`
                    Code::KeyF if is_pressing_cmd_shift => {
                        commands.trigger(FindInFilesCommand::id());
                    }
                    // Pressing `Ctrl/Cmd F`
                    Code::KeyF if is_pressing_cmd => {
                        commands.trigger(FindCommand::id());
                    }
                    // Pressing `Ctrl/Cmd G`
                    Code::KeyG if is_pressing_cmd => {
                        commands.trigger(GoToLineCommand::id());
                    }
                    // Pressing `Ctrl/Cmd S` (Shift allowed)
                    Code::KeyS if is_pressing_cmd => {
                        commands.trigger(SaveFileCommand::id());
                    }
                    // Pressing `Ctrl/Cmd /`
                    Code::Slash if is_pressing_cmd => {
                        commands.trigger(ToggleCommentCommand::id());
                    }
                    _ => return false,
                }

                true
            },
        )
    }
}

/// Put the cursor at the start of a 1-based line.
fn move_cursor_to_line(editor_tab: &mut EditorTab, line: usize) {
    let line = line
        .saturating_sub(1)
        .min(editor_tab.data.rope.len_lines().saturating_sub(1));
    let char_pos = editor_tab.data.rope.line_to_char(line);
    let utf16_pos = editor_tab.data.rope.char_to_utf16_cu(char_pos);
    let selection = editor_tab.data.selection_mut();
    selection.set_as_cursor();
    selection.move_to(utf16_pos);
    editor_tab.needs_scroll_to_cursor = true;
}
