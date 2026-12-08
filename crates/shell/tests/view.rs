//! Input dispatch to nodes, focus and scrolling of a headless window, with
//! handlers set through the `InputStyled` helpers.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use comet_geom::{Point as StylePoint, unit::*};
use comet_reactivity::{cx::UiCx, style::Styled};
use comet_shell::{style::InputStyled, view::View};
use comet_tree::node::NodeKey;
use dpi::{PhysicalPosition, PhysicalSize};
use reactive_graph::{
    effect::RenderEffect,
    traits::{GetUntracked, Set, Track},
};
use taffy::Overflow;
use ui_events::{
    ScrollDelta,
    keyboard::{Code, Key, KeyState, KeyboardEvent, Modifiers, NamedKey},
    pointer::{
        PointerButton, PointerButtonEvent, PointerEvent, PointerId, PointerInfo,
        PointerScrollEvent, PointerState, PointerType, PointerUpdate,
    },
};

type Log = Rc<RefCell<Vec<String>>>;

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

const MOUSE: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Mouse,
};

fn state(x: f64, y: f64) -> PointerState {
    PointerState {
        position: PhysicalPosition::new(x, y),
        count: 1,
        ..Default::default()
    }
}

fn down(x: f64, y: f64) -> PointerEvent {
    PointerEvent::Down(PointerButtonEvent {
        button: Some(PointerButton::Primary),
        pointer: MOUSE,
        state: state(x, y),
    })
}

fn up(x: f64, y: f64) -> PointerEvent {
    PointerEvent::Up(PointerButtonEvent {
        button: Some(PointerButton::Primary),
        pointer: MOUSE,
        state: state(x, y),
    })
}

fn moved(x: f64, y: f64) -> PointerEvent {
    PointerEvent::Move(PointerUpdate {
        pointer: MOUSE,
        current: state(x, y),
        coalesced: Vec::new(),
        predicted: Vec::new(),
    })
}

fn key_down(key: Key, modifiers: Modifiers) -> KeyboardEvent {
    KeyboardEvent {
        state: KeyState::Down,
        key,
        code: Code::Unidentified,
        modifiers,
        ..Default::default()
    }
}

fn logger(log: &Log, name: &'static str) -> impl Fn(&str) + Clone + 'static {
    let log = log.clone();
    move |event| log.borrow_mut().push(format!("{name}:{event}"))
}

struct Nodes {
    outer: NodeKey,
    inner: NodeKey,
    second: NodeKey,
}

/// `outer` (0,0)-(200,100) holds `inner` (0,0)-(100,50); `second` is below
/// at (0,100)-(200,200). All are focusable.
fn window(log: &Log) -> (View, Rc<RefCell<Option<Nodes>>>) {
    let nodes = Rc::new(RefCell::new(None));
    let window = View::new({
        let log = log.clone();
        let nodes = nodes.clone();
        move |root: &UiCx| {
            let cx = root;
            let outer_log = logger(&log, "outer");
            let inner_log = logger(&log, "inner");
            let second_log = logger(&log, "second");
            let inner;

            let outer = cx
                .div()
                .size(size(px(200), px(100)))
                .focusable(true)
                .on_click({
                    let log = outer_log.clone();
                    move |_, _| log("click")
                })
                .on_key_down({
                    let log = outer_log.clone();
                    move |cx, _| log(&format!("key({:?})", cx.target() == cx.current_target()))
                })
                .on_focus({
                    let log = outer_log.clone();
                    move |_, _| log("focus")
                })
                .on_blur(move |_, _| outer_log("blur"))
                .build();
            {
                let cx = &cx.within(outer);
                let key = cx
                    .div()
                    .size(size(px(100), px(50)))
                    .focusable(true)
                    .on_click({
                        let log = inner_log.clone();
                        move |_, _| log("click")
                    })
                    .on_hover(move |entered| inner_log(if entered { "enter" } else { "leave" }))
                    .append();
                inner = Some(key);
            }
            let second = cx
                .div()
                .size(size(px(200), px(100)))
                .focusable(true)
                .on_focus(move |_, _| second_log("focus"))
                .append();

            *nodes.borrow_mut() = Some(Nodes {
                outer,
                inner: inner.unwrap(),
                second,
            });
            {
                let built = root.div();
                let built_key = built.append();
                let cx = &cx.within(built_key);
                adopt(cx, [outer, second]);
                built_key
            }
        }
    });

    (window, nodes)
}

/// The first node the root component built.
fn top(window: &View) -> NodeKey {
    let tree = window.ui().tree().borrow();
    tree.ui
        .children(window.root())
        .next()
        .expect("a top-level node")
}

fn open(window: &mut View) {
    window.resize(PhysicalSize::new(400, 300), 1.0);
    window.poll();
    assert!(window.layout(), "lays out");
}

/// Place `nodes` at the end of `cx`'s parent, in order, moving those
/// built elsewhere.
fn adopt(cx: &UiCx, nodes: impl IntoIterator<Item = NodeKey>) {
    for node in nodes {
        cx.append(node);
    }
}

#[test]
fn click_bubbles_from_the_target() {
    let log = Log::default();
    let (mut window, _) = window(&log);
    open(&mut window);

    window.pointer_event(&down(10.0, 10.0));
    window.pointer_event(&up(10.0, 10.0));
    window.poll();

    assert_eq!(
        *log.borrow(),
        ["inner:click", "outer:click"].map(String::from),
        "clicked inner, then its ancestor"
    );
}

#[test]
fn click_requires_release_over_the_pressed_node() {
    let log = Log::default();
    let (mut window, _) = window(&log);
    open(&mut window);

    window.pointer_event(&down(10.0, 10.0));
    window.pointer_event(&up(10.0, 150.0));

    assert!(
        !log.borrow().iter().any(|entry| entry.ends_with("click")),
        "no click when released elsewhere: {:?}",
        log.borrow()
    );
}

#[test]
fn stop_propagation_skips_ancestors() {
    let log = Log::default();
    let stopper = Rc::new(RefCell::new(None));
    let mut window = View::new({
        let log = log.clone();
        let stopper = stopper.clone();
        move |cx: &UiCx| {
            let parent_log = logger(&log, "parent");
            {
                let built = cx
                    .div()
                    .size(size(px(100), px(100)))
                    .on_pointer_down(move |_, _| parent_log("down"));
                let built_key = built.append();
                let cx = &cx.within(built_key);
                let child_log = logger(&log, "child");
                let key = cx
                    .div()
                    .size(size(px(50), px(50)))
                    .on_pointer_down(move |cx, _| {
                        child_log("down");
                        cx.stop_propagation();
                    })
                    .append();
                *stopper.borrow_mut() = Some(key);
                built_key
            }
        }
    });
    open(&mut window);

    window.pointer_event(&down(10.0, 10.0));

    assert_eq!(*log.borrow(), ["child:down"].map(String::from));
}

#[test]
fn hover_enters_and_leaves() {
    let log = Log::default();
    let (mut window, _) = window(&log);
    open(&mut window);

    window.pointer_event(&moved(10.0, 10.0));
    window.pointer_event(&moved(20.0, 20.0));
    window.pointer_event(&moved(150.0, 20.0));
    window.pointer_event(&PointerEvent::Leave(MOUSE));

    assert_eq!(
        *log.borrow(),
        ["inner:enter", "inner:leave"].map(String::from),
        "entered once, left when moving to outer"
    );
}

const TOUCH: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Touch,
};

fn touch(event: PointerEvent) -> PointerEvent {
    match event {
        PointerEvent::Down(event) => PointerEvent::Down(PointerButtonEvent {
            button: None,
            pointer: TOUCH,
            ..event
        }),
        PointerEvent::Up(event) => PointerEvent::Up(PointerButtonEvent {
            button: None,
            pointer: TOUCH,
            ..event
        }),
        PointerEvent::Move(event) => PointerEvent::Move(PointerUpdate {
            pointer: TOUCH,
            ..event
        }),
        event => event,
    }
}

#[test]
fn tap_enters_clicks_and_leaves() {
    let log = Log::default();
    let (mut window, _) = window(&log);
    open(&mut window);

    window.pointer_event(&touch(down(10.0, 10.0)));
    assert!(
        window.state().pointer_inside.get_untracked(),
        "inside when down"
    );
    window.pointer_event(&touch(up(10.0, 10.0)));

    assert_eq!(
        *log.borrow(),
        ["inner:enter", "inner:click", "outer:click", "inner:leave"].map(String::from),
        "entered when down, left after the click"
    );
    assert!(
        !window.state().pointer_inside.get_untracked(),
        "outside when up"
    );
}

#[test]
fn cancelled_touch_leaves() {
    let log = Log::default();
    let (mut window, _) = window(&log);
    open(&mut window);

    window.pointer_event(&touch(down(10.0, 10.0)));
    window.pointer_event(&touch(moved(20.0, 20.0)));
    window.pointer_event(&PointerEvent::Cancel(TOUCH));

    assert_eq!(
        *log.borrow(),
        ["inner:enter", "inner:leave"].map(String::from)
    );
    assert!(!window.state().pointer_inside.get_untracked());
}

#[test]
fn press_focuses_the_nearest_focusable_node() {
    let log = Log::default();
    let (mut window, nodes) = window(&log);
    open(&mut window);
    let (outer, second) = {
        let nodes = nodes.borrow();
        let nodes = nodes.as_ref().unwrap();
        (nodes.outer, nodes.second)
    };

    window.pointer_event(&down(150.0, 20.0));
    assert_eq!(window.focused(), Some(outer));
    assert_eq!(window.state().focused_node.get_untracked(), Some(outer));

    window.pointer_event(&down(10.0, 150.0));
    assert_eq!(window.focused(), Some(second));
    assert_eq!(
        *log.borrow(),
        ["outer:focus", "outer:blur", "second:focus"].map(String::from)
    );

    // Pressing outside every focusable node clears the focus.
    window.pointer_event(&down(350.0, 250.0));
    assert_eq!(window.focused(), None);
}

#[test]
fn keys_go_to_the_focused_node_and_tab_moves_focus() {
    let log = Log::default();
    let (mut window, nodes) = window(&log);
    open(&mut window);
    let (outer, inner, second) = {
        let nodes = nodes.borrow();
        let nodes = nodes.as_ref().unwrap();
        (nodes.outer, nodes.inner, nodes.second)
    };

    let tab = key_down(Key::Named(NamedKey::Tab), Modifiers::empty());
    let back_tab = key_down(Key::Named(NamedKey::Tab), Modifiers::SHIFT);

    window.keyboard_event(&tab);
    assert_eq!(window.focused(), Some(outer), "tree order starts at outer");
    window.keyboard_event(&tab);
    assert_eq!(window.focused(), Some(inner));
    window.keyboard_event(&tab);
    assert_eq!(window.focused(), Some(second));
    window.keyboard_event(&tab);
    assert_eq!(window.focused(), Some(outer), "wraps around");
    window.keyboard_event(&back_tab);
    assert_eq!(window.focused(), Some(second), "shift goes back");

    log.borrow_mut().clear();
    window.keyboard_event(&tab);
    window.keyboard_event(&tab);
    window.keyboard_event(&key_down(Key::Character("a".into()), Modifiers::empty()));
    assert_eq!(
        log.borrow().last().map(String::as_str),
        Some("outer:key(false)"),
        "a key on inner bubbles to outer"
    );
}

#[test]
fn focus_follows_the_focused_node_signal() {
    let log = Log::default();
    let (mut window, nodes) = window(&log);
    open(&mut window);
    let second = nodes.borrow().as_ref().unwrap().second;

    window.state().focused_node.set(Some(second));
    window.poll();

    assert_eq!(window.focused(), Some(second));
    assert_eq!(*log.borrow(), ["second:focus"].map(String::from));
}

#[test]
fn wheel_scrolls_the_innermost_scroll_container() {
    let mut window = View::new(|cx: &UiCx| {
        let cx = &cx.within(
            cx.div()
                .size(size(px(100), px(100)))
                .overflow(StylePoint::new(Overflow::Scroll, Overflow::Scroll))
                .append(),
        );
        cx.div().size(size(px(100), px(300))).append();
    });
    open(&mut window);
    let scroller = top(&window);
    let redraws = Redraws::new(&window);

    window.pointer_event(&PointerEvent::Scroll(PointerScrollEvent {
        pointer: MOUSE,
        delta: ScrollDelta::LineDelta(0.0, -1.0),
        state: state(10.0, 10.0),
    }));
    window.poll();

    let top = window
        .ui()
        .tree()
        .borrow()
        .ui
        .prop::<comet_paint2::style::ScrollTop>(scroller)
        .map(|top| top.0);
    assert_eq!(top, Some(40.0), "one line down");
    assert!(redraws.take(), "the scroll asks for a frame");
}

#[test]
fn wheel_does_not_pass_to_outer_container_at_the_end() {
    let inner = Rc::new(Cell::new(None));
    let mut window = View::new({
        let inner = inner.clone();
        move |cx: &UiCx| {
            let cx = &cx.within(scroll_box(cx).append());
            let key = scroll_box(cx).append();
            cx.within(key).div().size(size(px(100), px(300))).append();
            inner.set(Some(key));
            vec![key, cx.div().size(size(px(100), px(300))).append()];
        }
    });
    open(&mut window);
    let inner = inner.get().unwrap();

    // Up, while the inner container is already at its top.
    window.pointer_event(&PointerEvent::Scroll(PointerScrollEvent {
        pointer: MOUSE,
        delta: ScrollDelta::LineDelta(0.0, 1.0),
        state: state(10.0, 10.0),
    }));
    assert_eq!(scroll_top(&window, inner), 0.0);
    assert_eq!(scroll_top(&window, top(&window)), 0.0, "not passed out");

    // Down, past the end of the inner container.
    for _ in 0..20 {
        window.pointer_event(&PointerEvent::Scroll(PointerScrollEvent {
            pointer: MOUSE,
            delta: ScrollDelta::LineDelta(0.0, -1.0),
            state: state(10.0, 10.0),
        }));
    }
    assert_eq!(scroll_top(&window, inner), 200.0, "at its end");
    assert_eq!(scroll_top(&window, top(&window)), 0.0, "not passed out");
}

#[test]
fn keys_do_not_click_the_focused_node() {
    let log = Log::default();
    let (mut window, nodes) = window(&log);
    open(&mut window);
    let inner = nodes.borrow().as_ref().unwrap().inner;

    window.state().focused_node.set(Some(inner));
    window.poll();
    let space = key_down(Key::Character(" ".into()), Modifiers::empty());
    window.keyboard_event(&key_down(Key::Named(NamedKey::Enter), Modifiers::empty()));
    window.keyboard_event(&space);
    window.keyboard_event(&KeyboardEvent {
        state: KeyState::Up,
        ..space
    });

    assert!(
        !log.borrow().iter().any(|entry| entry.ends_with("click")),
        "clicking with keys is left to components: {:?}",
        log.borrow()
    );
}

/// A focusable 100×50 row.
fn row(cx: &UiCx, rows: &RefCell<Vec<NodeKey>>) -> NodeKey {
    let key = cx
        .div()
        .size(size(px(100), px(50)))
        .focusable(true)
        .append();
    rows.borrow_mut().push(key);
    key
}

/// A 100×100 container scrolling both ways.
fn scroll_box(cx: &UiCx) -> comet_reactivity::cx::NodeBuild<'_> {
    cx.div()
        .size(size(px(100), px(100)))
        .overflow(StylePoint::new(Overflow::Scroll, Overflow::Scroll))
}

fn scroll_top(window: &View, node: NodeKey) -> f64 {
    window
        .ui()
        .tree()
        .borrow()
        .ui
        .prop::<comet_paint2::style::ScrollTop>(node)
        .map_or(0.0, |top| top.0)
}

/// A scroll box holding `count` rows, as the root.
fn list(count: usize) -> (View, Rc<RefCell<Vec<NodeKey>>>) {
    let rows = Rc::new(RefCell::new(Vec::new()));
    let window = View::new({
        let rows = rows.clone();
        move |cx: &UiCx| {
            let cx = &cx.within(scroll_box(cx).append());
            for _ in 0..count {
                row(cx, &rows);
            }
        }
    });

    (window, rows)
}

#[test]
fn focus_scrolls_the_node_into_view() {
    let (mut window, _) = list(6);
    open(&mut window);
    let root = top(&window);
    let tab = key_down(Key::Named(NamedKey::Tab), Modifiers::empty());
    let back = key_down(Key::Named(NamedKey::Tab), Modifiers::SHIFT);
    let press = |window: &mut View, key: &KeyboardEvent| {
        window.keyboard_event(key);
        window.poll();
        window.layout();
        scroll_top(window, root)
    };

    assert_eq!(press(&mut window, &tab), 0.0, "row 0 is visible");
    assert_eq!(press(&mut window, &tab), 0.0, "row 1 is visible");
    assert_eq!(press(&mut window, &tab), 50.0, "row 2 ends at the bottom");
    assert_eq!(press(&mut window, &tab), 100.0, "row 3 ends at the bottom");
    assert_eq!(press(&mut window, &back), 100.0, "row 2 is still visible");
    assert_eq!(press(&mut window, &back), 50.0, "row 1 starts at the top");
    assert_eq!(press(&mut window, &back), 0.0, "row 0 starts at the top");
}

#[test]
fn focus_before_the_first_layout_is_revealed_by_it() {
    let (mut window, rows) = list(5);
    let last = *rows.borrow().last().unwrap();

    window.state().focused_node.set(Some(last));
    window.poll();
    assert_eq!(window.focused(), Some(last));
    let redraws = Redraws::new(&window);
    window.resize(PhysicalSize::new(400, 300), 1.0);
    window.poll();
    redraws.take();
    window.layout();
    window.poll();

    assert_eq!(
        scroll_top(&window, top(&window)),
        150.0,
        "the last row ends at the bottom"
    );
    assert!(redraws.take(), "the scroll asks for a frame");
}

#[test]
fn focus_scrolls_nested_containers_from_the_innermost() {
    let rows = Rc::new(RefCell::new(Vec::new()));
    let inner = Rc::new(RefCell::new(None));
    let mut window = View::new({
        let (rows, inner) = (rows.clone(), inner.clone());
        move |cx: &UiCx| {
            let cx = &cx.within(scroll_box(cx).append());
            cx.div().size(size(px(100), px(150))).append();
            let key = scroll_box(cx).append();
            {
                let cx = &cx.within(key);
                for _ in 0..4 {
                    row(cx, &rows);
                }
            }
            *inner.borrow_mut() = Some(key);
        }
    });
    open(&mut window);
    let inner = inner.borrow().unwrap();
    let last = *rows.borrow().last().unwrap();

    window.state().focused_node.set(Some(last));
    window.poll();

    assert_eq!(
        scroll_top(&window, inner),
        100.0,
        "the row ends at the inner bottom"
    );
    assert_eq!(
        scroll_top(&window, top(&window)),
        150.0,
        "the inner box scrolled to show the row"
    );
}

#[test]
fn focus_scrolls_an_inline_element_into_view() {
    use comet_prelayout::style::bx::DisplayOuter;

    // A focusable span at the end of a paragraph wrapping far below the
    // scroll box: it has no box of its own, only pieces on its lines.
    let span = Rc::new(RefCell::new(None));
    let mut window = View::new({
        let span = span.clone();
        move |cx: &UiCx| {
            let cx = &cx.within(scroll_box(cx).append());
            cx.text("word ".repeat(60)).append();
            let key = cx
                .div()
                .display_outer(DisplayOuter::Inline)
                .focusable(true)
                .append();
            cx.within(key).text("target").append();
            *span.borrow_mut() = Some(key);
        }
    });
    open(&mut window);
    let span = span.borrow().unwrap();
    let range = window
        .pipeline()
        .trees
        .scroll_range(top(&window))
        .expect("a scroll container");
    assert!(range.y > 0.0, "the paragraph overflows: {range:?}");

    window.state().focused_node.set(Some(span));
    window.poll();

    let top = scroll_top(&window, top(&window));
    assert!(
        top > 0.0 && top <= range.y,
        "scrolled down to the span: {top} of {}",
        range.y
    );
}
