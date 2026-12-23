use std::fmt::Display;

#[derive(Clone, Default, PartialEq, Copy, Debug)]
pub enum EditorView {
    #[default]
    Panels,
    FilesExplorer,
    Commander,
    FileSearch,
    TabSwitcher,
    Find,
    GoToLine,
    FindInFiles,
    ConfirmClose,
}

impl EditorView {
    pub fn is_popup(&self) -> bool {
        matches!(
            self,
            Self::Commander
                | Self::FileSearch
                | Self::TabSwitcher
                | Self::Find
                | Self::GoToLine
                | Self::FindInFiles
                | Self::ConfirmClose
        )
    }
}

impl Display for EditorView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Panels => f.write_str("Panels"),
            Self::FilesExplorer => f.write_str("Files Explorer"),
            Self::Commander => f.write_str("Commander"),
            Self::FileSearch => f.write_str("File Search"),
            Self::TabSwitcher => f.write_str("Tab Switcher"),
            Self::Find => f.write_str("Find"),
            Self::GoToLine => f.write_str("Go To Line"),
            Self::FindInFiles => f.write_str("Find In Files"),
            Self::ConfirmClose => f.write_str("Confirm Close"),
        }
    }
}
