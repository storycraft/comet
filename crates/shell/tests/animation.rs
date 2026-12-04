//! Animations and the redraw trigger of a headless window.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    thread,
    time::Duration,
};

use comet_geometry::unit::*;
use comet_reactivity::{cx::UiCx, prop::PropHint, style::Styled};
use comet_shell::{
    animation::{animate, animate_while},
    view::View,
};
use comet_tree::node::NodeKey;
use dpi::PhysicalSize;
use reactive_graph::{
    effect::RenderEffect,
    owner::Owner,
    signal::RwSignal,
    traits::{Get, Set, Track},
    wrappers::read::Signal,
};

fn open(window: &mut View) {
    window.resize(PhysicalSize::new(400, 300), 1.0);
    window.poll();
    window.layout();
}

/// Watches the redraw trigger of a window: whether it was notified since
/// the last [`take`](Self::take), seen when the window is polled.
struct Redraws {
    notified: Rc<Cell<bool>>,
    _effect: RenderEffect<()>,
}

impl Redraws {
    fn new(window: &View) -> Self {
        let notified = Rc::new(Cell::new(false));
        let trigger = window.redraw_trigger();
        // The first run only subscribes.
        let effect = RenderEffect::new({
            let notified = notified.clone();
            move |previous: Option<()>| {
                trigger.track();
                if previous.is_some() {
                    notified.set(true);
                }
            }
        });

        Self {
            notified,
            _effect: effect,
        }
    }

    fn take(&self) -> bool {
        self.notified.replace(false)
    }
}

/// A window with one box built by `setup`, which gets its key. Returns the
/// box's key.
fn window_with(setup: impl FnOnce(&UiCx, NodeKey) + 'static) -> (View, NodeKey) {
    let node = Rc::new(Cell::new(None));
    let mut window = View::new({
        let node = node.clone();
        move |cx: &UiCx| {
            let key = cx.div().size(size(px(100), px(100))).append();
            node.set(Some(key));
            setup(cx, key);
        }
    });
    open(&mut window);

    (window, node.get().expect("the box is built"))
}

#[test]
fn render_marks_notify_the_redraw_trigger() {
    let (mut window, node) = window_with(|_, _| {});
    let redraws = Redraws::new(&window);
    window.poll();
    assert!(!redraws.take(), "idle");

    window.ui().tree().borrow_mut().mark(node, PropHint::A11Y);
    window.poll();
    assert!(!redraws.take(), "nothing to paint");

    window.ui().tree().borrow_mut().mark(node, PropHint::PAINT);
    window.poll();
    assert!(redraws.take(), "painted again");

    window.ui().tree().borrow_mut().mark(node, PropHint::FRAME);
    window.poll();
    assert!(redraws.take(), "asks for a frame");
    assert!(PropHint::FRAME.layout().is_empty(), "invalidating nothing");

    window
        .ui()
        .tree()
        .borrow_mut()
        .mark(node, PropHint::BOX_LAYOUT);
    window.poll();
    assert!(redraws.take(), "layout changes are painted too");
}

#[test]
fn prop_changes_notify_the_redraw_trigger() {
    let width = RwSignal::new(100.0);
    let mut window = View::new(move |cx: &UiCx| {
        cx.div()
            .size(Signal::derive(move || size(px(width.get()), px(100))))
            .append();
    });
    open(&mut window);
    let redraws = Redraws::new(&window);

    width.set(200.0);
    window.poll();
    assert!(redraws.take());
}

#[test]
fn window_changes_notify_the_redraw_trigger() {
    let (mut window, _) = window_with(|_, _| {});
    let redraws = Redraws::new(&window);

    window.resize(PhysicalSize::new(200, 100), 1.0);
    window.poll();
    assert!(redraws.take());
}

#[test]
fn animation_delta_is_zero_first_then_the_frame_interval() {
    let deltas = Rc::new(RefCell::new(Vec::new()));
    let (mut window, _) = window_with({
        let deltas = deltas.clone();
        move |cx, node| animate(cx, node, move |delta| deltas.borrow_mut().push(delta))
    });
    assert_eq!(
        deltas.borrow()[0],
        Duration::ZERO,
        "zero on the first frame"
    );

    thread::sleep(Duration::from_millis(5));
    window.layout();

    let deltas = deltas.borrow();
    assert!(deltas.len() >= 2, "called on each frame");
    assert!(
        *deltas.last().unwrap() >= Duration::from_millis(5),
        "the time between frames"
    );
}

#[test]
fn animation_asks_for_the_next_frame_on_every_frame() {
    let (mut window, _) = window_with(|cx, node| animate(cx, node, |_| {}));
    let redraws = Redraws::new(&window);

    for frame in 1..=3 {
        thread::sleep(Duration::from_millis(1));
        // The mark made while laying out is painted in this frame.
        window.layout();
        window.poll();
        assert!(redraws.take(), "frame {frame} asks for the next one");
    }
}

#[test]
fn animation_while_active_stops_the_frames() {
    let active = RwSignal::new(true);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let (mut window, _) = window_with({
        let calls = calls.clone();
        move |cx, node| {
            animate_while(cx, node, active, move |delta| {
                calls.borrow_mut().push(delta)
            })
        }
    });
    let redraws = Redraws::new(&window);
    thread::sleep(Duration::from_millis(1));
    window.layout();
    window.poll();
    let before = calls.borrow().len();

    active.set(false);
    window.poll();
    redraws.take();
    window.layout();
    window.poll();
    assert!(!redraws.take(), "no frame while inactive");
    assert_eq!(calls.borrow().len(), before, "not called while inactive");

    thread::sleep(Duration::from_millis(5));
    window.layout();
    active.set(true);
    window.poll();
    assert!(redraws.take(), "asks for a frame again");
    assert_eq!(
        calls.borrow().last(),
        Some(&Duration::ZERO),
        "no jump over the inactive time"
    );
}

#[test]
fn animation_stops_with_its_owner() {
    let owner = Rc::new(RefCell::new(None::<Owner>));
    let calls = Rc::new(Cell::new(0));
    let (mut window, _) = window_with({
        let (owner, calls) = (owner.clone(), calls.clone());
        move |cx, node| {
            let child = Owner::new();
            child.with(|| animate(cx, node, move |_| calls.set(calls.get() + 1)));
            *owner.borrow_mut() = Some(child);
        }
    });
    let redraws = Redraws::new(&window);
    let called = calls.get();
    assert!(called > 0);

    owner.borrow_mut().take().expect("owner").cleanup();
    window.layout();
    window.poll();
    assert_eq!(calls.get(), called, "not called after its owner");
    assert!(!redraws.take(), "no frame without animations");
}

#[test]
fn animation_frames_change_no_layer() {
    let (mut window, _) = window_with(|cx, node| animate(cx, node, |_| {}));
    window.pipeline_mut().clear_changed_layers();

    for _ in 0..3 {
        thread::sleep(Duration::from_millis(1));
        window.poll();
        window.layout();
    }
    assert_eq!(
        window.pipeline().changed_layers().count(),
        0,
        "frames alone paint nothing again"
    );
}
