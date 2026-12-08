//! Scrolled layers.

use std::{cell::Cell, rc::Rc};

use comet_geom::{Point as StylePoint, unit::*};
use comet_prepaint::style::Paint;
use comet_reactivity::{cx::UiCx, style::Styled};
use comet_shell::view::View;
use dpi::PhysicalSize;
use kurbo::{Point, Vec2};
use peniko::Color;
use reactive_graph::{
    signal::RwSignal,
    traits::{Get, Set},
    wrappers::read::Signal,
};
use taffy::Overflow;

fn frame(window: &mut View) {
    window.poll();
    assert!(window.layout());
}

#[test]
fn hits_follow_the_scroll() {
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

    top.set(150.0);
    frame(&mut window);
    let trees = &window.pipeline().trees;
    assert_eq!(
        trees.scroll(trees.box_fragment(scroller).unwrap()),
        Vec2::new(0.0, 150.0)
    );

    // Hits still follow the scroll: 150 down, the middle row is at the top.
    let hit = window.pipeline_mut().hit(Point::new(50.0, 10.0));
    assert_eq!(hit.map(|hit| hit.node), Some(rows[1]));
}
