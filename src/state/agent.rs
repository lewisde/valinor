use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::llm::ChatMessage;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentRunState {
    Idle,
    Running,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentRole {
    User,
    Assistant,
    Error,
    Status,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentChatMessage {
    pub role: AgentRole,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditProposalStatus {
    Pending,
    Accepted,
    Rejected,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditProposal {
    pub id: u64,
    pub path: String,
    pub old_string: String,
    pub new_string: String,
    pub description: String,
    pub status: EditProposalStatus,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AgentChatState {
    pub messages: Vec<AgentChatMessage>,
    pub run_state: AgentRunState,
    pub model: Option<String>,
    /// Set while a request is running; toggled to true to request cancellation.
    pub cancel: Option<Arc<AtomicBool>>,
    pub proposals: Vec<EditProposal>,
    pub next_proposal_id: u64,
}

impl Default for AgentChatState {
    fn default() -> Self {
        Self {
            messages: vec![AgentChatMessage {
                role: AgentRole::Status,
                content: "Agent chat ready. Configure AI in Settings, then ask a question.".into(),
            }],
            run_state: AgentRunState::Idle,
            model: None,
            cancel: None,
            proposals: Vec::new(),
            next_proposal_id: 1,
        }
    }
}

impl AgentChatState {
    pub fn push_user(&mut self, text: String) {
        self.messages.push(AgentChatMessage {
            role: AgentRole::User,
            content: text,
        });
    }

    pub fn push_assistant(&mut self, text: String) {
        self.messages.push(AgentChatMessage {
            role: AgentRole::Assistant,
            content: text,
        });
    }

    pub fn push_error(&mut self, text: String) {
        self.messages.push(AgentChatMessage {
            role: AgentRole::Error,
            content: text,
        });
    }

    pub fn push_status(&mut self, text: String) {
        self.messages.push(AgentChatMessage {
            role: AgentRole::Status,
            content: text,
        });
    }

    pub fn clear(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.cancel = None;
        self.run_state = AgentRunState::Idle;
        self.messages.clear();
        self.proposals.clear();
        self.push_status("New chat.".into());
    }

    pub fn begin_run(&mut self) -> Arc<AtomicBool> {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.run_state = AgentRunState::Running;
        cancel
    }

    pub fn finish_run(&mut self, cancel: &Arc<AtomicBool>) {
        if self.cancel.as_ref().is_some_and(|c| Arc::ptr_eq(c, cancel)) {
            self.cancel = None;
            self.run_state = AgentRunState::Idle;
        }
    }

    pub fn request_cancel(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.cancel = None;
        self.run_state = AgentRunState::Idle;
    }

    pub fn to_chat_messages(&self) -> Vec<ChatMessage> {
        let mut out = vec![ChatMessage::system(
            "You are a helpful coding assistant inside the Valinor code editor. Be concise and practical.",
        )];
        for msg in &self.messages {
            match msg.role {
                AgentRole::User => out.push(ChatMessage::user(msg.content.clone())),
                AgentRole::Assistant => out.push(ChatMessage::assistant(msg.content.clone())),
                AgentRole::Error | AgentRole::Status => {}
            }
        }
        out
    }
}
