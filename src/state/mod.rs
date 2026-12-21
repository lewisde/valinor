mod app;
pub mod commands;
pub mod file_icons;
mod keyboard_shortcuts;
mod panels_tabs;
mod settings;
mod views;

pub use app::*;
pub use commands::*;
pub use file_icons::FileIcons;
pub use keyboard_shortcuts::*;
pub use panels_tabs::{PanelId, PanelTab, PanelTabData, TabId, TabProps, TabSwitcherState};
pub use settings::*;
pub use views::*;

use std::path::Path;

/// Quote a path for use in a POSIX shell command.
pub fn shell_escape_path(path: &Path) -> String {
    let path = path.to_string_lossy();
    format!("'{}'", path.replace('\'', "'\\''"))
}
