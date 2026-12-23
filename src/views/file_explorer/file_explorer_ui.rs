use std::path::{Path, PathBuf};

use freya::prelude::*;
use freya::radio::use_radio;
use futures::StreamExt;
use futures_channel::mpsc::UnboundedSender;

use crate::{
    components::ButtonStatus,
    fs::FSTransport,
    state::{AppState, Channel, DropValue, EditorView, RadioAppState},
    views::panels::tabs::editor::EditorTab,
};

#[derive(Debug, Clone, PartialEq)]
pub enum FolderState {
    Opened(Vec<ExplorerItem>),
    Closed,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExplorerItem {
    Folder { path: PathBuf, state: FolderState },
    File { path: PathBuf },
}

impl ExplorerItem {
    pub fn path(&self) -> &PathBuf {
        match self {
            Self::Folder { path, .. } => path,
            Self::File { path } => path,
        }
    }

    pub fn set_folder_state(&mut self, folder_path: &PathBuf, folder_state: FolderState) {
        let ExplorerItem::Folder { path, state } = self else {
            return;
        };

        if path == folder_path {
            *state = folder_state;
            return;
        }

        if !folder_path.starts_with(path) {
            return;
        }

        let FolderState::Opened(items) = state else {
            return;
        };
        for item in items.iter_mut() {
            item.set_folder_state(folder_path, folder_state.clone());
        }
    }

    pub fn flat(&self, depth: usize, root_path: &PathBuf) -> Vec<FlatItem> {
        let mut flat_items = vec![self.clone().into_flat(depth, root_path)];
        if let ExplorerItem::Folder {
            state: FolderState::Opened(items),
            ..
        } = self
        {
            for item in items {
                let inner_items = item.flat(depth + 1, root_path);
                flat_items.extend(inner_items);
            }
        }
        flat_items
    }

    fn into_flat(self, depth: usize, root_path: &Path) -> FlatItem {
        match self {
            ExplorerItem::File { path } => FlatItem {
                path,
                is_file: true,
                is_opened: false,
                depth,
                root_path: root_path.to_path_buf(),
            },
            ExplorerItem::Folder { path, state } => FlatItem {
                path,
                is_file: false,
                is_opened: state != FolderState::Closed,
                depth,
                root_path: root_path.to_path_buf(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlatItem {
    path: PathBuf,
    is_opened: bool,
    is_file: bool,
    depth: usize,
    root_path: PathBuf,
}

pub async fn read_folder_as_items(
    dir: &Path,
    transport: &FSTransport,
) -> smol::io::Result<Vec<ExplorerItem>> {
    let mut paths = transport.read_dir(dir).await?;
    let mut folder_items = Vec::default();
    let mut files_items = Vec::default();

    while let Some(entry) = paths.next().await {
        // Skip unreadable entries instead of dropping the whole listing.
        let Ok(entry) = entry else {
            tracing::info!("Failed to read a directory entry in {dir:?}, skipping it.");
            continue;
        };
        let path = entry.path();

        // Stat through symlinks so a symlink-to-file isn't classified as a
        // folder (and vice versa).
        let is_file = match transport.metadata(&path).await {
            Ok(metadata) => metadata.is_file(),
            // Broken symlink or vanished entry: treat it as a file so it
            // still shows up; opening it will log an error.
            Err(err) => {
                tracing::info!("Failed to stat {path:?}: {err}");
                true
            }
        };

        if is_file {
            files_items.push(ExplorerItem::File { path })
        } else {
            folder_items.push(ExplorerItem::Folder {
                path,
                state: FolderState::Closed,
            })
        }
    }

    folder_items.extend(files_items);

    Ok(folder_items)
}

/// Count the flattened items of a folder tree, used to clamp the focused
/// item index after the list changes size.
fn count_flat_items(item: &ExplorerItem) -> usize {
    let mut count = 1;
    if let ExplorerItem::Folder {
        state: FolderState::Opened(items),
        ..
    } = item
    {
        count += items.iter().map(count_flat_items).sum::<usize>();
    }
    count
}

#[derive(Debug, Clone, PartialEq)]
enum TreeTask {
    OpenFolder {
        folder_path: PathBuf,
        root_path: PathBuf,
    },
    CloseFolder {
        folder_path: PathBuf,
        root_path: PathBuf,
    },
    OpenFile {
        file_path: PathBuf,
        root_path: PathBuf,
    },
    RemoveFolder {
        root_path: PathBuf,
    },
}

#[derive(Clone, PartialEq)]
pub struct FileExplorer;

impl Component for FileExplorer {
    fn render(&self) -> impl IntoElement {
        let mut radio_app_state = use_radio::<AppState, Channel>(Channel::FileExplorer);
        let app_state = radio_app_state.read();
        let focus_id = app_state.file_explorer.focus_id;
        let mut focused_item_index = use_state(|| 0);

        let items = app_state
            .file_explorer
            .folders
            .iter()
            .flat_map(|tree| tree.flat(0, tree.path()))
            .collect::<Vec<FlatItem>>();
        let items_len = items.len();
        let focused_item = items.get(focused_item_index()).cloned();

        let channel = use_hook(move || {
            let (tx, mut rx) = futures_channel::mpsc::unbounded::<(TreeTask, usize)>();
            spawn(async move {
                while let Some((task, item_index)) = rx.next().await {
                    // Focus the FilesExplorer view if it wasn't focused already
                    if radio_app_state.read().focused_view != EditorView::FilesExplorer {
                        radio_app_state
                            .write_channel(Channel::Global)
                            .focus_view(EditorView::FilesExplorer);
                    }

                    match task {
                        TreeTask::OpenFolder {
                            folder_path,
                            root_path,
                        } => {
                            let transport = radio_app_state.read().default_transport.clone();
                            if let Ok(items) = read_folder_as_items(&folder_path, &transport).await
                            {
                                let mut app_state = radio_app_state.write();
                                // The root may have been removed in the meantime
                                // (e.g. right-click remove), so don't assume it exists.
                                if let Some(folder) = app_state
                                    .file_explorer
                                    .folders
                                    .iter_mut()
                                    .find(|folder| folder.path() == &root_path)
                                {
                                    folder
                                        .set_folder_state(&folder_path, FolderState::Opened(items));
                                }
                            }
                        }
                        TreeTask::CloseFolder {
                            folder_path,
                            root_path,
                        } => {
                            let mut app_state = radio_app_state.write();
                            // Same as above: the root may be gone already.
                            if let Some(folder) = app_state
                                .file_explorer
                                .folders
                                .iter_mut()
                                .find(|folder| folder.path() == &root_path)
                            {
                                folder.set_folder_state(&folder_path, FolderState::Closed);
                            }
                        }
                        TreeTask::OpenFile { file_path, .. } => {
                            let transport = radio_app_state.read().default_transport.clone();
                            let mut app_state = radio_app_state.write_channel(Channel::Global);
                            EditorTab::open_with(
                                radio_app_state,
                                &mut app_state,
                                file_path,
                                transport.as_read(),
                            );
                        }
                        TreeTask::RemoveFolder { root_path } => {
                            let mut app_state = radio_app_state.write();
                            app_state.file_explorer.remove_folder(&root_path);
                        }
                    }
                    // Clamp to the current item count: a removal may have
                    // shrunk the list, leaving `item_index` stale.
                    let item_count: usize = radio_app_state
                        .read()
                        .file_explorer
                        .folders
                        .iter()
                        .map(count_flat_items)
                        .sum();
                    focused_item_index.set(item_index.min(item_count.saturating_sub(1)));
                }
            });
            tx
        });

        let open_dialog = move |_| {
            spawn(async move {
                let folder = rfd::AsyncFileDialog::new().pick_folder().await;

                if let Some(folder) = folder {
                    let transport = radio_app_state.read().default_transport.clone();
                    let path = folder.path().to_owned();
                    let items = read_folder_as_items(&path, &transport)
                        .await
                        .unwrap_or_default();

                    // Terminal follows the opened project folder.
                    if let Some(handle) = radio_app_state.read().terminal_handle.clone() {
                        let command = crate::state::terminal_command(&format!(
                            "cd {}",
                            crate::state::shell_escape_path(&path)
                        ));
                        if let Err(err) = handle.write(command.as_bytes()) {
                            tracing::info!("Failed to send cd command to the terminal: {err}");
                        }
                    }

                    let mut app_state = radio_app_state.write();
                    app_state.file_explorer.open_folder(ExplorerItem::Folder {
                        path,
                        state: FolderState::Opened(items),
                    });
                    app_state.focus_view(EditorView::FilesExplorer);
                }
            });
        };

        let on_key_down = {
            let channel = channel.clone();
            move |ev: Event<KeyboardEventData>| {
                let is_focused_files_explorer =
                    radio_app_state.read().focused_view == EditorView::FilesExplorer;
                if is_focused_files_explorer {
                    match ev.code {
                        Code::ArrowDown => {
                            focused_item_index.with_mut(|mut i| {
                                if *i < items_len - 1 {
                                    *i += 1
                                }
                            });
                        }
                        Code::ArrowUp => {
                            focused_item_index.with_mut(|mut i| {
                                if *i > 0 {
                                    *i -= 1
                                }
                            });
                        }
                        Code::Enter => {
                            if let Some(item) = &focused_item {
                                let task = match (item.is_file, item.is_opened) {
                                    (true, _) => TreeTask::OpenFile {
                                        file_path: item.path.clone(),
                                        root_path: item.root_path.clone(),
                                    },
                                    (false, true) => TreeTask::CloseFolder {
                                        folder_path: item.path.clone(),
                                        root_path: item.root_path.clone(),
                                    },
                                    (false, false) => TreeTask::OpenFolder {
                                        folder_path: item.path.clone(),
                                        root_path: item.root_path.clone(),
                                    },
                                };
                                let _ = channel.unbounded_send((task, focused_item_index()));
                            }
                        }
                        _ => {}
                    }
                }
            }
        };

        let on_press = move |e: Event<PointerEventData>| {
            e.stop_propagation();
            focus_id.request_focus();
        };

        let length = items.len();

        if items.is_empty() {
            rect()
                .expanded()
                .center()
                .child(Button::new().on_press(open_dialog).child("Open Folder"))
        } else {
            rect()
                .expanded()
                .on_key_down(on_key_down)
                .on_pointer_press(on_press)
                .a11y_id(focus_id)
                .child(
                    VirtualScrollView::new_with_data(
                        (items, focused_item_index, radio_app_state),
                        move |item: VirtualItem, b| {
                            file_explorer_item_builder(item.index, channel.clone(), b)
                        },
                    )
                    .length(length)
                    .item_size(25.)
                    .scroll_with_arrows(false),
                )
        }
    }
}

fn file_explorer_item_builder(
    index: usize,
    channel: UnboundedSender<(TreeTask, usize)>,
    (items, focused_item, radio_app_state): &(Vec<FlatItem>, State<usize>, RadioAppState),
) -> Element {
    let item: &FlatItem = &items[index];

    // Fall back to the full path (lossily) for entries without a file name or
    // with non-UTF-8 file names, which are valid on Linux.
    let name = item
        .path
        .file_name()
        .map(|name| name.to_string_lossy())
        .unwrap_or_else(|| item.path.to_string_lossy())
        .into_owned();
    let is_focused = *focused_item.read() == index;

    let item = item.clone();
    let is_file = item.is_file;
    let path = item.path.clone();
    let icon_svg = {
        let app_state = radio_app_state.read();
        if item.is_file {
            app_state.file_icons.get_file(&item.path).svg.clone()
        } else {
            app_state.file_icons.get_folder(item.is_opened).svg.clone()
        }
    };

    let task_path = item.path.clone();
    let task_root_path = item.root_path.clone();
    let on_press = {
        let channel = channel.clone();
        let task_path = task_path.clone();
        let task_root_path = task_root_path.clone();
        move |_| {
            let task = match (item.is_file, item.is_opened) {
                (true, _) => TreeTask::OpenFile {
                    file_path: task_path.clone(),
                    root_path: task_root_path.clone(),
                },
                (false, true) => TreeTask::CloseFolder {
                    folder_path: task_path.clone(),
                    root_path: task_root_path.clone(),
                },
                (false, false) => TreeTask::OpenFolder {
                    folder_path: task_path.clone(),
                    root_path: task_root_path.clone(),
                },
            };
            let _ = channel.unbounded_send((task, index));
        }
    };

    let is_root_folder = !item.is_file && item.depth == 0;
    let on_secondary_down = {
        let channel = channel.clone();
        let root_path = task_root_path.clone();
        move |e: Event<PointerEventData>| {
            if e.button() == Some(MouseButton::Right) {
                // Stop the event so the subsequent press doesn't also
                // open/close the folder that is about to be removed.
                e.stop_propagation();
                e.prevent_default();
                let _ = channel.unbounded_send((
                    TreeTask::RemoveFolder {
                        root_path: root_path.clone(),
                    },
                    index,
                ));
            }
        }
    };

    let explorer_item = FileExplorerItem {
        depth: item.depth,
        radio_app_state: *radio_app_state,
        on_press: on_press.into(),
        on_secondary_down: if is_root_folder {
            Some(EventHandler::from(on_secondary_down))
        } else {
            None
        },
        is_focused,
        children: rect()
            .horizontal()
            .cross_align(Alignment::Center)
            .expanded()
            .child(
                SvgViewer::new(icon_svg)
                    .width(Size::px(14.0))
                    .height(Size::px(14.0))
                    .fill(Color::from_rgb(180, 180, 180))
                    .margin(Gaps::new(0., 5., 0., 0.)),
            )
            .child(
                label()
                    .max_lines(1)
                    .text_overflow(TextOverflow::Ellipsis)
                    .text(name.clone()),
            )
            .into(),
    }
    .into_element();

    // Folders are not draggable.
    if !is_file {
        return explorer_item;
    }

    DragZone::<DockDrag<DropValue>>::new(DockDrag::new(DropValue::File(path)))
        .child(explorer_item)
        .drag_element(
            rect()
                .interactive(false)
                .background((13, 17, 23))
                .corner_radius(6.)
                .padding((4., 8.))
                .child(label().max_lines(1).text(name)),
        )
        .into_element()
}

#[derive(Clone, PartialEq)]
pub struct FileExplorerItem {
    pub children: Element,
    pub on_press: EventHandler<()>,
    pub on_secondary_down: Option<EventHandler<Event<PointerEventData>>>,
    pub depth: usize,
    pub is_focused: bool,
    pub radio_app_state: RadioAppState,
}

impl Component for FileExplorerItem {
    fn render(&self) -> impl IntoElement {
        let mut status = use_state(|| ButtonStatus::Idle);

        let on_pointerenter = move |_| status.set(ButtonStatus::Hovering);

        let on_pointer_leave = move |_| status.set(ButtonStatus::Idle);

        let on_press_handler = self.on_press.clone();
        let on_press = move |_: Event<PressEventData>| {
            on_press_handler.call(());
        };

        let on_secondary_down = self.on_secondary_down.clone();
        let on_pointer_down = move |e: Event<PointerEventData>| {
            if let Some(handler) = &on_secondary_down {
                handler.call(e);
            }
        };

        let background = match *status.read() {
            ButtonStatus::Idle | ButtonStatus::Hovering if self.is_focused => (22, 27, 34).into(),
            ButtonStatus::Hovering => (110, 118, 129, 0.1).into(),
            ButtonStatus::Idle => Color::TRANSPARENT,
        };

        let color: Color = if self.is_focused {
            (230, 237, 243).into()
        } else {
            (125, 133, 144).into()
        };

        let padding_left = (self.depth * 10) + 10;

        let border = if self.is_focused {
            Border::new().width(1.).fill((140, 148, 158))
        } else {
            Border::new().width(0.).fill(Color::TRANSPARENT)
        };

        rect()
            .on_pointer_enter(on_pointerenter)
            .on_pointer_leave(on_pointer_leave)
            .on_press(on_press)
            .on_pointer_down(on_pointer_down)
            .background(background)
            .border(border)
            .width(Size::fill())
            .padding(Gaps::new(0., 0., 0., padding_left as f32))
            .main_align(Alignment::Center)
            .height(Size::px(25.0))
            .color(color)
            .font_size(14.0)
            .child(self.children.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(path: &str, state: FolderState) -> ExplorerItem {
        ExplorerItem::Folder {
            path: PathBuf::from(path),
            state,
        }
    }

    fn file(path: &str) -> ExplorerItem {
        ExplorerItem::File {
            path: PathBuf::from(path),
        }
    }

    fn find<'a>(items: &'a [FlatItem], path: &str) -> &'a FlatItem {
        items
            .iter()
            .find(|item| item.path == Path::new(path))
            .unwrap_or_else(|| panic!("{path} not found in flattened items"))
    }

    #[test]
    fn set_folder_state_opens_a_nested_folder() {
        let mut root = folder(
            "/proj",
            FolderState::Opened(vec![folder(
                "/proj/src",
                FolderState::Opened(vec![folder("/proj/src/views", FolderState::Closed)]),
            )]),
        );

        root.set_folder_state(
            &PathBuf::from("/proj/src/views"),
            FolderState::Opened(vec![file("/proj/src/views/a.rs")]),
        );

        let flat = root.flat(0, &PathBuf::from("/proj"));
        assert!(find(&flat, "/proj/src/views").is_opened);
        assert_eq!(find(&flat, "/proj/src/views/a.rs").depth, 3);
    }

    #[test]
    fn set_folder_state_does_not_match_a_sibling_with_a_shared_prefix() {
        let mut root = folder(
            "/proj",
            FolderState::Opened(vec![
                folder("/proj/a", FolderState::Closed),
                folder("/proj/ab", FolderState::Closed),
            ]),
        );

        root.set_folder_state(
            &PathBuf::from("/proj/ab"),
            FolderState::Opened(vec![file("/proj/ab/x.rs")]),
        );

        let flat = root.flat(0, &PathBuf::from("/proj"));
        assert!(!find(&flat, "/proj/a").is_opened);
        assert!(find(&flat, "/proj/ab").is_opened);
    }

    #[test]
    fn flat_is_depth_first_with_increasing_depths() {
        let root = folder(
            "/proj",
            FolderState::Opened(vec![
                folder(
                    "/proj/src",
                    FolderState::Opened(vec![file("/proj/src/main.rs")]),
                ),
                file("/proj/README.md"),
            ]),
        );

        let flat = root.flat(0, &PathBuf::from("/proj"));
        let summary: Vec<(String, usize)> = flat
            .iter()
            .map(|item| (item.path.to_string_lossy().into_owned(), item.depth))
            .collect();

        assert_eq!(
            summary,
            vec![
                ("/proj".to_string(), 0),
                ("/proj/src".to_string(), 1),
                ("/proj/src/main.rs".to_string(), 2),
                ("/proj/README.md".to_string(), 1),
            ]
        );
    }

    #[test]
    fn count_flat_items_matches_the_flattened_list() {
        let root = folder(
            "/proj",
            FolderState::Opened(vec![
                folder(
                    "/proj/src",
                    FolderState::Opened(vec![file("/proj/src/a.rs"), file("/proj/src/b.rs")]),
                ),
                file("/proj/README.md"),
            ]),
        );

        assert_eq!(
            count_flat_items(&root),
            root.flat(0, &PathBuf::from("/proj")).len()
        );
    }
}
