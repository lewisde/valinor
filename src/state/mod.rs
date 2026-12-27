pub mod agent;
mod app;
pub mod commands;
pub mod file_icons;
mod keyboard_shortcuts;
mod panels_tabs;
mod settings;
mod views;

pub use agent::*;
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

/// Build a command line to send to the embedded terminal.
///
/// The `\x15` (Ctrl-U) prefix is the readline kill-line binding: it discards
/// whatever the user is currently typing, so the command isn't appended to
/// an in-progress command line. It's a no-op on an empty prompt.
pub fn terminal_command(command: &str) -> String {
    format!("\x15{command}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_a_plain_path() {
        assert_eq!(
            shell_escape_path(Path::new("/home/user/project/file.rs")),
            "'/home/user/project/file.rs'"
        );
    }

    #[test]
    fn escapes_spaces_and_single_quotes() {
        assert_eq!(
            shell_escape_path(Path::new("/tmp/it's a file.txt")),
            "'/tmp/it'\\''s a file.txt'"
        );
    }

    #[test]
    fn escapes_shell_metacharacters() {
        assert_eq!(
            shell_escape_path(Path::new("/tmp/$HOME; rm -rf x `id`")),
            "'/tmp/$HOME; rm -rf x `id`'"
        );
    }

    #[test]
    fn terminal_command_prefixes_ctrl_u_and_ends_with_newline() {
        assert_eq!(terminal_command("cargo run"), "\x15cargo run\n");
    }
}
