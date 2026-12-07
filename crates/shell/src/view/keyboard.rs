//! Keyboard and text input, dispatched to the focused node.

use comet_tree::node::NodeKey;
use ui_events::{
    keyboard::{Key, KeyState, KeyboardEvent, Modifiers, NamedKey},
    text::TextInputEvent,
};

use super::View;
use crate::{
    listeners::Phase,
    style::{OnKeyDown, OnKeyUp, OnTextInput},
};

impl View {
    /// See [`View::keyboard_event`].
    pub(super) fn handle_key(&mut self, event: &KeyboardEvent) {
        let path = self.focus_path();
        let capture = self.listeners.keyboard(Phase::Capture);
        let bubble = self.listeners.keyboard(Phase::Bubble);

        let prevented = match event.state {
            KeyState::Down => self.dispatch_focused::<OnKeyDown>(&path, &capture, &bubble, event),
            KeyState::Up => self.dispatch_focused::<OnKeyUp>(&path, &capture, &bubble, event),
        };

        if !prevented && event.state == KeyState::Down && event.key == Key::Named(NamedKey::Tab) {
            self.move_focus(!event.modifiers.contains(Modifiers::SHIFT));
        }
    }

    /// See [`View::text_input_event`].
    pub(super) fn handle_text_input(&mut self, event: &TextInputEvent) {
        let path = self.focus_path();
        let capture = self.listeners.text_input(Phase::Capture);
        let bubble = self.listeners.text_input(Phase::Bubble);

        self.dispatch_focused::<OnTextInput>(&path, &capture, &bubble, event);
    }

    /// The focused node, or the root without focus, and its ancestors,
    /// innermost first.
    fn focus_path(&self) -> Vec<NodeKey> {
        let target = self
            .focus
            .focused
            .filter(|&node| self.attached(node))
            .unwrap_or(self.ui.root());

        self.ancestors(Some(target))
    }
}
