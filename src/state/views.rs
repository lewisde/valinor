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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transient_views_are_popups() {
        let popups = [
            EditorView::Commander,
            EditorView::FileSearch,
            EditorView::TabSwitcher,
            EditorView::Find,
            EditorView::GoToLine,
            EditorView::FindInFiles,
            EditorView::ConfirmClose,
        ];
        for view in popups {
            assert!(view.is_popup(), "{view} should be a popup");
        }
    }

    #[test]
    fn main_views_are_not_popups() {
        assert!(!EditorView::Panels.is_popup());
        assert!(!EditorView::FilesExplorer.is_popup());
    }

    #[test]
    fn views_display_human_readable_names() {
        assert_eq!(EditorView::Panels.to_string(), "Panels");
        assert_eq!(EditorView::FilesExplorer.to_string(), "Files Explorer");
        assert_eq!(EditorView::TabSwitcher.to_string(), "Tab Switcher");
        assert_eq!(EditorView::GoToLine.to_string(), "Go To Line");
    }

    #[test]
    fn panels_is_the_default_view() {
        assert_eq!(EditorView::default(), EditorView::Panels);
    }
}
