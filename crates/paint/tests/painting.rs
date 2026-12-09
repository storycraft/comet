//! Painting fragments into a buffer and compositing it, ported from the
//! scene tests of comet-paint.

mod common;

use anyrender::{Scene, recording::RenderCommand};
use comet_geom::{AutoValue, Point as LayoutPoint, Rect as LayoutRect, StyleUnit};
use comet_layout::fragment::FragmentRef;
use comet_paint::{
    buffer::{PaintBuffer, PaintChunkType},
    painter::PaintBufferPainter,
    style::{BackdropFilter, Filter, Opacity, ScrollLeft, ScrollTop, Transform, ZIndex},
};
use comet_prelayout::style::bx;
use comet_prepaint::{
    DEFAULT_SELECTION_COLOR,
    selection::caret::CARET_WIDTH,
    style::{
        self, Background, BorderRadius, CaretColor, CaretVisibility, OutlineFill, OutlineOffset,
        OutlineWidth, Paint, SelectionColor, SelectionFill,
    },
};
use comet_tree::{
    node::{Node, NodeKey},
    ui::Ui,
};
use kurbo::{Affine, Point, Rect, Shape, Vec2};
use peniko::Color;
use taffy::Overflow;

use common::*;

const SCENE_VIEWPORT: Rect = Rect::new(0.0, 0.0, 120.0, 400.0);

impl Fixture {
    /// Record the whole tree into a buffer.
    fn record(&self, ui: &Ui, scale_factor: f64) -> PaintBuffer {
        let mut buffer = PaintBuffer::new();
        PaintBufferPainter::new().paint(
            self.sources(ui, scale_factor),
            &self.dirty,
            self.root.unwrap(),
            &mut buffer,
            &mut comet_damage::DamageRegion::<8>::new(),
        );
        buffer
    }

    /// Record the whole tree and composite it into a scene.
    fn draw_scaled(&self, ui: &Ui, scale_factor: f64) -> Scene {
        let mut scene = Scene::new();
        self.record(ui, scale_factor).replay(
            &mut scene,
            Affine::scale(scale_factor),
            SCENE_VIEWPORT,
        );
        scene
    }

    fn draw(&self, ui: &Ui) -> Scene {
        self.draw_scaled(ui, 1.0)
    }

    /// Record the whole tree and composite it into a scene, showing
    /// `viewport`.
    fn draw_in(&self, ui: &Ui, viewport: Rect) -> Scene {
        let mut scene = Scene::new();
        self.record(ui, 1.0)
            .replay(&mut scene, Affine::IDENTITY, viewport);
        scene
    }

    /// Colors of the glyph runs painted, in paint order, with consecutive
    /// equal colors merged.
    fn text_colors(&self, ui: &Ui) -> Vec<Color> {
        let mut colors: Vec<Color> = self
            .draw(ui)
            .commands
            .iter()
            .filter_map(|command| match command {
                RenderCommand::GlyphRun(run) => Some(solid(&run.brush)),
                _ => None,
            })
            .collect();
        colors.dedup();

        colors
    }
}

/// Fills, clip layers, layers and pops of a scene, with their bounding
/// boxes in scene coordinates.
fn commands(scene: &Scene) -> Vec<String> {
    scene
        .commands
        .iter()
        .map(|command| match command {
            RenderCommand::Fill(fill) => format!(
                "fill {:?}",
                fill.transform
                    .transform_rect_bbox(fill.shape.bounding_box())
            ),
            RenderCommand::PushClipLayer(clip) => format!(
                "clip {:?}",
                clip.transform.transform_rect_bbox(clip.clip.bounding_box())
            ),
            RenderCommand::PushLayer(layer) => format!("layer {}", layer.alpha),
            RenderCommand::PopLayer => "pop".into(),
            _ => "other".into(),
        })
        .collect()
}

fn fills(scene: &Scene) -> Vec<String> {
    commands(scene)
        .into_iter()
        .filter(|command| command.starts_with("fill"))
        .collect()
}

fn fill_at(rect: Rect) -> String {
    format!("fill {rect:?}")
}

fn clip_at(rect: Rect) -> String {
    format!("clip {rect:?}")
}

#[test]
fn glyphs_paint_with_the_color_of_their_text_item() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (style::Color(AutoValue::Value(Paint::Solid(BLUE))),),
    );
    text(&mut ui, root, "blue ");
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            style::Color(AutoValue::Value(Paint::Solid(RED))),
        ),
    );
    ui.append(root, span);
    text(&mut ui, span, "red ");
    let block = ui.create(Node::Box, (fixed(10.0, 10.0),));
    ui.append(span, block);
    text(&mut ui, block, "still red");
    let own = text(&mut ui, span, "blue ");
    ui.set_props(own, (style::Color(AutoValue::Value(Paint::Solid(BLUE))),));
    text(&mut ui, span, "red again ");
    let green = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            style::Color(AutoValue::Value(Paint::Solid(GREEN))),
        ),
    );
    ui.append(span, green);
    text(&mut ui, green, "green");

    let mut f = Fixture::default();
    f.build(&ui, root);

    assert_eq!(f.text_colors(&ui), [BLUE, RED, BLUE, RED, GREEN]);
}

#[test]
fn painting_multiplies_transforms_down_the_tree() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let outer = ui.create(
        Node::Box,
        (fixed(100.0, 40.0), Transform(Affine::scale(2.0))),
    );
    let inner = ui.create(
        Node::Box,
        (
            fixed(20.0, 10.0),
            Transform(Affine::translate((5.0, 0.0))),
            Background(Paint::Solid(RED)),
        ),
    );
    ui.append(root, outer);
    ui.append(outer, inner);

    let mut f = Fixture::default();
    f.build(&ui, root);

    let outer_transform =
        Affine::translate((50.0, 20.0)) * Affine::scale(2.0) * Affine::translate((-50.0, -20.0));
    // The box lands above and left of the scene origin.
    let scene = f.draw_in(&ui, Rect::new(-100.0, -100.0, 200.0, 200.0));
    let fill = scene
        .commands
        .iter()
        .find_map(|command| match command {
            RenderCommand::Fill(fill) => Some(fill),
            _ => None,
        })
        .unwrap();

    assert_affine(
        fill.transform,
        outer_transform * Affine::translate((5.0, 0.0)),
    );
    assert_eq!(fill.shape.bounding_box(), Rect::new(0.0, 0.0, 20.0, 10.0));
}

#[test]
fn overflow_clips_contents_to_the_fragment_box() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let clipper = ui.create(
        Node::Box,
        (
            fixed(50.0, 30.0),
            border(2.0),
            hidden(),
            Background(Paint::Solid(RED)),
        ),
    );
    let colored = ui.create(
        Node::Box,
        (fixed(10.0, 4.0), Background(Paint::Solid(GREEN))),
    );
    let column = ui.create(
        Node::Box,
        (
            bx::Size(comet_geom::Size::new(px(20.0), AutoValue::Auto)),
            bx::Overflow(LayoutPoint::new(Overflow::Clip, Overflow::Visible)),
        ),
    );
    ui.append(root, clipper);
    ui.append(clipper, colored);
    ui.append(clipper, column);
    let tall = ui.create(
        Node::Box,
        (fixed(40.0, 100.0), Background(Paint::Solid(BLUE))),
    );
    ui.append(column, tall);

    let mut f = Fixture::default();
    f.build(&ui, root);

    // A box is painted outside its own clip; its contents inside it. Clip
    // layers nest, and unclipped axes reach far out.
    let commands = commands(&f.draw(&ui));
    assert_eq!(commands.len(), 7, "{commands:?}");
    assert_eq!(commands[0], fill_at(Rect::new(5.0, 5.0, 55.0, 35.0)));
    assert_eq!(commands[1], clip_at(Rect::new(5.0, 5.0, 55.0, 35.0)));
    assert_eq!(commands[2], fill_at(Rect::new(7.0, 7.0, 17.0, 11.0)));
    assert!(commands[3].starts_with("clip Rect { x0: 7.0, y0: -"));
    assert_eq!(commands[4], fill_at(Rect::new(7.0, 11.0, 47.0, 111.0)));
    assert_eq!(&commands[5..], ["pop", "pop"]);
}

#[test]
fn only_box_fragments_clip() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let span = ui.create(Node::Box, (bx::DisplayOuter::Inline, hidden()));
    ui.append(root, span);
    text(&mut ui, span, "inline");

    let mut f = Fixture::default();
    f.build(&ui, root);

    assert!(
        !commands(&f.draw(&ui))
            .iter()
            .any(|command| command.starts_with("clip"))
    );
}

#[test]
fn clips_follow_the_transform_of_their_item() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let clipper = ui.create(
        Node::Box,
        (fixed(40.0, 20.0), hidden(), Transform(Affine::rotate(0.3))),
    );
    let content = ui.create(
        Node::Box,
        (fixed(40.0, 20.0), Background(Paint::Solid(RED))),
    );
    ui.append(root, clipper);
    ui.append(clipper, content);

    let mut f = Fixture::default();
    f.build(&ui, root);

    let scene = f.draw(&ui);
    let clip = scene
        .commands
        .iter()
        .find_map(|command| match command {
            RenderCommand::PushClipLayer(clip) => Some(clip),
            _ => None,
        })
        .unwrap();

    let transform =
        Affine::translate((20.0, 10.0)) * Affine::rotate(0.3) * Affine::translate((-20.0, -10.0));
    assert_affine(clip.transform, transform);
    assert_eq!(clip.clip.bounding_box(), Rect::new(0.0, 0.0, 40.0, 20.0));
}

#[test]
fn clips_round_with_the_border_radius_on_both_axes() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let radius = || BorderRadius(LayoutRect::new_all(StyleUnit::Px(5.0).into()));
    let rounded = ui.create(Node::Box, (fixed(40.0, 20.0), hidden(), radius()));
    let content = ui.create(
        Node::Box,
        (fixed(40.0, 20.0), Background(Paint::Solid(RED))),
    );
    ui.append(root, rounded);
    ui.append(rounded, content);

    let mut f = Fixture::default();
    f.build(&ui, root);

    let scene = f.draw(&ui);
    let areas: Vec<_> = scene
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::PushClipLayer(clip) => Some(clip.clip.area().abs()),
            _ => None,
        })
        .collect();

    let rounded_area = Rect::new(0.0, 0.0, 40.0, 20.0).to_rounded_rect(5.0).area();
    assert_eq!(areas.len(), 1);
    assert!((areas[0] - rounded_area).abs() < 0.1, "{areas:?}");
}

#[test]
fn collapsed_fragments_paint_nothing_inside() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let collapsed = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            hidden(),
            Transform(Affine::scale_non_uniform(0.0, 1.0)),
        ),
    );
    let content = ui.create(
        Node::Box,
        (fixed(40.0, 20.0), Background(Paint::Solid(RED))),
    );
    ui.append(root, collapsed);
    ui.append(collapsed, content);

    let mut f = Fixture::default();
    f.build(&ui, root);

    assert!(commands(&f.draw(&ui)).is_empty());
}

#[test]
fn outlines_stroke_outside_the_offset_box() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(10.0),));
    let outlined = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            OutlineFill(Paint::Solid(RED)),
            OutlineWidth(StyleUnit::Px(2.0)),
            OutlineOffset(StyleUnit::Px(3.0)),
        ),
    );
    ui.append(root, outlined);

    let mut f = Fixture::default();
    f.build(&ui, root);

    let strokes: Vec<_> = f
        .draw(&ui)
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::Stroke(stroke) => Some((
                stroke.style.width,
                stroke
                    .transform
                    .transform_rect_bbox(stroke.shape.bounding_box()),
            )),
            _ => None,
        })
        .collect();

    // The path runs 3 out, plus half the 2 wide stroke.
    assert_eq!(strokes, [(2.0, Rect::new(6.0, 6.0, 54.0, 34.0))]);
}

#[test]
fn paints_logical_layouts_at_the_display_scale_factor() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let block = ui.create(
        Node::Box,
        (fixed(40.0, 20.0), Background(Paint::Solid(RED))),
    );
    ui.append(root, block);
    text(&mut ui, root, "scaled text");

    let mut f = Fixture::default();
    f.build(&ui, root);

    let glyphs = |scene: &Scene| -> Vec<(f32, Point)> {
        scene
            .commands
            .iter()
            .filter_map(|command| match command {
                RenderCommand::GlyphRun(run) => Some(run),
                _ => None,
            })
            .flat_map(|run| {
                run.glyphs.iter().map(|glyph| {
                    (
                        run.font_size,
                        run.transform * Point::new(glyph.x as f64, glyph.y as f64),
                    )
                })
            })
            .collect()
    };
    let logical = f.draw_scaled(&ui, 1.0);
    let physical = f.draw_scaled(&ui, 2.0);

    assert_eq!(
        fills(&physical)[0],
        fill_at(Rect::new(10.0, 10.0, 90.0, 50.0))
    );

    let logical = glyphs(&logical);
    let physical = glyphs(&physical);
    assert!(!logical.is_empty());
    assert_eq!(logical.len(), physical.len());
    for ((logical_size, logical), (physical_size, physical)) in logical.into_iter().zip(physical) {
        assert_eq!(physical_size, logical_size * 2.0);
        assert!((physical - logical.to_vec2() * 2.0).to_vec2().hypot() < 1e-3);
    }
}

#[test]
fn invalid_scale_factors_paint_nothing() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (fixed(40.0, 20.0), Background(Paint::Solid(RED))),
    );

    let mut f = Fixture::default();
    f.build(&ui, root);

    for scale_factor in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let buffer = f.record(&ui, scale_factor);
        assert!(buffer.chunks.is_empty() && buffer.ops.commands.is_empty());
    }
}

/// A root with 5px padding holding a 50x30 scroll container with a 2px
/// border, scrolled by `scroll`, with `extra` props on the container, and
/// three 40x20 rows inside. Returns the UI, the root, the container and
/// the rows.
fn scroll_fixture(
    scroll: (ScrollLeft, ScrollTop),
    extra: impl comet_tree::style::StyleProps,
) -> (Ui, NodeKey, NodeKey, [NodeKey; 3]) {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let scroller = ui.create(
        Node::Box,
        (
            fixed(50.0, 30.0),
            border(2.0),
            hidden(),
            Background(Paint::Solid(RED)),
            scroll.0,
            scroll.1,
        ),
    );
    ui.set_props(scroller, extra);
    ui.append(root, scroller);

    let rows = [GREEN, BLUE, RED].map(|color| {
        let row = ui.create(
            Node::Box,
            (fixed(40.0, 20.0), Background(Paint::Solid(color))),
        );
        ui.append(scroller, row);
        row
    });

    (ui, root, scroller, rows)
}

#[test]
fn scroll_containers_move_their_contents_but_not_themselves() {
    let (ui, root, scroller, _) = scroll_fixture((ScrollLeft(0.0), ScrollTop(10.0)), ());

    let mut f = Fixture::default();
    f.build(&ui, root);

    // The container and its clip stay; the rows move up by 10. Nothing is
    // culled: the third row records outside the clip.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            fill_at(Rect::new(5.0, 5.0, 55.0, 35.0)),
            clip_at(Rect::new(5.0, 5.0, 55.0, 35.0)),
            fill_at(Rect::new(7.0, -3.0, 47.0, 17.0)),
            fill_at(Rect::new(7.0, 17.0, 47.0, 37.0)),
            fill_at(Rect::new(7.0, 37.0, 47.0, 57.0)),
            "pop".into(),
        ]
    );

    // The root chunk holds the container, and the container's contents
    // chunk the rows, in its unscrolled coordinates.
    let buffer = f.record(&ui, 1.0);
    let kinds: Vec<_> = buffer
        .chunks
        .iter()
        .map(|chunk| (chunk.kind, chunk.parent, chunk.range.len()))
        .collect();
    assert_eq!(
        kinds,
        [
            (PaintChunkType::Fragment, None, 1),
            (PaintChunkType::Contents, Some(0), 3),
        ]
    );
    let contents = &buffer.chunks[1];
    assert_eq!(contents.source, FragmentRef::Box(f.box_of(scroller)));
    assert_eq!(contents.bounds, Rect::new(2.0, 2.0, 42.0, 62.0));
    assert_eq!(
        contents.properties.scroll,
        Some(kurbo::Vec2::new(0.0, 10.0))
    );
}

#[test]
fn opacity_groups_the_box_with_its_scrolled_contents() {
    let (ui, root, _, _) = scroll_fixture((ScrollLeft(0.0), ScrollTop(10.0)), (Opacity(0.5),));

    let mut f = Fixture::default();
    f.build(&ui, root);

    let commands = commands(&f.draw(&ui));
    assert_eq!(commands[0], "layer 0.5");
    assert_eq!(commands[1], fill_at(Rect::new(5.0, 5.0, 55.0, 35.0)));
    assert_eq!(commands[2], clip_at(Rect::new(5.0, 5.0, 55.0, 35.0)));
    assert_eq!(commands[3], fill_at(Rect::new(7.0, -3.0, 47.0, 17.0)));
    assert_eq!(&commands[commands.len() - 2..], ["pop", "pop"]);
}

#[test]
fn groups_composite_their_stacking_contexts_once() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let blue = || Background(Paint::Solid(BLUE));
    let group = ui.create(Node::Box, (fixed(40.0, 40.0), blue(), Opacity(0.5)));
    ui.append(root, group);
    let raised = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), blue(), ZIndex(AutoValue::Value(1))),
    );
    ui.append(group, raised);
    let plain = ui.create(Node::Box, (fixed(10.0, 10.0), blue()));
    ui.append(group, plain);
    let after = ui.create(Node::Box, (fixed(40.0, 40.0), blue()));
    ui.append(root, after);

    let mut f = Fixture::default();
    f.build(&ui, root);

    // The raised box paints last in the group, under the box after it.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            "layer 0.5".to_string(),
            fill_at(Rect::new(0.0, 0.0, 40.0, 40.0)),
            fill_at(Rect::new(0.0, 10.0, 10.0, 20.0)),
            fill_at(Rect::new(0.0, 0.0, 10.0, 10.0)),
            "pop".into(),
            fill_at(Rect::new(0.0, 40.0, 40.0, 80.0)),
        ]
    );
}

#[test]
fn buffers_give_the_transforms_and_scroll_offsets_they_painted_with() {
    let (mut ui, root, scroller, rows) = scroll_fixture((ScrollLeft(0.0), ScrollTop(100.0)), ());
    // Inside the scroller's contents chunk, placed in the scroller.
    ui.set_props(rows[1], (Transform(Affine::translate((7.0, 0.0))),));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui, 1.0);

    // Clamped to the range the rows overflow by.
    assert_eq!(
        buffer.scroll_offset(f.box_of(scroller)),
        Vec2::new(0.0, 34.0)
    );
    assert_eq!(buffer.scroll_offset(f.box_of(root)), Vec2::ZERO);
    assert_affine(
        buffer.own_transform(&f.fragments, f.box_of(rows[1])),
        Affine::translate((7.0, 0.0)),
    );
    assert_affine(
        buffer.own_transform(&f.fragments, f.box_of(rows[0])),
        Affine::IDENTITY,
    );
    assert_affine(
        buffer.own_transform(&f.fragments, f.box_of(root)),
        Affine::IDENTITY,
    );
}

#[test]
fn nested_chunks_scroll_with_their_container_and_cut_its_chunk() {
    let (mut ui, root, scroller, rows) = scroll_fixture((ScrollLeft(0.0), ScrollTop(10.0)), ());
    ui.set_props(rows[1], (Opacity(0.5),));

    let mut f = Fixture::default();
    f.build(&ui, root);

    // The second row groups inside the container's clip, scrolled, after
    // the first. The third row continues the contents chunk below the clip,
    // so it is skipped.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            fill_at(Rect::new(5.0, 5.0, 55.0, 35.0)),
            clip_at(Rect::new(5.0, 5.0, 55.0, 35.0)),
            fill_at(Rect::new(7.0, -3.0, 47.0, 17.0)),
            "layer 0.5".into(),
            fill_at(Rect::new(7.0, 17.0, 47.0, 37.0)),
            "pop".into(),
            "pop".into(),
        ]
    );

    // The contents chunk continues after the row's chunk, with the same
    // parent, and the row's chunk records at its own origin.
    let buffer = f.record(&ui, 1.0);
    let scroller = FragmentRef::Box(f.box_of(scroller));
    let chunks: Vec<_> = buffer
        .chunks
        .iter()
        .map(|chunk| (chunk.source == scroller, chunk.kind, chunk.parent))
        .collect();
    assert_eq!(
        chunks,
        [
            (false, PaintChunkType::Fragment, None),
            (true, PaintChunkType::Contents, Some(0)),
            (false, PaintChunkType::Fragment, Some(1)),
            (true, PaintChunkType::Contents, Some(0)),
        ]
    );
    assert_eq!(buffer.chunks[2].bounds, Rect::new(0.0, 0.0, 40.0, 20.0));
    assert_affine(
        buffer.chunks[2].properties.transform,
        Affine::translate((2.0, 22.0)),
    );
}

/// A root holding red boxes 100 wide stacked down, at the heights given,
/// each given more props by `props`.
fn stacked_boxes(heights: &[f64], props: impl Fn(&mut Ui, NodeKey)) -> (Ui, NodeKey, Vec<NodeKey>) {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let boxes = heights
        .iter()
        .map(|&height| {
            let node = ui.create(
                Node::Box,
                (fixed(100.0, height), Background(Paint::Solid(RED))),
            );
            props(&mut ui, node);
            ui.append(root, node);
            node
        })
        .collect();

    (ui, root, boxes)
}

#[test]
fn chunks_outside_the_viewport_are_skipped() {
    let (ui, root, _) = stacked_boxes(&[150.0; 4], |ui, node| ui.set_props(node, (Opacity(0.5),)));

    let mut f = Fixture::default();
    f.build(&ui, root);

    // The fourth box starts below the scene viewport: neither its layer nor
    // its fill is drawn.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            "layer 0.5".into(),
            fill_at(Rect::new(0.0, 0.0, 100.0, 150.0)),
            "pop".into(),
            "layer 0.5".into(),
            fill_at(Rect::new(0.0, 150.0, 100.0, 300.0)),
            "pop".into(),
            "layer 0.5".into(),
            fill_at(Rect::new(0.0, 300.0, 100.0, 450.0)),
            "pop".into(),
        ]
    );

    // Edges touching the viewport show nothing.
    assert_eq!(
        commands(&f.draw_in(&ui, Rect::new(0.0, 150.0, 120.0, 300.0))),
        [
            "layer 0.5".into(),
            fill_at(Rect::new(0.0, 150.0, 100.0, 300.0)),
            "pop".into(),
        ]
    );
}

#[test]
fn filters_draw_what_spreads_into_the_viewport() {
    let (ui, root, _) = stacked_boxes(&[50.0], |ui, node| {
        ui.set_props(
            node,
            (Filter(vec![anyrender::filters::FilterEffect::blur(5.0)]),),
        )
    });

    let mut f = Fixture::default();
    f.build(&ui, root);

    // Blurred, the box spreads below its edge into the viewport.
    let viewport = Rect::new(0.0, 55.0, 120.0, 200.0);
    assert_eq!(
        fills(&f.draw_in(&ui, viewport)),
        [fill_at(Rect::new(0.0, 0.0, 100.0, 50.0))]
    );

    // Out of its reach, it is skipped.
    let viewport = Rect::new(0.0, 100.0, 120.0, 200.0);
    assert!(commands(&f.draw_in(&ui, viewport)).is_empty());
}

#[test]
fn backdrop_filters_draw_what_they_read_past_the_viewport() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let behind = ui.create(
        Node::Box,
        (fixed(100.0, 50.0), Background(Paint::Solid(RED))),
    );
    // Blurs what is behind it, from 50 down.
    let glass = ui.create(
        Node::Box,
        (
            fixed(100.0, 50.0),
            BackdropFilter(vec![anyrender::filters::FilterEffect::blur(5.0)]),
        ),
    );
    ui.append(root, behind);
    ui.append(root, glass);

    let mut f = Fixture::default();
    f.build(&ui, root);

    // The box behind is out of the viewport, but the blur reads it.
    let viewport = Rect::new(0.0, 55.0, 120.0, 200.0);
    assert_eq!(
        fills(&f.draw_in(&ui, viewport)),
        [fill_at(Rect::new(0.0, 0.0, 100.0, 50.0))]
    );

    // Without the glass in the viewport, nothing reads it.
    let viewport = Rect::new(0.0, 150.0, 120.0, 200.0);
    assert!(fills(&f.draw_in(&ui, viewport)).is_empty());
}

#[test]
fn run_boxes_draw_in_the_chunk_of_their_group() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let card = ui.create(Node::Box, (fixed(110.0, 60.0), Opacity(0.5)));
    ui.append(root, card);
    text(&mut ui, card, "hello world");
    // Splits the text into an anonymous run box, which takes the card's
    // opacity without applying it again.
    let block = ui.create(
        Node::Box,
        (fixed(28.0, 20.0), Background(Paint::Solid(RED))),
    );
    ui.append(card, block);

    let mut f = Fixture::default();
    f.build(&ui, root);

    let card = FragmentRef::Box(f.box_of(card));
    let buffer = f.record(&ui, 1.0);
    assert!(
        buffer.chunks[1..].iter().all(|chunk| chunk.source == card),
        "only the card opens a chunk under the root"
    );
    let layers = commands(&f.draw(&ui))
        .into_iter()
        .filter(|command| command.starts_with("layer"))
        .count();
    assert_eq!(layers, 1);
}

#[test]
fn stacking_contexts_reopen_the_clips_they_escape() {
    let (mut ui, root, scroller, rows) = scroll_fixture((ScrollLeft(0.0), ScrollTop(10.0)), ());
    // Painted after the container, in the root's stacking context.
    ui.set_props(rows[0], (ZIndex(AutoValue::Value(1)),));
    let after = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), Background(Paint::Solid(BLUE))),
    );
    ui.append(root, after);

    let mut f = Fixture::default();
    f.build(&ui, root);

    // The first row paints last, after the box following the container,
    // inside the container's clip again and scrolled.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            fill_at(Rect::new(5.0, 5.0, 55.0, 35.0)),
            clip_at(Rect::new(5.0, 5.0, 55.0, 35.0)),
            fill_at(Rect::new(7.0, 17.0, 47.0, 37.0)),
            fill_at(Rect::new(7.0, 37.0, 47.0, 57.0)),
            "pop".into(),
            fill_at(Rect::new(5.0, 35.0, 15.0, 45.0)),
            clip_at(Rect::new(5.0, 5.0, 55.0, 35.0)),
            fill_at(Rect::new(7.0, -3.0, 47.0, 17.0)),
            "pop".into(),
        ]
    );

    let buffer = f.record(&ui, 1.0);
    let scroller = FragmentRef::Box(f.box_of(scroller));
    let reopened = buffer.chunks.last().unwrap();
    assert_eq!(reopened.source, scroller);
    assert_eq!(reopened.kind, PaintChunkType::Contents);
}

/// Fills, glyph runs with their glyph counts, layers and pops of a scene,
/// with their colors.
fn selection_commands(scene: &Scene) -> Vec<String> {
    scene
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::Fill(fill) => Some(format!("fill {:?}", solid(&fill.brush))),
            RenderCommand::GlyphRun(run) => Some(format!(
                "glyphs {:?} x{}",
                solid(&run.brush),
                run.glyphs.len()
            )),
            RenderCommand::PushLayer(_) => Some("layer".into()),
            RenderCommand::PushClipLayer(_) => Some("clip".into()),
            RenderCommand::PopLayer => Some("pop".into()),
            _ => None,
        })
        .collect()
}

#[test]
fn selections_paint_between_the_unselected_and_selected_glyphs() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (
            style::Color(AutoValue::Value(Paint::Solid(BLUE))),
            SelectionFill(AutoValue::Value(Paint::Solid(GREEN))),
        ),
    );
    let label = text(&mut ui, root, "hello world");

    let mut f = Fixture::default();
    f.build(&ui, root);
    let glyphs_of = |color: Color, count: usize| format!("glyphs {color:?} x{count}");
    let fill_of = |color: Color| format!("fill {color:?}");

    assert_eq!(selection_commands(&f.draw(&ui)), [glyphs_of(BLUE, 11)]);

    f.select(&ui, Some(selection((label, 0), (label, 5))));
    assert_eq!(
        selection_commands(&f.draw(&ui)),
        [
            glyphs_of(BLUE, 6),
            fill_of(GREEN),
            glyphs_of(DEFAULT_SELECTION_COLOR, 5)
        ]
    );

    ui.set_props(root, (SelectionColor(AutoValue::Value(Paint::Solid(RED))),));
    f.mark(root, comet_prelayout::dirty::DirtyFlags::PRE_PAINT);
    f.build(&ui, root);
    f.select(&ui, Some(selection((label, 0), (label, 11))));
    assert_eq!(
        selection_commands(&f.draw(&ui)),
        [fill_of(GREEN), glyphs_of(RED, 11)]
    );
}

#[test]
fn caret_paints_over_the_glyphs_in_its_caret_paint() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (
            style::Color(AutoValue::Value(Paint::Solid(BLUE))),
            CaretVisibility(AutoValue::Value(true)),
            CaretColor(AutoValue::Value(RED)),
        ),
    );
    let label = text(&mut ui, root, "hello");

    let mut f = Fixture::default();
    f.build(&ui, root);
    f.select(&ui, Some(selection((label, 2), (label, 2))));

    let scene = f.draw(&ui);
    assert_eq!(
        selection_commands(&scene),
        [format!("glyphs {BLUE:?} x5"), format!("fill {RED:?}")]
    );
    let caret = scene
        .commands
        .iter()
        .find_map(|command| match command {
            RenderCommand::Fill(fill) => Some(fill.shape.bounding_box()),
            _ => None,
        })
        .unwrap();
    assert_eq!(caret.width(), CARET_WIDTH);
}

#[test]
fn underlined_runs_paint_a_line_under_their_glyphs() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (style::Color(AutoValue::Value(Paint::Solid(BLUE))),),
    );
    let under = text(&mut ui, root, "under");
    ui.set_props(under, (bx::Underline(true),));

    let mut f = Fixture::default();
    f.build(&ui, root);

    assert_eq!(
        selection_commands(&f.draw(&ui)),
        [format!("fill {BLUE:?}"), format!("glyphs {BLUE:?} x5")]
    );
}
