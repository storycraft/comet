use anyrender::{Scene, recording::RenderCommand};
use comet_content::manager::ContentManager;
use comet_geom::{
    AutoValue, Point as LayoutPoint, Rect as LayoutRect, Size, StyleUnit, UnitResolveContext,
};
use comet_layer::style::Opacity;
use comet_layer::style::{ScrollLeft, ScrollTop, Transform};
use comet_layer::{PaintLayerKey, builder::PaintLayerBuilder, tree::PaintLayerTree};
use comet_layout::{
    fragment::{BoxFragmentKey, builder::FragmentTreeBuilder, tree::FragmentTree},
    style::LayoutConstraint,
};
use comet_paint::painter::CometCompositePainter;
use comet_prelayout::{
    dirty::{DirtyFlags, DirtyMap},
    input::{LayoutInputKey, builder::LayoutInputTreeBuilder, tree::LayoutInputTree},
    style::bx,
};
use comet_prepaint::selection::{
    Affinity, Selection, TextPosition,
    caret::{CARET_WIDTH, Caret},
    rects::SelectionRects,
};
use comet_prepaint::style;
use comet_prepaint::style::Paint;
use comet_prepaint::style::{
    CaretColor, CaretVisibility, OutlineFill, SelectionColor, SelectionFill,
};
use comet_prepaint::{
    DEFAULT_SELECTION_COLOR,
    builder::PrepaintTreeBuilder,
    style::{Background, BorderRadius, OutlineOffset, OutlineWidth},
    tree::PrepaintTree,
};
use comet_tree::{
    node::{Node, NodeKey, Text},
    ui::Ui,
};
use kurbo::{Affine, Point, Vec2};
use kurbo::{Rect, Shape};
use peniko::Color;
use taffy::Overflow;

const VIEWPORT: Size<f64> = Size::new(120.0, 400.0);
const SCENE_VIEWPORT: Rect = Rect::new(0.0, 0.0, 120.0, 400.0);
const UNITS: UnitResolveContext = LayoutConstraint::new_root(VIEWPORT, 16.0, 1.0).units;

const RED: Color = Color::from_rgb8(200, 20, 20);
const GREEN: Color = Color::from_rgb8(20, 160, 20);
const BLUE: Color = Color::from_rgb8(20, 40, 180);

/// Input, fragment and pre-paint trees of one UI root.
#[derive(Default)]
struct Fixture {
    inputs: LayoutInputTree,
    dirty: DirtyMap,
    fragments: FragmentTree,
    prepaint: PrepaintTree,
    /// Rectangles behind the selected text, built by [`Fixture::select`].
    selection: SelectionRects,
    /// The caret, built by [`Fixture::select`].
    caret: Caret,
    resolver: PrepaintTreeBuilder,
    input_builder: LayoutInputTreeBuilder,
    builder: FragmentTreeBuilder,
    fonts: parley::FontContext,
    root: Option<BoxFragmentKey>,
    input_root: Option<LayoutInputKey>,
}

impl Fixture {
    /// Build the layout, resolve the pre-paint tree and clear the flags.
    fn build(&mut self, ui: &Ui, node: NodeKey) -> BoxFragmentKey {
        let root = self.layout(ui, node);
        self.resolve(ui, root).unwrap();
        self.clear_flags();

        root
    }

    /// Clear the input flags, once the pre-paint tree was resolved.
    fn clear_flags(&mut self) {
        if let Some(input_root) = self.input_root {
            self.dirty.clear(&self.inputs, input_root);
        }
    }

    /// Build or update the layout only, keeping the resolved pre-paint tree
    /// and the input flags for the next resolve.
    fn layout(&mut self, ui: &Ui, node: NodeKey) -> BoxFragmentKey {
        let input_root = self
            .input_builder
            .prepare(&mut self.inputs, &mut self.dirty)
            .ui(ui)
            .source(node)
            .root_font_size(16.0)
            .viewport(VIEWPORT)
            .build()
            .unwrap();
        let root = self
            .builder
            .prepare(&mut self.fragments, &mut self.dirty)
            .ui(ui)
            .tree(&self.inputs)
            .contents(&ContentManager::new())
            .fonts(&mut self.fonts)
            .root(input_root)
            .constraint(&LayoutConstraint::new_root(VIEWPORT, 16.0, 1.0))
            .build()
            .unwrap();
        self.input_root = Some(input_root);
        self.root = Some(root);

        root
    }

    /// Resolve the pre-paint tree from `key`.
    fn resolve(&mut self, ui: &Ui, key: BoxFragmentKey) -> Option<()> {
        self.resolver
            .prepare(&mut self.prepaint)
            .ui(ui)
            .inputs(&self.inputs)
            .dirty(&mut self.dirty)
            .fragments(&self.fragments)
            .units(&UNITS)
            .root(key)
            .viewport_changed(false)
            .build()
    }

    /// Mark the item of a node as needing pre-paint.
    fn mark(&mut self, node: NodeKey) {
        self.dirty
            .mark_node(&self.inputs, node, DirtyFlags::PRE_PAINT);
    }

    fn item(&self, node: NodeKey) -> LayoutInputKey {
        self.inputs.item_for_node(node).unwrap()
    }

    fn box_of(&self, node: NodeKey) -> BoxFragmentKey {
        self.fragments.box_fragment(self.item(node)).unwrap()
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

    /// Build the paint layers of the whole fragment tree, with their root.
    fn layers(&self, ui: &Ui) -> (PaintLayerTree, PaintLayerKey) {
        let mut layers = PaintLayerTree::new();
        let root = PaintLayerBuilder::new()
            .prepare(&mut layers)
            .ui(ui)
            .inputs(&self.inputs)
            .dirty(&self.dirty)
            .fragments(&self.fragments)
            .prepaint(&self.prepaint)
            .units(&UNITS)
            .root(self.input_root.unwrap())
            .viewport_changed(false)
            .build()
            .unwrap();

        (layers, root)
    }

    /// Paint the whole tree into a scene.
    fn draw(&self, ui: &Ui) -> Scene {
        let mut scene = Scene::new();
        let (layers, root) = self.layers(ui);
        CometCompositePainter::new().draw(
            ui,
            &self.inputs,
            &self.fragments,
            &self.prepaint,
            &self.selection,
            &self.caret,
            &ContentManager::new(),
            &layers,
            root,
            SCENE_VIEWPORT,
            1.0,
            &mut scene,
        );

        scene
    }
}

impl Fixture {
    /// Build the selection rects and the caret for `selection`.
    fn select(&mut self, ui: &Ui, selection: Option<Selection>) {
        self.selection
            .prepare()
            .ui(ui)
            .inputs(&self.inputs)
            .fragments(&self.fragments)
            .prepaint(&self.prepaint)
            .root(self.root.unwrap())
            .maybe_selection(selection)
            .build();
        self.caret
            .prepare()
            .ui(ui)
            .inputs(&self.inputs)
            .fragments(&self.fragments)
            .prepaint(&self.prepaint)
            .root(self.root.unwrap())
            .maybe_selection(selection)
            .build();
    }
}

/// A selection from `anchor` to `extent`, both downstream.
fn selection(anchor: (NodeKey, usize), extent: (NodeKey, usize)) -> Selection {
    Selection::new(
        TextPosition::new(anchor.0, anchor.1, Affinity::Downstream),
        TextPosition::new(extent.0, extent.1, Affinity::Downstream),
    )
}

fn solid(paint: &anyrender::Paint) -> Color {
    match paint {
        anyrender::Paint::Solid(color) => *color,
        _ => panic!("test only uses solid paints"),
    }
}

fn px(value: f64) -> AutoValue<StyleUnit> {
    AutoValue::Value(StyleUnit::Px(value))
}

fn fixed(width: f64, height: f64) -> bx::Size {
    bx::Size(Size::new(px(width), px(height)))
}

fn text(ui: &mut Ui, parent: NodeKey, value: &str) -> NodeKey {
    let node = ui.create(Node::Text, (Text(value.into()),));
    ui.append(parent, node);
    node
}

fn hidden() -> bx::Overflow {
    bx::Overflow(LayoutPoint::new(Overflow::Hidden, Overflow::Hidden))
}

fn assert_affine(actual: Affine, expected: Affine) {
    let (actual, expected) = (actual.as_coeffs(), expected.as_coeffs());

    for (a, b) in actual.iter().zip(expected.iter()) {
        assert!((a - b).abs() < 1e-9, "{actual:?} != {expected:?}");
    }
}

/// Fills, clip layers and pops of a scene, with their bounding boxes.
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
            RenderCommand::PopLayer => "pop".into(),
            _ => "other".into(),
        })
        .collect()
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
    // A block inside the span is a fragment child of the root box, but still
    // inherits from the span.
    let block = ui.create(Node::Box, (fixed(10.0, 10.0),));
    ui.append(span, block);
    text(&mut ui, block, "still red");
    // A text node's own color applies to its glyph runs, but not to its
    // siblings.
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
    let root_fragment = f.build(&ui, root);

    assert_eq!(
        f.fragments.boxes.parent(f.box_of(block)),
        Some(root_fragment)
    );
    // Blue, then red before, inside and after the block, the text node's
    // own blue, red again, then green.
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

    // The painter draws in local coordinates, multiplying transforms down the
    // tree.
    let scene = f.draw(&ui);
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
    let root = ui.create(
        Node::Box,
        (bx::Padding(LayoutRect::new_all(StyleUnit::Px(5.0))),),
    );
    let clipper = ui.create(
        Node::Box,
        (
            fixed(50.0, 30.0),
            bx::Border(LayoutRect::new_all(StyleUnit::Px(2.0))),
            hidden(),
            Background(Paint::Solid(RED)),
        ),
    );
    let colored = ui.create(
        Node::Box,
        (
            fixed(10.0, 4.0),
            style::Color(AutoValue::Value(Paint::Solid(GREEN))),
            Background(Paint::Solid(GREEN)),
        ),
    );
    // Clips horizontally only, inside the clipper.
    let column = ui.create(
        Node::Box,
        (
            bx::Size(Size::new(px(20.0), AutoValue::Auto)),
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
    // layers nest, and unclipped axes are bounded by the viewport.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            format!("fill {:?}", Rect::new(5.0, 5.0, 55.0, 35.0)),
            format!("clip {:?}", Rect::new(5.0, 5.0, 55.0, 35.0)),
            format!("fill {:?}", Rect::new(7.0, 7.0, 17.0, 11.0)),
            format!("clip {:?}", Rect::new(7.0, 0.0, 27.0, 400.0)),
            format!("fill {:?}", Rect::new(7.0, 11.0, 47.0, 111.0)),
            "pop".into(),
            "pop".into(),
        ]
    );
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

    // The item clips, but its inline fragments push no clip layer.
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

    // The bounding box is clipped exactly, under the item's transform.
    let (layers, _) = f.layers(&ui);
    let transform = layers.transform(&f.fragments, f.box_of(clipper)).unwrap();
    assert_affine(clip.transform, transform);
    assert_eq!(clip.clip.bounding_box(), Rect::new(0.0, 0.0, 40.0, 20.0));
}

#[test]
fn clips_round_with_the_border_radius_on_both_axes() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let radius = || BorderRadius(LayoutRect::new_all(StyleUnit::Px(5.0).into()));
    let rounded = ui.create(Node::Box, (fixed(40.0, 20.0), hidden(), radius()));
    // Clips horizontally only: its corners lie on the viewport bound.
    let column = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            bx::Overflow(LayoutPoint::new(Overflow::Clip, Overflow::Visible)),
            radius(),
        ),
    );
    for parent in [rounded, column] {
        let content = ui.create(
            Node::Box,
            (fixed(40.0, 20.0), Background(Paint::Solid(RED))),
        );
        ui.append(root, parent);
        ui.append(parent, content);
    }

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

    // The rounded box hides its overflow, so it starts a layer, painting
    // after the column in the root layer's contents.
    let rounded_area = Rect::new(0.0, 0.0, 40.0, 20.0).to_rounded_rect(5.0).area();
    assert_eq!(areas.len(), 2);
    assert_eq!(areas[0], 40.0 * 400.0);
    assert!((areas[1] - rounded_area).abs() < 0.1, "{areas:?}");
}

#[test]
fn content_outside_its_clip_is_not_painted() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let clipper = ui.create(Node::Box, (fixed(50.0, 20.0), hidden()));
    let inside = ui.create(
        Node::Box,
        (fixed(50.0, 20.0), Background(Paint::Solid(RED))),
    );
    // Boxes touching the clip edge are painted, so leave a gap.
    let gap = ui.create(Node::Box, (fixed(50.0, 5.0),));
    let outside = ui.create(
        Node::Box,
        (fixed(50.0, 20.0), Background(Paint::Solid(BLUE))),
    );
    ui.append(root, clipper);
    ui.append(clipper, inside);
    ui.append(clipper, gap);
    ui.append(clipper, outside);

    let mut f = Fixture::default();
    f.build(&ui, root);
    let fills: Vec<_> = f
        .draw(&ui)
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::Fill(fill) => Some(solid(&fill.brush)),
            _ => None,
        })
        .collect();

    assert_eq!(fills, [RED]);
}

#[test]
fn collapsed_fragments_push_no_clip() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    // Scaled to zero width, and clipping: it collapses with its contents.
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

    // No clip layer is pushed for a box that covers no area.
    assert!(
        !commands(&f.draw(&ui))
            .iter()
            .any(|command| command.starts_with("clip"))
    );
}

/// Strokes of a scene, with their widths and path bounding boxes in scene
/// coordinates.
fn strokes(scene: &Scene) -> Vec<(f64, Rect)> {
    scene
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
        .collect()
}

#[test]
fn outlines_stroke_outside_the_offset_box() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (bx::Padding(LayoutRect::new_all(StyleUnit::Px(10.0))),),
    );
    let outlined = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            OutlineWidth(StyleUnit::Px(2.0)),
            OutlineOffset(StyleUnit::Px(3.0)),
            OutlineFill(Paint::Solid(RED)),
        ),
    );
    // Without a fill, nothing is stroked.
    let unfilled = ui.create(
        Node::Box,
        (fixed(40.0, 20.0), OutlineWidth(StyleUnit::Px(2.0))),
    );
    ui.append(root, outlined);
    ui.append(root, unfilled);

    let mut f = Fixture::default();
    f.build(&ui, root);

    // Stroked along the box moved out by the offset and half the width.
    assert_eq!(
        strokes(&f.draw(&ui)),
        [(2.0, Rect::new(6.0, 6.0, 54.0, 34.0))]
    );
}

#[test]
fn outlines_of_split_fragments_round_all_four_corners() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(4.0).into())),
            OutlineWidth(StyleUnit::Px(2.0)),
            OutlineFill(Paint::Solid(RED)),
        ),
    );
    ui.append(root, span);
    text(
        &mut ui,
        span,
        "one two three four five six seven eight nine ten",
    );

    let mut f = Fixture::default();
    f.build(&ui, root);

    let scene = f.draw(&ui);
    let outlines: Vec<_> = scene
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::Stroke(stroke) => Some(&stroke.shape),
            _ => None,
        })
        .collect();
    let fragments: Vec<_> = f.fragments.inline_boxes(&f.inputs, f.item(span)).collect();

    assert!(fragments.len() > 1);
    assert_eq!(outlines.len(), fragments.len());

    // Every corner of every fragment's outline is rounded, also at the
    // joins, grown by half the outline width.
    for (outline, key) in outlines.into_iter().zip(fragments) {
        let size = f.fragments.boxes[key].layout.geometry.size;
        let expected = Rect::from_origin_size(Point::ORIGIN, (size.width, size.height))
            .inflate(1.0, 1.0)
            .to_rounded_rect(5.0)
            .to_path(scene.tolerance);

        assert_eq!(outline.elements().len(), expected.elements().len());
        assert!(
            outline
                .elements()
                .iter()
                .zip(expected.elements())
                .all(|(actual, expected)| format!("{actual:?}") == format!("{expected:?}"))
        );
    }
}

impl Fixture {
    /// Paint the whole tree at a display scale factor, into a physical
    /// viewport scaled with it.
    fn draw_scaled(&self, ui: &Ui, scale_factor: f64) -> Scene {
        let mut scene = Scene::new();
        let (layers, root) = self.layers(ui);
        CometCompositePainter::new().draw(
            ui,
            &self.inputs,
            &self.fragments,
            &self.prepaint,
            &self.selection,
            &self.caret,
            &ContentManager::new(),
            &layers,
            root,
            SCENE_VIEWPORT.scale_from_origin(scale_factor),
            scale_factor,
            &mut scene,
        );

        scene
    }
}

/// Glyphs painted, as their font size and scene position.
fn scene_glyphs(scene: &Scene) -> Vec<(f32, Point)> {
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
}

#[test]
fn paints_logical_layouts_at_the_display_scale_factor() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (bx::Padding(LayoutRect::new_all(StyleUnit::Px(5.0))),),
    );
    let block = ui.create(
        Node::Box,
        (fixed(40.0, 20.0), Background(Paint::Solid(RED))),
    );
    ui.append(root, block);
    text(&mut ui, root, "scaled text");

    let mut f = Fixture::default();
    f.build(&ui, root);

    let logical = f.draw_scaled(&ui, 1.0);
    let physical = f.draw_scaled(&ui, 2.0);

    // Boxes paint in physical pixels.
    let fill = physical
        .commands
        .iter()
        .find_map(|command| match command {
            RenderCommand::Fill(fill) => Some(fill),
            _ => None,
        })
        .unwrap();
    assert_affine(
        fill.transform,
        Affine::scale(2.0) * Affine::translate((5.0, 5.0)),
    );
    assert_eq!(
        fill.transform
            .transform_rect_bbox(fill.shape.bounding_box()),
        Rect::new(10.0, 10.0, 90.0, 50.0)
    );

    // Glyphs draw at their physical font size, in the same places scaled.
    let logical = scene_glyphs(&logical);
    let physical = scene_glyphs(&physical);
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
        assert!(f.draw_scaled(&ui, scale_factor).commands.is_empty());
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
    let root = ui.create(
        Node::Box,
        (bx::Padding(LayoutRect::new_all(StyleUnit::Px(5.0))),),
    );
    let scroller = ui.create(
        Node::Box,
        (
            fixed(50.0, 30.0),
            bx::Border(LayoutRect::new_all(StyleUnit::Px(2.0))),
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
    let (ui, root, _, _) = scroll_fixture((ScrollLeft(0.0), ScrollTop(10.0)), ());

    let mut f = Fixture::default();
    f.build(&ui, root);

    // The container and its clip stay; the rows move up by 10. The third
    // row, at 37..57 after scrolling, is outside the clip and skipped.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            format!("fill {:?}", Rect::new(5.0, 5.0, 55.0, 35.0)),
            format!("clip {:?}", Rect::new(5.0, 5.0, 55.0, 35.0)),
            format!("fill {:?}", Rect::new(7.0, -3.0, 47.0, 17.0)),
            format!("fill {:?}", Rect::new(7.0, 17.0, 47.0, 37.0)),
            "pop".into(),
        ]
    );
}

#[test]
fn painted_scroll_is_clamped_to_the_scrollable_range() {
    let (ui, root, _, _) = scroll_fixture((ScrollLeft(100.0), ScrollTop(1000.0)), ());

    let mut f = Fixture::default();
    f.build(&ui, root);

    // 60 high rows overflow the 26 high padding box by 34; nothing
    // overflows horizontally. Only the last row is in view.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            format!("fill {:?}", Rect::new(5.0, 5.0, 55.0, 35.0)),
            format!("clip {:?}", Rect::new(5.0, 5.0, 55.0, 35.0)),
            format!("fill {:?}", Rect::new(7.0, -7.0, 47.0, 13.0)),
            format!("fill {:?}", Rect::new(7.0, 13.0, 47.0, 33.0)),
            "pop".into(),
        ]
    );
}

#[test]
fn layer_owners_scroll_their_contents() {
    let (ui, root, _, _) = scroll_fixture((ScrollLeft(0.0), ScrollTop(10.0)), (Opacity(0.5),));

    let mut f = Fixture::default();
    f.build(&ui, root);

    let commands = commands(&f.draw(&ui));
    let fills: Vec<_> = commands
        .iter()
        .filter(|command| command.starts_with("fill"))
        .cloned()
        .collect();

    assert_eq!(
        fills,
        [
            format!("fill {:?}", Rect::new(5.0, 5.0, 55.0, 35.0)),
            format!("fill {:?}", Rect::new(7.0, -3.0, 47.0, 17.0)),
            format!("fill {:?}", Rect::new(7.0, 17.0, 47.0, 37.0)),
        ]
    );
}

#[test]
fn child_layers_scroll_with_their_container() {
    let (mut ui, root, _, rows) = scroll_fixture((ScrollLeft(0.0), ScrollTop(10.0)), ());
    // The second row starts a layer of its own.
    ui.set_props(rows[1], (Transform(Affine::IDENTITY),));

    let mut f = Fixture::default();
    f.build(&ui, root);

    // The container starts a layer, holding the row's layer as a child: it
    // paints after the contents, inside the container's clip, and scrolled.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            format!("fill {:?}", Rect::new(5.0, 5.0, 55.0, 35.0)),
            format!("clip {:?}", Rect::new(5.0, 5.0, 55.0, 35.0)),
            format!("fill {:?}", Rect::new(7.0, -3.0, 47.0, 17.0)),
            format!("fill {:?}", Rect::new(7.0, 17.0, 47.0, 37.0)),
            "pop".into(),
        ]
    );
}

#[test]
fn layers_painted_alone_scroll_with_their_ancestors() {
    let (mut ui, root, _, rows) = scroll_fixture((ScrollLeft(0.0), ScrollTop(10.0)), ());
    ui.set_props(rows[1], (Transform(Affine::IDENTITY),));

    let mut f = Fixture::default();
    f.build(&ui, root);

    let (layers, _) = f.layers(&ui);
    let layer = layers.layer_of(f.box_of(rows[1])).unwrap();
    let mut scene = Scene::new();
    CometCompositePainter::new().draw(
        &ui,
        &f.inputs,
        &f.fragments,
        &f.prepaint,
        &f.selection,
        &f.caret,
        &ContentManager::new(),
        &layers,
        layer,
        SCENE_VIEWPORT,
        1.0,
        &mut scene,
    );

    // Clips of the ancestors do not apply, but their scroll does.
    assert_eq!(
        commands(&scene),
        [format!("fill {:?}", Rect::new(7.0, 17.0, 47.0, 37.0))]
    );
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

    // Without a selection, only the glyphs paint.
    assert_eq!(selection_commands(&f.draw(&ui)), [glyphs_of(BLUE, 11)]);

    // The unselected glyphs paint first, then the fill, then the selected
    // glyphs over it in the selection color, navy by default, without
    // clipping.
    f.select(&ui, Some(selection((label, 0), (label, 5))));
    let selected = |color: Color| vec![glyphs_of(BLUE, 6), fill_of(GREEN), glyphs_of(color, 5)];
    assert_eq!(
        selection_commands(&f.draw(&ui)),
        selected(DEFAULT_SELECTION_COLOR)
    );

    ui.set_props(root, (SelectionColor(AutoValue::Value(Paint::Solid(RED))),));
    f.mark(root);
    let fragment_root = f.root.unwrap();
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert_eq!(selection_commands(&f.draw(&ui)), selected(RED));

    // Selecting everything leaves no unselected glyph.
    f.select(&ui, Some(selection((label, 0), (label, 11))));
    assert_eq!(
        selection_commands(&f.draw(&ui)),
        [fill_of(GREEN), glyphs_of(RED, 11)]
    );
}

#[test]
fn selections_fill_their_line_boxes_over_atomic_inline_boxes() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (SelectionFill(AutoValue::Value(Paint::Solid(GREEN))),),
    );
    let first = text(&mut ui, root, "a ");
    let image = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            bx::DisplayInner::FlowRoot,
            fixed(30.0, 40.0),
            Background(Paint::Solid(RED)),
        ),
    );
    ui.append(root, image);
    let last = text(&mut ui, root, " b");

    let mut f = Fixture::default();
    f.build(&ui, root);
    f.select(&ui, Some(selection((first, 0), (last, 2))));
    let scene = f.draw(&ui);

    // The box paints with the unselected content, under the fill.
    let fills: Vec<_> = scene
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::Fill(fill) => Some((
                solid(&fill.brush),
                fill.transform
                    .transform_rect_bbox(fill.shape.bounding_box()),
            )),
            _ => None,
        })
        .collect();
    let [(image_color, image_rect), (selected_color, selected)] = fills[..] else {
        panic!("{fills:?}");
    };
    assert_eq!((image_color, selected_color), (RED, GREEN));

    // One fill spans the text and the box, as tall as the line box.
    let owner = f.box_of(root);
    let inline = f.fragments.inline_layout(owner).unwrap();
    let metrics = *inline.layout.get(0).unwrap().metrics();
    let top = inline.origin().y + f64::from(metrics.block_min_coord);
    assert!(selected.x0 < image_rect.x0 && selected.x1 > image_rect.x1);
    assert_eq!(selected.y0, top);
    assert_eq!(selected.height(), f64::from(metrics.line_height));
    assert!(selected.y0 <= image_rect.y0 && selected.y1 >= image_rect.y1);
}

#[test]
fn selections_inside_inline_elements_starting_layers_paint_in_them() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (
            style::Color(AutoValue::Value(Paint::Solid(BLUE))),
            SelectionFill(AutoValue::Value(Paint::Solid(GREEN))),
        ),
    );
    let first = text(&mut ui, root, "ab ");
    let span = ui.create(Node::Box, (bx::DisplayOuter::Inline, Opacity(0.5)));
    ui.append(root, span);
    text(&mut ui, span, "cd ");
    let last = text(&mut ui, root, "ef");

    let mut f = Fixture::default();
    f.build(&ui, root);
    f.select(&ui, Some(selection((first, 0), (last, 2))));

    // The layer of the element paints its own glyphs, fill and selected
    // glyphs, and the owner leaves them to it.
    let glyphs_of = |color: Color, count: usize| format!("glyphs {color:?} x{count}");
    let fill_of = |color: Color| format!("fill {color:?}");
    let commands = selection_commands(&f.draw(&ui));
    let layer = commands
        .iter()
        .position(|command| command == "layer")
        .unwrap();
    let (owner, rest) = commands.split_at(layer);
    assert_eq!(
        owner,
        [
            fill_of(GREEN),
            fill_of(GREEN),
            glyphs_of(DEFAULT_SELECTION_COLOR, 3),
            glyphs_of(DEFAULT_SELECTION_COLOR, 2),
        ]
    );
    assert_eq!(
        rest,
        [
            "layer".to_string(),
            fill_of(GREEN),
            glyphs_of(DEFAULT_SELECTION_COLOR, 3),
            "pop".to_string(),
        ]
    );
}

/// A collapsed selection at `index` of `node`, downstream.
fn caret_at(node: NodeKey, index: usize) -> Option<Selection> {
    Some(Selection::collapsed(TextPosition::new(
        node,
        index,
        Affinity::Downstream,
    )))
}

/// Fills and glyph runs of a scene, with their colors.
fn colored_commands(scene: &Scene) -> Vec<String> {
    scene
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::Fill(fill) => Some(format!("fill {:?}", solid(&fill.brush))),
            RenderCommand::GlyphRun(run) => Some(format!("glyphs {:?}", solid(&run.brush))),
            RenderCommand::PushClipLayer(_) => Some("clip".into()),
            RenderCommand::PopLayer => Some("pop".into()),
            _ => None,
        })
        .collect()
}

#[test]
fn caret_paints_over_the_glyphs_in_its_caret_paint() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (
            style::Color(AutoValue::Value(Paint::Solid(BLUE))),
            CaretVisibility(AutoValue::Value(true)),
        ),
    );
    let label = text(&mut ui, root, "hello");

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);
    let glyphs = format!("glyphs {BLUE:?}");

    // No caret without a collapsed selection.
    assert_eq!(colored_commands(&f.draw(&ui)), [glyphs.as_str()]);
    f.select(&ui, Some(selection((label, 0), (label, 2))));
    assert!(
        !colored_commands(&f.draw(&ui))
            .iter()
            .any(|command| command == &format!("fill {BLUE:?}"))
    );

    // Without a caret color, the caret follows the text color.
    f.select(&ui, caret_at(label, 2));
    assert_eq!(
        colored_commands(&f.draw(&ui)),
        [glyphs.clone(), format!("fill {BLUE:?}")]
    );

    ui.set_props(root, (CaretColor(AutoValue::Value(RED)),));
    f.mark(root);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    f.select(&ui, caret_at(label, 2));
    assert_eq!(
        colored_commands(&f.draw(&ui)),
        [glyphs.clone(), format!("fill {RED:?}")]
    );

    // Turned off, no caret paints.
    ui.set_props(root, (CaretVisibility(AutoValue::Value(false)),));
    f.mark(root);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    f.select(&ui, caret_at(label, 2));
    assert_eq!(colored_commands(&f.draw(&ui)), [glyphs]);
}

#[test]
fn caret_snaps_to_physical_pixels() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (
            bx::Padding(LayoutRect::new_all(StyleUnit::Px(3.0))),
            CaretVisibility(AutoValue::Value(true)),
        ),
    );
    let label = text(&mut ui, root, "hello");

    let mut f = Fixture::default();
    f.build(&ui, root);
    f.select(&ui, caret_at(label, 3));
    let caret = f.caret.get().copied().unwrap();

    for scale_factor in [1.0, 1.5, 2.0] {
        let scene = f.draw_scaled(&ui, scale_factor);
        let fill = scene
            .commands
            .iter()
            .rev()
            .find_map(|command| match command {
                RenderCommand::Fill(fill) => Some(
                    fill.transform
                        .transform_rect_bbox(fill.shape.bounding_box()),
                ),
                _ => None,
            })
            .unwrap();

        // At the caret, past the padding, whole physical pixels wide.
        let expected = (caret.rect + Vec2::new(3.0, 3.0)).scale_from_origin(scale_factor);
        assert!(
            (fill.x0 - expected.x0).abs() <= 0.5,
            "{fill:?} {expected:?}"
        );
        assert!((fill.y0 - expected.y0).abs() <= 0.5);
        assert_eq!(fill.x0, fill.x0.round());
        assert_eq!(fill.width(), (CARET_WIDTH * scale_factor).round().max(1.0));
    }
}

#[test]
fn caret_paints_inside_the_clip_of_its_owner() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let field = ui.create(
        Node::Box,
        (
            fixed(60.0, 30.0),
            hidden(),
            CaretVisibility(AutoValue::Value(true)),
        ),
    );
    ui.append(root, field);
    let label = text(&mut ui, field, "hello");

    let mut f = Fixture::default();
    f.build(&ui, root);
    f.select(&ui, caret_at(label, 1));

    assert_eq!(
        colored_commands(&f.draw(&ui)),
        [
            "clip".to_owned(),
            format!("glyphs {:?}", Color::BLACK),
            format!("fill {:?}", Color::BLACK),
            "pop".into(),
        ]
    );
}

#[test]
fn caret_paints_in_empty_text() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (
            fixed(60.0, 30.0),
            CaretVisibility(AutoValue::Value(true)),
            CaretColor(AutoValue::Value(GREEN)),
        ),
    );
    let empty = text(&mut ui, root, "");

    let mut f = Fixture::default();
    f.build(&ui, root);
    f.select(&ui, caret_at(empty, 0));

    assert_eq!(colored_commands(&f.draw(&ui)), [format!("fill {GREEN:?}")]);
}

#[test]
fn underlined_runs_paint_a_line_under_their_glyphs() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (style::Color(AutoValue::Value(Paint::Solid(RED))),),
    );
    text(&mut ui, root, "plain ");
    let under = text(&mut ui, root, "under");
    ui.set_props(under, (bx::Underline(true),));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let scene = f.draw(&ui);

    let lines: Vec<_> = scene
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::Fill(fill) if solid(&fill.brush) == RED => Some(
                fill.transform
                    .transform_rect_bbox(fill.shape.bounding_box()),
            ),
            _ => None,
        })
        .collect();
    let glyphs: Vec<_> = scene_glyphs(&scene)
        .into_iter()
        .map(|(_, point)| point)
        .collect();

    // One line, under the second run only, below the baseline.
    let [line] = lines[..] else {
        panic!("one underline: {lines:?}");
    };
    let baseline = glyphs[0].y;
    assert!(
        line.x0 > glyphs[0].x,
        "starts after the plain run: {line:?}"
    );
    assert!(
        line.y0 >= baseline,
        "below the baseline {baseline}: {line:?}"
    );
    assert!(line.height() > 0.0 && line.height() < 4.0, "thin: {line:?}");
}

#[test]
fn underlines_paint_with_the_inherited_decoration_color() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (
            style::Color(AutoValue::Value(Paint::Solid(RED))),
            style::TextDecorationColor(AutoValue::Value(GREEN)),
        ),
    );
    let under = text(&mut ui, root, "under");
    ui.set_props(under, (bx::Underline(true),));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let scene = f.draw(&ui);

    let fills: Vec<_> = scene
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::Fill(fill) => Some(solid(&fill.brush)),
            _ => None,
        })
        .collect();

    // The text keeps its color, and its underline takes the root's.
    assert_eq!(fills, [GREEN]);
    assert_eq!(f.text_colors(&ui), [RED]);
}
