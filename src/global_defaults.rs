use freya::prelude::{AccessibilityIdExt, spawn_in_window};
use tracing::info;

use crate::{
    state::{
        Channel, CommandRunContext, EditorCommand, EditorSidePanel, EditorView, RadioAppState,
        command_matches, shell_escape_path, terminal_command,
    },
    views::file_explorer::file_explorer_ui::{ExplorerItem, FolderState, read_folder_as_items},
    views::panels::tabs::editor::EditorTab,
    views::panels::tabs::settings::Settings,
};

#[allow(non_snake_case)]
pub mod GlobalDefaults {
    use freya::prelude::{AccessibilityIdExt, Code, Key, KeyboardEventData, NamedKey};

    use crate::state::{
        Channel, EditorCommands, EditorView, KeyboardShortcuts, RadioAppState, is_alt, is_cmd,
        is_cmd_shift,
    };

    use super::{
        BuildRunCommand, ClosePanelCommand, CloseTabCommand, CycleTabSwitcherBackCommand,
        CycleTabSwitcherCommand, FocusNextPanelCommand, FocusPreviousPanelCommand, OpenFileCommand,
        OpenFileSearchCommand, OpenFolderCommand, OpenSettingsCommand, SplitPanelCommand,
        ToggleCommanderCommand,
    };

    pub fn init(
        keyboard_shorcuts: &mut KeyboardShortcuts,
        commands: &mut EditorCommands,
        radio_app_state: RadioAppState,
    ) {
        // Register Commands
        commands.register(SplitPanelCommand(radio_app_state));
        commands.register(ClosePanelCommand(radio_app_state));
        commands.register(ToggleCommanderCommand(radio_app_state));
        commands.register(OpenSettingsCommand(radio_app_state));
        commands.register(CloseTabCommand(radio_app_state));
        commands.register(FocusNextPanelCommand(radio_app_state));
        commands.register(FocusPreviousPanelCommand(radio_app_state));
        commands.register(OpenFileSearchCommand(radio_app_state));
        commands.register(OpenFileCommand(radio_app_state));
        commands.register(OpenFolderCommand(radio_app_state));
        commands.register(BuildRunCommand(radio_app_state));
        commands.register(CycleTabSwitcherCommand(radio_app_state));
        commands.register(CycleTabSwitcherBackCommand(radio_app_state));

        // Register Shortcuts
        keyboard_shorcuts.register(
            |data: &KeyboardEventData,
             commands: &mut EditorCommands,
             mut radio_app_state: RadioAppState| {
                let is_pressing_alt = is_alt(data.modifiers);
                let is_pressing_cmd = is_cmd(data.modifiers);
                let is_pressing_cmd_shift = is_cmd_shift(data.modifiers);

                match data.code {
                    // Pressing `Escape` closes any popup view
                    Code::Escape => {
                        if !radio_app_state.read().focused_view.is_popup() {
                            return false;
                        }
                        radio_app_state
                            .write_channel(Channel::Global)
                            .focus_previous_view();
                    }
                    // Pressing `Ctrl/Cmd Shift P`
                    Code::KeyP if is_pressing_cmd_shift => {
                        commands.trigger(ToggleCommanderCommand::id());
                    }
                    // Pressing `Ctrl/Cmd P`
                    Code::KeyP if is_pressing_cmd => {
                        commands.trigger(OpenFileSearchCommand::id());
                    }
                    // Pressing `Ctrl/Cmd Shift O`
                    Code::KeyO if is_pressing_cmd_shift => {
                        commands.trigger(OpenFolderCommand::id());
                    }
                    // Pressing `Ctrl/Cmd O`
                    Code::KeyO if is_pressing_cmd => {
                        commands.trigger(OpenFileCommand::id());
                    }
                    // Pressing `Alt E`
                    Code::KeyE if is_pressing_alt => {
                        let mut app_state = radio_app_state.write_channel(Channel::Global);
                        if app_state.focused_view == EditorView::FilesExplorer {
                            app_state.focus_view(EditorView::Panels)
                        } else {
                            app_state.focus_view(EditorView::FilesExplorer)
                        }
                    }
                    // Pressing `Ctrl/Cmd W`
                    Code::KeyW if is_pressing_cmd => {
                        commands.trigger(CloseTabCommand::id());
                    }
                    // Pressing `Ctrl/Cmd Tab`
                    Code::Tab if is_pressing_cmd => {
                        commands.trigger(CycleTabSwitcherCommand::id());
                    }
                    // Pressing `Ctrl/Cmd Shift Tab`
                    Code::Tab if is_pressing_cmd_shift => {
                        commands.trigger(CycleTabSwitcherBackCommand::id());
                    }
                    // Pressing `Alt +`
                    _ if is_pressing_alt && data.key == Key::Character("+".to_string()) => {
                        commands.trigger(SplitPanelCommand::id());
                    }
                    // Pressing `Alt -`
                    _ if is_pressing_alt && data.key == Key::Character("-".to_string()) => {
                        commands.trigger(ClosePanelCommand::id());
                    }
                    // Pressing `Alt ArrowRight`
                    _ if is_pressing_alt && data.key == Key::Named(NamedKey::ArrowRight) => {
                        commands.trigger(FocusNextPanelCommand::id());
                    }
                    // Pressing `Alt ArrowLeft`
                    _ if is_pressing_alt && data.key == Key::Named(NamedKey::ArrowLeft) => {
                        commands.trigger(FocusPreviousPanelCommand::id());
                    }
                    // Pressing `Ctrl/Cmd Backtick` to toggle terminal
                    Code::Backquote if is_pressing_cmd => {
                        let mut app_state = radio_app_state.write_channel(Channel::Global);
                        let visible = app_state.toggle_terminal();
                        let focus_id = app_state.terminal_focus_id;
                        drop(app_state);
                        if visible {
                            focus_id.request_focus();
                        }
                    }
                    // Pressing `Ctrl/Cmd B` to build/run in the terminal
                    Code::KeyB if is_pressing_cmd => {
                        commands.trigger(BuildRunCommand::id());
                    }
                    _ => return false,
                }
                true
            },
        );
    }
}

#[derive(Clone)]
pub struct SplitPanelCommand(pub RadioAppState);

impl SplitPanelCommand {
    pub fn id() -> &'static str {
        "split-panel"
    }
}

impl EditorCommand for SplitPanelCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Split Panel"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        radio_app_state
            .write_channel(Channel::Global)
            .split_focused_panel();
    }
}

#[derive(Clone)]
pub struct ClosePanelCommand(pub RadioAppState);

impl ClosePanelCommand {
    pub fn id() -> &'static str {
        "close-panel"
    }
}

impl EditorCommand for ClosePanelCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Close Panel"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        let mut app_state = radio_app_state.write_channel(Channel::Global);
        app_state.close_active_panel();
    }
}

#[derive(Clone)]
pub struct ToggleCommanderCommand(pub RadioAppState);

impl ToggleCommanderCommand {
    pub fn id() -> &'static str {
        "toggle-commander"
    }
}

impl EditorCommand for ToggleCommanderCommand {
    fn is_visible(&self) -> bool {
        // It doesn't make sense to show this command in the Commander.
        false
    }

    fn matches(&self, _input: &str) -> bool {
        false
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Toggle Commander"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        let mut app_state = radio_app_state.write_channel(Channel::Global);
        if app_state.focused_view == EditorView::Commander {
            app_state.focus_previous_view();
        } else {
            app_state.focus_view(EditorView::Commander);
        }
    }
}

#[derive(Clone)]
pub struct OpenSettingsCommand(pub RadioAppState);

impl OpenSettingsCommand {
    pub fn id() -> &'static str {
        "open-settings"
    }
}

impl EditorCommand for OpenSettingsCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Open Settings"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        let mut app_state = radio_app_state.write_channel(Channel::Global);
        Settings::open_with(radio_app_state, &mut app_state);
    }
}

#[derive(Clone)]
pub struct CloseTabCommand(pub RadioAppState);

impl CloseTabCommand {
    pub fn id() -> &'static str {
        "close-tab"
    }
}

impl EditorCommand for CloseTabCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Close Tab"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        let mut app_state = radio_app_state.write_channel(Channel::Global);
        app_state.close_active_tab();
    }
}

#[derive(Clone)]
pub struct FocusNextPanelCommand(pub RadioAppState);

impl FocusNextPanelCommand {
    pub fn id() -> &'static str {
        "focus-next-panel"
    }
}

impl EditorCommand for FocusNextPanelCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Focus Next Panel"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        let mut app_state = radio_app_state.write_channel(Channel::Global);
        app_state.focus_next_panel();
    }
}

#[derive(Clone)]
pub struct OpenFileSearchCommand(pub RadioAppState);

impl OpenFileSearchCommand {
    pub fn id() -> &'static str {
        "open-file-search"
    }
}

impl EditorCommand for OpenFileSearchCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Search Files"
    }

    fn run(&self, ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        let mut app_state = radio_app_state.write_channel(Channel::Global);
        app_state.focus_view(EditorView::FileSearch);
        ctx.focus_previous_view = false;
    }
}

#[derive(Clone)]
pub struct FocusPreviousPanelCommand(pub RadioAppState);

impl FocusPreviousPanelCommand {
    pub fn id() -> &'static str {
        "focus-previous-panel"
    }
}

impl EditorCommand for FocusPreviousPanelCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Focus Previous Panel"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        let mut app_state = radio_app_state.write_channel(Channel::Global);
        app_state.focus_previous_panel();
    }
}

#[derive(Clone)]
pub struct CycleTabSwitcherCommand(pub RadioAppState);

impl CycleTabSwitcherCommand {
    pub fn id() -> &'static str {
        "cycle-tab-switcher"
    }
}

impl EditorCommand for CycleTabSwitcherCommand {
    fn is_visible(&self) -> bool {
        false
    }

    fn matches(&self, _input: &str) -> bool {
        false
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Cycle Tab Switcher"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        let mut app_state = radio_app_state.write_channel(Channel::Global);
        app_state.cycle_tab_switcher(false);
    }
}

#[derive(Clone)]
pub struct CycleTabSwitcherBackCommand(pub RadioAppState);

impl CycleTabSwitcherBackCommand {
    pub fn id() -> &'static str {
        "cycle-tab-switcher-back"
    }
}

impl EditorCommand for CycleTabSwitcherBackCommand {
    fn is_visible(&self) -> bool {
        false
    }

    fn matches(&self, _input: &str) -> bool {
        false
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Cycle Tab Switcher (Back)"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        let mut app_state = radio_app_state.write_channel(Channel::Global);
        app_state.cycle_tab_switcher(true);
    }
}

/// Open a file using the native file dialog.
#[derive(Clone)]
pub struct OpenFileCommand(pub RadioAppState);

impl OpenFileCommand {
    pub fn id() -> &'static str {
        "open-file"
    }
}

impl EditorCommand for OpenFileCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Open File"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        spawn_in_window(async move {
            let Some(file) = rfd::AsyncFileDialog::new().pick_file().await else {
                return;
            };
            let path = file.path().to_owned();
            let transport = radio_app_state.read().default_transport.clone();
            let mut app_state = radio_app_state.write_channel(Channel::Global);
            EditorTab::open_with(radio_app_state, &mut app_state, path, transport.as_read());
        });
    }
}

/// Open a folder using the native folder dialog.
#[derive(Clone)]
pub struct OpenFolderCommand(pub RadioAppState);

impl OpenFolderCommand {
    pub fn id() -> &'static str {
        "open-folder"
    }
}

impl EditorCommand for OpenFolderCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Open Folder"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;
        spawn_in_window(async move {
            let Some(folder) = rfd::AsyncFileDialog::new().pick_folder().await else {
                return;
            };
            let path = folder.path().to_owned();
            let transport = radio_app_state.read().default_transport.clone();
            let items = read_folder_as_items(&path, &transport)
                .await
                .unwrap_or_default();

            // Move the terminal to the opened project so manual commands and
            // build/run start in the right place. The handle is read from the
            // app state so there is a single source of truth.
            if let Some(handle) = radio_app_state.read().terminal_handle.clone() {
                let command = terminal_command(&format!("cd {}", shell_escape_path(&path)));
                if let Err(err) = handle.write(command.as_bytes()) {
                    info!("Failed to send cd command to the terminal: {err}");
                }
            }

            // File explorer state lives on its own radio channel, while focus
            // and side-panel visibility are global. Notify both.
            {
                let mut app_state = radio_app_state.write_channel(Channel::FileExplorer);
                app_state.file_explorer.open_folder(ExplorerItem::Folder {
                    path,
                    state: FolderState::Opened(items),
                });
            }
            let mut app_state = radio_app_state.write_channel(Channel::Global);
            app_state.side_panel = Some(EditorSidePanel::FileExplorer);
            app_state.focus_view(EditorView::FilesExplorer);
        });
    }
}

/// Build and run the current project by sending `cargo run` to the terminal panel.
#[derive(Clone)]
pub struct BuildRunCommand(pub RadioAppState);

impl BuildRunCommand {
    pub fn id() -> &'static str {
        "build-run"
    }
}

impl EditorCommand for BuildRunCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Build / Run"
    }

    fn run(&self, _ctx: &mut CommandRunContext) {
        let mut radio_app_state = self.0;

        // Prefer the open project folder; fall back to the directory of the
        // active file so opening a single file inside a project still works.
        let project_dir = {
            let app_state = radio_app_state.read();
            app_state
                .file_explorer
                .folders
                .last()
                .map(|folder| folder.path().to_path_buf())
                .or_else(|| {
                    let panel_id = app_state.focused_panel?;
                    let tab_id = app_state
                        .panel_tree
                        .as_ref()?
                        .panel(&panel_id)?
                        .active_tab_id?;
                    let path = app_state.tabs.get(&tab_id)?.as_text_editor()?.path.clone();
                    path.parent().map(|parent| parent.to_path_buf())
                })
        };

        let Some(project_dir) = project_dir else {
            info!("Nothing is open, so there is no project to build or run.");
            return;
        };

        let mut app_state = radio_app_state.write_channel(Channel::Global);
        app_state.terminal_visible = true;
        let focus_id = app_state.terminal_focus_id;
        drop(app_state);

        focus_id.request_focus();

        // The handle is read from the app state so there is a single source
        // of truth (the same one the file explorer uses).
        if let Some(handle) = radio_app_state.read().terminal_handle.clone() {
            let command = terminal_command(&format!(
                "cd {} && cargo run",
                shell_escape_path(&project_dir)
            ));
            if let Err(err) = handle.write(command.as_bytes()) {
                info!("Failed to send build/run command to the terminal: {err}");
            }
        }
    }
}
