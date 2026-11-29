//! Keyboard input of the controls, in a window without a platform window.

use std::{cell::RefCell, rc::Rc};

use comet_components::prelude::*;
use comet_reactivity::cx::UiCx;
use comet_shell::window::Window;
use comet_tree::node::NodeKey;
use dpi::PhysicalSize;
use reactive_graph::{
    signal::RwSignal,
    traits::{GetUntracked, Set},
};
use ui_events::keyboard::{Code, Key, KeyState, KeyboardEvent, Modifiers, NamedKey};

/// A laid out window showing `control`, focused, with what it returned.
fn focused<T: 'static>(control: impl FnOnce(&UiCx) -> (NodeKey, T) + 'static) -> (Window, T) {
    let out = Rc::new(RefCell::new(None));
    let mut window = Window::new({
        let out = out.clone();
        move |cx| {
            cx.div().children(move |cx| {
                let (node, value) = control(cx);
                *out.borrow_mut() = Some((node, value));
                node
            })
        }
    });
    window.resize(PhysicalSize::new(400, 300), 1.0);
    window.poll();
    window.layout();

    let (node, value) = out.take().expect("the control is built");
    window.state().focused_node.set(Some(node));
    window.poll();
    (window, value)
}

fn press(window: &mut Window, key: Key, modifiers: Modifiers) {
    for state in [KeyState::Down, KeyState::Up] {
        window.keyboard_event(&KeyboardEvent {
            state,
            key: key.clone(),
            code: Code::Unidentified,
            modifiers,
            ..Default::default()
        });
        window.poll();
    }
}

fn typed(window: &mut Window, text: &str) {
    for c in text.chars() {
        press(window, Key::Character(c.to_string()), Modifiers::empty());
    }
}

fn named(window: &mut Window, key: NamedKey) {
    press(window, Key::Named(key), Modifiers::empty());
}

#[test]
fn text_field_edits_at_the_caret() {
    let (mut window, (value, submitted)) = focused(|cx| {
        let value = RwSignal::new(String::new());
        let submitted = Rc::new(RefCell::new(Vec::new()));
        let node = text_field(cx)
            .value(value)
            .on_submit({
                let submitted = submitted.clone();
                Handler::new(move |_, text: &String| submitted.borrow_mut().push(text.clone()))
            })
            .build(|node| node);
        (node, (value, submitted))
    });

    typed(&mut window, "ab");
    assert_eq!(value.get_untracked(), "ab");

    named(&mut window, NamedKey::ArrowLeft);
    typed(&mut window, "한");
    assert_eq!(value.get_untracked(), "a한b");

    named(&mut window, NamedKey::Backspace);
    assert_eq!(value.get_untracked(), "ab");
    named(&mut window, NamedKey::Delete);
    assert_eq!(value.get_untracked(), "a");

    named(&mut window, NamedKey::Home);
    typed(&mut window, "x");
    assert_eq!(value.get_untracked(), "xa");

    named(&mut window, NamedKey::Enter);
    assert_eq!(*submitted.borrow(), ["xa"]);

    // Everything selected is replaced by what is typed next.
    press(&mut window, Key::Character("a".into()), Modifiers::CONTROL);
    typed(&mut window, "z");
    assert_eq!(value.get_untracked(), "z");
}

#[test]
fn checkbox_toggles_with_space() {
    let (mut window, checked) = focused(|cx| {
        let checked = RwSignal::new(false);
        (checkbox(cx).checked(checked).build(|node| node), checked)
    });

    typed(&mut window, " ");
    assert!(checked.get_untracked());
    named(&mut window, NamedKey::Enter);
    assert!(!checked.get_untracked());
}

#[test]
fn slider_steps_with_arrows() {
    let (mut window, value) = focused(|cx| {
        let value = RwSignal::new(0.5);
        let node = slider(cx)
            .value(value)
            .min(0.0)
            .max(1.0)
            .step(0.25)
            .build(|node| node);
        (node, value)
    });

    named(&mut window, NamedKey::ArrowRight);
    assert_eq!(value.get_untracked(), 0.75);
    named(&mut window, NamedKey::ArrowRight);
    named(&mut window, NamedKey::ArrowRight);
    assert_eq!(value.get_untracked(), 1.0);
    named(&mut window, NamedKey::Home);
    assert_eq!(value.get_untracked(), 0.0);
}

#[test]
fn select_chooses_with_arrows() {
    let (mut window, value) = focused(|cx| {
        let value = RwSignal::new(None::<u32>);
        let node = select(cx)
            .value(value)
            .options(vec![
                SelectOption::new(1, "One"),
                SelectOption::new(2, "Two"),
            ])
            .build(|node| node);
        (node, value)
    });

    named(&mut window, NamedKey::ArrowDown);
    assert_eq!(value.get_untracked(), Some(1));
    named(&mut window, NamedKey::ArrowDown);
    named(&mut window, NamedKey::ArrowDown);
    assert_eq!(value.get_untracked(), Some(2));
    named(&mut window, NamedKey::ArrowUp);
    assert_eq!(value.get_untracked(), Some(1));
}
