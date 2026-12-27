use std::collections::HashMap;

use freya::prelude::*;
use freya::radio::{Radio, RadioChannel};
use freya::terminal::TerminalHandle;
use futures_channel::mpsc::UnboundedSender;
use tracing::info;

use crate::{fs::FSTransport, views::file_explorer::file_explorer_state::FileExplorerState};

use super::{AppSettings, EditorView, FileIcons, PanelId, PanelTab, TabId, TabSwitcherState};

pub type RadioAppState = Radio<AppState, Channel>;

pub trait AppStateUtils {
    fn get_active_tab(&self) -> Option<TabId>;
}

impl AppStateUtils for RadioAppState {
    fn get_active_tab(&self) -> Option<TabId> {
        let app_state = self.read();
        let panel_id = app_state.focused_panel?;
        app_state
            .panel_tree
            .as_ref()?
            .panel(&panel_id)?
            .active_tab_id
    }
}

/// Request focus for a UI node.
///
/// Under `cfg(test)` this is a no-op: Freya's focus machinery requires a
/// running renderer context and panics outside of it (as in unit tests).
fn request_node_focus(id: &AccessibilityId) {
    #[cfg(not(test))]
    id.request_focus();
    #[cfg(test)]
    let _ = id;
}

#[derive(PartialEq, Eq, Debug, Clone, Copy, Hash, PartialOrd, Ord)]
pub enum Channel {
    /// Affects global components
    Global,
    /// Affects all tabs
    AllTabs,
    /// Affects individual tab
    Tab {
        tab_id: TabId,
    },
    /// Only affects the active tab
    ActiveTab,
    /// Affects the settings
    Settings,
    // Only affects the file explorer
    FileExplorer,
}

impl RadioChannel<AppState> for Channel {
    fn derive_channel(self, app_state: &AppState) -> Vec<Self> {
        match self {
            Self::AllTabs => [self, Self::ActiveTab]
                .into_iter()
                .chain(app_state.tabs.keys().map(|&tab_id| Self::Tab { tab_id }))
                .collect(),
            Self::Tab { tab_id } => {
                let is_active_in_focused = app_state
                    .focused_panel
                    .and_then(|pid| app_state.panel_tree.as_ref()?.panel(&pid))
                    .map(|panel| panel.active_tab_id == Some(tab_id))
                    .unwrap_or(false);
                if is_active_in_focused {
                    vec![self, Self::ActiveTab]
                } else {
                    vec![self]
                }
            }
            Self::Settings => vec![self, Self::Global],
            Self::Global => std::iter::once(self)
                .chain(Self::AllTabs.derive_channel(app_state))
                .collect(),
            _ => vec![self],
        }
    }
}

impl Channel {
    pub fn follow_tab(tab_id: TabId) -> Self {
        Self::Tab { tab_id }
    }
}

#[derive(Clone, Default, PartialEq, Copy)]
pub enum EditorSidePanel {
    #[default]
    FileExplorer,
    Agent,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TopMenu {
    File,
    Edit,
    View,
    AI,
}

pub struct AppState {
    pub previous_focused_view: Option<EditorView>,
    pub focused_view: EditorView,

    pub focused_panel: Option<PanelId>,
    pub panel_tree: Option<DockNode<TabId, PanelId>>,

    pub tabs: HashMap<TabId, Box<dyn PanelTab>>,
    pub tab_history: Vec<TabId>,
    pub tab_switcher: Option<TabSwitcherState>,
    /// Tabs with unsaved changes waiting for the user to decide what to do.
    pub pending_close: Option<PendingClose>,
    pub settings: AppSettings,
    pub side_panel: Option<EditorSidePanel>,
    pub default_transport: FSTransport,

    pub file_explorer: FileExplorerState,
    pub file_icons: FileIcons,

    pub terminal_visible: bool,
    pub terminal_handle: Option<TerminalHandle>,
    pub terminal_focus_id: AccessibilityId,

    pub agent_chat: super::AgentChatState,
    pub agent_panel_visible: bool,
    pub open_menu: Option<TopMenu>,

    pub task_sender: UnboundedSender<AppTask>,
}

/// A close request held back because some tabs have unsaved changes.
#[derive(Clone, PartialEq, Debug)]
pub struct PendingClose {
    pub tab_ids: Vec<TabId>,
    /// Set when the request came from closing a whole panel.
    pub panel_id: Option<PanelId>,
}

/// A background task.
pub enum AppTask {
    OpenFile {
        path: std::path::PathBuf,
        panel_id: PanelId,
        /// Optional 1-based line to put the cursor on after loading.
        line: Option<usize>,
    },
}

/// What a drag can carry onto the docking area: an existing tab, or a file path
/// (dragged in from the file explorer) to open as a new tab.
#[derive(Clone, PartialEq)]
pub enum DropValue {
    Tab(TabId),
    File(std::path::PathBuf),
}

impl From<TabId> for DropValue {
    fn from(tab_id: TabId) -> Self {
        DropValue::Tab(tab_id)
    }
}

impl AppState {
    pub fn new(default_transport: FSTransport, task_sender: UnboundedSender<AppTask>) -> Self {
        let panel_id = PanelId::new();
        Self {
            previous_focused_view: None,
            focused_view: EditorView::default(),
            focused_panel: Some(panel_id),
            panel_tree: Some(DockNode::Panel(DockPanel::new(panel_id, vec![]))),
            tabs: HashMap::new(),
            tab_history: Vec::new(),
            tab_switcher: None,
            pending_close: None,
            settings: AppSettings::load(),
            side_panel: Some(EditorSidePanel::default()),
            default_transport,
            file_explorer: FileExplorerState::new(),
            file_icons: FileIcons::new(),
            terminal_visible: false,
            terminal_handle: None,
            terminal_focus_id: AccessibilityId::new_unique(),
            agent_chat: crate::state::AgentChatState::default(),
            agent_panel_visible: false,
            open_menu: None,
            task_sender,
        }
    }

    pub fn toggle_side_panel(&mut self, side_panel: EditorSidePanel) {
        self.side_panel = if self.side_panel == Some(side_panel) {
            None
        } else {
            Some(side_panel)
        };
    }

    pub fn toggle_terminal(&mut self) -> bool {
        self.terminal_visible = !self.terminal_visible;
        self.terminal_visible
    }

    pub fn set_settings(&mut self, settings: AppSettings) {
        self.settings = settings;
        self.apply_settings();
    }

    pub fn set_fontsize(&mut self, font_size: f32) {
        self.settings.editor.font_size = font_size;
        self.apply_settings();
        // Persist so the change survives restarts and watcher-triggered
        // reloads instead of being silently reverted.
        crate::settings::save_settings(&self.settings);
    }

    pub fn apply_settings(&mut self) {
        for tab in self.tabs.values_mut() {
            tab.on_settings_changed(&self.settings)
        }
    }

    fn focus_view_inner(&mut self, view: EditorView) {
        match view {
            EditorView::Panels => {
                if let Some(panel_id) = self.focused_panel {
                    let active_tab = self
                        .panel_tree
                        .as_ref()
                        .and_then(|t| t.panel(&panel_id))
                        .and_then(|p| p.active_tab_id);
                    self.focus_tab(panel_id, active_tab);
                }
            }
            EditorView::FilesExplorer => self.file_explorer.focus(),
            _ => {}
        }
    }

    pub fn focus_view(&mut self, view: EditorView) {
        if !self.focused_view.is_popup() {
            self.previous_focused_view = Some(self.focused_view);
        }
        self.focused_view = view;
        self.focus_view_inner(view);
    }

    pub fn focus_previous_view(&mut self) {
        if self.focused_view == EditorView::TabSwitcher {
            self.tab_switcher = None;
        }
        if self.focused_view == EditorView::ConfirmClose {
            self.pending_close = None;
        }
        if let Some(previous_focused_view) = self.previous_focused_view {
            self.focused_view = previous_focused_view;
            self.previous_focused_view = None;
        }
        self.focus_view_inner(self.focused_view);
    }

    fn tab_is_edited(&self, tab_id: TabId) -> bool {
        self.tabs
            .get(&tab_id)
            .map(|tab| tab.get_data().edited)
            .unwrap_or(false)
    }

    /// Hold a close request back until the user decided about unsaved tabs.
    fn request_close(&mut self, tab_ids: Vec<TabId>, panel_id: Option<PanelId>) {
        self.pending_close = Some(PendingClose { tab_ids, panel_id });
        self.focus_view(EditorView::ConfirmClose);
    }

    pub fn font_size(&self) -> f32 {
        self.settings.editor.font_size
    }

    pub fn line_height(&self) -> f32 {
        self.settings.editor.line_height
    }

    pub fn tab(&self, tab_id: &TabId) -> Option<&(dyn PanelTab + 'static)> {
        self.tabs.get(tab_id).map(|tab| tab.as_ref())
    }

    /// Find an open tab by its content id.
    fn find_tab_by_content_id(&self, content_id: &str) -> Option<TabId> {
        self.tabs
            .iter()
            .find_map(|(id, tab)| (tab.get_data().content_id == content_id).then_some(*id))
    }

    /// Return all panel ids in tree-traversal order.
    pub fn panels_in_order(&self) -> Vec<PanelId> {
        fn collect(node: &DockNode<TabId, PanelId>, result: &mut Vec<PanelId>) {
            match node {
                DockNode::Panel(panel) => result.push(panel.panel_id),
                DockNode::Split { children, .. } => {
                    for child in children {
                        collect(child, result);
                    }
                }
            }
        }
        let mut result = Vec::new();
        if let Some(tree) = &self.panel_tree {
            collect(tree, &mut result);
        }
        result
    }

    /// Remove a single panel from the tree, flattening splits left with one child.
    fn remove_panel_node(&mut self, panel_id: PanelId) {
        if let Some(tree) = self.panel_tree.as_mut() {
            remove_panel_from_tree(tree, panel_id);
        }
    }

    /// Push a tab into the given panel (or the focused / first available panel).
    /// Returns `true` if the tab was newly opened, `false` if it already existed.
    pub fn push_tab(&mut self, tab: impl PanelTab + 'static, panel_id: Option<PanelId>) -> bool {
        let opened_tab = self.find_tab_by_content_id(&tab.get_data().content_id);

        if let Some(existing_id) = opened_tab {
            if let Some((existing_panel_id, _)) = self
                .panel_tree
                .as_ref()
                .and_then(|tree| tree.find_tab(&existing_id))
            {
                self.focused_panel = Some(existing_panel_id);
                self.focus_tab(existing_panel_id, Some(existing_id));
            }
            self.focused_view = EditorView::Panels;
            return false;
        }

        let tab_id = tab.get_data().id;

        // Prefer the requested panel, then the focused one, then any panel
        // left in the tree. A stale `focused_panel` must not abort the app.
        let Some(target) = panel_id
            .or(self.focused_panel)
            .filter(|pid| {
                self.panel_tree
                    .as_ref()
                    .and_then(|t| t.panel(pid))
                    .is_some()
            })
            .or_else(|| self.panels_in_order().first().copied())
        else {
            info!("Cannot open tab {tab_id:?}: there is no panel to put it in.");
            return false;
        };

        self.tabs.insert(tab_id, Box::new(tab));

        if let Some(panel) = self.panel_tree.as_mut().and_then(|t| t.panel_mut(&target)) {
            panel.tabs.push(tab_id);
            panel.active_tab_id = Some(tab_id);
        }

        self.focused_panel = Some(target);
        self.focus_tab(target, Some(tab_id));
        self.focused_view = EditorView::Panels;

        info!("Opened tab [panel={target:?}] [tab={tab_id}]",);
        true
    }

    /// Close a tab, asking first if it has unsaved changes.
    pub fn close_tab(&mut self, tab_id: TabId) {
        if self.pending_close.is_some() {
            return;
        }
        if self.tab_is_edited(tab_id) {
            self.request_close(vec![tab_id], None);
            return;
        }
        self.close_tab_now(tab_id);
    }

    /// Close without asking about unsaved changes.
    pub fn close_tab_now(&mut self, tab_id: TabId) {
        let Some((panel_id, tab_pos)) = self
            .panel_tree
            .as_ref()
            .and_then(|tree| tree.find_tab(&tab_id))
        else {
            return;
        };

        let is_active = self
            .panel_tree
            .as_ref()
            .and_then(|tree| tree.panel(&panel_id))
            .map(|panel| panel.active_tab_id == Some(tab_id))
            .unwrap_or(false);

        if is_active {
            let next = self
                .panel_tree
                .as_ref()
                .and_then(|tree| tree.panel(&panel_id))
                .and_then(|panel| {
                    panel
                        .tabs
                        .get(tab_pos + 1)
                        .or_else(|| tab_pos.checked_sub(1).and_then(|i| panel.tabs.get(i)))
                        .copied()
                });
            self.focus_tab(panel_id, next);
        }

        let Some(mut panel_tab) = self.tabs.remove(&tab_id) else {
            return;
        };
        panel_tab.on_close(self);

        // Keep the panel even if it becomes empty.
        if let Some(tree) = self.panel_tree.as_mut() {
            tree.remove_tab_except(&tab_id, None);
        }

        self.tab_history.retain(|t| *t != tab_id);
        if let Some(switcher) = self.tab_switcher.as_mut() {
            switcher.order.retain(|t| *t != tab_id);
            if switcher.selected >= switcher.order.len() {
                switcher.selected = switcher.order.len().saturating_sub(1);
            }
        }

        info!("Closed tab [{tab_id:?}]");
    }

    pub fn focus_tab(&mut self, panel_id: PanelId, tab_id: Option<TabId>) {
        if let Some(panel) = self
            .panel_tree
            .as_mut()
            .and_then(|tree| tree.panel_mut(&panel_id))
        {
            panel.active_tab_id = tab_id;
        }
        if let Some(tab_id) = tab_id
            && let Some(tab) = self.tab(&tab_id)
        {
            request_node_focus(&tab.get_data().focus_id);
            if self.tab_switcher.is_none() {
                self.tab_history.retain(|t| *t != tab_id);
                self.tab_history.insert(0, tab_id);
            }
        }
    }

    pub fn close_active_tab(&mut self) {
        let active_tab = self
            .focused_panel
            .and_then(|pid| self.panel_tree.as_ref()?.panel(&pid))
            .and_then(|panel| panel.active_tab_id);
        if let Some(tab_id) = active_tab {
            self.close_tab(tab_id);
        }
    }

    pub fn close_active_panel(&mut self) {
        if let Some(panel_id) = self.focused_panel {
            self.close_panel(panel_id);
        }
    }

    pub fn split_focused_panel(&mut self) {
        if let Some(panel_id) = self.focused_panel {
            self.split_panel(panel_id);
        }
    }

    pub fn split_panel(&mut self, panel_id: PanelId) {
        self.split_panel_side(panel_id, Side::Right);
    }

    /// Split `panel_id` on `side` with a new empty panel and return its id.
    pub fn split_panel_side(&mut self, panel_id: PanelId, side: Side) -> PanelId {
        let new_panel_id = PanelId::new();
        let new_panel = DockPanel::new(new_panel_id, vec![]);

        if let Some(tree) = self.panel_tree.as_mut() {
            tree.split_panel(&panel_id, side, &new_panel);
        }

        self.focused_panel = Some(new_panel_id);
        self.focused_view = EditorView::Panels;
        new_panel_id
    }

    /// Move an existing tab to a drop target.
    fn move_tab(&mut self, tab: TabId, target: DropTarget<PanelId>) -> bool {
        // Panel the tab currently lives in.
        let source_panel = self
            .panel_tree
            .as_ref()
            .and_then(|tree| tree.find_tab(&tab))
            .map(|(panel_id, _)| panel_id);

        let Some(tree) = self.panel_tree.as_mut() else {
            return false;
        };

        // Panel the tab lands in.
        let destination = match target {
            DropTarget::Tab { panel_id, position } => {
                let Some(target_panel) = tree.panel_mut(&panel_id) else {
                    return false;
                };
                target_panel.insert_tab(tab, position);
                tree.remove_tab_except(&tab, Some(&panel_id));
                panel_id
            }
            DropTarget::Center(panel_id) => {
                let Some(target_panel) = tree.panel_mut(&panel_id) else {
                    return false;
                };
                target_panel.append_tab(tab);
                tree.remove_tab_except(&tab, Some(&panel_id));
                panel_id
            }
            DropTarget::Split { panel_id, side } => {
                let new_panel_id = PanelId::new();
                let new_panel = DockPanel::new(new_panel_id, vec![tab]);
                if !tree.split_panel(&panel_id, side, &new_panel) {
                    return false;
                }
                tree.remove_tab_except(&tab, Some(&new_panel_id));
                new_panel_id
            }
        };

        self.focused_panel = Some(destination);

        // Collapse the source panel if now empty.
        if let Some(source) = source_panel {
            let source_empty = self
                .panel_tree
                .as_ref()
                .and_then(|tree| tree.panel(&source))
                .map(|panel| panel.tabs.is_empty())
                .unwrap_or(false);
            if source_empty && self.panels_in_order().len() > 1 {
                self.remove_panel_node(source);
            }
        }

        true
    }

    /// Open a dropped file at a drop target.
    fn open_file_at(&mut self, path: std::path::PathBuf, target: DropTarget<PanelId>) -> bool {
        if let Some(tab_id) = self.find_tab_by_content_id(&path.to_string_lossy()) {
            return self.move_tab(tab_id, target);
        }
        let panel_id = match target {
            DropTarget::Tab { panel_id, .. } | DropTarget::Center(panel_id) => panel_id,
            DropTarget::Split { panel_id, side } => self.split_panel_side(panel_id, side),
        };
        self.task_sender
            .unbounded_send(AppTask::OpenFile {
                path,
                panel_id,
                line: None,
            })
            .is_ok()
    }

    /// Close a panel, asking first if any of its tabs has unsaved changes.
    pub fn close_panel(&mut self, panel_id: PanelId) {
        if self.pending_close.is_some() {
            return;
        }
        let edited: Vec<TabId> = self
            .panel_tree
            .as_ref()
            .and_then(|tree| tree.panel(&panel_id))
            .map(|panel| {
                panel
                    .tabs
                    .iter()
                    .copied()
                    .filter(|tab_id| self.tab_is_edited(*tab_id))
                    .collect()
            })
            .unwrap_or_default();
        if !edited.is_empty() {
            self.request_close(edited, Some(panel_id));
            return;
        }
        self.close_panel_now(panel_id);
    }

    /// Close a panel without asking about unsaved changes.
    pub fn close_panel_now(&mut self, panel_id: PanelId) {
        let order = self.panels_in_order();
        // Prevent closing the last panel
        if order.len() <= 1 {
            return;
        }

        // Next panel to focus, the one after or else before.
        let neighbor = order.iter().position(|&id| id == panel_id).and_then(|idx| {
            order
                .get(idx + 1)
                .or_else(|| idx.checked_sub(1).and_then(|prev| order.get(prev)))
                .copied()
        });

        let tabs: Vec<TabId> = self
            .panel_tree
            .as_ref()
            .and_then(|tree| tree.panel(&panel_id))
            .map(|panel| panel.tabs.clone())
            .unwrap_or_default();

        for tab_id in tabs {
            if let Some(mut tab) = self.tabs.remove(&tab_id) {
                tab.on_close(self);
            }
            self.tab_history.retain(|t| *t != tab_id);
            if let Some(switcher) = self.tab_switcher.as_mut() {
                switcher.order.retain(|t| *t != tab_id);
            }
        }

        self.remove_panel_node(panel_id);

        if self.focused_panel == Some(panel_id) {
            self.focused_panel = neighbor;
        }

        if let Some(switcher) = self.tab_switcher.as_mut()
            && switcher.selected >= switcher.order.len()
        {
            switcher.selected = switcher.order.len().saturating_sub(1);
        }
    }

    /// Drop the pending close request and go back to the previous view.
    pub fn cancel_pending_close(&mut self) {
        self.pending_close = None;
        self.focus_previous_view();
    }

    /// Close the pending tabs (and panel) without saving.
    pub fn discard_pending_close(&mut self) {
        let Some(pending) = self.pending_close.take() else {
            return;
        };
        for tab_id in pending.tab_ids {
            self.close_tab_now(tab_id);
        }
        if let Some(panel_id) = pending.panel_id {
            self.close_panel_now(panel_id);
        }
        self.focus_previous_view();
    }

    pub fn focus_next_panel(&mut self) {
        let panels = self.panels_in_order();
        let Some(current) = self.focused_panel else {
            return;
        };
        if let Some(idx) = panels.iter().position(|&id| id == current)
            && let Some(&next_id) = panels.get(idx + 1)
        {
            self.focused_panel = Some(next_id);
            let active_tab = self
                .panel_tree
                .as_ref()
                .and_then(|t| t.panel(&next_id))
                .and_then(|p| p.active_tab_id);
            self.focus_tab(next_id, active_tab);
        }
    }

    pub fn focus_previous_panel(&mut self) {
        let panels = self.panels_in_order();
        let Some(current) = self.focused_panel else {
            return;
        };
        if let Some(idx) = panels.iter().position(|&id| id == current)
            && idx > 0
        {
            let prev_id = panels[idx - 1];
            self.focused_panel = Some(prev_id);
            let active_tab = self
                .panel_tree
                .as_ref()
                .and_then(|t| t.panel(&prev_id))
                .and_then(|p| p.active_tab_id);
            self.focus_tab(prev_id, active_tab);
        }
    }

    pub fn cycle_tab_switcher(&mut self, reverse: bool) {
        let step = |selected: usize, len: usize| {
            let delta = if reverse { len - 1 } else { 1 };
            (selected + delta) % len
        };

        if let Some(switcher) = self.tab_switcher.as_mut() {
            if !switcher.order.is_empty() {
                switcher.selected = step(switcher.selected, switcher.order.len());
            }
            return;
        }

        if self.tab_history.len() < 2 {
            return;
        }
        let order = self.tab_history.clone();
        let selected = step(0, order.len());
        self.tab_switcher = Some(TabSwitcherState { order, selected });
        self.focus_view(EditorView::TabSwitcher);
    }

    pub fn commit_tab_switcher(&mut self) {
        let Some(switcher) = self.tab_switcher.take() else {
            return;
        };
        if let Some(&tab_id) = switcher.order.get(switcher.selected)
            && let Some((panel_id, _)) = self
                .panel_tree
                .as_ref()
                .and_then(|tree| tree.find_tab(&tab_id))
        {
            self.focused_panel = Some(panel_id);
            self.focus_tab(panel_id, Some(tab_id));
        }
        self.focus_previous_view();
    }
}

impl DockingModel for AppState {
    type TabId = TabId;
    type PanelId = PanelId;
    type DropValue = DropValue;

    fn root(&self) -> Option<&DockNode<TabId, PanelId>> {
        self.panel_tree.as_ref()
    }

    fn on_drop(&mut self, value: DropValue, target: DropTarget<PanelId>) -> bool {
        match value {
            DropValue::Tab(tab) => self.move_tab(tab, target),
            DropValue::File(path) => self.open_file_at(path, target),
        }
    }

    fn set_active(&mut self, panel: PanelId, tab: TabId) -> bool {
        let Some(panel_node) = self.panel_tree.as_mut().and_then(|t| t.panel_mut(&panel)) else {
            return false;
        };
        if !panel_node.tabs.contains(&tab) {
            return false;
        }
        panel_node.active_tab_id = Some(tab);
        self.focused_panel = Some(panel);
        self.focused_view = EditorView::Panels;
        true
    }
}

/// Remove the `target` panel from the tree and flatten single-child splits.
/// Returns `true` if it was found.
fn remove_panel_from_tree(node: &mut DockNode<TabId, PanelId>, target: PanelId) -> bool {
    let DockNode::Split { children, .. } = node else {
        return false;
    };

    let removed = if let Some(pos) = children
        .iter()
        .position(|child| matches!(child, DockNode::Panel(panel) if panel.panel_id == target))
    {
        children.remove(pos);
        true
    } else {
        children
            .iter_mut()
            .any(|child| remove_panel_from_tree(child, target))
    };

    if removed && children.len() == 1 {
        *node = children.remove(0);
    }

    removed
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };

    // use freya::prelude::*;

    use crate::{
        fs::FSLocal,
        state::{PanelTabData, TabProps},
    };

    use super::*;

    static TEST_NODE_IDS: AtomicU64 = AtomicU64::new(1);

    /// `AccessibilityId::new_unique()` needs a renderer context, so hand out
    /// plain ids in tests (0 is reserved for the accessibility root).
    fn next_node_id() -> AccessibilityId {
        AccessibilityId(TEST_NODE_IDS.fetch_add(1, Ordering::Relaxed))
    }

    /// A minimal tab for testing panel/tab bookkeeping without a renderer.
    struct DummyTab {
        id: TabId,
        title: String,
        focus_id: AccessibilityId,
        edited: bool,
    }

    impl PanelTab for DummyTab {
        fn get_data(&self) -> PanelTabData {
            PanelTabData {
                edited: self.edited,
                title: self.title.clone(),
                content_id: self.title.clone(),
                id: self.id,
                focus_id: self.focus_id,
                icon: None,
            }
        }

        fn render(&self) -> fn(&TabProps) -> Element {
            |_| rect().into_element()
        }

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }

        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    fn dummy_tab(title: &str) -> DummyTab {
        DummyTab {
            id: TabId::new(),
            title: title.to_owned(),
            focus_id: next_node_id(),
            edited: false,
        }
    }

    fn edited_dummy_tab(title: &str) -> DummyTab {
        DummyTab {
            edited: true,
            ..dummy_tab(title)
        }
    }

    /// Build an `AppState` without touching the filesystem or Freya's
    /// renderer context (both of which `AppState::new` requires).
    fn test_app_state() -> AppState {
        let (task_sender, _task_receiver) = futures_channel::mpsc::unbounded();
        let panel_id = PanelId::new();
        AppState {
            previous_focused_view: None,
            focused_view: EditorView::default(),
            focused_panel: Some(panel_id),
            panel_tree: Some(DockNode::Panel(DockPanel::new(panel_id, vec![]))),
            tabs: HashMap::new(),
            tab_history: Vec::new(),
            tab_switcher: None,
            pending_close: None,
            settings: AppSettings::default(),
            side_panel: Some(EditorSidePanel::default()),
            default_transport: Arc::new(Box::new(FSLocal)),
            file_explorer: FileExplorerState {
                folders: Vec::new(),
                focus_id: next_node_id(),
                git_statuses: std::collections::HashMap::new(),
            },
            file_icons: FileIcons::new(),
            terminal_visible: false,
            terminal_handle: None,
            open_menu: None,
            terminal_focus_id: next_node_id(),
            agent_chat: crate::state::AgentChatState::default(),
            agent_panel_visible: false,
            task_sender,
        }
    }

    #[test]
    fn split_panel_adds_a_panel_and_focuses_it() {
        let mut app_state = test_app_state();
        let panel_id = app_state.focused_panel.unwrap();

        let new_panel_id = app_state.split_panel_side(panel_id, Side::Right);

        assert_eq!(app_state.panels_in_order().len(), 2);
        assert_eq!(app_state.focused_panel, Some(new_panel_id));
    }

    #[test]
    fn close_panel_refocuses_a_neighbor_and_keeps_the_last_panel() {
        let mut app_state = test_app_state();
        let first = app_state.focused_panel.unwrap();
        let second = app_state.split_panel_side(first, Side::Right);

        // Closing the focused panel focuses the remaining one.
        app_state.close_panel(second);
        assert_eq!(app_state.panels_in_order().len(), 1);
        assert_eq!(app_state.focused_panel, Some(first));

        // The last panel can't be closed.
        app_state.close_panel(first);
        assert_eq!(app_state.panels_in_order().len(), 1);
    }

    #[test]
    fn close_panel_removes_its_tabs() {
        let mut app_state = test_app_state();
        let first = app_state.focused_panel.unwrap();
        let second = app_state.split_panel_side(first, Side::Right);

        let tab_a = dummy_tab("a.txt");
        let tab_b = dummy_tab("b.txt");
        let (tab_a_id, tab_b_id) = (tab_a.id, tab_b.id);
        app_state.push_tab(tab_a, Some(second));
        app_state.push_tab(tab_b, Some(second));

        app_state.close_panel(second);

        assert!(!app_state.tabs.contains_key(&tab_a_id));
        assert!(!app_state.tabs.contains_key(&tab_b_id));
        assert_eq!(app_state.panels_in_order().len(), 1);
        assert_eq!(app_state.focused_panel, Some(first));
    }

    #[test]
    fn move_tab_moves_the_tab_and_collapses_the_empty_source() {
        let mut app_state = test_app_state();
        let first = app_state.focused_panel.unwrap();
        let second = app_state.split_panel_side(first, Side::Right);

        let tab = dummy_tab("a.txt");
        let tab_id = tab.id;
        app_state.push_tab(tab, Some(first));

        assert!(app_state.move_tab(tab_id, DropTarget::Center(second)));

        // The tab now lives in the second panel...
        assert_eq!(
            app_state
                .panel_tree
                .as_ref()
                .and_then(|tree| tree.find_tab(&tab_id))
                .map(|(panel_id, _)| panel_id),
            Some(second)
        );
        // ...and the now-empty source panel was collapsed.
        assert_eq!(app_state.panels_in_order(), vec![second]);
        assert_eq!(app_state.focused_panel, Some(second));
    }

    #[test]
    fn cycle_tab_switcher_advances_and_commits() {
        let mut app_state = test_app_state();
        let panel_id = app_state.focused_panel.unwrap();

        let tab_a = dummy_tab("a.txt");
        let tab_b = dummy_tab("b.txt");
        let (tab_a_id, tab_b_id) = (tab_a.id, tab_b.id);
        app_state.push_tab(tab_a, Some(panel_id));
        app_state.push_tab(tab_b, Some(panel_id));

        // History: most recently focused tab first.
        assert_eq!(app_state.tab_history, vec![tab_b_id, tab_a_id]);

        // The first cycle opens the switcher on the last history entry.
        app_state.cycle_tab_switcher(false);
        let switcher = app_state.tab_switcher.as_ref().unwrap();
        assert_eq!(switcher.order, vec![tab_b_id, tab_a_id]);
        assert_eq!(switcher.selected, 1);

        // Cycling forward wraps around to the first entry.
        app_state.cycle_tab_switcher(false);
        assert_eq!(app_state.tab_switcher.as_ref().unwrap().selected, 0);

        // Committing focuses the selected tab and closes the switcher.
        app_state.commit_tab_switcher();
        assert!(app_state.tab_switcher.is_none());
        assert_eq!(app_state.focused_panel, Some(panel_id));
        assert_eq!(
            app_state
                .panel_tree
                .as_ref()
                .and_then(|tree| tree.panel(&panel_id))
                .and_then(|panel| panel.active_tab_id),
            Some(tab_b_id)
        );
    }

    #[test]
    fn closing_an_edited_tab_asks_first() {
        let mut app_state = test_app_state();
        let panel_id = app_state.focused_panel.unwrap();
        let tab = edited_dummy_tab("edited.txt");
        let tab_id = tab.id;
        app_state.push_tab(tab, Some(panel_id));

        app_state.close_tab(tab_id);

        // The tab stays open until the user decides.
        assert!(app_state.tabs.contains_key(&tab_id));
        assert_eq!(app_state.focused_view, EditorView::ConfirmClose);
        assert!(app_state.pending_close.is_some());

        app_state.discard_pending_close();
        assert!(!app_state.tabs.contains_key(&tab_id));
        assert!(app_state.pending_close.is_none());
    }

    #[test]
    fn closing_a_panel_with_edited_tabs_asks_first() {
        let mut app_state = test_app_state();
        let first = app_state.focused_panel.unwrap();
        let second = app_state.split_panel_side(first, Side::Right);

        let tab = edited_dummy_tab("edited.txt");
        let tab_id = tab.id;
        app_state.push_tab(tab, Some(second));

        app_state.close_panel(second);

        assert!(app_state.tabs.contains_key(&tab_id));
        assert_eq!(app_state.panels_in_order().len(), 2);
        assert_eq!(
            app_state.pending_close.as_ref().and_then(|p| p.panel_id),
            Some(second)
        );

        app_state.discard_pending_close();
        assert!(!app_state.tabs.contains_key(&tab_id));
        assert_eq!(app_state.panels_in_order(), vec![first]);
    }

    fn panel_node(id: PanelId) -> DockNode<TabId, PanelId> {
        DockNode::Panel(DockPanel::new(id, vec![]))
    }

    fn split_node(children: Vec<DockNode<TabId, PanelId>>) -> DockNode<TabId, PanelId> {
        DockNode::Split {
            direction: Direction::Horizontal,
            children,
        }
    }

    fn panel_ids(node: &DockNode<TabId, PanelId>, out: &mut Vec<PanelId>) {
        match node {
            DockNode::Panel(panel) => out.push(panel.panel_id),
            DockNode::Split { children, .. } => {
                children.iter().for_each(|child| panel_ids(child, out))
            }
        }
    }

    #[test]
    fn remove_panel_flattens_a_nested_split_left_with_one_child() {
        let (a, b, c) = (PanelId::new(), PanelId::new(), PanelId::new());
        let mut tree = split_node(vec![
            panel_node(a),
            split_node(vec![panel_node(b), panel_node(c)]),
        ]);

        assert!(remove_panel_from_tree(&mut tree, c));

        let mut ids = Vec::new();
        panel_ids(&tree, &mut ids);
        assert_eq!(ids, vec![a, b]);
    }

    #[test]
    fn remove_panel_keeps_the_other_children_of_a_three_way_split() {
        let (a, b, c) = (PanelId::new(), PanelId::new(), PanelId::new());
        let mut tree = split_node(vec![panel_node(a), panel_node(b), panel_node(c)]);

        assert!(remove_panel_from_tree(&mut tree, b));

        let mut ids = Vec::new();
        panel_ids(&tree, &mut ids);
        assert_eq!(ids, vec![a, c]);
    }

    #[test]
    fn remove_panel_returns_false_when_the_target_is_absent() {
        let (a, missing) = (PanelId::new(), PanelId::new());
        let mut tree = split_node(vec![panel_node(a)]);

        assert!(!remove_panel_from_tree(&mut tree, missing));

        let mut ids = Vec::new();
        panel_ids(&tree, &mut ids);
        assert_eq!(ids, vec![a]);
    }

    /// Deterministic pseudo-random generator, so a failure is reproducible.
    struct Lcg(u64);

    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }

        fn pick(&mut self, len: usize) -> usize {
            (self.next() as usize) % len
        }
    }

    fn assert_docking_invariants(app_state: &AppState, step: usize) {
        let tree = app_state
            .panel_tree
            .as_ref()
            .expect("the panel tree must always exist");

        fn collect_tabs(node: &DockNode<TabId, PanelId>, out: &mut Vec<TabId>) {
            match node {
                DockNode::Panel(panel) => out.extend(panel.tabs.iter().copied()),
                DockNode::Split { children, .. } => {
                    children.iter().for_each(|child| collect_tabs(child, out))
                }
            }
        }
        let mut in_tree = Vec::new();
        collect_tabs(tree, &mut in_tree);

        for tab_id in &in_tree {
            assert!(
                app_state.tabs.contains_key(tab_id),
                "step {step}: {tab_id:?} is in the panel tree but not in the tab map"
            );
        }
        for tab_id in app_state.tabs.keys() {
            assert!(
                in_tree.contains(tab_id),
                "step {step}: {tab_id:?} is in the tab map but not in the panel tree"
            );
        }

        let panels = app_state.panels_in_order();
        assert!(!panels.is_empty(), "step {step}: there must be a panel");
        if let Some(panel_id) = app_state.focused_panel {
            assert!(
                tree.panel(&panel_id).is_some(),
                "step {step}: focused panel {panel_id:?} is not in the tree"
            );
        }
        for panel_id in panels {
            if let Some(panel) = tree.panel(&panel_id)
                && let Some(active) = panel.active_tab_id
            {
                assert!(
                    panel.tabs.contains(&active),
                    "step {step}: active tab {active:?} is not in panel {panel_id:?}"
                );
            }
        }
    }

    #[test]
    fn docking_operations_keep_the_tree_and_tab_map_consistent() {
        for seed in 0..5u64 {
            let mut app_state = test_app_state();
            let mut rng = Lcg(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) + 1);
            let mut tab_counter = 0usize;

            for step in 0..300 {
                let panels = app_state.panels_in_order();
                match rng.next() % 5 {
                    0 => {
                        let tab = dummy_tab(&format!("tab-{tab_counter}"));
                        tab_counter += 1;
                        let panel_id = panels[rng.pick(panels.len())];
                        app_state.push_tab(tab, Some(panel_id));
                    }
                    1 => {
                        let panel_id = panels[rng.pick(panels.len())];
                        let side = [Side::Right, Side::Bottom, Side::Left, Side::Top][rng.pick(4)];
                        app_state.split_panel_side(panel_id, side);
                    }
                    2 => {
                        if !app_state.tabs.is_empty() {
                            let tab_id = *app_state
                                .tabs
                                .keys()
                                .nth(rng.pick(app_state.tabs.len()))
                                .unwrap();
                            let panel_id = panels[rng.pick(panels.len())];
                            let target = match rng.next() % 3 {
                                0 => DropTarget::Center(panel_id),
                                1 => DropTarget::Split {
                                    panel_id,
                                    side: Side::Right,
                                },
                                _ => {
                                    let len = app_state
                                        .panel_tree
                                        .as_ref()
                                        .and_then(|tree| tree.panel(&panel_id))
                                        .map(|panel| panel.tabs.len())
                                        .unwrap_or(0);
                                    DropTarget::Tab {
                                        panel_id,
                                        position: rng.pick(len + 1),
                                    }
                                }
                            };
                            app_state.move_tab(tab_id, target);
                        }
                    }
                    3 => {
                        if !app_state.tabs.is_empty() {
                            let tab_id = *app_state
                                .tabs
                                .keys()
                                .nth(rng.pick(app_state.tabs.len()))
                                .unwrap();
                            app_state.close_tab(tab_id);
                        }
                    }
                    _ => {
                        if panels.len() > 1 {
                            let panel_id = panels[rng.pick(panels.len())];
                            app_state.close_panel(panel_id);
                        }
                    }
                }
                assert_docking_invariants(&app_state, step);
            }
        }
    }
}
