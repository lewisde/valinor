use std::collections::HashMap;
use std::path::{Path, PathBuf};

use freya::prelude::*;

use super::file_explorer_ui::ExplorerItem;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitStatusKind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
    Ignored,
}

impl GitStatusKind {
    pub fn color(self) -> (u8, u8, u8) {
        match self {
            Self::Modified => (227, 179, 65),
            Self::Added => (126, 231, 135),
            Self::Deleted => (248, 81, 73),
            Self::Renamed => (121, 192, 255),
            Self::Untracked => (126, 231, 135),
            Self::Conflicted => (248, 81, 73),
            Self::Ignored => (125, 133, 144),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GitChange {
    pub added: usize,
    pub deleted: usize,
    pub kind: Option<GitStatusKind>,
}

pub struct FileExplorerState {
    pub folders: Vec<ExplorerItem>,
    pub focus_id: AccessibilityId,
    /// Git status keyed by absolute path. Directories may also be marked when
    /// they contain changed descendants.
    pub git_statuses: HashMap<PathBuf, GitChange>,
}

impl Default for FileExplorerState {
    fn default() -> Self {
        Self::new()
    }
}

impl FileExplorerState {
    pub fn new() -> Self {
        Self {
            folders: Vec::new(),
            focus_id: AccessibilityId::new_unique(),
            git_statuses: HashMap::new(),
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
        self.git_statuses.retain(|p, _| !p.starts_with(path));
    }

    pub fn set_git_statuses(&mut self, statuses: HashMap<PathBuf, GitChange>) {
        self.git_statuses = statuses;
    }

    pub fn git_status_for(&self, path: &Path) -> Option<GitChange> {
        self.git_statuses.get(path).copied()
    }
}
