//! Fixture shared by the painting tests: the input, fragment and pre-paint
//! trees of one UI root.

#![allow(dead_code)]

use comet_content::manager::ContentManager;
use comet_geom::{
    AutoValue, Point as LayoutPoint, Rect as LayoutRect, Size, StyleUnit, UnitResolveContext,
};
use comet_layout::{
    fragment::{BoxFragmentKey, builder::FragmentTreeBuilder, tree::FragmentTree},
    style::LayoutConstraint,
};
use comet_paint2::Sources;
use comet_prelayout::{
    dirty::{DirtyFlags, DirtyMap},
    input::{LayoutInputKey, builder::LayoutInputTreeBuilder, tree::LayoutInputTree},
    style::bx,
};
use comet_prepaint::{
    builder::PrepaintTreeBuilder,
    selection::{Affinity, Selection, TextPosition, caret::Caret, rects::SelectionRects},
    tree::PrepaintTree,
};
use comet_tree::{
    node::{Node, NodeKey, Text},
    ui::Ui,
};
use peniko::Color;
use taffy::Overflow;

pub const VIEWPORT: Size<f64> = Size::new(120.0, 400.0);
pub const UNITS: UnitResolveContext = LayoutConstraint::new_root(VIEWPORT, 16.0, 1.0).units;

pub const RED: Color = Color::from_rgb8(200, 20, 20);
pub const GREEN: Color = Color::from_rgb8(20, 160, 20);
pub const BLUE: Color = Color::from_rgb8(20, 40, 180);

#[derive(Default)]
pub struct Fixture {
    pub inputs: LayoutInputTree,
    pub dirty: DirtyMap,
    pub fragments: FragmentTree,
    pub prepaint: PrepaintTree,
    pub selection: SelectionRects,
    pub caret: Caret,
    pub contents: ContentManager,
    resolver: PrepaintTreeBuilder,
    input_builder: LayoutInputTreeBuilder,
    builder: FragmentTreeBuilder,
    fonts: parley::FontContext,
    pub root: Option<BoxFragmentKey>,
    pub input_root: Option<LayoutInputKey>,
}

impl Fixture {
    /// Build or update the layout and the pre-paint tree, keeping the dirty
    /// flags for painting.
    pub fn update(&mut self, ui: &Ui, node: NodeKey) -> BoxFragmentKey {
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
            .contents(&self.contents)
            .fonts(&mut self.fonts)
            .root(input_root)
            .constraint(&LayoutConstraint::new_root(VIEWPORT, 16.0, 1.0))
            .build()
            .unwrap();
        self.resolver
            .prepare(&mut self.prepaint)
            .ui(ui)
            .inputs(&self.inputs)
            .dirty(&mut self.dirty)
            .fragments(&self.fragments)
            .units(&UNITS)
            .root(root)
            .viewport_changed(false)
            .build()
            .unwrap();
        self.input_root = Some(input_root);
        self.root = Some(root);

        root
    }

    /// [`Self::update`], then clear the flags.
    pub fn build(&mut self, ui: &Ui, node: NodeKey) -> BoxFragmentKey {
        let root = self.update(ui, node);
        self.clear_flags();
        root
    }

    pub fn clear_flags(&mut self) {
        if let Some(input_root) = self.input_root {
            self.dirty.clear(&self.inputs, input_root);
        }
    }

    /// Mark the item of `node` with `flags`, as a prop change would.
    pub fn mark(&mut self, node: NodeKey, flags: DirtyFlags) {
        self.dirty.mark_node(&self.inputs, node, flags);
    }

    pub fn item(&self, node: NodeKey) -> LayoutInputKey {
        self.inputs.item_for_node(node).unwrap()
    }

    pub fn box_of(&self, node: NodeKey) -> BoxFragmentKey {
        self.fragments.box_fragment(self.item(node)).unwrap()
    }

    pub fn sources<'a>(&'a self, ui: &'a Ui, scale_factor: f64) -> Sources<'a> {
        Sources {
            ui,
            inputs: &self.inputs,
            fragments: &self.fragments,
            prepaint: &self.prepaint,
            selection: &self.selection,
            caret: &self.caret,
            contents: &self.contents,
            scale_factor,
        }
    }

    /// Build the selection rects and the caret for `selection`.
    pub fn select(&mut self, ui: &Ui, selection: Option<Selection>) {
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
pub fn selection(anchor: (NodeKey, usize), extent: (NodeKey, usize)) -> Selection {
    Selection::new(
        TextPosition::new(anchor.0, anchor.1, Affinity::Downstream),
        TextPosition::new(extent.0, extent.1, Affinity::Downstream),
    )
}

pub fn px(value: f64) -> AutoValue<StyleUnit> {
    AutoValue::Value(StyleUnit::Px(value))
}

pub fn fixed(width: f64, height: f64) -> bx::Size {
    bx::Size(Size::new(px(width), px(height)))
}

pub fn padding(value: f64) -> bx::Padding {
    bx::Padding(LayoutRect::new_all(StyleUnit::Px(value)))
}

pub fn border(value: f64) -> bx::Border {
    bx::Border(LayoutRect::new_all(StyleUnit::Px(value)))
}

pub fn hidden() -> bx::Overflow {
    bx::Overflow(LayoutPoint::new(Overflow::Hidden, Overflow::Hidden))
}

pub fn text(ui: &mut Ui, parent: NodeKey, value: &str) -> NodeKey {
    let node = ui.create(Node::Text, (Text(value.into()),));
    ui.append(parent, node);
    node
}

pub fn solid(paint: &anyrender::Paint) -> Color {
    match paint {
        anyrender::Paint::Solid(color) => *color,
        _ => panic!("test only uses solid paints"),
    }
}

pub fn assert_affine(actual: kurbo::Affine, expected: kurbo::Affine) {
    let (actual, expected) = (actual.as_coeffs(), expected.as_coeffs());

    for (a, b) in actual.iter().zip(expected.iter()) {
        assert!((a - b).abs() < 1e-9, "{actual:?} != {expected:?}");
    }
}
