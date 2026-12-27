use freya::prelude::*;
use freya::radio::Radio;

use crate::state::{AppState, Channel, EditorSidePanel, EditorView, TopMenu};
use crate::views::panels::tabs::settings::Settings;

pub fn menu_bar(open_menu: Option<TopMenu>, radio: Radio<AppState, Channel>) -> impl IntoElement {
    let mut radio = radio;

    let mk = |text: &str, kind: TopMenu| {
        let mut radio = radio;
        let is_open = open_menu == Some(kind);
        let bg = if is_open {
            (48, 54, 61, 255)
        } else {
            (0, 0, 0, 0)
        };
        rect()
            .padding((4., 8.))
            .corner_radius(6.)
            .background(bg)
            .on_press(move |_| {
                let mut app = radio.write_channel(Channel::Global);
                app.open_menu = if app.open_menu == Some(kind) {
                    None
                } else {
                    Some(kind)
                };
            })
            .child(label().font_size(13.0).text(text.to_string()))
    };

    let action = |text: &str, mut f: Box<dyn FnMut() + 'static>| {
        let mut radio = radio;
        rect()
            .padding((6., 10.))
            .corner_radius(6.)
            .on_pointer_down(move |e: Event<PointerEventData>| {
                e.stop_propagation();
                e.prevent_default();
                f();
                radio.write_channel(Channel::Global).open_menu = None;
            })
            .child(label().font_size(13.0).text(text.to_string()))
    };

    let mut bar = rect()
        .width(Size::fill())
        .height(Size::px(34.))
        .background((16, 20, 27))
        .border(Border::new().width(1.).fill((35, 39, 47)))
        .horizontal()
        .cross_align(Alignment::Center)
        .padding((0., 8.))
        .spacing(4.)
        .child(mk("File", TopMenu::File))
        .child(mk("Edit", TopMenu::Edit))
        .child(mk("View", TopMenu::View))
        .child(mk("AI", TopMenu::AI));

    if let Some(kind) = open_menu {
        let mut menu = rect()
            .background((22, 27, 34))
            .border(Border::new().width(1.).fill((48, 54, 61)))
            .corner_radius(8.)
            .padding((6., 4.))
            .width(Size::px(240.))
            .spacing(2.);

        match kind {
            TopMenu::File => {
                let mut r = radio;
                menu = menu.child(action(
                    "Open Folder...",
                    Box::new(move || {
                        let mut app = r.write_channel(Channel::Global);
                        app.side_panel = Some(EditorSidePanel::FileExplorer);
                        app.focus_view(EditorView::FilesExplorer);
                    }),
                ));
                let mut r = radio;
                menu = menu.child(action(
                    "Settings",
                    Box::new(move || {
                        let mut app = r.write_channel(Channel::Global);
                        Settings::open_with(r, &mut app);
                    }),
                ));
                let mut r = radio;
                menu = menu.child(action(
                    "Toggle Terminal",
                    Box::new(move || {
                        let mut app = r.write_channel(Channel::Global);
                        let shown = app.toggle_terminal();
                        if shown {
                            let term_id = app.terminal_focus_id;
                            drop(app);
                            term_id.request_focus();
                        }
                    }),
                ));
            }
            TopMenu::Edit => {
                let mut r = radio;
                menu = menu.child(action(
                    "Find",
                    Box::new(move || {
                        r.write_channel(Channel::Global)
                            .focus_view(EditorView::Find);
                    }),
                ));
                let mut r = radio;
                menu = menu.child(action(
                    "Find in Files",
                    Box::new(move || {
                        r.write_channel(Channel::Global)
                            .focus_view(EditorView::FindInFiles);
                    }),
                ));
                let mut r = radio;
                menu = menu.child(action(
                    "Go To Line",
                    Box::new(move || {
                        r.write_channel(Channel::Global)
                            .focus_view(EditorView::GoToLine);
                    }),
                ));
                let mut r = radio;
                menu = menu.child(action(
                    "Command Palette",
                    Box::new(move || {
                        r.write_channel(Channel::Global)
                            .focus_view(EditorView::Commander);
                    }),
                ));
            }
            TopMenu::View => {
                let mut r = radio;
                menu = menu.child(action(
                    "Toggle File Explorer",
                    Box::new(move || {
                        let mut app = r.write_channel(Channel::Global);
                        app.toggle_side_panel(EditorSidePanel::FileExplorer);
                    }),
                ));
                let mut r = radio;
                menu = menu.child(action(
                    "Toggle Agent Panel",
                    Box::new(move || {
                        let mut app = r.write_channel(Channel::Global);
                        app.agent_panel_visible = !app.agent_panel_visible;
                    }),
                ));
                let mut r = radio;
                menu = menu.child(action(
                    "Toggle Terminal",
                    Box::new(move || {
                        let mut app = r.write_channel(Channel::Global);
                        app.toggle_terminal();
                    }),
                ));
            }
            TopMenu::AI => {
                let mut r = radio;
                menu = menu.child(action(
                    "Toggle Agent Chat",
                    Box::new(move || {
                        let mut app = r.write_channel(Channel::Global);
                        app.agent_panel_visible = !app.agent_panel_visible;
                    }),
                ));
                let mut r = radio;
                menu = menu.child(action(
                    "AI Settings",
                    Box::new(move || {
                        let mut app = r.write_channel(Channel::Global);
                        Settings::open_with(r, &mut app);
                    }),
                ));
                let mut r = radio;
                menu = menu.child(action(
                    "Clear Chat",
                    Box::new(move || {
                        let mut app = r.write_channel(Channel::Global);
                        app.agent_chat.clear();
                    }),
                ));
            }
        }

        bar = bar.child(
            rect()
                .width(Size::fill())
                .height(Size::px(0.))
                .layer(Layer::Overlay)
                .child(
                    rect()
                        .width(Size::fill())
                        .height(Size::window_percent(100.))
                        .position(Position::new_global())
                        .on_pointer_down(move |_: Event<PointerEventData>| {
                            let mut app = radio.write_channel(Channel::Global);
                            app.open_menu = None;
                        })
                        .child(
                            rect()
                                .margin((36., 0., 0., 8.))
                                .on_pointer_down(|e: Event<PointerEventData>| {
                                    e.stop_propagation();
                                })
                                .child(menu),
                        ),
                ),
        );
    }

    bar
}
