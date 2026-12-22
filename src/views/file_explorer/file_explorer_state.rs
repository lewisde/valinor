use std::path::PathBuf;

use freya::prelude::*;

use super::file_explorer_ui::ExplorerItem;

pub struct FileExplorerState {
    pub folders: Vec<ExplorerItem>,
    pub focus_id: AccessibilityId,
}

impl FileExplorerState {
    pub fn new() -> Self {
        Self {
            folders: Vec::new(),
            focus_id: AccessibilityId::new_unique(),
        }
    }

    pub fn focus(&self) {
        self.focus_id.request_focus();
    }

    pub fn open_folder(&mut self, item: ExplorerItem) {
        let path = item.path().clone();
        if let Some(existing) = self
            .folders
            .iter_mut()
            .find(|folder| folder.path() == &path)
        {
            *existing = item;
        } else {
            self.folders.push(item);
        }
    }

    pub fn remove_folder(&mut self, path: &PathBuf) {
        self.folders.retain(|folder| folder.path() != path);
    }
}
