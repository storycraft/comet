//! Keyboard input of the controls, in a window without a platform window.

use std::{cell::RefCell, rc::Rc};

use comet_components::prelude::*;
use comet_prepaint::selection::{Affinity, Selection, TextPosition};
use comet_reactivity::cx::UiCx;
use comet_shell::view::View;
use comet_tree::node::NodeKey;
use dpi::{PhysicalPosition, PhysicalSize};
use reactive_graph::{
    signal::RwSignal,
    traits::{GetUntracked, Set},
};
use ui_events::{
    keyboard::{Code, Key, KeyState, KeyboardEvent, Modifiers, NamedKey},
    pointer::{
        PointerButton, PointerButtonEvent, PointerEvent, PointerId, PointerInfo, PointerState,
        PointerType,
    },
    text::TextInputEvent,
};

/// A laid out window showing `control`, focused, with what it returned.
fn focused<T: 'static>(control: impl FnOnce(&UiCx) -> (NodeKey, T) + 'static) -> (View, T) {
    let out = Rc::new(RefCell::new(None));
    let mut window = View::new({
        let out = out.clone();
        move |cx| {
            let cx = &cx.within(cx.div().append());
            let (node, value) = control(cx);
            *out.borrow_mut() = Some((node, value));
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

fn press(window: &mut View, key: Key, modifiers: Modifiers) {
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

fn typed(window: &mut View, text: &str) {
    for c in text.chars() {
        press(window, Key::Character(c.to_string()), Modifiers::empty());
    }
}

fn named(window: &mut View, key: NamedKey) {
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

/// Click at `(x, y)` with the primary mouse button.
fn click(window: &mut View, x: f64, y: f64) {
    let pointer = PointerInfo {
        pointer_id: Some(PointerId::PRIMARY),
        persistent_device_id: None,
        pointer_type: PointerType::Mouse,
    };
    let state = PointerState {
        position: PhysicalPosition::new(x, y),
        count: 1,
        ..Default::default()
    };
    for event in [PointerEvent::Down, PointerEvent::Up] {
        window.pointer_event(&event(PointerButtonEvent {
            button: Some(PointerButton::Primary),
            pointer,
            state: state.clone(),
        }));
        window.poll();
    }
}

#[test]
fn text_field_starts_at_the_end() {
    let field = |cx: &UiCx| {
        let value = RwSignal::new("Hello".to_owned());
        (text_field(cx).value(value).build(|node| node), value)
    };

    // Focused from the keyboard.
    let (mut window, value) = focused(field);
    typed(&mut window, "!");
    assert_eq!(value.get_untracked(), "Hello!");

    // Clicked past the end of the text.
    let (mut window, value) = focused(field);
    window.layout();
    click(&mut window, 180.0, 18.0);
    window.layout();
    typed(&mut window, "!");
    assert_eq!(value.get_untracked(), "Hello!");
}

#[test]
fn text_field_scrolls_to_the_caret() {
    let (mut window, node) = focused(|cx| {
        let node = text_field(cx).build(|node| node);
        (node, node)
    });
    let scroll = |window: &View| {
        let trees = &window.pipeline().trees;
        let key = trees.box_fragment(node).expect("the field has a box");
        let width = trees.fragments.get(key).unwrap().layout.geometry.size.width;
        (
            width,
            trees.scroll_range(node).unwrap().x,
            trees.scroll(key).x,
        )
    };

    typed(&mut window, &"wide text ".repeat(8));
    // Lay out the text, then paint the scroll revealing the caret.
    window.layout();
    window.layout();
    let (width, range, offset) = scroll(&window);
    assert_eq!(width, 200.0, "keeps its width");
    assert!(range > 0.0, "the text overflows");
    assert_eq!(offset, range, "scrolled to the caret at the end");

    named(&mut window, NamedKey::Home);
    window.layout();
    window.layout();
    assert_eq!(scroll(&window).2, 0.0, "scrolled back to the start");
}

#[test]
fn text_field_draws_a_native_caret_while_focused() {
    let (mut window, node) = focused(|cx| {
        let node = text_field(cx).build(|node| node);
        (node, node)
    });
    let caret = |window: &View| window.pipeline().trees.caret.get().copied();
    let field_height = |window: &View| {
        let trees = &window.pipeline().trees;
        let key = trees.box_fragment(node).expect("the field has a box");
        trees
            .fragments
            .get(key)
            .unwrap()
            .layout
            .geometry
            .size
            .height
    };

    // Empty, the field keeps a line, and the caret sits at its start.
    window.layout();
    let empty = caret(&window).expect("a caret in the empty field");
    assert_eq!(
        empty.owner,
        window.pipeline().trees.box_fragment(node).unwrap()
    );
    assert!(empty.rect.height() > 0.0);
    let height = field_height(&window);
    assert!(height > 16.0, "{height}");

    // It follows what is typed, on the same line.
    typed(&mut window, "abc");
    window.layout();
    let typed = caret(&window).expect("a caret after typing");
    assert!(typed.rect.x0 > empty.rect.x0);
    assert_eq!(field_height(&window), height);

    // Not drawn once the field loses the focus.
    window.state().focused_node.set(None);
    window.poll();
    window.layout();
    assert!(caret(&window).is_none());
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

#[test]
fn select_toggles_once_with_enter() {
    let (mut window, node) = focused(|cx| {
        let node = select(cx)
            .value(RwSignal::new(None::<u32>))
            .options(vec![SelectOption::new(1, "One")])
            .build(|node| node);
        (node, node)
    });
    let children = |window: &View| window.ui().tree().borrow().ui.children(node).count();
    let closed = children(&window);

    named(&mut window, NamedKey::Enter);
    let open = children(&window);
    assert!(open > closed, "Enter opens the popup");

    named(&mut window, NamedKey::Enter);
    assert_eq!(children(&window), closed, "Enter closes it again");
}

fn text_input(window: &mut View, event: TextInputEvent) {
    window.text_input_event(&event);
    window.poll();
}

/// The text nodes of the field `node`: before the composition, the
/// composition, and after it.
fn parts(window: &View, node: NodeKey) -> [NodeKey; 3] {
    let tree = window.ui().tree().borrow();
    let mut children = tree.ui.children(node);
    std::array::from_fn(|_| children.next().expect("the field's text"))
}

/// The text shown by the field `node`, with any composition in it.
fn shown(window: &View, node: NodeKey) -> String {
    let [before, _, after] = parts(window, node);
    window.selected_text(Selection::new(
        TextPosition::new(before, 0, Affinity::Downstream),
        TextPosition::new(after, usize::MAX, Affinity::Upstream),
    ))
}

#[test]
fn text_field_composes_with_an_input_method() {
    let (mut window, (node, value)) = focused(|cx| {
        let value = RwSignal::new("ab".to_owned());
        let node = text_field(cx).value(value).build(|node| node);
        (node, (node, value))
    });
    assert!(
        window.state().ime.get_untracked(),
        "focusing enables input methods"
    );

    named(&mut window, NamedKey::ArrowLeft);
    text_input(&mut window, TextInputEvent::composition("ㅎ"));
    text_input(&mut window, TextInputEvent::composition("하"));
    window.layout();
    // Shown at the caret, but not part of the value yet, with the caret at
    // its end.
    assert_eq!(value.get_untracked(), "ab");
    assert_eq!(shown(&window, node), "a하b");
    let [_, composing, _] = parts(&window, node);
    let caret = window.selection().expect("the caret").extent;
    assert_eq!((caret.node, caret.index), (composing, "하".len()));

    // Keys belong to the input method while it composes.
    named(&mut window, NamedKey::Backspace);
    assert_eq!(value.get_untracked(), "ab");

    text_input(&mut window, TextInputEvent::CompositionEnd);
    text_input(&mut window, TextInputEvent::insert("한"));
    window.layout();
    assert_eq!(value.get_untracked(), "a한b");
    assert_eq!(shown(&window, node), "a한b");

    // The caret is after the commit.
    typed(&mut window, "!");
    assert_eq!(value.get_untracked(), "a한!b");

    // A composition replaces the selected range, and is dropped when
    // cancelled.
    press(&mut window, Key::Character("a".into()), Modifiers::CONTROL);
    text_input(&mut window, TextInputEvent::composition("ㄱ"));
    assert_eq!(value.get_untracked(), "");
    text_input(&mut window, TextInputEvent::CompositionEnd);
    assert_eq!(value.get_untracked(), "");

    text_input(&mut window, TextInputEvent::insert("ok"));
    text_input(&mut window, TextInputEvent::DeleteBackward);
    assert_eq!(value.get_untracked(), "o");
}

#[test]
fn text_field_commits_the_composition_on_blur() {
    let (mut window, value) = focused(|cx| {
        let value = RwSignal::new(String::new());
        (text_field(cx).value(value).build(|node| node), value)
    });

    text_input(&mut window, TextInputEvent::composition("한"));
    window.state().focused_node.set(None);
    window.poll();

    assert_eq!(value.get_untracked(), "한");
    assert!(
        !window.state().ime.get_untracked(),
        "blurring disables input methods"
    );
}
