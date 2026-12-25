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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::file_explorer::file_explorer_ui::FolderState;

    /// `FileExplorerState::new()` needs a renderer context for the unique
    /// accessibility id, so build the state directly instead.
    fn state() -> FileExplorerState {
        FileExplorerState {
            folders: Vec::new(),
            focus_id: AccessibilityId(1),
            git_statuses: HashMap::new(),
        }
    }

    fn folder(path: &str) -> ExplorerItem {
        ExplorerItem::Folder {
            path: PathBuf::from(path),
            state: FolderState::Closed,
        }
    }

    #[test]
    fn open_folder_appends_new_roots() {
        let mut state = state();
        state.open_folder(folder("/proj"));
        state.open_folder(ExplorerItem::File {
            path: PathBuf::from("/other"),
        });

        assert_eq!(state.folders.len(), 2);
        assert_eq!(state.folders[0].path(), Path::new("/proj"));
        assert_eq!(state.folders[1].path(), Path::new("/other"));
    }

    #[test]
    fn open_folder_replaces_an_existing_root_in_place() {
        let mut state = state();
        state.open_folder(folder("/proj"));
        state.open_folder(ExplorerItem::File {
            path: PathBuf::from("/other"),
        });

        // Same path again: replaced, not duplicated.
        state.open_folder(folder("/proj"));

        assert_eq!(state.folders.len(), 2);
        assert_eq!(state.folders[0].path(), Path::new("/proj"));
    }

    #[test]
    fn remove_folder_drops_only_its_own_git_statuses() {
        let mut state = state();
        state.open_folder(folder("/proj"));
        let mut statuses = HashMap::new();
        statuses.insert(
            PathBuf::from("/proj/src/a.rs"),
            GitChange {
                added: 1,
                deleted: 0,
                kind: Some(GitStatusKind::Added),
            },
        );
        statuses.insert(PathBuf::from("/proj/src"), GitChange::default());
        // Shares a string prefix with "/proj" but not a path prefix.
        statuses.insert(PathBuf::from("/project/b.rs"), GitChange::default());
        state.set_git_statuses(statuses);

        state.remove_folder(&PathBuf::from("/proj"));

        assert!(state.folders.is_empty());
        assert!(state.git_status_for(Path::new("/proj/src/a.rs")).is_none());
        assert!(state.git_status_for(Path::new("/proj/src")).is_none());
        assert!(state.git_status_for(Path::new("/project/b.rs")).is_some());
    }

    #[test]
    fn git_status_for_returns_the_stored_change() {
        let mut state = state();
        let change = GitChange {
            added: 2,
            deleted: 1,
            kind: Some(GitStatusKind::Modified),
        };
        state
            .git_statuses
            .insert(PathBuf::from("/proj/a.rs"), change);

        assert_eq!(state.git_status_for(Path::new("/proj/a.rs")), Some(change));
        assert_eq!(state.git_status_for(Path::new("/proj/missing.rs")), None);
    }
}
