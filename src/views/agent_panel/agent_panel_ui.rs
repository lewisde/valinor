use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use freya::prelude::*;
use freya::radio::use_radio;

use crate::llm::{AiSettings, ChatMessage, Client, SseEvent};
use crate::state::{AgentRole, AgentRunState, AppState, Channel, EditProposalStatus};

#[derive(Clone, PartialEq)]
pub struct AgentPanel;

impl Component for AgentPanel {
    fn render(&self) -> impl IntoElement {
        let radio = use_radio::<AppState, Channel>(Channel::Global);
        let (messages, run_state, ai_enabled, model, endpoint, proposals) = {
            let app = radio.read();
            (
                app.agent_chat.messages.clone(),
                app.agent_chat.run_state.clone(),
                app.settings.ai.enabled,
                app.settings
                    .ai
                    .chat_model
                    .clone()
                    .or_else(|| app.settings.ai.completion_model.clone())
                    .unwrap_or_else(|| "(default)".to_string()),
                app.settings.ai.endpoint().to_string(),
                app.agent_chat.proposals.clone(),
            )
        };

        let input_state = use_state(String::new);
        let mut scroll_controller = use_scroll_controller(|| ScrollConfig {
            default_vertical_position: ScrollPosition::End,
            ..Default::default()
        });
        let mut last_msg_key = use_state(|| (0usize, 0usize));
        let mut follow_bottom = use_state(|| true);
        let mut last_content_height = use_state(|| 0.0f32);
        let msg_key = (
            messages.len(),
            messages.last().map(|m| m.content.len()).unwrap_or(0),
        );

        // Subscribe so this component rerenders on scroll/bounds updates too.
        let _ = <(i32, i32)>::from(scroll_controller);
        let _ = *scroll_controller.bounds.read();

        // Sticky autoscroll:
        // - follow when user was already at bottom
        // - don't yank the view if user scrolled up
        // scroll_to(End) is clamped to current bounds; when content grows, bounds may
        // update later. Re-apply End on content-height changes while following.
        use_side_effect(move || {
            let (_, y) = <(i32, i32)>::from(scroll_controller);
            let bounds = *scroll_controller.bounds.read();
            let (content_h, near_bottom) = bounds
                .map(|(content, viewport)| {
                    let min_scroll = -((content.height - viewport.height).max(0.0)).round() as i32;
                    let near = y == i32::MIN || y <= min_scroll + 80;
                    (content.height, near)
                })
                .unwrap_or((0.0, true));

            let last = *last_msg_key.peek();
            let msg_changed = last != msg_key;
            let prev_h = *last_content_height.peek();
            let height_changed = (content_h - prev_h).abs() > 0.5;

            if msg_changed {
                let should_follow = *follow_bottom.peek() || near_bottom;
                if last != msg_key {
                    last_msg_key.set(msg_key);
                }
                if *follow_bottom.peek() != should_follow {
                    follow_bottom.set(should_follow);
                }
                if should_follow {
                    scroll_controller.scroll_to(ScrollPosition::End, Direction::Vertical);
                }
            }

            if height_changed {
                last_content_height.set(content_h);
                if *follow_bottom.peek() {
                    scroll_controller.scroll_to(ScrollPosition::End, Direction::Vertical);
                }
                return;
            }

            if !msg_changed && *follow_bottom.peek() != near_bottom {
                // No content/layout change: this reflects user scroll intent.
                follow_bottom.set(near_bottom);
            }
        });

        let on_send = {
            let mut radio = radio;
            let mut input_state = input_state;
            move || {
                let text = input_state.read().trim().to_string();
                if text.is_empty() {
                    return;
                }
                let (settings, cancel, msgs) = {
                    let mut app = radio.write_channel(Channel::Global);
                    if app.agent_chat.run_state == AgentRunState::Running {
                        return;
                    }
                    app.agent_chat.push_user(text.clone());
                    app.agent_chat.push_assistant(String::new());
                    let cancel = app.agent_chat.begin_run();
                    let context = build_editor_context(&app);
                    let msgs = build_messages(&app.agent_chat.to_chat_messages(), context, &text);
                    (app.settings.ai.clone(), cancel, msgs)
                };
                input_state.set(String::new());

                spawn(async move {
                    let result = run_agent_chat(settings, msgs, radio, cancel.clone()).await;
                    let mut app = radio.write_channel(Channel::Global);
                    match result {
                        Ok(()) => {}
                        Err(err) if err == "cancelled" || err.contains("cancelled") => {
                            // keep partial response, just mark idle
                        }
                        Err(err) => {
                            if let Some(last) = app.agent_chat.messages.last_mut() {
                                if last.role == AgentRole::Assistant && last.content.is_empty() {
                                    last.role = AgentRole::Error;
                                    last.content = err;
                                } else {
                                    app.agent_chat.push_error(err);
                                }
                            } else {
                                app.agent_chat.push_error(err);
                            }
                        }
                    }
                    app.agent_chat.finish_run(&cancel);
                });
            }
        };

        let on_stop = {
            let mut radio = radio;
            move |_| {
                let mut app = radio.write_channel(Channel::Global);
                // Mark cancelled; the streaming loop checks this flag.
                app.agent_chat.request_cancel();
                app.agent_chat.push_status("Cancelled.".to_string());
            }
        };

        let on_clear = {
            let mut radio = radio;
            let mut input_state = input_state;
            move |_| {
                let mut app = radio.write_channel(Channel::Global);
                app.agent_chat.clear();
                input_state.set(String::new());
            }
        };

        let on_test = {
            let mut radio = radio;
            move |_| {
                let settings = radio.read().settings.ai.clone();
                {
                    let mut app = radio.write_channel(Channel::Global);
                    app.agent_chat.push_status(format!(
                        "Testing AI connection to {} ...",
                        settings.endpoint()
                    ));
                }
                spawn(async move {
                    let result = async {
                        let client = Client::new(&settings).map_err(|e| e.to_string())?;
                        let models = client.list_models().await.map_err(|e| e.to_string())?;
                        Ok::<_, String>(models)
                    }
                    .await;
                    let mut app = radio.write_channel(Channel::Global);
                    match result {
                        Ok(models) => {
                            if models.is_empty() {
                                app.agent_chat
                                    .push_status("Connected, but no models were reported.".into());
                            } else {
                                let preview = models
                                    .iter()
                                    .take(10)
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                let more = if models.len() > 10 {
                                    format!(" (+{} more)", models.len() - 10)
                                } else {
                                    String::new()
                                };
                                app.agent_chat
                                    .push_status(format!("Connected. Models: {preview}{more}"));
                            }
                        }
                        Err(err) => app
                            .agent_chat
                            .push_error(format!("Connection test failed: {err}")),
                    }
                });
            }
        };

        let on_submit = {
            let mut on_send = on_send;
            move |_: String| {
                on_send();
            }
        };

        let status = if !ai_enabled {
            format!("AI disabled (enable in Settings) | {endpoint}")
        } else if run_state == AgentRunState::Running {
            format!("Running... model={model} endpoint={endpoint}")
        } else {
            format!("Model: {model} | Endpoint: {endpoint}")
        };

        rect()
            .expanded()
            .background((13, 17, 23))
            .padding((8., 8.))
            .spacing(8.)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .child(label().font_size(14.0).text("Agent Chat"))
                    .child(
                        rect()
                            .width(Size::fill())
                            .horizontal()
                            .main_align(Alignment::End)
                            .spacing(6.)
                            .child(if run_state == AgentRunState::Running {
                                Button::new().on_press(on_stop).child("Stop").into_element()
                            } else {
                                rect().into_element()
                            })
                            .child(Button::new().on_press(on_test).child("Test"))
                            .child(Button::new().on_press(on_clear).child("Clear")),
                    ),
            )
            .child(
                label()
                    .width(Size::fill())
                    .font_size(11.0)
                    .color(Color::from_rgb(139, 148, 158))
                    .text(status),
            )
            .child(
                rect()
                    .width(Size::fill())
                    // Leave room for header/status/input/padding/spacing.
                    .height(Size::func(|ctx| Some((ctx.parent - 170.0).max(60.0))))
                    .background((18, 22, 29))
                    .corner_radius(8.)
                    .padding((6., 6.))
                    .overflow(Overflow::Clip)
                    .child(
                        ScrollView::new_controlled(scroll_controller)
                            .width(Size::fill())
                            .height(Size::fill())
                            .child(rect().width(Size::fill()).spacing(8.).children(
                                messages.into_iter().enumerate().map(|(i, msg)| {
                                    let (label_text, color) = match msg.role {
                                        AgentRole::User => ("You", Color::from_rgb(121, 192, 255)),
                                        AgentRole::Assistant => {
                                            ("Agent", Color::from_rgb(126, 231, 135))
                                        }
                                        AgentRole::Error => ("Error", Color::from_rgb(248, 81, 73)),
                                        AgentRole::Status => {
                                            ("Status", Color::from_rgb(227, 179, 65))
                                        }
                                    };
                                    let content = if msg.content.is_empty()
                                        && msg.role == AgentRole::Assistant
                                    {
                                        "…".to_string()
                                    } else {
                                        msg.content
                                    };
                                    rect()
                                        .key(i)
                                        .width(Size::fill())
                                        .background((22, 27, 34))
                                        .corner_radius(8.)
                                        .padding((8., 8.))
                                        .spacing(4.)
                                        .child(
                                            label()
                                                .width(Size::fill())
                                                .font_size(11.0)
                                                .color(color)
                                                .text(label_text),
                                        )
                                        .child(
                                            label()
                                                .width(Size::fill())
                                                .font_size(13.0)
                                                .text(content),
                                        )
                                }),
                            )),
                    ),
            )
            .children(if proposals.is_empty() {
                Vec::new()
            } else {
                vec![
                    rect()
                        .width(Size::fill())
                        .spacing(6.)
                        .children(proposals.into_iter().rev().take(3).map(|p| {
                            let mut radio_accept = radio;
                            let mut radio_reject = radio;
                            let id_accept = p.id;
                            let id_reject = p.id;
                            let status = format!("{:?}", p.status);
                            let color = match p.status {
                                EditProposalStatus::Pending => Color::from_rgb(227, 179, 65),
                                EditProposalStatus::Accepted => Color::from_rgb(126, 231, 135),
                                EditProposalStatus::Rejected => Color::from_rgb(139, 148, 158),
                                EditProposalStatus::Failed => Color::from_rgb(248, 81, 73),
                            };
                            let mut card = rect()
                                .width(Size::fill())
                                .background((30, 34, 42))
                                .corner_radius(8.)
                                .padding((8., 8.))
                                .spacing(4.)
                                .child(
                                    label()
                                        .font_size(11.0)
                                        .color(color)
                                        .text(format!("Proposal #{} - {}", p.id, status)),
                                )
                                .child(label().font_size(12.0).text(p.description))
                                .child(
                                    label()
                                        .font_size(11.0)
                                        .color(Color::from_rgb(139, 148, 158))
                                        .text(p.path),
                                );
                            if let Some(err) = p.error {
                                card = card.child(
                                    label()
                                        .font_size(11.0)
                                        .color(Color::from_rgb(248, 81, 73))
                                        .text(err),
                                );
                            }
                            if p.status == EditProposalStatus::Pending {
                                card = card.child(
                                    rect()
                                        .horizontal()
                                        .spacing(8.)
                                        .child(
                                            Button::new()
                                                .on_press(move |_| {
                                                    let mut app =
                                                        radio_accept.write_channel(Channel::Global);
                                                    apply_proposal(&mut app, id_accept);
                                                })
                                                .child("Accept"),
                                        )
                                        .child(
                                            Button::new()
                                                .on_press(move |_| {
                                                    let mut app =
                                                        radio_reject.write_channel(Channel::Global);
                                                    reject_proposal(&mut app, id_reject);
                                                })
                                                .child("Reject"),
                                        ),
                                );
                            }
                            card.into_element()
                        }))
                        .into_element(),
                ]
            })
            .child(
                rect()
                    .width(Size::fill())
                    .height(Size::px(40.))
                    .horizontal()
                    .cross_align(Alignment::Center)
                    .spacing(8.)
                    .child(
                        Input::new(input_state)
                            .width(Size::fill())
                            .placeholder("Ask the agent...")
                            .on_submit(on_submit),
                    )
                    .child(
                        Button::new()
                            .on_press({
                                let mut on_send = on_send;
                                move |_| on_send()
                            })
                            .child("Send"),
                    ),
            )
    }
}

fn build_messages(base: &[ChatMessage], context: Option<String>, prompt: &str) -> Vec<ChatMessage> {
    let mut msgs = base.to_vec();

    if let Some(context) = context {
        if let Some(first) = msgs.first_mut() {
            if first.role == "system" {
                let base_text = first.content.clone().unwrap_or_default();
                first.content = Some(format!("{base_text}\n\n{context}"));
            } else {
                msgs.insert(0, ChatMessage::system(context));
            }
        } else {
            msgs.insert(0, ChatMessage::system(context));
        }
    }

    // Ensure latest prompt is present.
    if msgs.last().and_then(|m| m.content.as_deref()) != Some(prompt) {
        msgs.push(ChatMessage::user(prompt.to_string()));
    }

    // Remove the trailing empty assistant placeholder if present (we added it to UI).
    if let Some(last) = msgs.last()
        && last.role == "assistant"
        && last.content.as_deref().unwrap_or("").is_empty()
    {
        msgs.pop();
    }
    // Also remove any trailing empty assistant messages from history.
    while let Some(last) = msgs.last() {
        if last.role == "assistant" && last.content.as_deref().unwrap_or("").is_empty() {
            msgs.pop();
        } else {
            break;
        }
    }

    msgs
}

async fn run_agent_chat(
    settings: AiSettings,
    mut messages: Vec<ChatMessage>,
    mut radio: freya::radio::Radio<AppState, Channel>,
    cancel: Arc<AtomicBool>,
) -> Result<(), String> {
    use crate::agent_tools::{ToolContext, execute_tool, tool_definitions};

    if !settings.enabled {
        return Err("AI is disabled in Settings.".into());
    }
    let client = Client::new(&settings).map_err(|e| e.to_string())?;
    let tools = tool_definitions();
    let max_steps = 12usize;

    for _step in 0..max_steps {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }

        let mut saw_any = false;
        let result = client
            .chat_stream_cancellable(&messages, &tools, Some(cancel.clone()), &mut |event| {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                if let SseEvent::Chunk(chunk) = event {
                    for choice in &chunk.choices {
                        if let Some(delta) = &choice.delta.content {
                            if delta.is_empty() {
                                continue;
                            }
                            saw_any = true;
                            let mut app = radio.write_channel(Channel::Global);
                            let is_current = app
                                .agent_chat
                                .cancel
                                .as_ref()
                                .is_some_and(|c| Arc::ptr_eq(c, &cancel));
                            if !is_current {
                                return;
                            }
                            if let Some(last) = app.agent_chat.messages.last_mut()
                                && last.role == AgentRole::Assistant
                            {
                                last.content.push_str(delta);
                                return;
                            }
                            app.agent_chat.push_assistant(delta.clone());
                        }
                    }
                }
            })
            .await;

        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".into());
        }

        let acc = result.map_err(|e| e.to_string())?;

        if !saw_any && !acc.text.is_empty() {
            let mut app = radio.write_channel(Channel::Global);
            let is_current = app
                .agent_chat
                .cancel
                .as_ref()
                .is_some_and(|c| Arc::ptr_eq(c, &cancel));
            if is_current
                && let Some(last) = app.agent_chat.messages.last_mut()
                && last.role == AgentRole::Assistant
                && last.content.is_empty()
            {
                last.content = acc.text.clone();
            }
        }

        if acc.tool_calls.is_empty() {
            return Ok(());
        }

        // Build assistant tool-call message for the model.
        let tool_calls: Vec<crate::llm::ToolCall> = acc
            .tool_calls
            .iter()
            .enumerate()
            .map(|(i, tc)| crate::llm::ToolCall {
                id: if tc.id.is_empty() {
                    format!("call_{i}")
                } else {
                    tc.id.clone()
                },
                kind: "function".into(),
                function: crate::llm::FunctionCall {
                    name: tc.name.clone(),
                    arguments: tc.arguments.clone(),
                },
            })
            .collect();

        messages.push(ChatMessage {
            role: "assistant".into(),
            content: if acc.text.is_empty() {
                None
            } else {
                Some(acc.text.clone())
            },
            tool_calls: Some(tool_calls.clone()),
            tool_call_id: None,
        });

        let workspace_roots = {
            let app = radio.read();
            app.file_explorer
                .folders
                .iter()
                .map(|f| f.path().clone())
                .collect::<Vec<_>>()
        };
        let ctx = ToolContext { workspace_roots };

        for tc in &tool_calls {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            let name = tc.function.name.clone();
            let args = tc.function.arguments.clone();
            {
                let mut app = radio.write_channel(Channel::Global);
                let is_current = app
                    .agent_chat
                    .cancel
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, &cancel));
                if is_current {
                    app.agent_chat.push_status(format!("Tool: {name} {args}"));
                }
            }

            let result_text = if name == "propose_edit_file" {
                handle_propose_edit(&args, &ctx, &mut radio, &cancel)
            } else if name == "open_file" {
                handle_open_file(&args, &ctx, &mut radio)
            } else if name == "list_open_tabs" {
                handle_list_open_tabs(&mut radio)
            } else if name == "highlight_lines" {
                handle_highlight_lines(&args, &ctx, &mut radio)
            } else {
                execute_tool(&name, &args, &ctx)
            };
            let preview = if result_text.chars().count() > 300 {
                let mut s: String = result_text.chars().take(300).collect();
                s.push('…');
                s
            } else {
                result_text.clone()
            };
            {
                let mut app = radio.write_channel(Channel::Global);
                let is_current = app
                    .agent_chat
                    .cancel
                    .as_ref()
                    .is_some_and(|c| Arc::ptr_eq(c, &cancel));
                if is_current {
                    app.agent_chat
                        .push_status(format!("Tool result ({name}): {preview}"));
                }
            }

            messages.push(ChatMessage::tool_result(tc.id.clone(), result_text));
        }

        // Prepare a new assistant placeholder for the next model turn.
        let mut app = radio.write_channel(Channel::Global);
        let is_current = app
            .agent_chat
            .cancel
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(c, &cancel));
        if is_current {
            // Only add a new placeholder if the last assistant has content or there were tools.
            let needs_new = app
                .agent_chat
                .messages
                .last()
                .is_none_or(|m| !(m.role == AgentRole::Assistant && m.content.is_empty()));
            if needs_new {
                app.agent_chat.push_assistant(String::new());
            }
        }
    }

    Err("Agent stopped after tool-call limit (12 steps).".into())
}

fn apply_proposal(app: &mut AppState, proposal_id: u64) {
    let Some(idx) = app
        .agent_chat
        .proposals
        .iter()
        .position(|p| p.id == proposal_id)
    else {
        return;
    };
    if app.agent_chat.proposals[idx].status != EditProposalStatus::Pending {
        return;
    }
    let path_str = app.agent_chat.proposals[idx].path.clone();
    let old_string = app.agent_chat.proposals[idx].old_string.clone();
    let new_string = app.agent_chat.proposals[idx].new_string.clone();
    let path = std::path::PathBuf::from(&path_str);
    match std::fs::read_to_string(&path) {
        Ok(content) => {
            let matches = content.match_indices(&old_string).count();
            if matches != 1 {
                let msg =
                    format!("Proposal #{proposal_id} failed: old_string match count is {matches}");
                let p = &mut app.agent_chat.proposals[idx];
                p.status = EditProposalStatus::Failed;
                p.error = Some(format!("old_string match count is {matches} (expected 1)"));
                app.agent_chat.push_error(msg);
                return;
            }
            let new_content = content.replacen(&old_string, &new_string, 1);
            match std::fs::write(&path, new_content) {
                Ok(()) => {
                    let p = &mut app.agent_chat.proposals[idx];
                    p.status = EditProposalStatus::Accepted;
                    p.error = None;
                    app.agent_chat
                        .push_status(format!("Applied proposal #{proposal_id} to {path_str}"));
                }
                Err(e) => {
                    let msg = format!("Proposal #{proposal_id} failed to write: {e}");
                    let p = &mut app.agent_chat.proposals[idx];
                    p.status = EditProposalStatus::Failed;
                    p.error = Some(e.to_string());
                    app.agent_chat.push_error(msg);
                }
            }
        }
        Err(e) => {
            let msg = format!("Proposal #{proposal_id} failed to read file: {e}");
            let p = &mut app.agent_chat.proposals[idx];
            p.status = EditProposalStatus::Failed;
            p.error = Some(e.to_string());
            app.agent_chat.push_error(msg);
        }
    }
}

fn reject_proposal(app: &mut AppState, proposal_id: u64) {
    if let Some(p) = app
        .agent_chat
        .proposals
        .iter_mut()
        .find(|p| p.id == proposal_id)
        && p.status == EditProposalStatus::Pending
    {
        p.status = EditProposalStatus::Rejected;
        app.agent_chat
            .push_status(format!("Rejected proposal #{proposal_id}"));
    }
}

fn handle_open_file(
    arguments: &str,
    ctx: &crate::agent_tools::ToolContext,
    radio: &mut freya::radio::Radio<AppState, Channel>,
) -> String {
    let args: serde_json::Value =
        serde_json::from_str(arguments).unwrap_or_else(|_| serde_json::json!({}));
    let Some(path_raw) = args.get("path").and_then(|v| v.as_str()) else {
        return "ERROR: missing path".into();
    };
    let line = args
        .get("line")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);
    let path = match ctx.resolve_path(Some(path_raw)) {
        Ok(p) => p,
        Err(e) => return format!("ERROR: {e}"),
    };
    let app = radio.read();
    let panel_id = app.focused_panel;
    let sender = app.task_sender.clone();
    drop(app);
    let Some(panel_id) = panel_id else {
        return "ERROR: no focused panel".into();
    };
    if let Err(e) = sender.unbounded_send(crate::state::AppTask::OpenFile {
        path: path.clone(),
        panel_id,
        line,
    }) {
        return format!("ERROR: failed to open file: {e}");
    }
    match line {
        Some(line) => format!("Opened {} at line {line}", path.display()),
        None => format!("Opened {}", path.display()),
    }
}

fn handle_highlight_lines(
    arguments: &str,
    ctx: &crate::agent_tools::ToolContext,
    radio: &mut freya::radio::Radio<AppState, Channel>,
) -> String {
    use crate::views::panels::tabs::editor::AppStateEditorUtils;
    use freya::text_edit::TextEditor;

    let args: serde_json::Value =
        serde_json::from_str(arguments).unwrap_or_else(|_| serde_json::json!({}));
    let Some(path_raw) = args.get("path").and_then(|v| v.as_str()) else {
        return "ERROR: missing path".into();
    };
    let Some(start_line) = args.get("start_line").and_then(|v| v.as_u64()) else {
        return "ERROR: missing start_line".into();
    };
    let end_line = args
        .get("end_line")
        .and_then(|v| v.as_u64())
        .unwrap_or(start_line);
    let path = match ctx.resolve_path(Some(path_raw)) {
        Ok(p) => p,
        Err(e) => return format!("ERROR: {e}"),
    };

    // Find matching open tab.
    let tab_id = {
        let app = radio.read();
        app.tabs.iter().find_map(|(id, tab)| {
            let t = tab.as_text_editor()?;
            if t.path == path { Some(*id) } else { None }
        })
    };
    let Some(tab_id) = tab_id else {
        return format!(
            "ERROR: file is not open in editor: {} (use open_file first)",
            path.display()
        );
    };

    let (focus_id, scroll_controller, font_size, line_height, panel_id) = {
        let mut app = radio.write_channel(Channel::follow_tab(tab_id));
        let font_size = app.font_size();
        let line_height = app.line_height();
        let panel_id = app
            .panel_tree
            .as_ref()
            .and_then(|tree| tree.find_tab(&tab_id))
            .map(|(p, _)| p);
        let Some(tab) = app.editor_tab_mut(tab_id) else {
            return "ERROR: tab not found".into();
        };
        let rope = tab.data.rope.clone();
        let total_lines = rope.len_lines().max(1);
        let s = ((start_line as usize).saturating_sub(1)).min(total_lines.saturating_sub(1));
        let e = ((end_line as usize).saturating_sub(1)).min(total_lines.saturating_sub(1));
        let (s, e) = if s <= e { (s, e) } else { (e, s) };

        let start_char = rope.line_to_char(s);
        let end_char = if e + 1 < rope.len_lines() {
            rope.line_to_char(e + 1)
        } else {
            rope.len_chars()
        };
        let start_utf16 = rope.char_to_utf16_cu(start_char);
        let end_utf16 = rope.char_to_utf16_cu(end_char);

        let selection = tab.data.selection_mut();
        selection.set_as_cursor();
        selection.move_to(start_utf16);
        selection.set_as_range();
        selection.move_to(end_utf16);

        tab.needs_scroll_to_cursor = true;
        tab.data.measure(font_size, "Jetbrains Mono");
        let controller = tab.scroll_controller;
        (tab.focus_id, controller, font_size, line_height, panel_id)
    };

    // Ensure the target tab/panel is focused so the highlight is visible.
    if let Some(panel_id) = panel_id {
        let mut app = radio.write_channel(Channel::Global);
        app.focused_panel = Some(panel_id);
        app.focus_tab(panel_id, Some(tab_id));
        app.focused_view = crate::state::EditorView::Panels;
    }

    // Best-effort immediate scroll when we have the editor's scroll controller.
    // The editor will also scroll on next render via `needs_scroll_to_cursor`.
    if let Some(controller) = scroll_controller {
        let app = radio.read();
        if let Some(tab) = app.editor_tab(tab_id) {
            let _ = tab
                .data
                .scroll_to_cursor(controller, (font_size * line_height).floor());
        }
    }
    focus_id.request_focus();

    format!(
        "Highlighted lines {}-{} in {}",
        start_line,
        end_line,
        path.display()
    )
}

fn handle_list_open_tabs(radio: &mut freya::radio::Radio<AppState, Channel>) -> String {
    let app = radio.read();
    let mut out = String::new();
    for (i, (id, tab)) in app.tabs.iter().enumerate() {
        let data = tab.get_data();
        out.push_str(&format!(
            "- [{}] {}{}\n",
            i + 1,
            data.title,
            if data.edited { " (edited)" } else { "" }
        ));
        // include path-ish content_id if useful
        if !data.content_id.is_empty() {
            out.push_str(&format!("  id={:?} path={}\n", id, data.content_id));
        }
    }
    if out.is_empty() {
        out.push_str("No open tabs.\n");
    }
    out
}

fn handle_propose_edit(
    arguments: &str,
    ctx: &crate::agent_tools::ToolContext,
    radio: &mut freya::radio::Radio<AppState, Channel>,
    cancel: &Arc<AtomicBool>,
) -> String {
    use crate::state::{EditProposal, EditProposalStatus};

    let args: serde_json::Value =
        serde_json::from_str(arguments).unwrap_or_else(|_| serde_json::json!({}));
    let Some(path_raw) = args.get("path").and_then(|v| v.as_str()) else {
        return "ERROR: missing path".into();
    };
    let Some(old_string) = args.get("old_string").and_then(|v| v.as_str()) else {
        return "ERROR: missing old_string".into();
    };
    let Some(new_string) = args.get("new_string").and_then(|v| v.as_str()) else {
        return "ERROR: missing new_string".into();
    };
    if old_string == new_string {
        return "ERROR: old_string and new_string are identical".into();
    }
    let description = args
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("Proposed edit")
        .to_string();

    let path = match ctx.resolve_path(Some(path_raw)) {
        Ok(p) => p,
        Err(e) => return format!("ERROR: {e}"),
    };
    let content = match std::fs::read_to_string(&path) {
        Ok(c) => c,
        Err(e) => return format!("ERROR: failed to read {}: {e}", path.display()),
    };
    let matches = content.match_indices(old_string).count();
    if matches == 0 {
        return "ERROR: old_string not found in file".into();
    }
    if matches > 1 {
        return format!("ERROR: old_string matches {matches} times; must match once");
    }

    let mut app = radio.write_channel(Channel::Global);
    let is_current = app
        .agent_chat
        .cancel
        .as_ref()
        .is_some_and(|c| Arc::ptr_eq(c, cancel));
    if !is_current {
        return "ERROR: cancelled".into();
    }
    let id = app.agent_chat.next_proposal_id;
    app.agent_chat.next_proposal_id += 1;
    app.agent_chat.proposals.push(EditProposal {
        id,
        path: path.display().to_string(),
        old_string: old_string.to_string(),
        new_string: new_string.to_string(),
        description: description.clone(),
        status: EditProposalStatus::Pending,
        error: None,
    });
    app.agent_chat.push_status(format!(
        "Edit proposal #{id} pending: {} ({})",
        path.display(),
        description
    ));

    format!(
        "Proposal #{id} created for {}. Waiting for user Accept/Reject in UI.",
        path.display()
    )
}

fn build_editor_context(app: &AppState) -> Option<String> {
    use crate::views::panels::tabs::editor::AppStateEditorUtils;

    let mut out = String::new();
    out.push_str("Editor context (use this when answering):\n");

    // Workspace roots
    let roots: Vec<String> = app
        .file_explorer
        .folders
        .iter()
        .map(|f| f.path().display().to_string())
        .collect();
    if !roots.is_empty() {
        out.push_str("Workspace folders:\n");
        for root in roots {
            out.push_str("- ");
            out.push_str(&root);
            out.push('\n');
        }
    }

    // Active file
    let active_tab = app
        .focused_panel
        .and_then(|pid| app.panel_tree.as_ref()?.panel(&pid))
        .and_then(|panel| panel.active_tab_id);
    if let Some(tab_id) = active_tab {
        if let Some(tab) = app.editor_tab(tab_id) {
            let path = tab.path.display().to_string();
            out.push_str(&format!("Active file: {path}\n"));
            // include content (truncated)
            let rope = &tab.data.rope;
            let total_chars = rope.len_chars();
            let max_chars = 12_000usize;
            let (content, truncated) = if total_chars > max_chars {
                (rope.slice(..max_chars).to_string(), true)
            } else {
                (rope.slice(..).to_string(), false)
            };
            out.push_str("Active file contents");
            if truncated {
                out.push_str(&format!(
                    " (truncated to first {max_chars} chars of {total_chars})"
                ));
            }
            out.push_str(":\n```\n");
            out.push_str(&content);
            if !content.ends_with('\n') {
                out.push('\n');
            }
            out.push_str("```\n");
        }
    } else {
        out.push_str("Active file: (none)\n");
    }

    Some(out)
}
