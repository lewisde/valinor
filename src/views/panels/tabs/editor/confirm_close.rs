use freya::prelude::*;
use tracing::info;

use crate::{
    components::Overlay,
    state::{Channel, RadioAppState},
};

use super::commands::save_editor_tab;

/// Asks what to do with tabs that have unsaved changes before closing them.
#[derive(PartialEq)]
pub struct ConfirmClose {
    pub radio_app_state: RadioAppState,
}

impl Component for ConfirmClose {
    fn render(&self) -> impl IntoElement {
        let radio = self.radio_app_state;
        let pending = radio.read().pending_close.clone();
        let Some(pending) = pending else {
            return rect().into_element();
        };
        let count = pending.tab_ids.len();

        let discard = move |_: Event<PressEventData>| {
            let mut radio = radio;
            radio.write_channel(Channel::Global).discard_pending_close();
        };
        let cancel = move |_: Event<PressEventData>| {
            let mut radio = radio;
            radio.write_channel(Channel::Global).cancel_pending_close();
        };
        let save = move |_: Event<PressEventData>| {
            let pending = pending.clone();
            spawn(async move {
                let mut radio = radio;
                for tab_id in &pending.tab_ids {
                    if let Err(err) = save_editor_tab(radio, *tab_id).await {
                        info!("Failed to save {err}");
                        return;
                    }
                }
                let mut app_state = radio.write_channel(Channel::Global);
                for tab_id in &pending.tab_ids {
                    app_state.close_tab_now(*tab_id);
                }
                if let Some(panel_id) = pending.panel_id {
                    app_state.close_panel_now(panel_id);
                }
                app_state.pending_close = None;
                app_state.focus_previous_view();
            });
        };

        Overlay::new()
            .child(
                rect()
                    .spacing(10.)
                    .padding(10.)
                    .child(label().text(format!(
                        "{count} file{} with unsaved changes. Save before closing?",
                        if count == 1 { "" } else { "s" }
                    )))
                    .child(
                        rect()
                            .horizontal()
                            .spacing(8.)
                            .main_align(Alignment::End)
                            .child(Button::new().on_press(save).child("Save All"))
                            .child(Button::new().on_press(discard).child("Discard"))
                            .child(Button::new().on_press(cancel).child("Cancel")),
                    ),
            )
            .into_element()
    }
}
