use anyrender::{Scene, recording::RenderCommand};
use comet_content::manager::ContentManager;
use comet_geom::Rect as LayoutRect;
use comet_geom::{AutoValue, Size, StyleUnit, UnitResolveContext};
use comet_layer::style::{BackdropFilter, Filter, MixBlend, Opacity, Transform, ZIndex};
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
use comet_prepaint::style;
use comet_prepaint::style::BorderRadius;
use comet_prepaint::style::Paint;
use comet_prepaint::{
    builder::PrepaintTreeBuilder,
    selection::{caret::Caret, rects::SelectionRects},
    style::Background,
    tree::PrepaintTree,
};
use comet_tree::{
    node::{Node, NodeKey, Text},
    ui::Ui,
};
use kurbo::{Affine, Rect, Shape};
use peniko::{BlendMode, Color, Mix};
use taffy::Overflow;

const VIEWPORT: Size<f64> = Size::new(120.0, 400.0);
const SCENE_VIEWPORT: Rect = Rect::new(0.0, 0.0, 120.0, 400.0);
const UNITS: UnitResolveContext = LayoutConstraint::new_root(VIEWPORT, 16.0, 1.0).units;

const RED: Color = Color::from_rgb8(200, 20, 20);
const GREEN: Color = Color::from_rgb8(20, 160, 20);
const BLUE: Color = Color::from_rgb8(20, 40, 180);

/// Layout, pre-paint and layer trees of one UI root.
struct Fixture {
    inputs: LayoutInputTree,
    dirty: DirtyMap,
    fragments: FragmentTree,
    prepaint: PrepaintTree,
    layers: PaintLayerTree,
    /// Root layer of `layers`.
    root: PaintLayerKey,
    builder: PaintLayerBuilder,
}

impl Fixture {
    fn build(ui: &Ui, node: NodeKey) -> Self {
        let mut inputs = LayoutInputTree::new();
        let mut dirty = DirtyMap::new();
        let input_root = LayoutInputTreeBuilder::new()
            .prepare(&mut inputs, &mut dirty)
            .ui(ui)
            .source(node)
            .root_font_size(16.0)
            .viewport(VIEWPORT)
            .build()
            .unwrap();
        let mut fragments = FragmentTree::new();
        let root = FragmentTreeBuilder::new()
            .prepare(&mut fragments, &mut dirty)
            .ui(ui)
            .tree(&inputs)
            .contents(&ContentManager::new())
            .fonts(&mut parley::FontContext::new())
            .root(input_root)
            .constraint(&LayoutConstraint::new_root(VIEWPORT, 16.0, 1.0))
            .build()
            .unwrap();

        let mut prepaint = PrepaintTree::new();
        PrepaintTreeBuilder::new()
            .prepare(&mut prepaint)
            .ui(ui)
            .inputs(&inputs)
            .dirty(&mut dirty)
            .fragments(&fragments)
            .units(&UNITS)
            .root(root)
            .viewport_changed(false)
            .build()
            .unwrap();

        let mut layers = PaintLayerTree::new();
        let mut builder = PaintLayerBuilder::new();
        let root = builder
            .prepare(&mut layers)
            .ui(ui)
            .inputs(&inputs)
            .dirty(&dirty)
            .fragments(&fragments)
            .prepaint(&prepaint)
            .units(&UNITS)
            .root(input_root)
            .viewport_changed(false)
            .build()
            .unwrap();
        dirty.clear(&inputs, input_root);

        Self {
            inputs,
            dirty,
            fragments,
            prepaint,
            layers,
            root,
            builder,
        }
    }

    /// Resolve the pre-paint data and layers of a node again, after its own
    /// paint styles changed, and update the layers under it.
    fn update(&mut self, ui: &Ui, node: NodeKey) {
        let fragment_root = self.root_box();

        self.dirty.mark_node(
            &self.inputs,
            node,
            DirtyFlags::PRE_PAINT | DirtyFlags::PAINT,
        );
        PrepaintTreeBuilder::new()
            .prepare(&mut self.prepaint)
            .ui(ui)
            .inputs(&self.inputs)
            .dirty(&mut self.dirty)
            .fragments(&self.fragments)
            .units(&UNITS)
            .root(fragment_root)
            .viewport_changed(false)
            .build()
            .unwrap();
        let input_root = self.input_root();
        self.root = self
            .builder
            .prepare(&mut self.layers)
            .ui(ui)
            .inputs(&self.inputs)
            .dirty(&self.dirty)
            .fragments(&self.fragments)
            .prepaint(&self.prepaint)
            .units(&UNITS)
            .root(input_root)
            .viewport_changed(false)
            .build()
            .unwrap();
        self.dirty.clear(&self.inputs, input_root);
    }

    /// The layout input item of the root layer's owner.
    fn input_root(&self) -> LayoutInputKey {
        self.fragments.boxes[self.root_box()].source
    }

    /// The box owning the root layer.
    fn root_box(&self) -> BoxFragmentKey {
        self.layers.layers[self.root].owner
    }

    fn draw(&self, ui: &Ui) -> Scene {
        let mut scene = Scene::new();
        CometCompositePainter::new().draw(
            ui,
            &self.inputs,
            &self.fragments,
            &self.prepaint,
            &SelectionRects::default(),
            &Caret::default(),
            &ContentManager::new(),
            &self.layers,
            self.root,
            SCENE_VIEWPORT,
            1.0,
            &mut scene,
        );

        scene
    }
}

fn fixed(width: f64, height: f64) -> bx::Size {
    bx::Size(Size::new(
        AutoValue::Value(StyleUnit::Px(width)),
        AutoValue::Value(StyleUnit::Px(height)),
    ))
}

fn solid(paint: &anyrender::Paint) -> Color {
    match paint {
        anyrender::Paint::Solid(color) => *color,
        _ => panic!("test only uses solid paints"),
    }
}

fn z(value: i32) -> ZIndex {
    ZIndex(AutoValue::Value(value))
}

/// Background colors, layer alphas, clips and pops of a scene, in order.
fn commands(scene: &Scene) -> Vec<String> {
    scene
        .commands
        .iter()
        .map(|command| match command {
            RenderCommand::Fill(fill) => format!("fill {:?}", solid(&fill.brush).to_rgba8()),
            RenderCommand::PushLayer(layer) => format!("layer {}", layer.alpha),
            RenderCommand::PushClipLayer(clip) => format!(
                "clip {:?}",
                clip.transform.transform_rect_bbox(clip.clip.bounding_box())
            ),
            RenderCommand::PopLayer => "pop".into(),
            _ => "other".into(),
        })
        .collect()
}

fn fill(color: Color) -> String {
    format!("fill {:?}", color.to_rgba8())
}

#[test]
fn layers_paint_in_z_index_order_around_their_owner() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (Background(Paint::Solid(Color::WHITE)),));
    let above = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), z(1), Background(Paint::Solid(GREEN))),
    );
    let flow = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), Background(Paint::Solid(BLUE))),
    );
    let below = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), z(-1), Background(Paint::Solid(RED))),
    );
    let also_above = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), z(1), Background(Paint::Solid(RED))),
    );
    ui.append(root, above);
    ui.append(root, flow);
    ui.append(root, below);
    ui.append(root, also_above);

    let f = Fixture::build(&ui, root);

    // The owner paints first, then negative layers, flow content, and the
    // other layers, in z index order.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            fill(Color::WHITE),
            fill(RED),
            fill(BLUE),
            fill(GREEN),
            fill(RED)
        ]
    );
}

#[test]
fn translucent_layers_paint_into_a_group() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let translucent = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    let content = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), Background(Paint::Solid(GREEN))),
    );
    let transparent = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            Opacity(0.0),
            Background(Paint::Solid(BLUE)),
        ),
    );
    ui.append(root, translucent);
    ui.append(translucent, content);
    ui.append(root, transparent);

    let f = Fixture::build(&ui, root);

    // Transparent layers are skipped with their contents.
    assert_eq!(
        commands(&f.draw(&ui)),
        ["layer 0.5".into(), fill(RED), fill(GREEN), "pop".into()]
    );
}

#[test]
fn clips_apply_to_descendants_in_other_layers() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let clipper = ui.create(
        Node::Box,
        (
            fixed(50.0, 20.0),
            bx::Overflow(comet_geom::Point::new(Overflow::Hidden, Overflow::Hidden)),
            bx::Padding(LayoutRect::new_all(StyleUnit::Px(5.0))),
        ),
    );
    let raised = ui.create(
        Node::Box,
        (
            fixed(10.0, 10.0),
            z(1),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    let flow = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), Background(Paint::Solid(BLUE))),
    );
    ui.append(root, clipper);
    ui.append(clipper, raised);
    ui.append(clipper, flow);

    let f = Fixture::build(&ui, root);
    let clip = format!("clip {:?}", Rect::new(0.0, 0.0, 50.0, 20.0));

    // The clipper hides its overflow, so it starts a layer: the raised layer
    // is its child, painting after the flow content inside its clip. Its
    // group nests in that clip.
    assert_eq!(
        commands(&f.draw(&ui)),
        [
            clip,
            fill(BLUE),
            "layer 0.5".into(),
            fill(RED),
            "pop".into(),
            "pop".into(),
        ]
    );
}

fn blur() -> Vec<anyrender::filters::FilterEffect> {
    vec![anyrender::filters::FilterEffect::blur(2.0)]
}

/// Layers pushed to a scene, with their alpha, transform, clip bounds rounded
/// to whole units, and whether they filter their contents and their backdrop.
fn pushed_layers(scene: &Scene) -> Vec<(f32, Affine, Rect, bool, bool)> {
    scene
        .commands
        .iter()
        .filter_map(|command| match command {
            RenderCommand::PushLayer(layer) => Some((
                layer.alpha,
                layer.transform,
                layer.clip.bounding_box().round(),
                layer.filter.is_some(),
                layer.backdrop_filter.is_some(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn filters_apply_to_a_group_in_the_owner_coordinates() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (bx::Padding(LayoutRect::new_all(StyleUnit::Px(5.0))),),
    );
    let filtered = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            Filter(blur()),
            Background(Paint::Solid(RED)),
        ),
    );
    let content = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), Background(Paint::Solid(GREEN))),
    );
    ui.append(root, filtered);
    ui.append(filtered, content);

    let f = Fixture::build(&ui, root);
    let scene = f.draw(&ui);

    // Opaque, but grouped for the filter, which applies in local coordinates.
    // The group clip is the viewport, mapped to them.
    assert_eq!(
        pushed_layers(&scene),
        [(
            1.0,
            Affine::translate((5.0, 5.0)),
            Rect::new(-5.0, -5.0, 115.0, 395.0),
            true,
            false
        )]
    );
    assert_eq!(
        commands(&scene),
        ["layer 1".into(), fill(RED), fill(GREEN), "pop".into()]
    );
}

#[test]
fn backdrop_filters_apply_behind_the_owner_border_box() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (Background(Paint::Solid(Color::WHITE)),));
    let glass = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            BackdropFilter(blur()),
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(4.0).into())),
            Background(Paint::Solid(BLUE)),
        ),
    );
    // Overflows the border box, unclipped by the backdrop filter.
    let content = ui.create(
        Node::Box,
        (fixed(80.0, 10.0), Background(Paint::Solid(GREEN))),
    );
    ui.append(root, glass);
    ui.append(glass, content);

    let f = Fixture::build(&ui, root);
    let scene = f.draw(&ui);

    // An empty layer filters the backdrop before the owner paints, without a
    // group for its contents.
    assert_eq!(
        pushed_layers(&scene),
        [(
            1.0,
            Affine::IDENTITY,
            Rect::new(0.0, 0.0, 40.0, 20.0),
            false,
            true
        )]
    );
    assert_eq!(
        commands(&scene),
        [
            fill(Color::WHITE),
            "layer 1".into(),
            "pop".into(),
            fill(BLUE),
            fill(GREEN),
        ]
    );
}

#[test]
fn filters_of_collapsed_owners_paint_nothing() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let collapsed = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            Filter(blur()),
            BackdropFilter(blur()),
            Transform(Affine::scale_non_uniform(0.0, 1.0)),
            Background(Paint::Solid(RED)),
        ),
    );
    ui.append(root, collapsed);

    let f = Fixture::build(&ui, root);

    assert!(commands(&f.draw(&ui)).is_empty());
}

#[test]
fn mix_blend_modes_blend_their_group() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let blended = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            MixBlend(BlendMode::from(Mix::Multiply)),
            Background(Paint::Solid(RED)),
        ),
    );
    ui.append(root, blended);

    let mut f = Fixture::build(&ui, root);

    let blends = |scene: &Scene| -> Vec<BlendMode> {
        scene
            .commands
            .iter()
            .filter_map(|command| match command {
                RenderCommand::PushLayer(layer) => Some(layer.blend),
                _ => None,
            })
            .collect()
    };
    // Opaque and unfiltered, but grouped for the blend mode.
    assert_eq!(blends(&f.draw(&ui)), [BlendMode::from(Mix::Multiply)]);

    // A changed blend mode blends the group with it.
    ui.set_props(blended, (MixBlend(BlendMode::from(Mix::Screen)),));
    f.update(&ui, blended);
    assert_eq!(blends(&f.draw(&ui)), [BlendMode::from(Mix::Screen)]);
}

/// Fills, glyph runs and layers of a scene, with the depth of the layers
/// pushed around each, in order.
fn painted(scene: &Scene) -> Vec<(String, usize)> {
    let mut depth = 0;
    let mut painted = Vec::new();

    for command in &scene.commands {
        match command {
            RenderCommand::Fill(fill) => painted.push((fill_name(&fill.brush), depth)),
            RenderCommand::GlyphRun(run) => {
                painted.push((format!("text {:?}", solid(&run.brush).to_rgba8()), depth));
            }
            RenderCommand::PushLayer(_) | RenderCommand::PushClipLayer(_) => depth += 1,
            RenderCommand::PopLayer => depth -= 1,
            _ => {}
        }
    }

    painted
}

fn fill_name(paint: &anyrender::Paint) -> String {
    fill(solid(paint))
}

fn text(color: Color) -> String {
    format!("text {:?}", color.to_rgba8())
}

#[test]
fn inline_element_layers_paint_every_piece_with_its_items() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (fixed(80.0, 200.0),));
    let lead = ui.create(Node::Text, (Text("lead ".into()),));
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            Opacity(0.5),
            Background(Paint::Solid(GREEN)),
            style::Color(AutoValue::Value(Paint::Solid(RED))),
        ),
    );
    let wrapped = ui.create(Node::Text, (Text("one two three four five six".into()),));
    // An atomic inline inside the span, painting in its layer.
    let atomic = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            bx::DisplayInner::FlowRoot,
            fixed(10.0, 10.0),
            Background(Paint::Solid(BLUE)),
        ),
    );
    ui.append(root, lead);
    ui.append(root, span);
    ui.append(span, wrapped);
    ui.append(span, atomic);

    let f = Fixture::build(&ui, root);
    let span_item = f.inputs.item_for_node(span).unwrap();
    let parts = f.fragments.inline_boxes(&f.inputs, span_item).count();
    assert!(parts > 1);

    // One group holds the pieces' backgrounds first, then their items.
    let painted = painted(&f.draw(&ui));
    let groups: Vec<_> = painted.iter().filter(|(_, depth)| *depth > 0).collect();
    let black = text(Color::BLACK);

    assert_eq!(painted.iter().filter(|(name, _)| *name == black).count(), 1);
    assert!(painted.iter().any(|entry| *entry == (black.clone(), 0)));
    assert_eq!(groups.len(), painted.len() - 1);
    assert!(groups[..parts].iter().all(|(name, _)| *name == fill(GREEN)));
    assert!(groups[parts..].iter().all(|(name, _)| *name != fill(GREEN)));
    assert!(groups.iter().any(|(name, _)| *name == text(RED)));
    assert!(groups.iter().any(|(name, _)| *name == fill(BLUE)));
}

#[test]
fn inline_element_layers_paint_above_the_content_around_them() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            z(1),
            Background(Paint::Solid(GREEN)),
            style::Color(AutoValue::Value(Paint::Solid(RED))),
        ),
    );
    let inside = ui.create(Node::Text, (Text("inside".into()),));
    let tail = ui.create(Node::Text, (Text(" tail".into()),));
    ui.append(root, span);
    ui.append(span, inside);
    ui.append(root, tail);

    let f = Fixture::build(&ui, root);

    // The span's piece and its glyphs are skipped by the root's contents, and
    // painted after them by its layer.
    let names: Vec<_> = painted(&f.draw(&ui))
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, [text(Color::BLACK), fill(GREEN), text(RED)]);
}
