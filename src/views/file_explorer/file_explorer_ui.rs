use std::collections::HashMap;
use std::path::{Path, PathBuf};

use freya::prelude::*;
use freya::radio::use_radio;
use futures::StreamExt;
use futures_channel::mpsc::UnboundedSender;

use crate::{
    components::ButtonStatus,
    fs::FSTransport,
    state::{AppState, Channel, DropValue, EditorView, RadioAppState},
    views::file_explorer::file_explorer_state::{GitChange, GitStatusKind},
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

fn parse_git_status_kind(x: u8, y: u8) -> Option<GitStatusKind> {
    if x == b'?' && y == b'?' {
        return Some(GitStatusKind::Untracked);
    }
    if x == b'!' && y == b'!' {
        return Some(GitStatusKind::Ignored);
    }
    if x == b'U' || y == b'U' || (x == b'A' && y == b'A') || (x == b'D' && y == b'D') {
        return Some(GitStatusKind::Conflicted);
    }
    if x == b'R' || y == b'R' {
        return Some(GitStatusKind::Renamed);
    }
    if x == b'A' || y == b'A' {
        return Some(GitStatusKind::Added);
    }
    if x == b'D' || y == b'D' {
        return Some(GitStatusKind::Deleted);
    }
    if x == b'M' || y == b'M' || x == b'T' || y == b'T' {
        return Some(GitStatusKind::Modified);
    }
    None
}

fn mark_parent_dirs(
    statuses: &mut HashMap<PathBuf, GitChange>,
    root: &Path,
    path: &Path,
    added: usize,
    deleted: usize,
) {
    let mut current = path.parent();
    while let Some(dir) = current {
        if !dir.starts_with(root) {
            break;
        }
        let entry = statuses.entry(dir.to_path_buf()).or_insert(GitChange {
            added: 0,
            deleted: 0,
            kind: Some(GitStatusKind::Modified),
        });
        entry.added += added;
        entry.deleted += deleted;
        if entry.kind.is_none() {
            entry.kind = Some(GitStatusKind::Modified);
        }
        if dir == root {
            break;
        }
        current = dir.parent();
    }
}

fn parse_numstat(output: &[u8], root: &Path, out: &mut HashMap<PathBuf, (usize, usize)>) {
    for line in String::from_utf8_lossy(output).lines() {
        let mut parts = line.splitn(3, '\t');
        let Some(a) = parts.next() else {
            continue;
        };
        let Some(d) = parts.next() else {
            continue;
        };
        let Some(path) = parts.next() else {
            continue;
        };
        let added = a.parse::<usize>().unwrap_or(0);
        let deleted = d.parse::<usize>().unwrap_or(0);
        let path = if let Some((_, newp)) = path.split_once(" => ") {
            newp.trim_end_matches('}').to_string()
        } else {
            path.to_string()
        };
        let abs = root.join(path);
        let e = out.entry(abs).or_insert((0, 0));
        e.0 += added;
        e.1 += deleted;
    }
}

pub async fn read_git_statuses(root: &Path) -> HashMap<PathBuf, GitChange> {
    let output = smol::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("status")
        .arg("--porcelain=v1")
        .arg("-z")
        .arg("--untracked-files=normal")
        .arg("--ignored=no")
        .output()
        .await;

    let Ok(output) = output else {
        return HashMap::new();
    };
    if !output.status.success() {
        return HashMap::new();
    }

    let mut numstats: HashMap<PathBuf, (usize, usize)> = HashMap::new();
    if let Ok(diff) = smol::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("diff")
        .arg("--numstat")
        .output()
        .await
    {
        if diff.status.success() {
            parse_numstat(&diff.stdout, root, &mut numstats);
        }
    }
    if let Ok(diff) = smol::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("diff")
        .arg("--cached")
        .arg("--numstat")
        .output()
        .await
    {
        if diff.status.success() {
            parse_numstat(&diff.stdout, root, &mut numstats);
        }
    }

    let mut statuses: HashMap<PathBuf, GitChange> = HashMap::new();
    let mut parts = output.stdout.split(|b| *b == 0).filter(|p| !p.is_empty());
    while let Some(entry) = parts.next() {
        if entry.len() < 4 {
            continue;
        }
        let x = entry[0];
        let y = entry[1];
        let path_bytes = &entry[3..];
        let rel = PathBuf::from(String::from_utf8_lossy(path_bytes).to_string());
        let abs = root.join(&rel);
        if let Some(kind) = parse_git_status_kind(x, y) {
            let (mut added, deleted) = numstats.get(&abs).copied().unwrap_or((0, 0));

            if kind == GitStatusKind::Untracked && added == 0 && deleted == 0 {
                if let Ok(content) = smol::fs::read_to_string(&abs).await {
                    added = content.lines().count();
                }
            }

            mark_parent_dirs(&mut statuses, root, &abs, added, deleted);
            let entry = statuses.entry(abs).or_insert(GitChange {
                added: 0,
                deleted: 0,
                kind: Some(kind),
            });
            entry.kind = Some(kind);
            entry.added += added;
            entry.deleted += deleted;
        }

        if x == b'R' || x == b'C' {
            let _orig = parts.next();
        }
    }

    statuses
}

pub async fn refresh_git_statuses(roots: Vec<PathBuf>) -> HashMap<PathBuf, GitChange> {
    let mut all = HashMap::new();
    for root in roots {
        let statuses = read_git_statuses(&root).await;
        all.extend(statuses);
    }
    all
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
    RefreshGitStatus,
}

#[derive(Clone, Debug, PartialEq)]
struct ContextMenuState {
    item_index: usize,
    path: PathBuf,
    root_path: PathBuf,
    is_file: bool,
    is_root: bool,
    is_opened: bool,
    x: f64,
    y: f64,
}

#[derive(Clone, Debug, PartialEq)]
enum NamePromptKind {
    NewFile {
        parent: PathBuf,
        root_path: PathBuf,
    },
    NewFolder {
        parent: PathBuf,
        root_path: PathBuf,
    },
    Rename {
        path: PathBuf,
        root_path: PathBuf,
        is_file: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct NamePromptState {
    kind: NamePromptKind,
    value: String,
}

#[derive(Clone, PartialEq)]
pub struct FileExplorer;

impl Component for FileExplorer {
    fn render(&self) -> impl IntoElement {
        let mut radio_app_state = use_radio::<AppState, Channel>(Channel::FileExplorer);
        let app_state = radio_app_state.read();
        let focus_id = app_state.file_explorer.focus_id;
        let mut focused_item_index = use_state(|| 0);
        let mut context_menu = use_state::<Option<ContextMenuState>>(|| None);
        let mut name_prompt = use_state::<Option<NamePromptState>>(|| None);
        let prompt_value = use_state(String::new);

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

                    let mut should_refresh_git = false;
                    match task {
                        TreeTask::OpenFolder {
                            folder_path,
                            root_path,
                        } => {
                            let transport = radio_app_state.read().default_transport.clone();
                            if let Ok(items) = read_folder_as_items(&folder_path, &transport).await
                            {
                                let mut app_state = radio_app_state.write();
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
                            should_refresh_git = true;
                        }
                        TreeTask::CloseFolder {
                            folder_path,
                            root_path,
                        } => {
                            let mut app_state = radio_app_state.write();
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
                            should_refresh_git = true;
                        }
                        TreeTask::RemoveFolder { root_path } => {
                            let mut app_state = radio_app_state.write();
                            app_state.file_explorer.remove_folder(&root_path);
                            should_refresh_git = true;
                        }
                        TreeTask::RefreshGitStatus => {
                            should_refresh_git = true;
                        }
                    }

                    if should_refresh_git {
                        let roots = radio_app_state
                            .read()
                            .file_explorer
                            .folders
                            .iter()
                            .map(|f| f.path().clone())
                            .collect::<Vec<_>>();
                        let statuses = refresh_git_statuses(roots).await;
                        radio_app_state
                            .write()
                            .file_explorer
                            .set_git_statuses(statuses);
                    }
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

        let open_dialog = {
            let channel = channel.clone();
            move |_| {
                let channel = channel.clone();
                spawn(async move {
                    let folder = rfd::AsyncFileDialog::new().pick_folder().await;
                    if let Some(folder) = folder {
                        let transport = radio_app_state.read().default_transport.clone();
                        let path = folder.path().to_owned();
                        let items = read_folder_as_items(&path, &transport)
                            .await
                            .unwrap_or_default();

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
                        drop(app_state);
                        let _ = channel.unbounded_send((TreeTask::RefreshGitStatus, 0));
                    }
                });
            }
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
        let mut main = if items.is_empty() {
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
                    {
                        let channel_for_list = channel.clone();
                        VirtualScrollView::new_with_data(
                            (items, focused_item_index, radio_app_state, context_menu),
                            move |item: VirtualItem, b| {
                                file_explorer_item_builder(item.index, channel_for_list.clone(), b)
                            },
                        )
                    }
                    .length(length)
                    .item_size(25.)
                    .scroll_with_arrows(false),
                )
        };

        if let Some(menu) = context_menu.read().clone() {
            let target_parent = if menu.is_file {
                menu.path.parent().unwrap_or(&menu.root_path).to_path_buf()
            } else {
                menu.path.clone()
            };
            let menu_root = menu.root_path.clone();
            let menu_path = menu.path.clone();
            let is_file = menu.is_file;
            let is_root = menu.is_root;

            let mut menu_col = rect()
                .background((22, 27, 34))
                .border(Border::new().width(1.).fill((48, 54, 61)))
                .corner_radius(8.)
                .padding((6., 4.))
                .width(Size::px(220.))
                .spacing(2.);
            let make_action = |text: &str| {
                rect()
                    .padding((6., 8.))
                    .corner_radius(6.)
                    .background(Color::TRANSPARENT)
                    .child(label().font_size(13.0).text(text.to_string()))
            };

            // New File / New Folder
            {
                let mut cm = context_menu;
                let mut np = name_prompt;
                let mut pv = prompt_value;
                let parent = target_parent.clone();
                let root = menu_root.clone();
                menu_col = menu_col.child(make_action("New File").on_pointer_down(
                    move |e: Event<PointerEventData>| {
                        e.stop_propagation();
                        e.prevent_default();
                        cm.set(None);
                        pv.set("untitled.txt".to_string());
                        np.set(Some(NamePromptState {
                            kind: NamePromptKind::NewFile {
                                parent: parent.clone(),
                                root_path: root.clone(),
                            },
                            value: "untitled.txt".to_string(),
                        }));
                    },
                ));
                let mut cm = context_menu;
                let mut np = name_prompt;
                let mut pv = prompt_value;
                let parent = target_parent.clone();
                let root = menu_root.clone();
                menu_col = menu_col.child(make_action("New Folder").on_pointer_down(
                    move |e: Event<PointerEventData>| {
                        e.stop_propagation();
                        e.prevent_default();
                        cm.set(None);
                        pv.set("new-folder".to_string());
                        np.set(Some(NamePromptState {
                            kind: NamePromptKind::NewFolder {
                                parent: parent.clone(),
                                root_path: root.clone(),
                            },
                            value: "new-folder".to_string(),
                        }));
                    },
                ));
            }
            // Rename
            {
                let mut cm = context_menu;
                let mut np = name_prompt;
                let mut pv = prompt_value;
                let path = menu_path.clone();
                let root = menu_root.clone();
                let default_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                menu_col = menu_col.child(make_action("Rename").on_pointer_down(
                    move |e: Event<PointerEventData>| {
                        e.stop_propagation();
                        e.prevent_default();
                        cm.set(None);
                        pv.set(default_name.clone());
                        np.set(Some(NamePromptState {
                            kind: NamePromptKind::Rename {
                                path: path.clone(),
                                root_path: root.clone(),
                                is_file,
                            },
                            value: default_name.clone(),
                        }));
                    },
                ));
            }
            // Delete
            if !is_root {
                let mut cm = context_menu;
                let channel = channel.clone();
                let path = menu_path.clone();
                let root = menu_root.clone();
                let transport = radio_app_state.read().default_transport.clone();
                menu_col = menu_col.child(make_action("Delete").on_pointer_press(
                    move |e: Event<PointerEventData>| {
                        e.stop_propagation();
                        e.prevent_default();
                        cm.set(None);
                        let channel = channel.clone();
                        let path = path.clone();
                        let root = root.clone();
                        let transport = transport.clone();
                        spawn(async move {
                            let result = if is_file {
                                transport.remove_file(&path).await
                            } else {
                                transport.remove_dir_all(&path).await
                            };
                            if let Err(err) = result {
                                tracing::info!("Failed to delete {path:?}: {err}");
                            }
                            let parent = path.parent().unwrap_or(&root).to_path_buf();
                            let _ = channel.unbounded_send((
                                TreeTask::OpenFolder {
                                    folder_path: parent,
                                    root_path: root.clone(),
                                },
                                0,
                            ));
                            let _ = channel.unbounded_send((TreeTask::RefreshGitStatus, 0));
                        });
                    },
                ));
            }
            // Copy Path
            {
                let mut cm = context_menu;
                let path = menu_path.clone();
                menu_col = menu_col.child(make_action("Copy Path").on_pointer_press(
                    move |e: Event<PointerEventData>| {
                        e.stop_propagation();
                        e.prevent_default();
                        cm.set(None);
                        let _ = std::process::Command::new("wl-copy")
                            .arg(path.to_string_lossy().to_string())
                            .spawn()
                            .or_else(|_| {
                                std::process::Command::new("xclip")
                                    .args(["-selection", "clipboard"])
                                    .arg(path.to_string_lossy().to_string())
                                    .spawn()
                            });
                    },
                ));
            }
            // Reveal
            {
                let mut cm = context_menu;
                let path = menu_path.clone();
                menu_col = menu_col.child(make_action("Reveal in File Manager").on_pointer_press(
                    move |e: Event<PointerEventData>| {
                        e.stop_propagation();
                        e.prevent_default();
                        cm.set(None);
                        let target = if is_file {
                            path.parent().unwrap_or(&path).to_path_buf()
                        } else {
                            path.clone()
                        };
                        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
                    },
                ));
            }
            // Refresh
            {
                let mut cm = context_menu;
                let channel = channel.clone();
                menu_col = menu_col.child(make_action("Refresh").on_pointer_down(
                    move |e: Event<PointerEventData>| {
                        e.stop_propagation();
                        e.prevent_default();
                        cm.set(None);
                        let _ = channel.unbounded_send((TreeTask::RefreshGitStatus, 0));
                    },
                ));
            }
            // Remove root
            if is_root {
                let mut cm = context_menu;
                let channel = channel.clone();
                let root = menu_root.clone();
                menu_col =
                    menu_col.child(make_action("Remove Folder from Workspace").on_pointer_down(
                        move |e: Event<PointerEventData>| {
                            e.stop_propagation();
                            e.prevent_default();
                            cm.set(None);
                            let _ = channel.unbounded_send((
                                TreeTask::RemoveFolder {
                                    root_path: root.clone(),
                                },
                                0,
                            ));
                        },
                    ));
            }

            let close_menu = move |_: Event<PointerEventData>| {
                context_menu.set(None);
            };
            main = rect().expanded().child(main).child(
                rect()
                    .width(Size::fill())
                    .height(Size::window_percent(100.))
                    .position(Position::new_global())
                    .layer(Layer::Overlay)
                    .on_pointer_down(close_menu)
                    .child(
                        rect()
                            .position(Position::new_global())
                            .margin((menu.y as f32, 0., 0., menu.x as f32))
                            .on_pointer_down(|e: Event<PointerEventData>| {
                                e.stop_propagation();
                            })
                            .child(menu_col),
                    ),
            );
        }

        if let Some(prompt) = name_prompt.read().clone() {
            let title = match &prompt.kind {
                NamePromptKind::NewFile { .. } => "New File",
                NamePromptKind::NewFolder { .. } => "New Folder",
                NamePromptKind::Rename { .. } => "Rename",
            };
            let kind = prompt.kind.clone();
            let channel2 = channel.clone();
            let transport = radio_app_state.read().default_transport.clone();
            let mut np = name_prompt;
            let mut cm = context_menu;
            let on_submit = move |value: String| {
                let name = value.trim().to_string();
                if name.is_empty() {
                    np.set(None);
                    return;
                }
                let kind = kind.clone();
                let channel = channel2.clone();
                let transport = transport.clone();
                np.set(None);
                cm.set(None);
                spawn(async move {
                    match kind {
                        NamePromptKind::NewFile { parent, root_path } => {
                            let new_path = parent.join(&name);
                            if let Err(err) = transport.create_file(&new_path).await {
                                tracing::info!("Failed to create file {new_path:?}: {err}");
                            }
                            let _ = channel.unbounded_send((
                                TreeTask::OpenFolder {
                                    folder_path: parent,
                                    root_path: root_path.clone(),
                                },
                                0,
                            ));
                            let _ = channel.unbounded_send((
                                TreeTask::OpenFile {
                                    file_path: new_path,
                                    root_path,
                                },
                                0,
                            ));
                        }
                        NamePromptKind::NewFolder { parent, root_path } => {
                            let new_path = parent.join(&name);
                            if let Err(err) = transport.create_dir_all(&new_path).await {
                                tracing::info!("Failed to create folder {new_path:?}: {err}");
                            }
                            let _ = channel.unbounded_send((
                                TreeTask::OpenFolder {
                                    folder_path: parent,
                                    root_path: root_path.clone(),
                                },
                                0,
                            ));
                            let _ = channel.unbounded_send((
                                TreeTask::OpenFolder {
                                    folder_path: new_path,
                                    root_path,
                                },
                                0,
                            ));
                        }
                        NamePromptKind::Rename {
                            path, root_path, ..
                        } => {
                            let Some(parent) = path.parent() else {
                                return;
                            };
                            let new_path = parent.join(&name);
                            if let Err(err) = transport.rename(&path, &new_path).await {
                                tracing::info!("Failed to rename {path:?} to {new_path:?}: {err}");
                            }
                            let _ = channel.unbounded_send((
                                TreeTask::OpenFolder {
                                    folder_path: parent.to_path_buf(),
                                    root_path,
                                },
                                0,
                            ));
                        }
                    }
                });
            };
            let on_cancel = move |_: Event<PointerEventData>| {
                name_prompt.set(None);
            };
            main = rect().expanded().child(main).child(
                rect()
                    .width(Size::fill())
                    .height(Size::window_percent(100.))
                    .position(Position::new_global())
                    .layer(Layer::Overlay)
                    .on_pointer_down(on_cancel)
                    .child(
                        rect()
                            .position(Position::new_global())
                            .margin((120., 0., 0., 220.))
                            .on_pointer_down(|e: Event<PointerEventData>| e.stop_propagation())
                            .child(
                                rect()
                                    .background((13, 17, 23))
                                    .border(Border::new().width(1.).fill((48, 54, 61)))
                                    .corner_radius(10.)
                                    .padding((10., 10.))
                                    .width(Size::px(420.))
                                    .spacing(8.)
                                    .child(label().text(title.to_string()))
                                    .child(
                                        Input::new(prompt_value)
                                            .width(Size::fill())
                                            .auto_focus(true)
                                            .placeholder("Name...")
                                            .on_submit(on_submit),
                                    ),
                            ),
                    ),
            );
        }

        main
    }
}

fn file_explorer_item_builder(
    index: usize,
    channel: UnboundedSender<(TreeTask, usize)>,
    (items, focused_item, radio_app_state, context_menu): &(
        Vec<FlatItem>,
        State<usize>,
        RadioAppState,
        State<Option<ContextMenuState>>,
    ),
) -> Element {
    let item: &FlatItem = &items[index];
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
    let (icon_svg, git_status) = {
        let app_state = radio_app_state.read();
        let icon = if item.is_file {
            app_state.file_icons.get_file(&item.path).svg.clone()
        } else {
            app_state.file_icons.get_folder(item.is_opened).svg.clone()
        };
        let status = app_state.file_explorer.git_status_for(&item.path);
        (icon, status)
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
        let mut context_menu = *context_menu;
        let mut focused_item_state = *focused_item;
        let item_for_menu = item.clone();
        move |e: Event<PointerEventData>| {
            if e.button() == Some(MouseButton::Right) {
                e.stop_propagation();
                e.prevent_default();
                focused_item_state.set(index);
                let pos = e.global_location();
                context_menu.set(Some(ContextMenuState {
                    item_index: index,
                    path: item_for_menu.path.clone(),
                    root_path: item_for_menu.root_path.clone(),
                    is_file: item_for_menu.is_file,
                    is_root: is_root_folder,
                    is_opened: item_for_menu.is_opened,
                    x: pos.x,
                    y: pos.y,
                }));
            }
        }
    };

    let name_color = if is_focused {
        None
    } else {
        git_status.and_then(|s| s.kind).map(|k| {
            let (r, g, b) = k.color();
            Color::from_rgb(r, g, b)
        })
    };

    let mut row = rect()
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
        .child({
            let mut l = label()
                .max_lines(1)
                .text_overflow(TextOverflow::Ellipsis)
                .text(name.clone());
            if let Some(color) = name_color {
                l = l.color(color);
            }
            l
        });

    if let Some(status) = git_status {
        let mut counts = rect()
            .width(Size::fill())
            .horizontal()
            .main_align(Alignment::End)
            .cross_align(Alignment::Center)
            .spacing(4.)
            .padding(Gaps::new(0., 8., 0., 0.));
        if status.added > 0 {
            counts = counts.child(
                label()
                    .font_size(11.0)
                    .color(Color::from_rgb(126, 231, 135))
                    .text(format!("+{}", status.added)),
            );
        }
        if status.deleted > 0 {
            counts = counts.child(
                label()
                    .font_size(11.0)
                    .color(Color::from_rgb(248, 81, 73))
                    .text(format!("-{}", status.deleted)),
            );
        }
        if status.added == 0 && status.deleted == 0 {
            if let Some(kind) = status.kind {
                let (r, g, b) = kind.color();
                let fallback = match kind {
                    GitStatusKind::Modified => "●",
                    GitStatusKind::Added => "+",
                    GitStatusKind::Deleted => "-",
                    GitStatusKind::Renamed => "R",
                    GitStatusKind::Untracked => "+",
                    GitStatusKind::Conflicted => "!",
                    GitStatusKind::Ignored => "·",
                };
                counts = counts.child(
                    label()
                        .font_size(11.0)
                        .color(Color::from_rgb(r, g, b))
                        .text(fallback.to_string()),
                );
            }
        }
        row = row.child(counts);
    }

    let explorer_item = FileExplorerItem {
        depth: item.depth,
        radio_app_state: *radio_app_state,
        on_press: on_press.into(),
        on_secondary_down: Some(EventHandler::from(on_secondary_down)),
        is_focused,
        git_status,
        children: row.into(),
    }
    .into_element();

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
    pub git_status: Option<GitChange>,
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
