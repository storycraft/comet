//! Text input dispatched to the focused node of a headless window.

use std::{cell::RefCell, rc::Rc};

use comet_geom::unit::*;
use comet_reactivity::{cx::UiCx, style::Styled};
use comet_shell::{
    listeners::{Phase, on_window_text_input},
    style::InputStyled,
    view::View,
};
use dpi::PhysicalSize;
use reactive_graph::traits::Set;
use ui_events::text::TextInputEvent;

type Log = Rc<RefCell<Vec<String>>>;

fn describe(event: &TextInputEvent) -> String {
    match event {
        TextInputEvent::Insert(insert) => format!("insert {}", insert.text),
        TextInputEvent::CompositionUpdate(state) => format!("compose {}", state.text),
        TextInputEvent::CompositionEnd => "end".to_owned(),
        other => format!("{other:?}"),
    }
}

/// A window with a focusable box inside a box, every listener logging with
/// its name. Returns the inner box's key.
fn window(log: &Log) -> (View, comet_tree::node::NodeKey) {
    let inner = Rc::new(RefCell::new(None));
    let mut window = View::new({
        let (log, inner) = (log.clone(), inner.clone());
        move |cx: &UiCx| {
            for (phase, name) in [(Phase::Capture, "capture"), (Phase::Bubble, "bubble")] {
                let log = log.clone();
                on_window_text_input(phase, move |_, event| {
                    log.borrow_mut().push(format!("{name} {}", describe(event)));
                });
            }

            let outer = cx
                .div()
                .on_text_input({
                    let log = log.clone();
                    move |_, event| log.borrow_mut().push(format!("outer {}", describe(event)))
                })
                .append();
            let key = cx
                .within(outer)
                .div()
                .size(size(px(100), px(100)))
                .focusable(true)
                .on_text_input({
                    let log = log.clone();
                    move |cx, event| {
                        assert_eq!(cx.position(), None, "text input has no pointer");
                        log.borrow_mut().push(format!("inner {}", describe(event)))
                    }
                })
                .append();
            *inner.borrow_mut() = Some(key);
        }
    });
    window.resize(PhysicalSize::new(400, 300), 1.0);
    window.poll();
    window.layout();

    let inner = inner.take().expect("the box is built");
    (window, inner)
}

#[test]
fn text_input_reaches_the_focused_node_and_its_ancestors() {
    let log = Log::default();
    let (mut window, inner) = window(&log);
    window.state().focused_node.set(Some(inner));
    window.poll();

    window.text_input_event(&TextInputEvent::composition("ㅎ"));
    window.text_input_event(&TextInputEvent::CompositionEnd);
    window.text_input_event(&TextInputEvent::insert("한"));

    assert_eq!(
        *log.borrow(),
        [
            "capture compose ㅎ",
            "inner compose ㅎ",
            "outer compose ㅎ",
            "bubble compose ㅎ",
            "capture end",
            "inner end",
            "outer end",
            "bubble end",
            "capture insert 한",
            "inner insert 한",
            "outer insert 한",
            "bubble insert 한",
        ]
    );
}

#[test]
fn text_input_without_focus_reaches_the_window_listeners() {
    let log = Log::default();
    let (mut window, _) = window(&log);

    window.text_input_event(&TextInputEvent::insert("a"));

    assert_eq!(*log.borrow(), ["capture insert a", "bubble insert a"]);
}
