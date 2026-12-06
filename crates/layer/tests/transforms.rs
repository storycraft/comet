use comet_content::manager::ContentManager;
use comet_geom::{
    AutoValue, Point as LayoutPoint, Rect as LayoutRect, Size, StyleUnit, UnitResolveContext,
};
use comet_layer::style::{ScrollLeft, ScrollTop, Transform, TransformOrigin};
use comet_layer::{builder::PaintLayerBuilder, tree::PaintLayerTree};
use comet_layout::{
    fragment::{BoxFragmentKey, builder::FragmentTreeBuilder, tree::FragmentTree},
    style::LayoutConstraint,
};
use comet_prelayout::{
    dirty::{DirtyFlags, DirtyMap},
    input::{LayoutInputKey, builder::LayoutInputTreeBuilder, tree::LayoutInputTree},
    style::bx,
};
use comet_prepaint::{builder::PrepaintTreeBuilder, tree::PrepaintTree};
use comet_tree::{
    node::{Node, NodeKey},
    ui::Ui,
};
use kurbo::{Affine, Vec2};
use taffy::Overflow;

const VIEWPORT: Size<f64> = Size::new(120.0, 400.0);
const UNITS: UnitResolveContext = LayoutConstraint::new_root(VIEWPORT, 16.0, 1.0).units;

/// Input, fragment, pre-paint and layer trees of one UI root.
#[derive(Default)]
struct Fixture {
    inputs: LayoutInputTree,
    dirty: DirtyMap,
    fragments: FragmentTree,
    prepaint: PrepaintTree,
    /// Paint layers built from scratch on every resolve, holding the
    /// transforms.
    layers: PaintLayerTree,
    resolver: PrepaintTreeBuilder,
    input_builder: LayoutInputTreeBuilder,
    builder: FragmentTreeBuilder,
    fonts: parley::FontContext,
    root: Option<BoxFragmentKey>,
    input_root: Option<LayoutInputKey>,
}

impl Fixture {
    /// Build the layout, resolve the pre-paint tree and the layers, and
    /// clear the flags.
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

    /// Resolve the pre-paint tree from `key`, and build the layers of the
    /// whole fragment tree from scratch.
    fn resolve(&mut self, ui: &Ui, key: BoxFragmentKey) -> Option<()> {
        let resolved = self
            .resolver
            .prepare(&mut self.prepaint)
            .ui(ui)
            .inputs(&self.inputs)
            .dirty(&mut self.dirty)
            .fragments(&self.fragments)
            .units(&UNITS)
            .root(key)
            .viewport_changed(false)
            .build();

        self.layers.clear();
        if let Some(input_root) = self.input_root {
            PaintLayerBuilder::new()
                .prepare(&mut self.layers)
                .ui(ui)
                .inputs(&self.inputs)
                .dirty(&self.dirty)
                .fragments(&self.fragments)
                .prepaint(&self.prepaint)
                .units(&UNITS)
                .root(input_root)
                .viewport_changed(false)
                .build();
        }

        resolved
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

    /// The scroll offset a node's box applies to its descendants.
    fn scroll(&self, node: NodeKey) -> Vec2 {
        self.layers.scroll_offset(self.box_of(node))
    }

    /// The transform of a fragment relative to its parent.
    fn transform(&self, key: BoxFragmentKey) -> Affine {
        self.layers.transform(&self.fragments, key).unwrap()
    }

    /// The inverse of the transform of a fragment relative to its parent.
    fn inverse(&self, key: BoxFragmentKey) -> Option<Affine> {
        self.layers.inverse_transform(&self.fragments, key)
    }
}

fn px(value: f64) -> AutoValue<StyleUnit> {
    AutoValue::Value(StyleUnit::Px(value))
}

fn fixed(width: f64, height: f64) -> bx::Size {
    bx::Size(Size::new(px(width), px(height)))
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

#[test]
fn transforms_place_boxes_relative_to_their_parents() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (bx::Padding(LayoutRect::new_all(StyleUnit::Px(5.0))),),
    );
    let block = ui.create(Node::Box, (fixed(40.0, 20.0),));
    ui.append(root, block);

    let mut f = Fixture::default();
    let root_fragment = f.build(&ui, root);

    assert_eq!(f.transform(root_fragment), Affine::IDENTITY);
    assert_eq!(f.transform(f.box_of(block)), Affine::translate((5.0, 5.0)));

    assert_eq!(
        f.inverse(f.box_of(block)),
        Some(Affine::translate((-5.0, -5.0)))
    );
}

#[test]
fn transforms_multiply_around_their_origins() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let outer = ui.create(
        Node::Box,
        (fixed(100.0, 40.0), Transform(Affine::scale(2.0))),
    );
    let inner = ui.create(
        Node::Box,
        (fixed(20.0, 10.0), Transform(Affine::translate((5.0, 0.0)))),
    );
    let corner = ui.create(
        Node::Box,
        (
            fixed(20.0, 10.0),
            Transform(Affine::scale(3.0)),
            TransformOrigin(LayoutPoint::new(StyleUnit::Px(0.0), StyleUnit::Px(0.0))),
        ),
    );
    ui.append(root, outer);
    ui.append(outer, inner);
    ui.append(outer, corner);

    let mut f = Fixture::default();
    f.build(&ui, root);

    let outer_transform =
        Affine::translate((50.0, 20.0)) * Affine::scale(2.0) * Affine::translate((-50.0, -20.0));

    assert_affine(f.transform(f.box_of(outer)), outer_transform);
    // A translation is the same around any origin. Ancestor transforms are
    // not included.
    assert_affine(f.transform(f.box_of(inner)), Affine::translate((5.0, 0.0)));

    // Placed at its location in the outer box, then scaled around its corner.
    assert_affine(
        f.transform(f.box_of(corner)),
        Affine::translate((0.0, 10.0)) * Affine::scale(3.0),
    );
}

#[test]
fn transforms_follow_the_layout() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let top = ui.create(Node::Box, (fixed(10.0, 10.0),));
    let clipper = ui.create(
        Node::Box,
        (
            fixed(50.0, 20.0),
            hidden(),
            Transform(Affine::translate((3.0, 0.0))),
        ),
    );
    ui.append(root, top);
    ui.append(root, clipper);

    let mut f = Fixture::default();
    f.build(&ui, root);
    let clipper_fragment = f.box_of(clipper);
    let root_transform = f.transform(f.box_of(root));

    ui.set_props(top, (fixed(10.0, 30.0),));
    f.dirty.mark_node(&f.inputs, top, DirtyFlags::BOX_LAYOUT);
    f.layout(&ui, root);

    // Locations are read from the layout, so the moved box is placed at
    // once, with the own transform its layer kept.
    assert_affine(
        f.transform(clipper_fragment),
        Affine::translate((3.0, 30.0)),
    );

    // Building the layers again keeps following them.
    let root_fragment = f.root.unwrap();
    f.resolve(&ui, root_fragment).unwrap();

    assert_affine(
        f.transform(clipper_fragment),
        Affine::translate((3.0, 30.0)),
    );
    // The root grew, but it stays in place.
    assert_eq!(f.transform(f.box_of(root)), root_transform);
}

#[test]
fn inverse_transforms_map_parent_coordinates_back() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let outer = ui.create(
        Node::Box,
        (
            fixed(100.0, 40.0),
            Transform(Affine::rotate(0.4) * Affine::scale(2.0)),
        ),
    );
    let inner = ui.create(
        Node::Box,
        (fixed(20.0, 10.0), Transform(Affine::translate((5.0, 3.0)))),
    );
    ui.append(root, outer);
    ui.append(outer, inner);

    let mut f = Fixture::default();
    f.build(&ui, root);

    assert_eq!(f.inverse(f.box_of(root)), Some(Affine::IDENTITY));

    for node in [outer, inner] {
        let key = f.box_of(node);
        assert_affine(f.inverse(key).unwrap() * f.transform(key), Affine::IDENTITY);
    }
}

#[test]
fn collapsed_fragments_have_no_inverse_transform() {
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
    let content = ui.create(Node::Box, (fixed(40.0, 20.0),));
    ui.append(root, collapsed);
    ui.append(collapsed, content);

    let mut f = Fixture::default();
    f.build(&ui, root);

    // Its contents keep their own inverse, relative to the collapsed box.
    assert_eq!(f.inverse(f.box_of(collapsed)), None);
    assert_eq!(f.inverse(f.box_of(content)), Some(Affine::IDENTITY));
}

#[test]
fn scroll_resolves_only_for_scroll_containers() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let scroll = |overflow: Option<bx::Overflow>, left: f64, top: f64| {
        let mut builder = comet_tree::builder::NodeBuilder::new();
        builder.add_bundle((fixed(10.0, 10.0), ScrollLeft(left), ScrollTop(top)));
        if let Some(overflow) = overflow {
            builder.add(overflow);
        }
        builder
    };
    let cases = [
        scroll(Some(hidden()), 3.0, 7.0),
        // Scrolling one axis makes both scroll.
        scroll(
            Some(bx::Overflow(LayoutPoint::new(
                Overflow::Visible,
                Overflow::Scroll,
            ))),
            3.0,
            7.0,
        ),
        scroll(
            Some(bx::Overflow(LayoutPoint::new(
                Overflow::Clip,
                Overflow::Clip,
            ))),
            3.0,
            7.0,
        ),
        scroll(None, 3.0, 7.0),
        scroll(Some(hidden()), -4.0, f64::NAN),
    ];
    let nodes = cases.map(|mut builder| {
        let key = ui.reserve_node();
        let node = ui.create_prebuilt(key, builder.build(Node::Box)).unwrap();
        // 20x20 content overflows the 10x10 box by 10 on both axes.
        let content = ui.create(Node::Box, (fixed(20.0, 20.0),));
        ui.append(root, node);
        ui.append(node, content);
        node
    });

    let mut f = Fixture::default();
    f.build(&ui, root);

    let scrolls = nodes.map(|node| f.scroll(node));
    assert_eq!(
        scrolls,
        [
            Vec2::new(3.0, 7.0),
            Vec2::new(3.0, 7.0),
            Vec2::ZERO,
            Vec2::ZERO,
            Vec2::ZERO,
        ]
    );
    assert_eq!(f.scroll(root), Vec2::ZERO);

    // Scroll containers have an offset even at zero; other boxes have none.
    let layers = &f.layers;
    let offsets = nodes.map(|node| {
        layers
            .layer_of(f.box_of(node))
            .and_then(|layer| layers.layers[layer].scroll)
    });
    assert_eq!(
        offsets,
        [
            Some(Vec2::new(3.0, 7.0)),
            Some(Vec2::new(3.0, 7.0)),
            None,
            None,
            Some(Vec2::ZERO),
        ]
    );
}

#[test]
fn scroll_is_clamped_to_the_overflowing_content() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let scroller = ui.create(
        Node::Box,
        (
            fixed(50.0, 30.0),
            bx::Border(LayoutRect::new_all(StyleUnit::Px(2.0))),
            hidden(),
            ScrollLeft(1000.0),
            ScrollTop(10.0),
        ),
    );
    let tall = ui.create(Node::Box, (fixed(40.0, 100.0),));
    ui.append(root, scroller);
    ui.append(scroller, tall);

    let mut f = Fixture::default();
    let root_fragment = f.build(&ui, root);

    // Nothing overflows horizontally; 10 is within the vertical range.
    assert_eq!(f.scroll(scroller), Vec2::new(0.0, 10.0));

    // The content, 100 high from the padding box top, overflows the 26 high
    // padding box by 74.
    ui.set_props(scroller, (ScrollTop(1000.0),));
    f.mark(scroller);
    f.resolve(&ui, root_fragment).unwrap();
    f.clear_flags();

    assert_eq!(f.scroll(scroller), Vec2::new(0.0, 74.0));

    // Shrinking the content changes the container's overflow but not its
    // size, which marks its layer to resolve the clamped scroll again.
    ui.set_props(tall, (fixed(40.0, 50.0),));
    f.dirty.mark_node(&f.inputs, tall, DirtyFlags::BOX_LAYOUT);
    f.layout(&ui, root);
    assert!(
        f.dirty
            .entry(f.item(scroller))
            .flags
            .contains(DirtyFlags::LAYER)
    );
    f.resolve(&ui, root_fragment).unwrap();
    f.clear_flags();

    assert_eq!(f.scroll(scroller), Vec2::new(0.0, 24.0));
}

#[test]
fn scroll_changes_resolve_without_layout() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let scroller = ui.create(Node::Box, (fixed(50.0, 30.0), hidden()));
    let tall = ui.create(Node::Box, (fixed(50.0, 100.0),));
    ui.append(root, scroller);
    ui.append(scroller, tall);

    let mut f = Fixture::default();
    let root_fragment = f.build(&ui, root);
    assert_eq!(f.scroll(scroller), Vec2::ZERO);

    ui.set_props(scroller, (ScrollTop(5.0),));
    f.mark(scroller);
    f.resolve(&ui, root_fragment).unwrap();

    assert_eq!(f.scroll(scroller), Vec2::new(0.0, 5.0));
}
