use std::collections::HashMap;

/// Case-insensitive substring match for command-palette filtering.
pub fn command_matches(text: &str, input: &str) -> bool {
    text.to_lowercase().contains(&input.to_lowercase())
}

pub struct CommandRunContext {
    /// Only for Commander.
    pub focus_previous_view: bool,
}

impl Default for CommandRunContext {
    fn default() -> Self {
        Self {
            focus_previous_view: true,
        }
    }
}

pub trait EditorCommand {
    fn is_visible(&self) -> bool {
        true
    }

    fn matches(&self, input: &str) -> bool;

    fn id(&self) -> &str;

    fn text(&self) -> &str;

    fn run(&self, ctx: &mut CommandRunContext);
}

#[derive(Default)]
pub struct EditorCommands {
    pub(crate) commands: HashMap<String, Box<dyn EditorCommand>>,
}

impl EditorCommands {
    pub fn register(&mut self, editor: impl EditorCommand + 'static) {
        self.commands
            .insert(editor.id().to_string(), Box::new(editor));
    }

    pub fn trigger(&self, command_name: &str) {
        let command = self.commands.get(command_name);

        if let Some(command) = command {
            command.run(&mut CommandRunContext::default());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::*;

    #[test]
    fn command_matches_is_a_case_insensitive_substring_match() {
        assert!(command_matches("Split Panel", "split"));
        assert!(command_matches("Split Panel", "PANEL"));
        assert!(command_matches("Split Panel", ""));
        assert!(!command_matches("Split Panel", "close"));
        assert!(!command_matches("Split Panel", "spl it"));
    }

    struct MockCommand {
        id: &'static str,
        text: &'static str,
        runs: Arc<AtomicUsize>,
    }

    impl EditorCommand for MockCommand {
        fn matches(&self, input: &str) -> bool {
            command_matches(self.text, input)
        }

        fn id(&self) -> &str {
            self.id
        }

        fn text(&self) -> &str {
            self.text
        }

        fn run(&self, _ctx: &mut CommandRunContext) {
            self.runs.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn mock(id: &'static str, text: &'static str, runs: &Arc<AtomicUsize>) -> MockCommand {
        MockCommand {
            id,
            text,
            runs: runs.clone(),
        }
    }

    #[test]
    fn trigger_runs_the_registered_command() {
        let runs = Arc::new(AtomicUsize::new(0));
        let mut commands = EditorCommands::default();
        commands.register(mock("mock", "Mock Command", &runs));

        commands.trigger("mock");
        assert_eq!(runs.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn triggering_an_unknown_command_does_nothing() {
        let commands = EditorCommands::default();
        commands.trigger("not-registered");
        // No panic is the assertion.
    }

    #[test]
    fn registering_an_existing_id_replaces_the_command() {
        let first = Arc::new(AtomicUsize::new(0));
        let second = Arc::new(AtomicUsize::new(0));
        let mut commands = EditorCommands::default();
        commands.register(mock("dup", "First", &first));
        commands.register(mock("dup", "Second", &second));

        commands.trigger("dup");
        assert_eq!(first.load(Ordering::Relaxed), 0);
        assert_eq!(second.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn default_run_context_refocuses_the_previous_view() {
        assert!(CommandRunContext::default().focus_previous_view);
    }
}
