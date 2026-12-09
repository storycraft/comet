//! Layout and paint timings of a headless view holding many panels, each a
//! box with one `TEST` text, in a wrapping flex grid inside a scroll
//! container filling the viewport. Paint replays into the `anyrender` null
//! painter, so it measures the replay walk without rasterizing.
//!
//! Scenarios: the initial draw, one text change, one panel added and
//! removed, the viewport resized and scrolled, and a frame without changes.
//!
//! `cargo run --release -p example-bench-panels -- [panels] [iterations] [layer]`
//!
//! With `layer`, every panel paints in a chunk of its own.

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use anyrender::NullScenePainter;
use comet_geom::{Point as StylePoint, unit::*};
use comet_paint::style::ScrollTop;
use comet_prepaint::style::Paint;
use comet_reactivity::{cx::UiCx, prelude::*};
use comet_shell::view::View;
use comet_tree::node::NodeKey;
use dpi::PhysicalSize;
use peniko::Color;
use reactive_graph::{
    signal::{WriteSignal, signal},
    traits::{Get, Set},
};
use taffy::{FlexWrap, Overflow};

const DEFAULT_PANELS: usize = 100_000;
const DEFAULT_ITERATIONS: usize = 30;
/// Builds of the whole view for the initial draw, each costly.
const INITIAL_ITERATIONS: usize = 5;

const SIZE_A: PhysicalSize<u32> = PhysicalSize::new(1280, 720);
const SIZE_B: PhysicalSize<u32> = PhysicalSize::new(1366, 768);

/// Nodes and signals the scenarios change.
struct Handles {
    scroller: NodeKey,
    grid: NodeKey,
    /// Text of the first panel, on screen.
    first_text: WriteSignal<String>,
    /// Text of the middle panel, off screen.
    middle_text: WriteSignal<String>,
}

thread_local! {
    /// Whether every panel paints in a chunk of its own.
    static LAYER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// One panel: a box with a background holding `text`.
fn panel(cx: &UiCx, text: impl FnOnce(&UiCx)) -> NodeKey {
    let node = cx
        .div()
        .layer(LAYER.get())
        .size(size(px(120), px(40)))
        .padding(all(px(8)))
        .border_radius(all(px(6)))
        .background(Paint::Solid(Color::from_rgb8(220, 228, 240)))
        .build();
    text(&cx.within(node));
    node
}

fn static_text(cx: &UiCx) {
    cx.text("TEST").append();
}

fn build_view(panels: usize) -> (View, Handles) {
    let handles = Rc::new(RefCell::new(None));
    let view = View::new({
        let handles = handles.clone();
        move |cx: &UiCx| {
            let scroller = cx
                .div()
                .size(size(vw(100), vh(100)))
                .overflow(StylePoint::new(Overflow::Scroll, Overflow::Scroll))
                .append();
            let cx = &cx.within(scroller);
            let grid = cx
                .div()
                .flex()
                .flex_wrap(FlexWrap::Wrap)
                .gap(size(px(8), px(8)))
                .padding(all(px(8)))
                .size(size(vw(100), auto()))
                .append();
            let cx = &cx.within(grid);

            let (first, first_text) = signal(String::from("TEST"));
            let (middle, middle_text) = signal(String::from("TEST"));
            for i in 0..panels {
                let node = if i == 0 {
                    panel(cx, |cx| {
                        cx.text_with(move || first.get()).append();
                    })
                } else if i == panels / 2 {
                    panel(cx, |cx| {
                        cx.text_with(move || middle.get()).append();
                    })
                } else {
                    panel(cx, static_text)
                };
                cx.append(node);
            }

            *handles.borrow_mut() = Some(Handles {
                scroller,
                grid,
                first_text,
                middle_text,
            });
        }
    });
    let handles = handles.borrow_mut().take().unwrap();

    (view, handles)
}

#[derive(Clone, Copy, Default)]
struct Sample {
    /// Running the bindings woken by the change.
    poll: Duration,
    /// `View::layout`: input tree, fragments, pre-paint and recording the
    /// paint buffer.
    layout: Duration,
    /// `View::paint`: replaying the paint buffer into the null painter.
    paint: Duration,
    /// Damaged area, in physical pixels, or `None` when full.
    damage: Option<u64>,
}

fn frame(view: &mut View) -> Sample {
    let t0 = Instant::now();
    view.poll();
    let t1 = Instant::now();
    assert!(view.layout(), "lays out");
    let t2 = Instant::now();
    let damage = view.take_damage();
    let t3 = Instant::now();
    let mut scene = NullScenePainter::new();
    view.paint(&mut scene);
    let t4 = Instant::now();

    Sample {
        poll: t1 - t0,
        layout: t2 - t1,
        paint: t4 - t3,
        damage: (!damage.is_full()).then(|| damage.rects().iter().map(|r| r.area()).sum()),
    }
}

/// Median, min and max of `values`.
fn stats(mut values: Vec<Duration>) -> (Duration, Duration, Duration) {
    values.sort();
    (values[values.len() / 2], values[0], values[values.len() - 1])
}

fn ms(d: Duration) -> String {
    format!("{:>9.3}", d.as_secs_f64() * 1e3)
}

fn report(name: &str, samples: &[Sample]) {
    let (lm, lmin, lmax) = stats(samples.iter().map(|s| s.layout).collect());
    let (pm, pmin, pmax) = stats(samples.iter().map(|s| s.paint).collect());
    let (om, _, _) = stats(samples.iter().map(|s| s.poll).collect());
    let damage = match samples.last().and_then(|s| s.damage) {
        None => "full".to_string(),
        Some(0) => "none".to_string(),
        Some(area) => format!("{area} px²"),
    };
    println!(
        "{name:<28} {} {} {} | {} {} {} | {} | {damage}",
        ms(lm),
        ms(lmin),
        ms(lmax),
        ms(pm),
        ms(pmin),
        ms(pmax),
        ms(om),
    );
}

/// Build a panel with a static text inside the grid, placed by `place`.
fn new_panel(view: &View, grid: NodeKey, place: impl FnOnce(&UiCx, NodeKey)) -> NodeKey {
    view.owner().with(|| {
        let cx = view.ui().cx().within(grid);
        let node = panel(&cx, static_text);
        place(&cx, node);
        node
    })
}

fn first_child(view: &View, parent: NodeKey) -> NodeKey {
    view.ui()
        .tree()
        .borrow()
        .ui
        .children(parent)
        .next()
        .expect("has children")
}

fn main() {
    let mut args = std::env::args().skip(1);
    let panels: usize = args.next().map_or(DEFAULT_PANELS, |a| a.parse().unwrap());
    let iterations: usize = args
        .next()
        .map_or(DEFAULT_ITERATIONS, |a| a.parse().unwrap());

    let layer = args.next().is_some_and(|a| a == "layer");
    LAYER.set(layer);

    println!(
        "panels: {panels}, iterations: {iterations}, viewport: {}x{} @1x, chunk per panel: {layer}",
        SIZE_A.width, SIZE_A.height
    );
    println!();

    // Initial draw.
    let mut builds = Vec::new();
    let mut initial = Vec::new();
    let mut kept = None;
    for _ in 0..INITIAL_ITERATIONS {
        drop(kept.take());
        let t = Instant::now();
        let (mut view, handles) = build_view(panels);
        builds.push(t.elapsed());
        view.resize(SIZE_A, 1.0);
        initial.push(frame(&mut view));
        kept = Some((view, handles));
    }
    let (mut view, handles) = kept.unwrap();
    let (bm, bmin, bmax) = stats(builds);
    println!(
        "build UI tree (View::new): median {} ms, min {} ms, max {} ms",
        ms(bm).trim(),
        ms(bmin).trim(),
        ms(bmax).trim()
    );
    println!();
    println!(
        "{:<28} {:>9} {:>9} {:>9} | {:>9} {:>9} {:>9} | {:>9} | damage",
        "scenario (ms)", "layout", "min", "max", "paint", "min", "max", "poll"
    );
    println!("{}", "-".repeat(118));
    report("initial draw", &initial);

    let run = |view: &mut View, change: &mut dyn FnMut(&mut View, usize)| {
        // Warm up.
        for i in 0..3 {
            change(view, i);
            frame(view);
        }
        (0..iterations)
            .map(|i| {
                change(view, i + 3);
                frame(view)
            })
            .collect::<Vec<_>>()
    };
    let text = |i: usize| String::from(if i % 2 == 0 { "TEXT" } else { "TEST" });

    let s = run(&mut view, &mut |_, i| handles.first_text.set(text(i)));
    report("text change (on screen)", &s);
    let s = run(&mut view, &mut |_, i| handles.middle_text.set(text(i)));
    report("text change (off screen)", &s);

    // Add then remove, measured apart.
    let add_remove =|view: &mut View, at_start: bool| {
        let (mut adds, mut removes) = (Vec::new(), Vec::new());
        for i in 0..iterations + 3 {
            let node = new_panel(view, handles.grid, |cx, node| {
                if at_start {
                    let first = first_child(view, handles.grid);
                    cx.before(first, node);
                } else {
                    cx.append(node);
                }
            });
            let add = frame(view);
            view.ui().tree().borrow_mut().delete(node);
            let remove = frame(view);
            if i >= 3 {
                adds.push(add);
                removes.push(remove);
            }
        }
        (adds, removes)
    };
    let (adds, removes) = add_remove(&mut view, false);
    report("panel add (end)", &adds);
    report("panel remove (end)", &removes);
    let (adds, removes) = add_remove(&mut view, true);
    report("panel add (start)", &adds);
    report("panel remove (start)", &removes);

    let s = run(&mut view, &mut |view, i| {
        view.resize(if i % 2 == 0 { SIZE_B } else { SIZE_A }, 1.0)
    });
    report("viewport resize", &s);
    view.resize(SIZE_A, 1.0);
    frame(&mut view);

    let s = run(&mut view, &mut |view, i| {
        let top = if i % 2 == 0 { 4000.0 } else { 0.0 };
        view.ui()
            .tree()
            .borrow_mut()
            .set_prop(handles.scroller, ScrollTop(top));
    });
    report("viewport scroll", &s);

    let s = run(&mut view, &mut |_, _| {});
    report("nothing changed", &s);
}
