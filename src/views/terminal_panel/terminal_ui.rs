use freya::prelude::*;
use freya::terminal::*;

use crate::state::{RadioAppState, is_cmd, shell_escape_path, terminal_command};

/// A terminal panel that can be shown below the editor.
#[derive(Clone, PartialEq)]
pub struct TerminalPanel {
    pub handle: Option<TerminalHandle>,
    pub font_size: f32,
    pub radio_app_state: RadioAppState,
}

impl Component for TerminalPanel {
    fn render(&self) -> impl IntoElement {
        let a11y_id = self.radio_app_state.read().terminal_focus_id;

        // Focus the terminal when it becomes visible/mounted.
        use_hook(move || {
            a11y_id.request_focus();
        });

        let handle_for_cwd = self.handle.clone();
        let radio_app_state = self.radio_app_state;
        use_hook(move || {
            let Some(handle) = handle_for_cwd else {
                return;
            };
            let Some(project_dir) = radio_app_state
                .read()
                .file_explorer
                .folders
                .last()
                .map(|folder| folder.path().to_path_buf())
            else {
                return;
            };
            let command = terminal_command(&format!("cd {}", shell_escape_path(&project_dir)));
            if let Err(err) = handle.write(command.as_bytes()) {
                tracing::info!("Failed to set terminal directory: {err}");
            }
        });

        rect()
            .expanded()
            .background((13, 17, 23))
            .border(Border::new().width(1.).fill((33, 38, 45)))
            .child(if let Some(handle) = self.handle.clone() {
                rect()
                    .expanded()
                    .background((8, 8, 12))
                    .padding(6.)
                    .child(
                        Terminal::new(handle.clone())
                            .font_family("Jetbrains Mono")
                            .font_size(self.font_size)
                            .a11y_id(a11y_id)
                            .on_mouse_down(move |_| a11y_id.request_focus())
                            .on_key_down(move |e: Event<KeyboardEventData>| {
                                if e.code == Code::KeyB && is_cmd(e.modifiers) {
                                    return;
                                }
                                let _ = handle.write_key(&e.key, e.modifiers);
                            }),
                    )
                    .into_element()
            } else {
                rect()
                    .expanded()
                    .center()
                    .child(
                        label()
                            .text("Failed to start terminal")
                            .color((125, 133, 144)),
                    )
                    .into_element()
            })
    }
}
