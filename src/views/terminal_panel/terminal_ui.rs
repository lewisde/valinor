use freya::prelude::*;
use freya::terminal::*;

/// A terminal panel that can be shown below the editor.
#[derive(Clone, PartialEq)]
pub struct TerminalPanel {
    pub handle: Option<TerminalHandle>,
    pub font_size: f32,
}

impl Component for TerminalPanel {
    fn render(&self) -> impl IntoElement {
        let a11y_id = use_a11y();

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
