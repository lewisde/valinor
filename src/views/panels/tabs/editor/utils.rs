use std::path::PathBuf;

use ropey::RopeSlice;

use crate::{
    fs::FSTransport,
    state::{AppState, PanelTab, TabId},
    views::panels::tabs::editor::EditorTab,
};

pub trait AppStateEditorUtils {
    fn editor_tab(&self, tab_id: TabId) -> Option<&EditorTab>;

    fn editor_tab_mut(&mut self, tab_id: TabId) -> Option<&mut EditorTab>;

    fn editor_tab_data(&self, tab_id: TabId) -> Option<(PathBuf, RopeSlice<'_>, FSTransport)>;
}

impl AppStateEditorUtils for AppState {
    fn editor_tab(&self, tab_id: TabId) -> Option<&EditorTab> {
        self.tabs.get(&tab_id).and_then(|tab| tab.as_text_editor())
    }

    fn editor_tab_mut(&mut self, tab_id: TabId) -> Option<&mut EditorTab> {
        self.tabs
            .get_mut(&tab_id)
            .and_then(|tab| tab.as_text_editor_mut())
    }

    fn editor_tab_data(&self, tab_id: TabId) -> Option<(PathBuf, RopeSlice<'_>, FSTransport)> {
        let tab = self.tabs.get(&tab_id)?.as_text_editor()?;
        // Borrow the buffer instead of materializing it; `save_editor_tab`
        // copies the bytes only after the read guard is released.
        Some((
            tab.path.clone(),
            tab.data.rope.slice(..),
            tab.transport.clone(),
        ))
    }
}

impl dyn PanelTab {
    pub fn as_text_editor(&self) -> Option<&EditorTab> {
        self.as_any().downcast_ref()
    }

    pub fn as_text_editor_mut(&mut self) -> Option<&mut EditorTab> {
        self.as_any_mut().downcast_mut()
    }
}
