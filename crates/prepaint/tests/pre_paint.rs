use anyrender::NonUniformRoundedRectRadii;
use comet_content::manager::ContentManager;
use comet_geom::{
    AutoValue, Point as LayoutPoint, Rect as LayoutRect, Size, StyleUnit, UnitResolveContext,
};
use comet_layout::{
    fragment::{
        BoxFragmentKey, BoxFragmentType, FragmentRef, builder::FragmentTreeBuilder,
        tree::FragmentTree,
    },
    style::LayoutConstraint,
};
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
    BoxDecorationBreak, CaretColor, CaretVisibility, Selectable, SelectionColor, SelectionFill,
    UserSelect,
};
use comet_prepaint::{
    DEFAULT_SELECTION_BACKGROUND, DEFAULT_SELECTION_COLOR, FragmentData, LayoutInputData,
    builder::PrepaintTreeBuilder,
    fragment::{for_each_paint_child, paint_parent},
    style::{Background, BorderRadius, OutlineOffset, OutlineWidth},
    tree::PrepaintTree,
};
use comet_tree::{
    node::{Node, NodeKey, Text},
    ui::Ui,
};
use kurbo::{Point, Vec2};
use peniko::Color;
use taffy::Overflow;

const VIEWPORT: Size<f64> = Size::new(120.0, 400.0);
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

    fn data(&self, node: NodeKey) -> &LayoutInputData {
        self.prepaint.get(self.item(node)).unwrap()
    }

    fn border_radius(&self, key: BoxFragmentKey) -> Option<NonUniformRoundedRectRadii> {
        self.prepaint.fragment(key)?.border_radius
    }

    /// The border radii of a fragment, square at its joins, or `None` if it
    /// has no border radius.
    fn border_radii(&self, key: BoxFragmentKey) -> Option<NonUniformRoundedRectRadii> {
        let data = self.prepaint.fragment(key)?;
        data.border_radius?;

        let fragment = &self.fragments.boxes[key];

        Some(data.border_radii(
            fragment,
            self.prepaint.box_decoration_break(fragment.source),
        ))
    }

    fn fragment(&self, key: BoxFragmentKey) -> &FragmentData {
        self.prepaint.fragment(key).unwrap()
    }

    /// The data of a node's box fragment.
    fn boxed(&self, node: NodeKey) -> &FragmentData {
        self.fragment(self.box_of(node))
    }

    fn clip(&self, node: NodeKey) -> (bool, bool) {
        self.data(node).clip
    }
}

impl Fixture {
    /// Build the selection rects for `selection`.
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
    }
}

/// A selection from `anchor` to `extent`, both downstream.
fn selection(anchor: (NodeKey, usize), extent: (NodeKey, usize)) -> Selection {
    Selection::new(
        TextPosition::new(anchor.0, anchor.1, Affinity::Downstream),
        TextPosition::new(extent.0, extent.1, Affinity::Downstream),
    )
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

impl Fixture {
    fn resolve_changed(&mut self, ui: &Ui, root: BoxFragmentKey) {
        self.resolve(ui, root).unwrap();
    }

    /// The pre-paint tree of `root`, resolved from scratch. Its marks go to
    /// a copy of the flags, which are left as they are.
    fn full_resolve(&self, ui: &Ui, root: BoxFragmentKey) -> PrepaintTree {
        let mut full = PrepaintTree::new();
        PrepaintTreeBuilder::new()
            .prepare(&mut full)
            .ui(ui)
            .inputs(&self.inputs)
            .dirty(&mut self.dirty.clone())
            .fragments(&self.fragments)
            .units(&UNITS)
            .root(root)
            .viewport_changed(false)
            .build()
            .unwrap();

        full
    }

    fn assert_matches_full_resolve(&self, ui: &Ui, root: BoxFragmentKey) {
        let full = self.full_resolve(ui, root);

        for key in self.fragments.boxes.descendants(root) {
            let source = self.fragments.boxes[key].source;

            // Generations differ by design: only the values must match.
            let (data, expected) = (self.prepaint.fragment(key), full.fragment(key));
            assert!(
                data.zip(expected)
                    .is_some_and(|(data, expected)| data == expected),
                "{key:?}: {data:?} != {expected:?}"
            );
            assert_eq!(self.prepaint.get(source), full.get(source), "{source:?}");
        }

        // Text items place no box, but have data too.
        let root_item = self.fragments.boxes[root].source;
        for key in self.inputs.items.descendants(root_item) {
            assert_eq!(self.prepaint.get(key), full.get(key), "{key:?}");
        }
    }
}

#[test]
fn split_fragments_square_joins_and_resolve_percentages_against_their_own_size() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(6.0).into())),
        ),
    );
    let relative = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            BorderRadius(LayoutRect::new_all(StyleUnit::Percent(0.5).into())),
        ),
    );
    let split = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            BorderRadius(LayoutRect::new_all(StyleUnit::Percent(0.5).into())),
        ),
    );
    ui.append(root, span);
    ui.append(root, relative);
    ui.append(root, split);
    text(&mut ui, split, "one two three four five six seven");
    text(
        &mut ui,
        span,
        "one two three four five six seven eight nine ten",
    );

    let mut f = Fixture::default();
    f.build(&ui, root);

    let fragments: Vec<_> = f.fragments.inline_boxes(&f.inputs, f.item(span)).collect();
    assert!(fragments.len() > 1);

    // Every fragment resolves all four corners, and its border squares the
    // corners at its joins.
    for &fragment in &fragments {
        assert_eq!(f.border_radius(fragment), Some(circular(6.0)));
    }
    assert_eq!(
        f.border_radii(fragments[0]),
        Some(circular_radii(6.0, 0.0, 0.0, 6.0))
    );
    assert_eq!(
        f.border_radii(*fragments.last().unwrap()),
        Some(circular_radii(0.0, 6.0, 6.0, 0.0))
    );
    for &fragment in &fragments[1..fragments.len() - 1] {
        assert_eq!(f.border_radii(fragment), Some(circular(0.0)));
    }

    // Hit testing follows the border: the joined corner is square, the outer
    // one rounded.
    let first = fragments[0];
    let width = f.fragments.boxes[first].layout.geometry.size.width;
    assert!(
        f.prepaint
            .hit_local(&f.fragments, first, Point::new(width - 0.5, 0.5))
    );
    assert!(
        !f.prepaint
            .hit_local(&f.fragments, first, Point::new(0.5, 0.5))
    );

    // Percentages resolve against the width horizontally and the height
    // vertically, making elliptical corners.
    assert_eq!(
        f.border_radius(f.box_of(relative)),
        Some(uniform(Vec2::new(20.0, 10.0)))
    );

    // Hit testing follows the elliptical corners: a point the circular
    // corner would cover falls outside the ellipse.
    let relative_box = f.box_of(relative);
    let hits = |point| f.prepaint.hit_local(&f.fragments, relative_box, point);
    assert!(!hits(Point::new(2.0, 2.0)));
    assert!(hits(Point::new(4.0, 8.0)));
    assert!(hits(Point::new(20.0, 0.5)));

    let split_fragments: Vec<_> = f.fragments.inline_boxes(&f.inputs, f.item(split)).collect();
    assert!(split_fragments.len() > 1);
    for (index, &fragment) in split_fragments.iter().enumerate() {
        let size = f.fragments.boxes[fragment].layout.geometry.size;
        let radius = Vec2::new(size.width, size.height) * 0.5;
        assert!(radius.x > 0.0 && radius.y > 0.0);
        let left = if index == 0 { radius } else { Vec2::ZERO };
        let right = if index == split_fragments.len() - 1 {
            radius
        } else {
            Vec2::ZERO
        };

        assert_eq!(f.border_radius(fragment), Some(uniform(radius)));
        assert_eq!(
            f.border_radii(fragment),
            Some(NonUniformRoundedRectRadii {
                top_left: left,
                top_right: right,
                bottom_right: right,
                bottom_left: left,
            })
        );
    }
}

#[test]
fn fragment_boxes_resolve_their_border_radii() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (BorderRadius(LayoutRect::new_all(StyleUnit::Px(2.0).into())),),
    );
    let rounded = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            BorderRadius(LayoutRect::new_invidiual(
                StyleUnit::Px(3.0).into(),
                StyleUnit::Em(0.25).into(),
                StyleUnit::Rem(0.5).into(),
                StyleUnit::Percent(0.5).into(),
            )),
        ),
    );
    ui.append(root, rounded);
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(3.0).into())),
        ),
    );
    ui.append(root, span);
    text(
        &mut ui,
        span,
        "one two three four five six seven eight nine ten",
    );

    let mut f = Fixture::default();
    let root_fragment = f.build(&ui, root);

    // The block splits the root's inline content into runs, which carry
    // the root's item but paint nothing, so have no radius.
    assert_eq!(f.border_radius(root_fragment), Some(circular(2.0)));
    let runs: Vec<_> = f.fragments.runs(root_fragment).collect();
    assert!(!runs.is_empty());
    for run in runs {
        assert_eq!(f.fragments.boxes[run].box_type, BoxFragmentType::Anonymous);
        assert_eq!(f.border_radius(run), None);
    }

    // Units resolve with the item's font size, percentages against the
    // width and height.
    assert_eq!(
        f.border_radius(f.box_of(rounded)),
        Some(NonUniformRoundedRectRadii {
            bottom_left: Vec2::new(20.0, 10.0),
            ..circular_radii(3.0, 4.0, 8.0, 0.0)
        })
    );

    // Only the outer corners of wrapped fragments' borders are rounded.
    let fragments: Vec<_> = f.fragments.inline_boxes(&f.inputs, f.item(span)).collect();
    assert!(fragments.len() > 1);

    for (index, &fragment) in fragments.iter().enumerate() {
        let left = if index == 0 { 3.0 } else { 0.0 };
        let right = if index == fragments.len() - 1 {
            3.0
        } else {
            0.0
        };

        assert_eq!(
            f.border_radii(fragment),
            Some(circular_radii(left, right, right, left))
        );
    }
}

#[test]
fn color_is_inherited_through_the_ui() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (style::Color(AutoValue::Value(Paint::Solid(BLUE))),),
    );
    let blue = text(&mut ui, root, "blue ");
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            style::Color(AutoValue::Value(Paint::Solid(RED))),
        ),
    );
    ui.append(root, span);
    let red = text(&mut ui, span, "red ");
    // A block inside the span is a fragment child of the root box, but still
    // inherits from the span.
    let block = ui.create(Node::Box, (fixed(10.0, 10.0),));
    ui.append(span, block);
    let still_red = text(&mut ui, block, "still red");
    // A text node's own color applies to it, but not to its siblings.
    let own = text(&mut ui, span, "blue ");
    ui.set_props(own, (style::Color(AutoValue::Value(Paint::Solid(BLUE))),));
    let red_again = text(&mut ui, span, "red again ");
    let green = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            style::Color(AutoValue::Value(Paint::Solid(GREEN))),
        ),
    );
    ui.append(span, green);
    let green_text = text(&mut ui, green, "green");

    let mut f = Fixture::default();
    let root_fragment = f.build(&ui, root);

    assert_eq!(
        f.fragments.boxes.parent(f.box_of(block)),
        Some(root_fragment)
    );
    let colors =
        [blue, red, still_red, own, red_again, green_text].map(|node| f.data(node).color.clone());
    assert_eq!(colors, [BLUE, RED, RED, BLUE, RED, GREEN].map(Paint::Solid));
}

#[test]
fn overflow_resolves_the_clip_of_items() {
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

    assert_eq!(f.clip(clipper), (true, true));
    assert_eq!(f.clip(colored), (false, false));
    assert_eq!(f.clip(column), (true, false));
}

#[test]
fn inline_elements_resolve_their_clip() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let span = ui.create(Node::Box, (bx::DisplayOuter::Inline, hidden()));
    ui.append(root, span);
    text(&mut ui, span, "inline");

    let mut f = Fixture::default();
    f.build(&ui, root);

    // The item clips, though its inline fragments clip nothing.
    assert_eq!(f.clip(span), (true, true));
}

#[test]
fn resolving_follows_the_layout() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let top = ui.create(Node::Box, (fixed(10.0, 10.0),));
    let clipper = ui.create(Node::Box, (fixed(50.0, 20.0), hidden()));
    ui.append(root, top);
    ui.append(root, clipper);

    let mut f = Fixture::default();
    f.build(&ui, root);

    ui.set_props(top, (fixed(10.0, 30.0),));
    f.dirty.mark_node(&f.inputs, top, DirtyFlags::BOX_LAYOUT);
    f.layout(&ui, root);

    // Resolving follows the moved and resized fragments.
    let root_fragment = f.root.unwrap();
    f.resolve(&ui, root_fragment).unwrap();
    f.assert_matches_full_resolve(&ui, root_fragment);
}

#[test]
fn color_defaults_to_black() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let label = text(&mut ui, root, "black");

    let mut f = Fixture::default();
    f.build(&ui, root);

    assert_eq!(f.data(root).color, Paint::Solid(Color::BLACK));
    assert_eq!(f.data(label).color, Paint::Solid(Color::BLACK));
}

#[test]
fn color_changes_resolve_the_subtree() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (style::Color(AutoValue::Value(Paint::Solid(BLUE))),),
    );
    text(&mut ui, root, "blue");
    let colored = ui.create(
        Node::Box,
        (
            style::Color(AutoValue::Value(Paint::Solid(RED))),
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(2.0).into())),
        ),
    );
    let block = ui.create(Node::Box, ());
    ui.append(root, colored);
    ui.append(colored, block);
    let nested = text(&mut ui, block, "text");

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);

    assert_eq!(f.data(nested).color, Paint::Solid(RED));

    // The data keeps the resolved color, so an unmarked change does not
    // show.
    ui.set_props(
        colored,
        (style::Color(AutoValue::Value(Paint::Solid(GREEN))),),
    );
    assert_eq!(f.data(nested).color, Paint::Solid(RED));

    // Resolving the marked item resolves its descendants, which inherit the
    // new color. Box data stays as it was: it does not inherit.
    let block_data = f.boxed(block).clone();
    f.mark(colored);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert_eq!(f.data(block).color, Paint::Solid(GREEN));
    assert_eq!(f.data(nested).color, Paint::Solid(GREEN));
    assert_eq!(f.boxed(block), &block_data);
    f.assert_matches_full_resolve(&ui, fragment_root);

    // Without a color of its own, the box inherits again.
    ui.remove_prop::<style::Color>(colored);
    f.mark(colored);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert_eq!(f.data(nested).color, Paint::Solid(BLUE));
    f.assert_matches_full_resolve(&ui, fragment_root);
}

#[test]
fn unchanged_inherited_values_stop_resolving_the_subtree() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let parent = ui.create(Node::Box, (OutlineWidth(StyleUnit::Px(4.0)),));
    // Sets its own color and outline, so the parent's changes stop here.
    let own = ui.create(
        Node::Box,
        (
            style::Color(AutoValue::Value(Paint::Solid(RED))),
            OutlineWidth(StyleUnit::Px(1.0)),
        ),
    );
    ui.append(root, parent);
    ui.append(parent, own);
    let nested = text(&mut ui, own, "red");

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);

    // A change the descendants would not see if they were resolved: change
    // the props of the nested text without marking it.
    ui.set_props(
        nested,
        (style::Color(AutoValue::Value(Paint::Solid(GREEN))),),
    );
    ui.set_props(
        parent,
        (
            OutlineWidth(StyleUnit::Px(8.0)),
            style::Color(AutoValue::Value(Paint::Solid(BLUE))),
        ),
    );
    f.mark(parent);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();

    assert_eq!(f.data(parent).outline_width, 8.0);
    // `own` is resolved again, to the same inherited values, so its text
    // child is not.
    assert_eq!(f.data(own).color, Paint::Solid(RED));
    assert_eq!(f.data(nested).color, Paint::Solid(RED));
}

#[test]
fn outline_percentages_resolve_against_the_parent() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (
            OutlineWidth(StyleUnit::Px(8.0)),
            OutlineOffset(StyleUnit::Px(-4.0)),
        ),
    );
    let half = ui.create(
        Node::Box,
        (
            fixed(10.0, 10.0),
            OutlineWidth(StyleUnit::Percent(0.5)),
            OutlineOffset(StyleUnit::Percent(0.5)),
        ),
    );
    let quarter = ui.create(
        Node::Box,
        (
            fixed(10.0, 10.0),
            OutlineWidth(StyleUnit::Percent(0.5)),
            OutlineOffset(StyleUnit::Percent(2.0)),
        ),
    );
    // Sets none, so its children's percentages resolve against 0.
    let unset = ui.create(Node::Box, ());
    let under_unset = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), OutlineWidth(StyleUnit::Percent(0.5))),
    );
    ui.append(root, half);
    ui.append(half, quarter);
    ui.append(root, unset);
    ui.append(unset, under_unset);

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);

    assert_eq!(f.data(half).outline_width, 4.0);
    assert_eq!(f.data(half).outline_offset, -2.0);
    assert_eq!(f.data(quarter).outline_width, 2.0);
    assert_eq!(f.data(quarter).outline_offset, -4.0);
    assert_eq!(f.data(under_unset).outline_width, 0.0);

    // Changing the root resolves the percentages below it again.
    ui.set_props(root, (OutlineWidth(StyleUnit::Px(16.0)),));
    f.mark(root);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();

    assert_eq!(f.data(half).outline_width, 8.0);
    assert_eq!(f.data(quarter).outline_width, 4.0);
    f.assert_matches_full_resolve(&ui, fragment_root);
}

#[test]
fn resolving_fails_for_nodes_deleted_since_the_layout_was_built() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let block = ui.create(Node::Box, ());
    ui.append(root, block);
    text(&mut ui, block, "text");

    let mut f = Fixture::default();
    let root_fragment = f.build(&ui, root);

    // The layout still holds the deleted node until it is rebuilt, so a
    // fragment of it fails to resolve.
    f.mark(block);
    ui.delete(block);
    assert_eq!(f.resolve(&ui, root_fragment), None);

    // Resolving succeeds again once the layout follows the UI.
    f.dirty.mark_node(&f.inputs, root, DirtyFlags::CHILDREN);
    let root_fragment = f.layout(&ui, root);
    assert_eq!(f.resolve(&ui, root_fragment), Some(()));
    f.clear_flags();
}

#[test]
fn local_hits_follow_the_rounded_border_box() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let rounded = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(10.0).into())),
        ),
    );
    ui.append(root, rounded);
    text(&mut ui, root, "text");

    let mut f = Fixture::default();
    let root_fragment = f.build(&ui, root);
    let rounded = f.box_of(rounded);
    let hit = |key, x, y| f.prepaint.hit_local(&f.fragments, key, Point::new(x, y));

    // Local coordinates start at the border box corner, whatever its layout
    // location.
    assert!(hit(rounded, 20.0, 10.0));
    assert!(hit(rounded, 0.0, 10.0));
    assert!(!hit(rounded, 1.0, 1.0));
    assert!(!hit(rounded, 41.0, 10.0));
    assert!(!hit(rounded, -1.0, 10.0));

    // Anonymous boxes are hit inside their box too.
    let run = f.fragments.runs(root_fragment).next().unwrap();
    assert!(hit(run, 1.0, 1.0));
    assert!(!hit(run, -1.0, 1.0));

    // Fragments missing from the trees are not hit instead of panicking.
    assert!(!hit(BoxFragmentKey::default(), 1.0, 1.0));
}

#[test]
fn resolving_marked_fragments_leaves_unmarked_descendants_as_they_are() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let parent = ui.create(Node::Box, (fixed(40.0, 20.0),));
    let child = ui.create(Node::Box, (fixed(10.0, 10.0),));
    ui.append(root, parent);
    ui.append(parent, child);

    let mut f = Fixture::default();
    f.build(&ui, root);
    let child_data = f.boxed(child).clone();

    ui.set_props(parent, (hidden(),));
    ui.set_props(child, (hidden(),));
    f.mark(parent);
    f.resolve(&ui, f.root.unwrap()).unwrap();
    f.clear_flags();

    // Only the parent's item and fragment are resolved again.
    assert_eq!(f.clip(parent), (true, true));
    assert_eq!(f.clip(child), (false, false));
    assert_eq!(f.boxed(child), &child_data);

    // Marking the child reaches it.
    f.mark(child);
    f.resolve(&ui, f.root.unwrap()).unwrap();

    assert_eq!(f.clip(child), (true, true));
}

#[test]
fn outlines_resolve_without_a_percentage_basis() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let lengths = ui.create(
        Node::Box,
        (
            fixed(10.0, 10.0),
            OutlineWidth(StyleUnit::Em(0.25)),
            OutlineOffset(StyleUnit::Px(-2.0)),
        ),
    );
    let relative = ui.create(
        Node::Box,
        (
            fixed(10.0, 10.0),
            OutlineWidth(StyleUnit::Percent(0.5)),
            OutlineOffset(StyleUnit::Percent(0.5)),
        ),
    );
    let negative = ui.create(
        Node::Box,
        (fixed(10.0, 10.0), OutlineWidth(StyleUnit::Px(-3.0))),
    );
    for node in [lengths, relative, negative] {
        ui.append(root, node);
    }

    let mut f = Fixture::default();
    f.build(&ui, root);

    assert_eq!(f.data(lengths).outline_width, 4.0);
    assert_eq!(f.data(lengths).outline_offset, -2.0);
    assert_eq!(f.data(relative).outline_width, 0.0);
    assert_eq!(f.data(relative).outline_offset, 0.0);
    assert_eq!(f.data(negative).outline_width, 0.0);
    assert_eq!(f.data(root).outline_width, 0.0);
    assert_eq!(f.data(root).outline_offset, 0.0);
}

#[test]
fn incremental_resolves_follow_changed_fragments_only() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let top = ui.create(Node::Box, (fixed(120.0, 20.0),));
    let middle = ui.create(
        Node::Box,
        (
            fixed(120.0, 30.0),
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(4.0).into())),
        ),
    );
    let bottom = ui.create(Node::Box, (fixed(120.0, 40.0),));
    ui.append(root, top);
    ui.append(root, middle);
    ui.append(root, bottom);
    text(&mut ui, top, "top");
    text(&mut ui, bottom, "bottom");

    let mut f = Fixture::default();
    let fragment_root = f.layout(&ui, root);
    f.resolve_changed(&ui, fragment_root);
    f.assert_matches_full_resolve(&ui, fragment_root);
    f.clear_flags();

    // A taller top box moves the boxes below it, which are not marked.
    ui.set_props(top, (fixed(120.0, 50.0),));
    f.dirty.mark_node(&f.inputs, top, DirtyFlags::BOX_LAYOUT);
    f.layout(&ui, root);
    f.resolve_changed(&ui, fragment_root);
    f.assert_matches_full_resolve(&ui, fragment_root);
    f.clear_flags();

    // Boxes that did not move or resize are skipped, so an unmarked paint
    // style edit on one is not seen.
    let radius = |data: &FragmentData| data.border_radius;
    let before = radius(f.boxed(middle));
    ui.set_props(
        middle,
        (BorderRadius(LayoutRect::new_all(StyleUnit::Px(8.0).into())),),
    );
    ui.set_props(bottom, (fixed(120.0, 60.0),));
    f.dirty.mark_node(&f.inputs, bottom, DirtyFlags::BOX_LAYOUT);
    f.layout(&ui, root);
    f.resolve_changed(&ui, fragment_root);

    assert_eq!(radius(f.boxed(middle)), before);
    assert_ne!(
        f.full_resolve(&ui, fragment_root)
            .fragment(f.box_of(middle))
            .unwrap()
            .border_radius,
        before
    );
    assert_eq!(
        f.prepaint.get(f.item(bottom)),
        f.full_resolve(&ui, fragment_root).get(f.item(bottom))
    );
}

#[test]
fn resolves_both_changed_and_marked_fragments() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let top = ui.create(Node::Box, (fixed(120.0, 20.0),));
    let wrapper = ui.create(Node::Box, (fixed(120.0, 40.0),));
    let marked = ui.create(Node::Box, (fixed(60.0, 20.0),));
    ui.append(root, top);
    ui.append(root, wrapper);
    ui.append(wrapper, marked);

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);

    // A paint style edit, marked by hand, and a layout change moving another
    // box, resolved together.
    ui.set_props(
        marked,
        (BorderRadius(LayoutRect::new_all(StyleUnit::Px(6.0).into())),),
    );
    ui.set_props(top, (fixed(120.0, 30.0),));
    f.dirty.mark_node(&f.inputs, top, DirtyFlags::BOX_LAYOUT);
    f.layout(&ui, root);
    f.mark(marked);

    let prepaint = DirtyFlags::PRE_PAINT;
    assert_eq!(f.dirty.entry(f.item(marked)).flags, prepaint);
    assert_eq!(f.dirty.entry(f.item(wrapper)).child_bits, prepaint);
    assert!(f.dirty.entry(f.item(root)).child_bits.contains(prepaint));

    f.resolve_changed(&ui, fragment_root);
    f.assert_matches_full_resolve(&ui, fragment_root);
    assert!(f.boxed(marked).border_radius.is_some());

    // The resolver keeps the flags for the caller to clear, and marks the
    // item whose box resolved to a new radius to be painted again.
    assert_eq!(
        f.dirty.entry(f.item(marked)).flags,
        prepaint | DirtyFlags::PAINT
    );
    assert!(
        f.dirty
            .entry(f.item(root))
            .child_bits
            .contains(DirtyFlags::PAINT)
    );
    f.clear_flags();
    assert!(f.dirty.entry(f.item(marked)).flags.is_empty());
    assert!(f.dirty.entry(f.item(root)).child_bits.is_empty());
}

#[test]
fn marks_kept_by_item_reach_every_fragment_set_before_the_layout() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let paragraph = ui.create(Node::Box, ());
    let span = ui.create(Node::Box, (bx::DisplayOuter::Inline,));
    let other = ui.create(Node::Box, (fixed(40.0, 10.0),));
    ui.append(root, paragraph);
    ui.append(paragraph, span);
    text(
        &mut ui,
        span,
        "one two three four five six seven eight nine ten",
    );
    ui.append(root, other);

    let mut f = Fixture::default();
    f.build(&ui, root);
    let fragments: Vec<_> = f.fragments.inline_boxes(&f.inputs, f.item(span)).collect();
    assert!(fragments.len() > 1);

    // An inline element has no box fragment to mark. Its item is marked
    // before a layout that leaves its lines in place.
    ui.set_props(
        span,
        (BorderRadius(LayoutRect::new_all(StyleUnit::Px(2.0).into())),),
    );
    f.mark(span);
    ui.set_props(other, (fixed(40.0, 20.0),));
    f.dirty.mark_node(&f.inputs, other, DirtyFlags::BOX_LAYOUT);
    let fragment_root = f.layout(&ui, root);

    // The layout kept the span's fragments, and the mark still reaches all
    // of them.
    assert_eq!(
        f.fragments
            .inline_boxes(&f.inputs, f.item(span))
            .collect::<Vec<_>>(),
        fragments
    );
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();

    for key in fragments {
        assert!(f.fragment(key).border_radius.is_some());
    }
    assert!(f.dirty.entry(f.item(span)).flags.is_empty());
}

#[test]
fn viewport_changes_resolve_viewport_dependent_paint_values_again() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let relative = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            BorderRadius(LayoutRect::new_all(StyleUnit::Vw(0.1).into())),
            OutlineWidth(StyleUnit::Vw(0.05)),
        ),
    );
    let absolute = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(3.0).into())),
        ),
    );
    ui.append(root, relative);
    ui.append(root, absolute);

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);
    let radius = |f: &Fixture, node| f.boxed(node).border_radius.unwrap().top_left.x;

    // 10vw and 5vw of the 120px wide viewport.
    assert_eq!(radius(&f, relative), 12.0);
    assert_eq!(f.data(relative).outline_width, 6.0);
    assert!(f.prepaint.depends_viewport(f.item(relative)));
    assert!(!f.prepaint.depends_viewport(f.item(absolute)));
    assert!(!f.prepaint.depends_viewport(f.item(root)));

    let wide = LayoutConstraint::new_root(Size::new(200.0, 400.0), 16.0, 1.0).units;
    let resolve = |f: &mut Fixture, ui: &Ui, units, viewport_changed| {
        f.resolver
            .prepare(&mut f.prepaint)
            .ui(ui)
            .inputs(&f.inputs)
            .dirty(&mut f.dirty)
            .fragments(&f.fragments)
            .units(units)
            .root(fragment_root)
            .viewport_changed(viewport_changed)
            .build()
            .unwrap();
    };

    // Without the change, nothing is resolved again.
    resolve(&mut f, &ui, &wide, false);
    assert_eq!(radius(&f, relative), 12.0);

    // With it, only the dependents are, against the wider viewport.
    let absolute_data = f.boxed(absolute).clone();
    resolve(&mut f, &ui, &wide, true);
    assert_eq!(radius(&f, relative), 20.0);
    assert_eq!(f.data(relative).outline_width, 10.0);
    assert_eq!(f.boxed(absolute), &absolute_data);
    assert!(f.prepaint.depends_viewport(f.item(relative)));

    // Dropping the viewport units stops tracking the item.
    ui.set_props(
        relative,
        (
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(2.0).into())),
            OutlineWidth(StyleUnit::Px(1.0)),
        ),
    );
    f.mark(relative);
    resolve(&mut f, &ui, &wide, false);
    f.clear_flags();
    assert_eq!(radius(&f, relative), 2.0);
    assert!(!f.prepaint.depends_viewport(f.item(relative)));

    resolve(&mut f, &ui, &UNITS, true);
    assert_eq!(radius(&f, relative), 2.0);
}

#[test]
fn font_size_changes_resolve_em_paint_values_again() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    // A fixed size, so the font size moves and resizes nothing.
    let rounded = ui.create(
        Node::Box,
        (
            fixed(40.0, 20.0),
            BorderRadius(LayoutRect::new_all(StyleUnit::Em(0.25).into())),
            OutlineWidth(StyleUnit::Em(0.125)),
        ),
    );
    ui.append(root, rounded);

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);
    let radius = |f: &Fixture| f.boxed(rounded).border_radius.unwrap().top_left.x;
    assert_eq!(radius(&f), 4.0);
    assert_eq!(f.data(rounded).outline_width, 2.0);

    ui.set_props(rounded, (bx::FontSize(StyleUnit::Px(32.0)),));
    f.dirty
        .mark_node(&f.inputs, rounded, DirtyFlags::TEXT_STYLE);
    let laid_out = f.layout(&ui, root);
    assert_eq!(laid_out, fragment_root);
    f.resolve(&ui, fragment_root).unwrap();

    assert_eq!(radius(&f), 8.0);
    assert_eq!(f.data(rounded).outline_width, 4.0);
    f.assert_matches_full_resolve(&ui, fragment_root);
}

#[test]
fn hiding_overflow_on_one_axis_clips_both() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let scroller = ui.create(
        Node::Box,
        (bx::Overflow(LayoutPoint::new(
            Overflow::Hidden,
            Overflow::Visible,
        )),),
    );
    let scrolled = ui.create(
        Node::Box,
        (bx::Overflow(LayoutPoint::new(
            Overflow::Visible,
            Overflow::Scroll,
        )),),
    );
    let clipped = ui.create(
        Node::Box,
        (bx::Overflow(LayoutPoint::new(
            Overflow::Visible,
            Overflow::Clip,
        )),),
    );
    ui.append(root, scroller);
    ui.append(root, scrolled);
    ui.append(root, clipped);

    let mut f = Fixture::default();
    f.build(&ui, root);

    // Like Taffy's layout overflow, which they bound.
    assert_eq!(f.clip(scroller), (true, true));
    assert_eq!(f.clip(scrolled), (true, true));
    assert_eq!(f.clip(clipped), (false, true));
}

#[test]
fn paint_parents_follow_the_inline_elements_holding_content() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let outer = ui.create(Node::Box, (bx::DisplayOuter::Inline,));
    let inner = ui.create(Node::Box, (bx::DisplayOuter::Inline,));
    let atomic = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            bx::DisplayInner::FlowRoot,
            fixed(10.0, 10.0),
        ),
    );
    ui.append(root, outer);
    text(&mut ui, outer, "outer ");
    ui.append(outer, inner);
    let content = text(&mut ui, inner, "inner");
    ui.append(inner, atomic);

    let mut f = Fixture::default();
    let root_fragment = f.build(&ui, root);
    let part = |node| {
        f.fragments
            .inline_boxes(&f.inputs, f.item(node))
            .next()
            .unwrap()
    };
    let (outer_part, inner_part) = (part(outer), part(inner));

    // Inline part and atomic inline boxes are flat children of the root.
    let atomic_box = f.box_of(atomic);
    for key in [outer_part, inner_part, atomic_box] {
        assert_eq!(f.fragments.boxes.parent(key), Some(root_fragment));
    }

    // In paint order, they are held by the items of the pieces of their
    // elements, which the inline part boxes decorate.
    let piece = |node| {
        f.fragments
            .fragments(&f.inputs, f.item(node))
            .next()
            .unwrap()
    };
    let (outer_piece, inner_piece) = (piece(outer), piece(inner));
    assert!(matches!(outer_piece, FragmentRef::Inline { .. }));

    let parent = |fragment| paint_parent(&f.fragments, fragment);
    assert_eq!(parent(FragmentRef::Box(atomic_box)), Some(inner_piece));
    assert_eq!(parent(inner_piece), Some(outer_piece));
    assert_eq!(parent(outer_piece), Some(FragmentRef::Box(root_fragment)));
    assert_eq!(parent(FragmentRef::Box(root_fragment)), None);

    // An inline part box has the parent of its piece.
    assert_eq!(parent(FragmentRef::Box(inner_part)), Some(outer_piece));

    // Glyph runs too, though they have no box.
    assert_eq!(parent(piece(content)), Some(inner_piece));

    // The paint children of a piece are its items.
    let mut children = Vec::new();
    for_each_paint_child(&f.fragments, inner_piece, |child| children.push(child));
    assert!(children.contains(&FragmentRef::Box(atomic_box)));
    assert!(children.contains(&piece(content)));
    assert!(!children.contains(&FragmentRef::Box(inner_part)));

    // Only boxes have data.
    for key in [outer_part, inner_part, atomic_box] {
        assert!(f.prepaint.fragment(key).is_some());
    }
}

#[test]
fn selection_paints_inherit_from_the_parent() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let colored = ui.create(
        Node::Box,
        (
            SelectionColor(AutoValue::Value(Paint::Solid(RED))),
            SelectionFill(AutoValue::Value(Paint::Solid(GREEN))),
        ),
    );
    ui.append(root, colored);
    let nested = text(&mut ui, colored, "text");

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);

    // Navy on blue at the root.
    assert_eq!(
        f.data(root).selection_color,
        Paint::Solid(DEFAULT_SELECTION_COLOR)
    );
    assert_eq!(
        f.data(root).selection_background,
        Paint::Solid(DEFAULT_SELECTION_BACKGROUND)
    );
    assert_eq!(f.data(nested).selection_color, Paint::Solid(RED));
    assert_eq!(f.data(nested).selection_background, Paint::Solid(GREEN));

    // Back to auto, the subtree inherits the root's again.
    ui.remove_prop::<SelectionColor>(colored);
    ui.remove_prop::<SelectionFill>(colored);
    f.mark(colored);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert_eq!(
        f.data(nested).selection_color,
        Paint::Solid(DEFAULT_SELECTION_COLOR)
    );
    assert_eq!(
        f.data(nested).selection_background,
        Paint::Solid(DEFAULT_SELECTION_BACKGROUND)
    );
}

/// The top and bottom of the line box of line `line` of the inline layout of
/// `owner`, in its coordinates.
fn line_box(f: &Fixture, owner: BoxFragmentKey, line: usize) -> (f64, f64) {
    let inline = f.fragments.inline_layout(owner).unwrap();
    let metrics = *inline.layout.get(line).unwrap().metrics();
    let top = f64::from(metrics.block_min_coord);

    (top, top + f64::from(metrics.line_height))
}

#[test]
fn selection_rects_cover_the_selectable_text_on_its_line_boxes() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let first = text(&mut ui, root, "hello ");
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            Selectable(AutoValue::Value(UserSelect::None)),
        ),
    );
    ui.append(root, span);
    let skipped = text(&mut ui, span, "skip ");
    let last = text(&mut ui, root, "world");
    text(&mut ui, root, " more");

    let mut f = Fixture::default();
    f.build(&ui, root);
    let owner = f.box_of(root);
    let line = line_box(&f, owner, 0);

    f.select(&ui, Some(selection((first, 0), (last, 5))));
    // Unselectable text splits the selection, and text after the extent is
    // left out.
    let rects = f.selection.get(owner);
    assert_eq!(rects.len(), 2);
    assert_eq!(rects[0].item, f.item(first));
    assert_eq!(rects[1].item, f.item(last));
    assert!(rects[0].rect.x1 <= rects[1].rect.x0);
    assert!(rects.iter().all(|rect| rect.item != f.item(skipped)));
    // Each is as tall as the line box.
    for rect in rects {
        assert_eq!((rect.rect.y0, rect.rect.y1), line);
    }
    assert_eq!(f.selection.all(), rects);
    assert_eq!(f.selection.layouts().count(), 1);
    let whole = rects[1].rect.width();

    // A part of a text item selects only that part.
    f.select(&ui, Some(selection((last, 1), (last, 3))));
    let rects = f.selection.get(owner);
    assert_eq!(rects.len(), 1);
    assert!(rects[0].rect.width() < whole);

    // Clearing the selection clears every rect.
    f.select(&ui, None);
    assert!(f.selection.get(owner).is_empty());
    assert!(f.selection.is_empty());
    assert!(f.selection.all().is_empty());
}

#[test]
fn selection_rects_take_the_line_box_under_a_tight_line_height() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (bx::LineHeight(StyleUnit::Px(6.0)), fixed(40.0, 200.0)),
    );
    let value = text(&mut ui, root, "aaaa bbbb cccc");

    let mut f = Fixture::default();
    f.build(&ui, root);
    let owner = f.box_of(root);

    f.select(&ui, Some(selection((value, 0), (value, 14))));
    let rects = f.selection.get(owner);
    assert!(rects.len() > 1, "the text wraps");
    // Lines 6px apart, each rect taking its own line box rather than the
    // glyphs overflowing it, so they do not overlap.
    for (line, rect) in rects.iter().enumerate() {
        assert_eq!((rect.rect.y0, rect.rect.y1), line_box(&f, owner, line));
        assert_eq!(rect.rect.height(), 6.0);
    }
}

#[test]
fn selection_rects_cover_atomic_inline_boxes() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let first = text(&mut ui, root, "a ");
    let image = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            bx::DisplayInner::FlowRoot,
            fixed(30.0, 40.0),
        ),
    );
    ui.append(root, image);
    let last = text(&mut ui, root, " b");

    let mut f = Fixture::default();
    f.build(&ui, root);
    let owner = f.box_of(root);
    let image_box = f.fragments.boxes[f.box_of(image)].layout.geometry;
    let origin = f.fragments.inline_layout(owner).unwrap().origin();

    // Adjacent content painting alike shares one rect, over the box too, as
    // tall as the line box holding it.
    f.select(&ui, Some(selection((first, 0), (last, 2))));
    let rects = f.selection.get(owner);
    assert_eq!(rects.len(), 1);
    let rect = rects[0].rect + origin;
    assert!(rect.x0 < image_box.location.x);
    assert!(rect.x1 > image_box.location.x + 30.0);
    assert_eq!((rects[0].rect.y0, rects[0].rect.y1), line_box(&f, owner, 0));
    assert!(rects[0].rect.height() >= 40.0);

    // An unselectable box splits the rect around it.
    ui.set_props(image, (Selectable(AutoValue::Value(UserSelect::None)),));
    f.mark(image);
    f.resolve(&ui, owner).unwrap();
    f.clear_flags();
    f.select(&ui, Some(selection((first, 0), (last, 2))));
    let rects = f.selection.get(owner);
    assert_eq!(rects.len(), 2);
    assert!(rects[0].rect.x1 + origin.x <= image_box.location.x);
    assert!(rects[1].rect.x0 + origin.x >= image_box.location.x + 30.0);
}

#[test]
fn selection_rects_split_where_the_selection_fill_changes() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let first = text(&mut ui, root, "ab ");
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            SelectionFill(AutoValue::Value(Paint::Solid(GREEN))),
        ),
    );
    ui.append(root, span);
    let green = text(&mut ui, span, "cd ");
    let last = text(&mut ui, root, "ef");

    let mut f = Fixture::default();
    f.build(&ui, root);
    let owner = f.box_of(root);

    f.select(&ui, Some(selection((first, 0), (last, 2))));
    let items: Vec<_> = f
        .selection
        .get(owner)
        .iter()
        .map(|rect| rect.item)
        .collect();
    assert_eq!(items, [f.item(first), f.item(green), f.item(last)]);

    // Painting alike again, they share one rect.
    ui.remove_prop::<SelectionFill>(span);
    f.mark(span);
    f.resolve(&ui, owner).unwrap();
    f.clear_flags();
    f.select(&ui, Some(selection((first, 0), (last, 2))));
    let items: Vec<_> = f
        .selection
        .get(owner)
        .iter()
        .map(|rect| rect.item)
        .collect();
    assert_eq!(items, [f.item(first)]);
}

#[test]
fn selectable_is_inherited_through_the_input_tree() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let free = text(&mut ui, root, "free ");
    let locked = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            Selectable(AutoValue::Value(UserSelect::None)),
        ),
    );
    ui.append(root, locked);
    let nested = text(&mut ui, locked, "locked ");
    // Selectable again inside the unselectable span.
    let reopened = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            Selectable(AutoValue::Value(UserSelect::Text)),
        ),
    );
    ui.append(locked, reopened);
    let inner = text(&mut ui, reopened, "inner");

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);

    // Selectable at the root.
    assert!(f.data(root).selectable);
    assert!(f.data(free).selectable);
    assert!(!f.data(nested).selectable);
    assert!(f.data(inner).selectable);
    assert!(f.prepaint.is_selectable(f.item(free)));
    assert!(!f.prepaint.is_selectable(f.item(nested)));

    // Back to auto, the span's text follows the root again.
    ui.remove_prop::<Selectable>(locked);
    f.mark(locked);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert!(f.data(nested).selectable);
    assert!(f.data(inner).selectable);
    f.assert_matches_full_resolve(&ui, fragment_root);
}

#[test]
fn contain_makes_the_nearest_selection_container() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let free = text(&mut ui, root, "free");
    let card = ui.create(
        Node::Box,
        (Selectable(AutoValue::Value(UserSelect::Contain)),),
    );
    ui.append(root, card);
    let inside = text(&mut ui, card, "inside ");
    // Unselectable and selectable descendants stay in the container.
    let locked = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            Selectable(AutoValue::Value(UserSelect::None)),
        ),
    );
    ui.append(card, locked);
    let locked_text = text(&mut ui, locked, "locked");
    // A nested container is the nearest one for its text.
    let nested = ui.create(
        Node::Box,
        (Selectable(AutoValue::Value(UserSelect::Contain)),),
    );
    ui.append(card, nested);
    let nested_text = text(&mut ui, nested, "nested");

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);
    let container = |f: &Fixture, node| f.prepaint.selection_container(f.item(node));

    assert_eq!(container(&f, root), None);
    assert_eq!(container(&f, free), None);
    assert_eq!(container(&f, card), Some(f.item(card)));
    assert!(f.data(inside).selectable);
    assert_eq!(container(&f, inside), Some(f.item(card)));
    assert!(!f.data(locked_text).selectable);
    assert_eq!(container(&f, locked_text), Some(f.item(card)));
    assert_eq!(container(&f, nested_text), Some(f.item(nested)));

    // Back to plain text, the card's descendants have no container.
    ui.set_props(card, (Selectable(AutoValue::Value(UserSelect::Text)),));
    f.mark(card);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert_eq!(container(&f, inside), None);
    assert_eq!(container(&f, locked_text), None);
    assert_eq!(container(&f, nested_text), Some(f.item(nested)));
    f.assert_matches_full_resolve(&ui, fragment_root);
}

#[test]
fn cloned_decorations_round_every_corner_of_split_fragments() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            BorderRadius(LayoutRect::new_all(StyleUnit::Px(6.0).into())),
            BoxDecorationBreak::Clone,
        ),
    );
    ui.append(root, span);
    text(
        &mut ui,
        span,
        "one two three four five six seven eight nine ten",
    );

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);
    let fragments: Vec<_> = f.fragments.inline_boxes(&f.inputs, f.item(span)).collect();
    assert!(fragments.len() > 1);

    assert_eq!(f.data(span).box_decoration_break, BoxDecorationBreak::Clone);
    assert_eq!(
        f.prepaint.box_decoration_break(f.item(span)),
        BoxDecorationBreak::Clone
    );
    // Not inherited: the text inside breaks by default.
    let label = ui.children(span).next().unwrap();
    assert_eq!(
        f.data(label).box_decoration_break,
        BoxDecorationBreak::Break
    );

    // Each fragment is closed: all four corners are rounded, joins too.
    for &fragment in &fragments {
        assert_eq!(f.border_radii(fragment), Some(circular(6.0)));
    }

    // Hit testing follows: the joined corner of the first fragment is round.
    let first = fragments[0];
    let width = f.fragments.boxes[first].layout.geometry.size.width;
    assert!(
        !f.prepaint
            .hit_local(&f.fragments, first, Point::new(width - 0.5, 0.5))
    );

    // Back to breaking, the joins are square again.
    ui.remove_prop::<BoxDecorationBreak>(span);
    f.mark(span);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert_eq!(
        f.border_radii(fragments[0]),
        Some(circular_radii(6.0, 0.0, 0.0, 6.0))
    );
    assert!(
        f.prepaint
            .hit_local(&f.fragments, first, Point::new(width - 0.5, 0.5))
    );
}

/// The same `radius` on both axes of every corner.
fn circular(radius: f64) -> NonUniformRoundedRectRadii {
    uniform(Vec2::new(radius, radius))
}

/// The same elliptical `radius` on every corner.
fn uniform(radius: Vec2) -> NonUniformRoundedRectRadii {
    NonUniformRoundedRectRadii {
        top_left: radius,
        top_right: radius,
        bottom_right: radius,
        bottom_left: radius,
    }
}

/// Circular corners, clockwise from the top left.
fn circular_radii(
    top_left: f64,
    top_right: f64,
    bottom_right: f64,
    bottom_left: f64,
) -> NonUniformRoundedRectRadii {
    let corner = |radius: f64| Vec2::new(radius, radius);

    NonUniformRoundedRectRadii {
        top_left: corner(top_left),
        top_right: corner(top_right),
        bottom_right: corner(bottom_right),
        bottom_left: corner(bottom_left),
    }
}

/// The caret of `selection` under the root of `f`.
fn caret(f: &Fixture, ui: &Ui, selection: Option<Selection>) -> Caret {
    let mut caret = Caret::new();
    caret
        .prepare()
        .ui(ui)
        .inputs(&f.inputs)
        .fragments(&f.fragments)
        .prepaint(&f.prepaint)
        .root(f.root.unwrap())
        .maybe_selection(selection)
        .build();

    caret
}

/// A collapsed selection at `index` of `node`.
fn at(node: NodeKey, index: usize, affinity: Affinity) -> Option<Selection> {
    Some(Selection::collapsed(TextPosition::new(
        node, index, affinity,
    )))
}

#[test]
fn caret_styles_inherit_from_the_parent() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (style::Color(AutoValue::Value(Paint::Solid(BLUE))),),
    );
    let field = ui.create(Node::Box, (CaretVisibility(AutoValue::Value(true)),));
    ui.append(root, field);
    let plain = text(&mut ui, field, "plain");
    let span = ui.create(
        Node::Box,
        (
            bx::DisplayOuter::Inline,
            style::Color(AutoValue::Value(Paint::Solid(GREEN))),
        ),
    );
    ui.append(field, span);
    let colored = text(&mut ui, span, "colored");

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);

    // No caret, in the text color, at the root.
    assert!(!f.data(root).caret_visible);
    assert_eq!(f.data(root).caret_color, None);
    assert_eq!(f.data(root).caret_paint(), BLUE);

    // Without a caret color, each item follows its own text color.
    assert!(f.data(plain).caret_visible);
    assert!(f.prepaint.is_caret_visible(f.item(colored)));
    assert_eq!(f.data(plain).caret_paint(), BLUE);
    assert_eq!(f.data(colored).caret_paint(), GREEN);

    // A caret color reaches every item below it.
    ui.set_props(field, (CaretColor(AutoValue::Value(RED)),));
    f.mark(field);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert_eq!(f.data(plain).caret_color, Some(RED));
    assert_eq!(f.data(colored).caret_paint(), RED);

    // Turned off below the field.
    ui.set_props(span, (CaretVisibility(AutoValue::Value(false)),));
    f.mark(span);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert!(f.data(plain).caret_visible);
    assert!(!f.data(colored).caret_visible);

    // Back to unset, the subtree inherits the root's again.
    ui.remove_prop::<CaretVisibility>(field);
    ui.remove_prop::<CaretColor>(field);
    f.mark(field);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert!(!f.data(plain).caret_visible);
    assert_eq!(f.data(plain).caret_color, None);
    assert_eq!(f.data(plain).caret_paint(), BLUE);
}

#[test]
fn caret_sits_at_the_extent_of_a_collapsed_selection() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (CaretVisibility(AutoValue::Value(true)),));
    let first = text(&mut ui, root, "hello ");
    let second = text(&mut ui, root, "world");

    let mut f = Fixture::default();
    f.build(&ui, root);
    let owner = f.box_of(root);

    let start = *caret(&f, &ui, at(first, 0, Affinity::Downstream))
        .get()
        .unwrap();
    assert_eq!(start.item, f.item(first));
    assert_eq!(start.owner, owner);
    assert_eq!(start.rect.x0, 0.0);
    assert!((start.rect.width() - CARET_WIDTH).abs() < 1e-6);
    assert!(start.rect.height() > 0.0);

    // Further along the line, in the second text node.
    let later = *caret(&f, &ui, at(second, 2, Affinity::Downstream))
        .get()
        .unwrap();
    assert_eq!(later.item, f.item(second));
    assert!(later.rect.x0 > start.rect.x0);
    assert_eq!(later.rect.y0, start.rect.y0);

    // A range, or no selection, has no caret.
    assert!(
        caret(&f, &ui, Some(selection((first, 0), (first, 3))))
            .get()
            .is_none()
    );
    assert!(caret(&f, &ui, None).get().is_none());
}

#[test]
fn caret_needs_selectable_text_showing_a_caret() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let value = text(&mut ui, root, "text");

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);
    assert!(
        caret(&f, &ui, at(value, 1, Affinity::Downstream))
            .get()
            .is_none()
    );

    ui.set_props(root, (CaretVisibility(AutoValue::Value(true)),));
    f.mark(root);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert!(
        caret(&f, &ui, at(value, 1, Affinity::Downstream))
            .get()
            .is_some()
    );

    ui.set_props(root, (Selectable(AutoValue::Value(UserSelect::None)),));
    f.mark(root);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert!(
        caret(&f, &ui, at(value, 1, Affinity::Downstream))
            .get()
            .is_none()
    );
}

#[test]
fn caret_in_empty_text_takes_the_line() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (CaretVisibility(AutoValue::Value(true)),));
    let empty = text(&mut ui, root, "");

    let mut f = Fixture::default();
    f.build(&ui, root);

    let caret = *caret(&f, &ui, at(empty, 0, Affinity::Downstream))
        .get()
        .expect("a caret in empty text");
    assert_eq!(caret.item, f.item(empty));
    assert_eq!(caret.rect.x0, 0.0);
    assert!(caret.rect.height() > 0.0);
}

#[test]
fn caret_follows_affinity_at_a_soft_line_break() {
    let mut ui = Ui::new();
    let root = ui.create(
        Node::Box,
        (CaretVisibility(AutoValue::Value(true)), fixed(40.0, 200.0)),
    );
    let value = text(&mut ui, root, "aaaa bbbb cccc dddd");

    let mut f = Fixture::default();
    f.build(&ui, root);
    let lines = f
        .fragments
        .inline_layout(f.box_of(root))
        .unwrap()
        .layout
        .len();
    assert!(lines > 1, "the text wraps");

    // The first break follows the first word and its space.
    let upstream = *caret(&f, &ui, at(value, 5, Affinity::Upstream))
        .get()
        .unwrap();
    let downstream = *caret(&f, &ui, at(value, 5, Affinity::Downstream))
        .get()
        .unwrap();
    assert!(upstream.rect.y0 < downstream.rect.y0);
    assert!(upstream.rect.x0 > downstream.rect.x0);
}

#[test]
fn z_index_resolves_without_inheriting() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (style::ZIndex2(AutoValue::Value(-2)),));
    let child = ui.create(Node::Box, (fixed(10.0, 10.0),));
    ui.append(root, child);

    let mut f = Fixture::default();
    let fragment_root = f.build(&ui, root);

    assert_eq!(f.data(root).z_index, Some(-2));
    // Auto, not the parent's.
    assert_eq!(f.data(child).z_index, None);

    ui.set_props(child, (style::ZIndex2(AutoValue::Value(3)),));
    f.mark(child);
    f.resolve(&ui, fragment_root).unwrap();
    f.clear_flags();
    assert_eq!(f.data(child).z_index, Some(3));

    ui.remove_prop::<style::ZIndex2>(child);
    f.mark(child);
    f.resolve(&ui, fragment_root).unwrap();
    assert_eq!(f.data(child).z_index, None);
}
