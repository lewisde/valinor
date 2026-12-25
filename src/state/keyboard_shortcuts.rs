use freya::prelude::{KeyboardEventData, Modifiers};

use super::{EditorCommands, RadioAppState};

/// Whether either the platform command modifier (Ctrl or Meta) is held.
/// Accepts both on every platform so Ctrl and Cmd bindings work everywhere.
pub fn is_cmd(modifiers: Modifiers) -> bool {
    modifiers.intersects(Modifiers::CONTROL | Modifiers::META)
}

/// Whether a command modifier and Shift are both held.
pub fn is_cmd_shift(modifiers: Modifiers) -> bool {
    is_cmd(modifiers) && modifiers.contains(Modifiers::SHIFT)
}

/// Whether Alt is held (allows Alt combined with other modifiers).
pub fn is_alt(modifiers: Modifiers) -> bool {
    modifiers.contains(Modifiers::ALT)
}

type KeyboardShortcutHandler =
    dyn Fn(&KeyboardEventData, &mut EditorCommands, RadioAppState) -> bool;

#[derive(Default)]
pub struct KeyboardShortcuts {
    handlers: Vec<Box<KeyboardShortcutHandler>>,
}

impl KeyboardShortcuts {
    pub fn register(
        &mut self,
        handler: impl Fn(&KeyboardEventData, &mut EditorCommands, RadioAppState) -> bool + 'static,
    ) {
        self.handlers.push(Box::new(handler))
    }

    pub fn run(
        &self,
        data: &KeyboardEventData,
        editor_commands: &mut EditorCommands,
        radio_app_state: RadioAppState,
    ) -> bool {
        for event_handler in &self.handlers {
            if (event_handler)(data, editor_commands, radio_app_state) {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_accepts_ctrl_and_meta() {
        assert!(is_cmd(Modifiers::CONTROL));
        assert!(is_cmd(Modifiers::META));
        assert!(!is_cmd(Modifiers::SHIFT));
        assert!(!is_cmd(Modifiers::empty()));
    }

    #[test]
    fn cmd_shift_requires_shift() {
        assert!(is_cmd_shift(Modifiers::CONTROL | Modifiers::SHIFT));
        assert!(is_cmd_shift(Modifiers::META | Modifiers::SHIFT));
        assert!(!is_cmd_shift(Modifiers::CONTROL));
    }
}

#[cfg(test)]
mod alt_tests {
    use super::*;

    #[test]
    fn alt_is_detected_alone_and_combined() {
        assert!(is_alt(Modifiers::ALT));
        assert!(is_alt(Modifiers::ALT | Modifiers::CONTROL));
        assert!(is_alt(Modifiers::ALT | Modifiers::META));
        assert!(!is_alt(Modifiers::CONTROL));
        assert!(!is_alt(Modifiers::empty()));
    }
}
