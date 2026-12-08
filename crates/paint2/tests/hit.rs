//! Hit testing painted buffers, ported from the hit tests of comet-layer.

mod common;

use comet_damage::region::DamageRegion;
use comet_geom::AutoValue;
use comet_geom::{Point as LayoutPoint, Rect as LayoutRect, StyleUnit};
use comet_layout::fragment::FragmentRef;
use comet_paint2::style::ZIndex;
use comet_paint2::{
    buffer::{PaintBuffer, PaintChunkType},
    hit::{HitTestResult, PaintHitTester, chunk_points},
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
    /// Hit test `buffer`, painted from the fixture, at `point`.
    fn hit(&self, buffer: &PaintBuffer, point: Point) -> Option<HitTestResult> {
        PaintHitTester::new().hit(buffer, &self.fragments, &self.prepaint, point)
    }

    /// The fragment hit at `point` of a fresh paint.
    fn hit_at(&self, ui: &Ui, point: Point) -> Option<FragmentRef> {
        self.hit(&self.record(ui), point).map(|hit| hit.fragment)
    }

    /// The fragments on the path to the fragment hit at `point`, with their
    /// positions.
    fn hit_path(&self, buffer: &PaintBuffer, point: Point) -> Vec<(FragmentRef, Point)> {
        let mut tester = PaintHitTester::new();
        let mut cursor = tester.cursor(point);
        let mut path = Vec::new();
        while let Some(hit) = cursor.hit_next(buffer, &self.fragments, &self.prepaint) {
            path.push((hit.fragment, hit.position));
        }
        path
    }

    /// The item of an inline item.
    fn inline_source(&self, fragment: FragmentRef) -> comet_prelayout::input::LayoutInputKey {
        let FragmentRef::Inline { owner, index } = fragment else {
            panic!("{fragment:?} is not an inline item");
        };
        self.fragments.inline_layout(owner).unwrap().items[index as usize].source
    }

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

#[test]
fn later_siblings_hit_over_earlier_ones_and_children_over_parents() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (fixed(100.0, 100.0),));
    let absolute = || bx::Position(taffy::Position::Absolute);
    let under = boxed(&mut ui, root, (fixed(40.0, 40.0), absolute()));
    boxed(&mut ui, under, (fixed(10.0, 10.0),));
    let over = boxed(&mut ui, root, (fixed(20.0, 20.0), absolute()));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);
    let at = |node| Some(FragmentRef::Box(f.box_of(node)));

    let hit = f.hit(&buffer, Point::new(5.0, 5.0)).unwrap();
    assert_eq!(Some(hit.fragment), at(over));
    assert_eq!(hit.position, Point::new(5.0, 5.0));
    assert_eq!(
        f.hit(&buffer, Point::new(30.0, 30.0))
            .map(|hit| hit.fragment),
        at(under)
    );
    assert_eq!(
        f.hit(&buffer, Point::new(60.0, 60.0))
            .map(|hit| hit.fragment),
        at(root)
    );
    assert_eq!(f.hit(&buffer, Point::new(150.0, 60.0)), None);

    // The child is under the box drawn later.
    assert_eq!(
        f.hit(&buffer, Point::new(8.0, 8.0)).map(|hit| hit.fragment),
        at(over)
    );
}

#[test]
fn chunks_drawn_later_hit_first() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let grouped = boxed(&mut ui, root, (fixed(40.0, 40.0), Opacity(0.0)));
    let inner = boxed(&mut ui, grouped, (fixed(10.0, 10.0), padding(1.0)));
    let raised = boxed(
        &mut ui,
        root,
        (fixed(20.0, 20.0), ZIndex(AutoValue::Value(1))),
    );
    let lowered = boxed(
        &mut ui,
        root,
        (fixed(20.0, 20.0), ZIndex(AutoValue::Value(-1))),
    );
    let _ = lowered;

    let mut f = Fixture::default();
    f.build(&ui, root);
    let at = |node| Some(FragmentRef::Box(f.box_of(node)));

    // Fully transparent boxes are still hit, inside their own chunk.
    let buffer = f.record(&ui);
    let hit = f.hit(&buffer, Point::new(5.0, 5.0)).unwrap();
    assert_eq!(Some(hit.fragment), at(inner));
    assert_eq!(f.hit_at(&ui, Point::new(30.0, 30.0)), at(grouped));

    // The raised box paints over the boxes before it; the lowered one, at
    // y = 60, paints right over the root.
    assert_eq!(f.hit_at(&ui, Point::new(5.0, 45.0)), at(raised));
    assert_eq!(f.hit_at(&ui, Point::new(5.0, 65.0)), at(lowered));
}

#[test]
fn escaped_stacking_contexts_hit_inside_the_clips_they_escape() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let scroller = boxed(
        &mut ui,
        root,
        (fixed(50.0, 30.0), border(2.0), hidden(), ScrollTop(10.0)),
    );
    let rows: Vec<_> = (0..3)
        .map(|_| boxed(&mut ui, scroller, (fixed(40.0, 20.0),)))
        .collect();
    ui.set_props(rows[0], (ZIndex(AutoValue::Value(1)),));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);
    let at = |node| Some(FragmentRef::Box(f.box_of(node)));

    // The first row is scrolled to y = -3, partly out of the clip.
    let hit = f.hit(&buffer, Point::new(10.0, 10.0)).unwrap();
    assert_eq!(Some(hit.fragment), at(rows[0]));
    assert_eq!(hit.position, Point::new(3.0, 13.0));
    assert_eq!(
        f.hit(&buffer, Point::new(10.0, 2.0))
            .map(|hit| hit.fragment),
        at(root)
    );
    assert_eq!(
        f.hit(&buffer, Point::new(10.0, 25.0))
            .map(|hit| hit.fragment),
        at(rows[1])
    );
    // The third row records past the clip, where only the root is hit.
    assert_eq!(
        f.hit(&buffer, Point::new(10.0, 38.0))
            .map(|hit| hit.fragment),
        at(root)
    );

    // Its path passes through the container it escaped, scrolled.
    let at = |node| FragmentRef::Box(f.box_of(node));
    assert_eq!(
        f.hit_path(&buffer, Point::new(10.0, 10.0)),
        [
            (at(root), Point::new(10.0, 10.0)),
            (at(scroller), Point::new(5.0, 5.0)),
            (at(rows[0]), Point::new(3.0, 13.0)),
        ]
    );
}

#[test]
fn glyph_runs_hit_over_the_pieces_holding_them() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let span = boxed(&mut ui, root, (bx::DisplayOuter::Inline,));
    let word = text(&mut ui, span, "word");

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);

    // The piece is recorded, under the glyph run covering it.
    let sources: Vec<_> = buffer.hits[buffer.chunks[0].hits.clone()]
        .iter()
        .filter(|record| matches!(record.fragment, FragmentRef::Inline { .. }))
        .map(|record| f.inline_source(record.fragment))
        .collect();
    assert_eq!(sources, [f.item(span), f.item(word)]);

    let run = f.hit(&buffer, Point::new(10.0, 10.0)).unwrap();
    assert_eq!(f.inline_source(run.fragment), f.item(word));
    assert_eq!(run.position, Point::new(10.0, 10.0));
    assert_eq!(
        f.hit(&buffer, Point::new(60.0, 10.0))
            .map(|hit| hit.fragment),
        Some(FragmentRef::Box(f.box_of(root)))
    );
}

#[test]
fn hit_paths_walk_down_through_transforms_and_scrolls() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let scroller = boxed(
        &mut ui,
        root,
        (fixed(50.0, 30.0), border(2.0), hidden(), ScrollTop(10.0)),
    );
    boxed(&mut ui, scroller, (fixed(40.0, 20.0),));
    let row = boxed(
        &mut ui,
        scroller,
        (
            fixed(40.0, 20.0),
            padding(3.0),
            Transform(Affine::translate((1.0, 0.0))),
        ),
    );
    let inner = boxed(&mut ui, row, (fixed(10.0, 10.0),));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);
    let at = |node| FragmentRef::Box(f.box_of(node));

    // The row is placed at (2, 22) in the scrolled contents, moved by 1.
    let point = Point::new(12.0, 22.0);
    assert_eq!(
        f.hit_path(&buffer, point),
        [
            (at(root), Point::new(12.0, 22.0)),
            (at(scroller), Point::new(7.0, 17.0)),
            (at(row), Point::new(4.0, 5.0)),
            (at(inner), Point::new(1.0, 2.0)),
        ]
    );
    assert_eq!(
        f.hit(&buffer, point),
        Some(HitTestResult {
            fragment: at(inner),
            position: Point::new(1.0, 2.0),
        })
    );

    // Nothing is under the point: the path is empty.
    assert_eq!(f.hit_path(&buffer, Point::new(500.0, 5.0)), []);
}

#[test]
fn hit_paths_pass_through_the_pieces_of_inline_elements() {
    for grouped in [false, true] {
        let mut ui = Ui::new();
        let root = ui.create(Node::Box, ());
        text(&mut ui, root, "lead ");
        let span = boxed(&mut ui, root, (bx::DisplayOuter::Inline,));
        if grouped {
            ui.set_props(span, (Opacity(0.5),));
        }
        let content = text(&mut ui, span, "in");
        let atomic = boxed(
            &mut ui,
            span,
            (
                bx::DisplayOuter::Inline,
                bx::DisplayInner::FlowRoot,
                fixed(20.0, 20.0),
            ),
        );

        let mut f = Fixture::default();
        f.build(&ui, root);
        let buffer = f.record(&ui);
        let piece = f
            .fragments
            .fragments(&f.inputs, f.item(span))
            .next()
            .unwrap();
        let run = f
            .fragments
            .fragments(&f.inputs, f.item(content))
            .next()
            .unwrap();
        let atomic_box = FragmentRef::Box(f.box_of(atomic));
        let root_box = FragmentRef::Box(f.box_of(root));
        let center = |fragment| {
            let geometry = f.fragments.geometry(fragment).unwrap();
            let location = Point::new(geometry.location.x, geometry.location.y);
            let half = Vec2::new(geometry.size.width / 2.0, geometry.size.height / 2.0);
            (location + half, location.to_vec2())
        };
        let fragments = |point| -> Vec<_> {
            f.hit_path(&buffer, point)
                .into_iter()
                .map(|(fragment, _)| fragment)
                .collect()
        };

        // A glyph run inside the span, with the point local to it.
        let (point, location) = center(run);
        let path = f.hit_path(&buffer, point);
        assert_eq!(
            fragments(point),
            [root_box, piece, run],
            "grouped: {grouped}"
        );
        assert_eq!(path[0].1, point);
        assert_eq!(path[2].1, point - location);

        // An atomic inline inside the span is a box held by its piece.
        let atomic_location = f
            .fragments
            .get(f.box_of(atomic))
            .unwrap()
            .layout
            .geometry
            .location;
        let point = Point::new(atomic_location.x + 10.0, atomic_location.y + 10.0);
        assert_eq!(
            f.hit_path(&buffer, point).last(),
            Some(&(atomic_box, Point::new(10.0, 10.0))),
            "grouped: {grouped}"
        );
        assert_eq!(
            fragments(point),
            [root_box, piece, atomic_box],
            "grouped: {grouped}"
        );
    }
}
