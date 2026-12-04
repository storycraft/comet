//! Layers whose contents changed, for renderers keeping them between frames.

use std::{cell::Cell, rc::Rc};

use comet_geometry::{AutoValue, Point as StylePoint, unit::*};
use comet_paint::{
    layer::PaintLayerKey,
    painter::{CometCompositePainter, LayerPart},
    style::Paint,
};
use comet_reactivity::{cx::UiCx, style::Styled};
use comet_shell::view::View;
use comet_tree::node::NodeKey;
use dpi::PhysicalSize;
use kurbo::{Point, Rect, Vec2};
use peniko::Color;
use reactive_graph::{
    signal::RwSignal,
    traits::{Get, Set},
    wrappers::read::Signal,
};
use taffy::Overflow;

/// Signals the child layer of the window follows.
#[derive(Clone, Copy)]
struct Styles {
    red: RwSignal<u8>,
    layered: RwSignal<bool>,
    z_index: RwSignal<AutoValue<i32>>,
    width: RwSignal<f64>,
}

/// A window whose root holds a box starting a layer, with a child box
/// painting in it, and the nodes of both.
fn window() -> (View, Styles, NodeKey, NodeKey) {
    let styles = Styles {
        red: RwSignal::new(0),
        layered: RwSignal::new(true),
        z_index: RwSignal::new(AutoValue::Auto),
        width: RwSignal::new(50.0),
    };
    let nodes = Rc::new(Cell::new(None));
    let mut window = View::new({
        let nodes = nodes.clone();
        move |cx: &UiCx| {
            let layer = cx
                .div()
                .size(size(px(200), px(200)))
                .layer(Signal::derive(move || styles.layered.get()))
                .z_index(Signal::derive(move || styles.z_index.get()))
                .append();
            let child = cx
                .within(layer)
                .div()
                .size(Signal::derive(move || size(px(styles.width.get()), px(50))))
                .background(Signal::derive(move || {
                    Paint::Solid(Color::from_rgb8(styles.red.get(), 0, 0))
                }))
                .append();
            nodes.set(Some((layer, child)));
        }
    });
    window.resize(PhysicalSize::new(400, 300), 1.0);
    frame(&mut window);
    let (layer, child) = nodes.get().expect("the boxes are built");

    (window, styles, layer, child)
}

fn frame(window: &mut View) {
    window.poll();
    assert!(window.layout());
}

fn layer_of(window: &View, node: NodeKey) -> PaintLayerKey {
    let trees = &window.pipeline().trees;

    trees
        .layers
        .layer_of(trees.box_fragment(node).expect("laid out"))
        .expect("starts a layer")
}

fn changed(window: &mut View) -> Vec<PaintLayerKey> {
    let changed = window.pipeline().changed_layers().collect();
    window.pipeline_mut().clear_changed_layers();

    changed
}

#[test]
fn first_layout_changes_every_layer() {
    let (mut window, _, layer, _) = window();
    let root = window.pipeline().layer_root().unwrap();

    assert_eq!(changed(&mut window), [root, layer_of(&window, layer)]);
    frame(&mut window);
    assert!(changed(&mut window).is_empty(), "nothing changed since");
}

#[test]
fn paint_changes_change_the_enclosing_layer() {
    let (mut window, styles, layer, _) = window();
    changed(&mut window);

    styles.red.set(255);
    frame(&mut window);
    assert_eq!(changed(&mut window), [layer_of(&window, layer)]);
}

#[test]
fn layout_changes_change_the_enclosing_layer() {
    let (mut window, styles, layer, _) = window();
    changed(&mut window);

    styles.width.set(80.0);
    frame(&mut window);
    assert!(changed(&mut window).contains(&layer_of(&window, layer)));
}

#[test]
fn compositing_changes_change_no_layer() {
    let (mut window, styles, _, _) = window();
    changed(&mut window);

    styles.z_index.set(AutoValue::Value(1));
    frame(&mut window);
    assert!(changed(&mut window).is_empty());
}

#[test]
fn losing_a_layer_changes_its_parent() {
    let (mut window, styles, _, _) = window();
    let root = window.pipeline().layer_root().unwrap();
    changed(&mut window);

    // The box paints in the root layer from now on.
    styles.layered.set(false);
    frame(&mut window);
    assert_eq!(changed(&mut window), [root]);
}

#[test]
fn viewport_changes_change_every_layer() {
    let (mut window, _, layer, _) = window();
    let root = window.pipeline().layer_root().unwrap();
    changed(&mut window);

    window.resize(PhysicalSize::new(300, 300), 1.0);
    frame(&mut window);
    assert_eq!(changed(&mut window), [root, layer_of(&window, layer)]);
}

#[test]
fn changes_add_up_until_cleared() {
    let (mut window, styles, layer, _) = window();
    changed(&mut window);

    styles.red.set(255);
    frame(&mut window);
    frame(&mut window);
    assert_eq!(changed(&mut window), [layer_of(&window, layer)]);
}

#[test]
fn scrolling_changes_no_layer() {
    let top = RwSignal::new(0.0);
    let nodes = Rc::new(Cell::new(None));
    let mut window = View::new({
        let nodes = nodes.clone();
        move |cx: &UiCx| {
            let scroller = cx
                .div()
                .size(size(px(100), px(100)))
                .overflow(StylePoint::new(Overflow::Visible, Overflow::Scroll))
                .scroll_top(Signal::derive(move || top.get()))
                .append();
            let rows = [0, 1, 2].map(|_| {
                cx.within(scroller)
                    .div()
                    .size(size(px(100), px(100)))
                    .background(Paint::Solid(Color::from_rgb8(255, 0, 0)))
                    .append()
            });
            nodes.set(Some((scroller, rows)));
        }
    });
    window.resize(PhysicalSize::new(400, 300), 1.0);
    frame(&mut window);
    let (scroller, rows) = nodes.get().expect("the boxes are built");
    changed(&mut window);

    top.set(150.0);
    frame(&mut window);
    assert!(changed(&mut window).is_empty(), "only composited elsewhere");
    let trees = &window.pipeline().trees;
    assert_eq!(
        trees.scroll(trees.box_fragment(scroller).unwrap()),
        Vec2::new(0.0, 150.0)
    );

    // Hits still follow the scroll: 150 down, the middle row is at the top.
    let hit = window.pipeline_mut().hit(Point::new(50.0, 10.0));
    assert_eq!(hit.map(|hit| hit.node), Some(rows[1]));
}

#[test]
fn layer_bounds_hold_the_outlines_of_descendants() {
    let nodes = Rc::new(Cell::new(None));
    let mut window = View::new({
        let nodes = nodes.clone();
        move |cx: &UiCx| {
            let layer = cx
                .div()
                .size(size(px(100), px(100)))
                .layer(true)
                .append();
            // Filling the layer's box, its outline reaching past it.
            cx.within(layer)
                .div()
                .size(size(px(100), px(100)))
                .outline_width(px(2))
                .outline_offset(px(2))
                .outline_fill(Paint::Solid(Color::from_rgb8(0, 0, 255)))
                .append();
            nodes.set(Some(layer));
        }
    });
    window.resize(PhysicalSize::new(400, 300), 1.0);
    frame(&mut window);
    let layer = layer_of(&window, nodes.get().expect("the boxes are built"));

    let bounds = window
        .with_paint_frame(|frame| {
            frame.layer_contents_bounds(
                &mut CometCompositePainter::new(),
                layer,
                LayerPart::Whole,
            )
        })
        .flatten();
    assert_eq!(bounds, Some(Rect::new(-4.0, -4.0, 104.0, 104.0)));
}
