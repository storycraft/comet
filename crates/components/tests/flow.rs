//! The control flow components, in a window without a platform window.

use std::{cell::Cell, rc::Rc};

use comet_components::prelude::*;
use comet_reactivity::cx::UiCx;
use comet_shell::window::Window;
use comet_tree::node::{NodeKey, Text};
use reactive_graph::{
    signal::{ReadSignal, RwSignal},
    traits::{Get, Set, Update},
};

/// A window whose root holds the view of `view`, with what it returned.
fn window<T: 'static>(view: impl FnOnce(&UiCx) -> (Vec<NodeKey>, T) + 'static) -> (Window, T) {
    let out = Rc::new(Cell::new(None));
    let window = Window::new({
        let out = out.clone();
        move |cx| {
            cx.div().children(move |cx| {
                let (nodes, value) = view(cx);
                out.set(Some(value));
                nodes
            })
        }
    });

    (window, out.take().expect("the view is built"))
}

/// The texts of the text nodes among the root's children, and their own
/// children, in order.
fn texts(window: &Window) -> Vec<String> {
    let tree = window.ui().tree().borrow();
    let ui = &tree.ui;
    let mut texts = Vec::new();
    for child in ui.children(window.root()) {
        let nodes = std::iter::once(child).chain(ui.children(child));
        for node in nodes {
            if let Some(text) = ui.prop::<Text>(node) {
                texts.push(text.0.clone());
            }
        }
    }
    texts
}

#[test]
fn show_switches_content() {
    let (mut window, when) = window(|cx| {
        let when = RwSignal::new(true);
        let view = show(cx)
            .when(when)
            .children(|cx: &UiCx| cx.text("shown").build())
            .fallback(|cx: &UiCx| [cx.text("fallback").build(), cx.text("two").build()])
            .build();
        (view, when)
    });
    assert_eq!(texts(&window), ["shown"]);

    when.set(false);
    window.poll();
    assert_eq!(texts(&window), ["fallback", "two"]);

    when.set(true);
    window.poll();
    assert_eq!(texts(&window), ["shown"]);
}

#[test]
fn show_keeps_its_place_among_siblings() {
    let (mut window, when) = window(|cx| {
        let when = RwSignal::new(false);
        let mut view = vec![cx.text("before").build()];
        view.extend(
            show(cx)
                .when(when)
                .children(|cx: &UiCx| cx.text("middle").build())
                .build(),
        );
        view.push(cx.text("after").build());
        (view, when)
    });
    assert_eq!(texts(&window), ["before", "after"]);

    when.set(true);
    window.poll();
    assert_eq!(texts(&window), ["before", "middle", "after"]);
}

#[test]
fn nested_show_is_removed_with_its_parent() {
    let (mut window, (outer, inner)) = window(|cx| {
        let (outer, inner) = (RwSignal::new(true), RwSignal::new(false));
        let view = show(cx)
            .when(outer)
            .children(move |cx: &UiCx| {
                show(cx)
                    .when(inner)
                    .children(|cx: &UiCx| cx.text("inner").build())
                    .build()
            })
            .build();
        (view, (outer, inner))
    });

    inner.set(true);
    window.poll();
    assert_eq!(texts(&window), ["inner"]);

    outer.set(false);
    window.poll();
    assert!(texts(&window).is_empty());
}

#[test]
fn index_reuses_equal_items() {
    let (mut window, items) = window(|cx| {
        let items = RwSignal::new(vec!["a", "b", "c"]);
        let view = index(cx)
            .each(items)
            .children(
                |cx: &UiCx, item: &'static str, position: ReadSignal<usize>| {
                    cx.text_with(move || format!("{item}{}", position.get()))
                        .build()
                },
            )
            .build();
        (view, items)
    });
    assert_eq!(texts(&window), ["a0", "b1", "c2"]);
    let keys = |window: &Window| -> Vec<NodeKey> {
        let tree = window.ui().tree().borrow();
        tree.ui
            .children(window.root())
            .filter(|&node| tree.ui.prop::<Text>(node).is_some())
            .collect()
    };
    let before = keys(&window);

    items.update(|items| items.reverse());
    window.poll();
    assert_eq!(texts(&window), ["c0", "b1", "a2"]);
    // The same nodes, moved.
    let after = keys(&window);
    assert_eq!(after, [before[2], before[1], before[0]]);

    items.set(vec!["b", "d"]);
    window.poll();
    assert_eq!(texts(&window), ["b0", "d1"]);
    let tree = window.ui().tree().borrow();
    assert!(
        tree.ui.kind(before[0]).is_none(),
        "removed items are deleted"
    );
    assert_eq!(tree.ui.children(window.root()).nth(1), Some(before[1]));
}

#[test]
fn dynamic_moves_detached_nodes() {
    let (mut window, (shown, first, second)) = window(|cx| {
        let first = cx.text("first").build();
        let second = cx.text("second").build();
        let shown = RwSignal::new(Some(first));
        (dynamic(cx).node(shown).build(), (shown, first, second))
    });
    assert_eq!(texts(&window), ["first"]);

    shown.set(Some(second));
    window.poll();
    assert_eq!(texts(&window), ["second"]);
    {
        let tree = window.ui().tree().borrow();
        assert!(tree.ui.kind(first).is_some(), "replaced nodes are kept");
        assert_eq!(tree.ui.parent(first), None);
    }

    shown.set(None);
    window.poll();
    assert!(texts(&window).is_empty());

    shown.set(Some(first));
    window.poll();
    assert_eq!(texts(&window), ["first"]);
}
