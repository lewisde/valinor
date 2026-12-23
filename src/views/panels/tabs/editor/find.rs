use std::path::PathBuf;

use freya::prelude::*;
use freya::text_edit::TextEditor;
use regex::RegexBuilder;

use crate::{
    components::Overlay,
    state::{
        AppStateUtils, Channel, CommandRunContext, EditorCommand, EditorView, RadioAppState, TabId,
        command_matches,
    },
};

use super::{EditorTab, utils::AppStateEditorUtils};

/// Byte ranges of every occurrence of `query` in `text`.
pub fn find_match_byte_ranges(
    text: &str,
    query: &str,
    case_sensitive: bool,
) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    let Ok(regex) = RegexBuilder::new(&regex::escape(query))
        .case_insensitive(!case_sensitive)
        .build()
    else {
        return Vec::new();
    };
    regex
        .find_iter(text)
        .map(|m| (m.start(), m.end()))
        .collect()
}

/// Select a byte range in an editor tab.
fn select_range(radio: RadioAppState, tab_id: TabId, range: (usize, usize)) {
    let mut radio = radio;
    let mut app_state = radio.write_channel(Channel::follow_tab(tab_id));
    let Some(tab) = app_state.editor_tab_mut(tab_id) else {
        return;
    };
    let (start, end) = {
        let rope = &tab.data.rope;
        let start = rope.char_to_utf16_cu(rope.byte_to_char(range.0));
        let end = rope.char_to_utf16_cu(rope.byte_to_char(range.1));
        (start, end)
    };
    let selection = tab.data.selection_mut();
    selection.set_as_cursor();
    selection.move_to(start);
    selection.set_as_range();
    selection.move_to(end);
}

#[derive(PartialEq)]
pub struct FindBar {
    pub radio_app_state: RadioAppState,
}

impl Component for FindBar {
    fn render(&self) -> impl IntoElement {
        let radio = self.radio_app_state;
        let value = use_state(String::new);
        let mut case_sensitive = use_state(|| false);
        let mut index = use_state(|| 0usize);

        let tab_id = radio.get_active_tab();
        let text = tab_id.and_then(|tab_id| {
            radio
                .read()
                .editor_tab(tab_id)
                .map(|tab| tab.data.rope.to_string())
        });
        let matches = match &text {
            Some(text) => find_match_byte_ranges(text, &value.read(), *case_sensitive.read()),
            None => Vec::new(),
        };
        let count = matches.len();
        let matches_for_effect = matches.clone();

        // Re-select the first match whenever the query changes.
        use_side_effect(move || {
            let _ = value.read();
            let _ = case_sensitive.read();
            let mut index = index;
            index.set(0);
            if let (Some(tab_id), Some(range)) = (tab_id, matches_for_effect.first()) {
                select_range(radio, tab_id, *range);
            }
        });

        let select = move |offset: isize| {
            if count == 0 {
                return;
            }
            let next = (*index.read() as isize + offset).rem_euclid(count as isize) as usize;
            index.set(next);
            if let (Some(tab_id), Some(range)) = (tab_id, matches.get(next)) {
                select_range(radio, tab_id, *range);
            }
        };

        let mut select_submit = select.clone();
        let mut select_shift_enter = select.clone();
        let mut select_prev_button = select.clone();
        let mut select_next_button = select;
        let toggle_case = move |_: Event<PressEventData>| {
            case_sensitive.set(!*case_sensitive.read());
        };

        Overlay::new().child(
            rect()
                .spacing(6.)
                .child(
                    Input::new(value)
                        .width(Size::fill())
                        .auto_focus(true)
                        .inner_margin(10.)
                        .placeholder("Find in file...")
                        .on_submit(move |_: String| select_submit(1))
                        .on_pre_key_down(move |e: Event<KeyboardEventData>| match e.code {
                            Code::Enter if e.modifiers.contains(Modifiers::SHIFT) => {
                                e.prevent_default();
                                select_shift_enter(-1);
                                true
                            }
                            Code::Enter | Code::Escape => true,
                            _ => {
                                e.stop_propagation();
                                e.prevent_default();
                                true
                            }
                        }),
                )
                .child(
                    rect()
                        .horizontal()
                        .cross_align(Alignment::Center)
                        .spacing(6.)
                        .child(rect().width(Size::flex(1.)).child(if tab_id.is_none() {
                            "No editor tab is active".to_string()
                        } else if count == 0 {
                            "No matches".to_string()
                        } else {
                            format!("{} / {count}", *index.read() + 1)
                        }))
                        .child(
                            Button::new()
                                .flat()
                                .compact()
                                .on_press(toggle_case)
                                .child(if *case_sensitive.read() { "Aa" } else { "aa" }),
                        )
                        .child(
                            Button::new()
                                .flat()
                                .compact()
                                .on_press(move |_: Event<PressEventData>| select_prev_button(-1))
                                .child("Previous"),
                        )
                        .child(
                            Button::new()
                                .flat()
                                .compact()
                                .on_press(move |_: Event<PressEventData>| select_next_button(1))
                                .child("Next"),
                        ),
                ),
        )
    }
}

#[derive(PartialEq)]
pub struct GoToLineBar {
    pub radio_app_state: RadioAppState,
}

impl Component for GoToLineBar {
    fn render(&self) -> impl IntoElement {
        let radio = self.radio_app_state;
        let value = use_state(String::new);

        let on_submit = move |text: String| {
            let Ok(line) = text.trim().parse::<usize>() else {
                return;
            };
            let mut radio = radio;
            let Some(tab_id) = radio.get_active_tab() else {
                return;
            };
            let focus_id = {
                let mut app_state = radio.write_channel(Channel::follow_tab(tab_id));
                let Some(tab) = app_state.editor_tab_mut(tab_id) else {
                    return;
                };
                let line = line
                    .saturating_sub(1)
                    .min(tab.data.rope.len_lines().saturating_sub(1));
                let char_pos = tab.data.rope.line_to_char(line);
                let utf16_pos = tab.data.rope.char_to_utf16_cu(char_pos);
                let selection = tab.data.selection_mut();
                selection.set_as_cursor();
                selection.move_to(utf16_pos);
                tab.focus_id
            };
            radio.write_channel(Channel::Global).focus_previous_view();
            focus_id.request_focus();
        };

        Overlay::new().child(
            rect().spacing(6.).child(
                Input::new(value)
                    .width(Size::fill())
                    .auto_focus(true)
                    .inner_margin(10.)
                    .placeholder("Go to line...")
                    .on_submit(on_submit)
                    .on_pre_key_down(|e: Event<KeyboardEventData>| match e.code {
                        Code::Enter | Code::Escape => true,
                        _ => {
                            e.stop_propagation();
                            e.prevent_default();
                            true
                        }
                    }),
            ),
        )
    }
}

#[derive(Clone, PartialEq)]
struct FileMatch {
    path: PathBuf,
    line: usize,
    text: String,
}

fn search_files(folders: &[PathBuf], query: &str, limit: usize) -> Vec<FileMatch> {
    const MAX_FILE_SIZE: u64 = 2 * 1024 * 1024;
    let needle = query.to_lowercase();
    let mut found = Vec::new();

    for folder in folders {
        let walker = ignore::WalkBuilder::new(folder).build();
        for entry in walker.flatten() {
            if found.len() >= limit {
                return found;
            }
            if !entry
                .file_type()
                .is_some_and(|file_type| file_type.is_file())
            {
                continue;
            }
            let path = entry.path();
            let Ok(metadata) = std::fs::metadata(path) else {
                continue;
            };
            if metadata.len() > MAX_FILE_SIZE {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(path) else {
                continue;
            };
            for (line_index, line) in content.lines().enumerate() {
                if found.len() >= limit {
                    return found;
                }
                if line.to_lowercase().contains(&needle) {
                    let text = line.trim();
                    let text = if text.len() > 160 {
                        format!("{}…", text.chars().take(160).collect::<String>())
                    } else {
                        text.to_string()
                    };
                    found.push(FileMatch {
                        path: path.to_path_buf(),
                        line: line_index + 1,
                        text,
                    });
                }
            }
        }
    }
    found
}

#[derive(PartialEq)]
pub struct FindInFiles {
    pub radio_app_state: RadioAppState,
}

impl Component for FindInFiles {
    fn render(&self) -> impl IntoElement {
        let radio = self.radio_app_state;
        let value = use_state(String::new);
        let results = use_state(Vec::<FileMatch>::new);
        let mut results_writer = results;

        let on_submit = move |query: String| {
            let query = query.trim().to_string();
            if query.is_empty() {
                results_writer.set(Vec::new());
                return;
            }
            let folders: Vec<PathBuf> = radio
                .read()
                .file_explorer
                .folders
                .iter()
                .map(|item| item.path().clone())
                .collect();
            if folders.is_empty() {
                results_writer.set(Vec::new());
                return;
            }
            spawn(async move {
                let matches = smol::unblock(move || search_files(&folders, &query, 500)).await;
                results_writer.set(matches);
            });
        };

        let matches = results.read().clone();
        let count = matches.len();
        let list_height = ((count as f32) * 24.).clamp(24., 380.);

        Overlay::new().child(
            rect()
                .spacing(6.)
                .child(
                    Input::new(value)
                        .width(Size::fill())
                        .auto_focus(true)
                        .inner_margin(10.)
                        .placeholder("Find in files... (Enter to search)")
                        .on_submit(on_submit)
                        .on_pre_key_down(|e: Event<KeyboardEventData>| match e.code {
                            Code::Enter | Code::Escape => true,
                            _ => {
                                e.stop_propagation();
                                e.prevent_default();
                                true
                            }
                        }),
                )
                .child(format!(
                    "{count} match{}",
                    if count == 1 { "" } else { "es" }
                ))
                .child(if count == 0 {
                    rect().into_element()
                } else {
                    rect()
                        .height(Size::px(list_height))
                        .child(
                            VirtualScrollView::new_with_data(
                                (matches, radio),
                                find_in_files_item_builder,
                            )
                            .length(count)
                            .item_size(24.)
                            .scroll_with_arrows(false),
                        )
                        .into_element()
                }),
        )
    }
}

fn find_in_files_item_builder(
    index: usize,
    (matches, radio_app_state): &(Vec<FileMatch>, RadioAppState),
) -> Element {
    let file_match = matches[index].clone();
    let mut radio = *radio_app_state;

    let on_press = {
        let file_match = file_match.clone();
        move |_: Event<PressEventData>| {
            let transport = radio.read().default_transport.clone();
            let mut app_state = radio.write_channel(Channel::Global);
            EditorTab::open_with_line(
                radio,
                &mut app_state,
                file_match.path.clone(),
                transport.as_read(),
                Some(file_match.line),
            );
        }
    };

    rect()
        .width(Size::fill())
        .height(Size::px(24.))
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(6.)
        .padding((0., 4.))
        .on_press(on_press)
        .child(
            label()
                .max_lines(1)
                .text_overflow(TextOverflow::Ellipsis)
                .text(format!("{}:{}", file_match.path.display(), file_match.line)),
        )
        .child(
            label()
                .color((125, 133, 144))
                .max_lines(1)
                .text_overflow(TextOverflow::Ellipsis)
                .text(file_match.text),
        )
        .into_element()
}

#[derive(Clone)]
pub struct FindCommand(pub RadioAppState);

impl FindCommand {
    pub fn id() -> &'static str {
        "find-in-file"
    }
}

impl EditorCommand for FindCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Find in File"
    }

    fn run(&self, ctx: &mut CommandRunContext) {
        let mut radio = self.0;
        radio
            .write_channel(Channel::Global)
            .focus_view(EditorView::Find);
        ctx.focus_previous_view = false;
    }
}

#[derive(Clone)]
pub struct FindInFilesCommand(pub RadioAppState);

impl FindInFilesCommand {
    pub fn id() -> &'static str {
        "find-in-files"
    }
}

impl EditorCommand for FindInFilesCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Find in Files"
    }

    fn run(&self, ctx: &mut CommandRunContext) {
        let mut radio = self.0;
        radio
            .write_channel(Channel::Global)
            .focus_view(EditorView::FindInFiles);
        ctx.focus_previous_view = false;
    }
}

#[derive(Clone)]
pub struct GoToLineCommand(pub RadioAppState);

impl GoToLineCommand {
    pub fn id() -> &'static str {
        "go-to-line"
    }
}

impl EditorCommand for GoToLineCommand {
    fn matches(&self, input: &str) -> bool {
        command_matches(self.text(), input)
    }

    fn id(&self) -> &str {
        Self::id()
    }

    fn text(&self) -> &str {
        "Go to Line"
    }

    fn run(&self, ctx: &mut CommandRunContext) {
        let mut radio = self.0;
        radio
            .write_channel(Channel::Global)
            .focus_view(EditorView::GoToLine);
        ctx.focus_previous_view = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_all_occurrences_case_insensitively_by_default() {
        let text = "fn main() {}\nfn other() {}\n";
        assert_eq!(
            find_match_byte_ranges(text, "FN", false),
            vec![(0, 2), (13, 15)]
        );
    }

    #[test]
    fn honours_case_sensitivity() {
        let text = "Foo foo FOO";
        assert_eq!(find_match_byte_ranges(text, "foo", true), vec![(4, 7)]);
        assert_eq!(
            find_match_byte_ranges(text, "foo", false),
            vec![(0, 3), (4, 7), (8, 11)]
        );
    }

    #[test]
    fn treats_the_query_as_literal_text() {
        let text = "a.b axb a.b";
        assert_eq!(
            find_match_byte_ranges(text, "a.b", true),
            vec![(0, 3), (8, 11)]
        );
    }

    #[test]
    fn empty_query_matches_nothing() {
        assert!(find_match_byte_ranges("anything", "", false).is_empty());
    }
}
