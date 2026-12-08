//! Hit testing painted buffers, ported from the hit tests of comet-layer.

mod common;

use comet_damage::region::DamageRegion;
use comet_geom::{Point as LayoutPoint, Rect as LayoutRect, StyleUnit};
use comet_layout::fragment::FragmentRef;
use comet_paint2::{
    buffer::{PaintBuffer, PaintChunkType},
    hit::chunk_points,
    painter::PaintBufferPainter,
    style::{Opacity, ScrollTop, Transform},
};
use comet_prelayout::style::bx;
use comet_prepaint::style::BorderRadius;
use comet_tree::{
    node::{Node, NodeKey},
    ui::Ui,
};
use kurbo::{Affine, Point, Rect, Vec2};
use taffy::Overflow;

use common::*;

impl Fixture {
    /// Record the whole tree into a buffer.
    fn record(&self, ui: &Ui) -> PaintBuffer {
        let mut buffer = PaintBuffer::new();
        PaintBufferPainter::new().paint(
            self.sources(ui, 1.0),
            &self.dirty,
            self.root.unwrap(),
            &mut buffer,
            &mut DamageRegion::<8>::new(),
        );
        buffer
    }
}

fn boxed(ui: &mut Ui, parent: NodeKey, props: impl comet_tree::style::StyleProps) -> NodeKey {
    let node = ui.create(Node::Box, props);
    ui.append(parent, node);
    node
}

#[test]
fn chunks_record_the_fragments_they_draw_even_without_painting_them() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let empty = boxed(&mut ui, root, (fixed(20.0, 10.0),));
    let group = boxed(
        &mut ui,
        root,
        (fixed(30.0, 30.0), padding(4.0), Opacity(0.5)),
    );
    let inner = boxed(&mut ui, group, (fixed(10.0, 10.0),));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);

    let records = |index: usize| -> Vec<(FragmentRef, Vec2)> {
        buffer.hits[buffer.chunks[index].hits.clone()]
            .iter()
            .map(|record| (record.fragment, record.offset))
            .collect()
    };
    let at = |node| FragmentRef::Box(f.box_of(node));

    // The root chunk holds the root and the box drawing nothing; the group's
    // chunk records in the group's coordinates.
    assert_eq!(
        records(0),
        [(at(root), Vec2::ZERO), (at(empty), Vec2::new(5.0, 5.0)),]
    );
    assert_eq!(buffer.chunks[0].bounds, Rect::ZERO);
    assert_eq!(
        buffer.chunks[0].hit_bounds,
        Rect::new(0.0, 0.0, 120.0, 50.0)
    );
    assert_eq!(
        records(1),
        [(at(group), Vec2::ZERO), (at(inner), Vec2::new(4.0, 4.0))]
    );
    assert_eq!(buffer.chunks[1].hit_bounds, Rect::new(0.0, 0.0, 30.0, 30.0));
}

/// `point` mapped into each chunk of `buffer`, with the chunk's source and
/// type.
fn mapped(buffer: &PaintBuffer, point: Point) -> Vec<(FragmentRef, PaintChunkType, Option<Point>)> {
    let mut points = Vec::new();
    chunk_points(&buffer.chunks, point, &mut points);

    buffer
        .chunks
        .iter()
        .zip(points)
        .map(|(chunk, point)| (chunk.source, chunk.kind, point))
        .collect()
}

fn assert_point(actual: Option<Point>, expected: Point) {
    let actual = actual.expect("the point maps into the chunk");
    assert!(
        (actual - expected).hypot() < 1e-9,
        "{actual:?} != {expected:?}"
    );
}

#[test]
fn points_map_through_transforms() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let scaled = boxed(
        &mut ui,
        root,
        (fixed(20.0, 10.0), Transform(Affine::scale(2.0))),
    );
    let collapsed = boxed(
        &mut ui,
        root,
        (fixed(20.0, 10.0), Transform(Affine::scale(0.0))),
    );
    boxed(&mut ui, collapsed, (fixed(10.0, 10.0), Opacity(0.5)));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);

    // Scaled by 2 around its center at (10, 5).
    let points = mapped(&buffer, Point::new(0.0, 0.0));
    assert_eq!(points[1].0, FragmentRef::Box(f.box_of(scaled)));
    assert_point(points[1].2, Point::new(5.0, 2.5));
    let points = mapped(&buffer, Point::new(10.0, 5.0));
    assert_point(points[1].2, Point::new(10.0, 5.0));

    // A collapsed chunk holds no point, nor do the chunks inside it.
    assert_eq!(points.len(), 4);
    assert_eq!(points[2].0, FragmentRef::Box(f.box_of(collapsed)));
    assert_eq!(points[2].2, None);
    assert_eq!(points[3].2, None);
}

#[test]
fn points_scroll_into_contents_inside_their_clip() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let scroller = boxed(
        &mut ui,
        root,
        (fixed(50.0, 30.0), border(2.0), hidden(), ScrollTop(10.0)),
    );
    for _ in 0..3 {
        boxed(&mut ui, scroller, (fixed(40.0, 20.0),));
    }

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);

    let points = mapped(&buffer, Point::new(10.0, 10.0));
    assert_eq!(
        (points[1].0, points[1].1),
        (
            FragmentRef::Box(f.box_of(scroller)),
            PaintChunkType::Contents
        )
    );
    assert_point(points[0].2, Point::new(10.0, 10.0));
    assert_point(points[1].2, Point::new(5.0, 15.0));

    // Below the container, where the third row would scroll to.
    assert_eq!(mapped(&buffer, Point::new(10.0, 40.0))[1].2, None);
}

#[test]
fn clips_on_one_axis_bound_points_on_that_axis_only() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let clipper = boxed(
        &mut ui,
        root,
        (
            fixed(40.0, 20.0),
            bx::Overflow(LayoutPoint::new(Overflow::Clip, Overflow::Visible)),
        ),
    );
    boxed(&mut ui, clipper, (fixed(40.0, 60.0),));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);

    assert_point(
        mapped(&buffer, Point::new(10.0, 50.0))[1].2,
        Point::new(10.0, 50.0),
    );
    assert_eq!(mapped(&buffer, Point::new(45.0, 10.0))[1].2, None);
}

#[test]
fn clips_on_both_axes_follow_rounded_corners() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let radius = BorderRadius(LayoutRect::new_all(StyleUnit::Px(10.0).into()));
    let rounded = boxed(&mut ui, root, (fixed(40.0, 20.0), hidden(), radius));
    boxed(&mut ui, rounded, (fixed(40.0, 20.0),));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);

    assert_eq!(mapped(&buffer, Point::new(0.5, 0.5))[1].2, None);
    assert_point(
        mapped(&buffer, Point::new(20.0, 0.5))[1].2,
        Point::new(20.0, 0.5),
    );
}
