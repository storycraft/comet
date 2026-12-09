use comet_content::manager::ContentManager;
use comet_geom::{AutoValue, Size, StyleUnit, UnitResolveContext};
use comet_layout::{
    fragment::{BoxFragmentKey, FragmentRef, builder::FragmentTreeBuilder, tree::FragmentTree},
    style::LayoutConstraint,
};
use comet_paint::style::{Opacity, ZIndex};
use comet_paint::walk::{PaintStep, PaintWalker};
use comet_prelayout::{
    dirty::{DirtyFlags, DirtyMap},
    input::{builder::LayoutInputTreeBuilder, tree::LayoutInputTree},
    style::bx,
};
use comet_prepaint::{builder::PrepaintTreeBuilder, tree::PrepaintTree};
use comet_tree::{
    node::{Node, NodeKey, Text},
    ui::Ui,
};

const VIEWPORT: Size<f64> = Size::new(120.0, 400.0);
const UNITS: UnitResolveContext = LayoutConstraint::new_root(VIEWPORT, 16.0, 1.0).units;

/// Input, fragment and pre-paint trees of one UI root.
#[derive(Default)]
struct Fixture {
    inputs: LayoutInputTree,
    dirty: DirtyMap,
    fragments: FragmentTree,
    prepaint: PrepaintTree,
    resolver: PrepaintTreeBuilder,
    input_builder: LayoutInputTreeBuilder,
    builder: FragmentTreeBuilder,
    fonts: parley::FontContext,
    walker: PaintWalker,
}

impl Fixture {
    fn build(&mut self, ui: &Ui, node: NodeKey) -> BoxFragmentKey {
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
        self.dirty.clear(&self.inputs, input_root);

        root
    }

    fn box_of(&self, node: NodeKey) -> BoxFragmentKey {
        self.fragments
            .box_fragment(self.inputs.item_for_node(node).unwrap())
            .unwrap()
    }

    /// The node generating `fragment`.
    fn node(&self, fragment: FragmentRef) -> NodeKey {
        let source = match fragment {
            FragmentRef::Box(key) => self.fragments.boxes[key].source,
            FragmentRef::Inline { owner, index } => {
                self.fragments.inline_layout(owner).unwrap().items[index as usize].source
            }
        };

        self.inputs.items.get(source).unwrap().node
    }

    /// The steps of a walk from `start`, as entered or left nodes.
    fn steps(&mut self, ui: &Ui, start: BoxFragmentKey) -> Vec<Step> {
        let walk = self.walker.walk(ui, &self.inputs, &self.fragments, start);
        let steps: Vec<_> = walk.collect();

        steps.into_iter().map(|step| self.step(step)).collect()
    }

    /// The steps of a walk from `start` reusing the stacking contexts found
    /// by the last one, with the changes marked since.
    fn steps_reusing(&mut self, ui: &Ui, start: BoxFragmentKey) -> Vec<Step> {
        let walk = self
            .walker
            .walk_reusing(ui, &self.inputs, &self.fragments, &self.dirty, start);
        let steps: Vec<_> = walk.collect();

        steps.into_iter().map(|step| self.step(step)).collect()
    }

    fn step(&self, step: PaintStep) -> Step {
        match step {
            PaintStep::Enter(fragment) => Step::Enter(self.node(fragment)),
            PaintStep::Leave(fragment) => Step::Leave(self.node(fragment)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Enter(NodeKey),
    Leave(NodeKey),
}

use Step::{Enter, Leave};

fn fixed(width: f64, height: f64) -> bx::Size {
    let px = |value| AutoValue::Value(StyleUnit::Px(value));
    bx::Size(Size::new(px(width), px(height)))
}

fn z(value: i32) -> ZIndex {
    ZIndex(AutoValue::Value(value))
}

fn block(ui: &mut Ui, parent: NodeKey, z_index: Option<i32>) -> NodeKey {
    let node = match z_index {
        Some(value) => ui.create(Node::Box, (fixed(10.0, 10.0), z(value))),
        None => ui.create(Node::Box, (fixed(10.0, 10.0),)),
    };
    ui.append(parent, node);
    node
}

/// Enter and leave `node` with nothing inside.
fn leaf(node: NodeKey) -> [Step; 2] {
    [Enter(node), Leave(node)]
}

#[test]
fn walks_in_tree_order_without_z_index() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let a = ui.create(Node::Box, ());
    ui.append(root, a);
    let a1 = block(&mut ui, a, None);
    let b = block(&mut ui, root, None);

    let mut f = Fixture::default();
    let start = f.build(&ui, root);

    assert_eq!(
        f.steps(&ui, start),
        [
            vec![Enter(root), Enter(a)],
            leaf(a1).to_vec(),
            vec![Leave(a)],
            leaf(b).to_vec(),
            vec![Leave(root)],
        ]
        .concat()
    );
}

#[test]
fn stacking_contexts_paint_around_the_flow_by_z_index() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let a = block(&mut ui, root, Some(1));
    let b = ui.create(Node::Box, ());
    ui.append(root, b);
    let c = block(&mut ui, b, Some(-1));
    let d = block(&mut ui, b, Some(0));
    let e = block(&mut ui, root, Some(1));

    let mut f = Fixture::default();
    let start = f.build(&ui, root);

    // Negative contexts, the flow, then the others, stable at equal z.
    assert_eq!(
        f.steps(&ui, start),
        [
            vec![Enter(root)],
            leaf(c).to_vec(),
            leaf(b).to_vec(),
            leaf(d).to_vec(),
            leaf(a).to_vec(),
            leaf(e).to_vec(),
            vec![Leave(root)],
        ]
        .concat()
    );
}

#[test]
fn nested_stacking_contexts_stay_in_their_context() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let a = ui.create(Node::Box, (z(1),));
    ui.append(root, a);
    let inner = block(&mut ui, a, Some(-5));
    let plain = block(&mut ui, a, None);
    let b = block(&mut ui, root, None);

    let mut f = Fixture::default();
    let start = f.build(&ui, root);

    // `inner` paints below the flow of `a`, not below the root's.
    assert_eq!(
        f.steps(&ui, start),
        [
            vec![Enter(root)],
            leaf(b).to_vec(),
            vec![Enter(a)],
            leaf(inner).to_vec(),
            leaf(plain).to_vec(),
            vec![Leave(a)],
            vec![Leave(root)],
        ]
        .concat()
    );
}

#[test]
fn starting_box_is_a_stacking_context_whatever_its_z_index() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let a = ui.create(Node::Box, ());
    ui.append(root, a);
    let raised = block(&mut ui, a, Some(2));
    let plain = block(&mut ui, a, None);
    let sibling = block(&mut ui, root, Some(-1));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let start = f.box_of(a);

    assert_eq!(
        f.steps(&ui, start),
        [
            vec![Enter(a)],
            leaf(plain).to_vec(),
            leaf(raised).to_vec(),
            vec![Leave(a)],
        ]
        .concat()
    );
    assert!(!f.steps(&ui, start).contains(&Enter(sibling)));

    // A start setting a z index walks the same.
    let start = f.box_of(raised);
    assert_eq!(f.steps(&ui, start), leaf(raised));
}

#[test]
fn skipping_children_keeps_the_stacking_contexts_they_hold() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let a = ui.create(Node::Box, ());
    ui.append(root, a);
    let hidden = block(&mut ui, a, None);
    let raised = block(&mut ui, a, Some(1));
    let b = ui.create(Node::Box, (z(2),));
    ui.append(root, b);
    let inside = block(&mut ui, b, Some(-1));

    let mut f = Fixture::default();
    let start = f.build(&ui, root);
    let skipped = [FragmentRef::Box(f.box_of(a)), FragmentRef::Box(f.box_of(b))];
    let mut steps = vec![];
    let mut walk = f.walker.walk(&ui, &f.inputs, &f.fragments, start);
    while let Some(step) = walk.next() {
        steps.push(step);
        if let PaintStep::Enter(fragment) = step
            && skipped.contains(&fragment)
        {
            walk.skip_children();
        }
    }
    let steps: Vec<_> = steps.into_iter().map(|step| f.step(step)).collect();

    // `raised` paints apart from `a`, but `inside` is in the context of `b`.
    assert_eq!(
        steps,
        [
            vec![Enter(root)],
            leaf(a).to_vec(),
            leaf(raised).to_vec(),
            leaf(b).to_vec(),
            vec![Leave(root)],
        ]
        .concat()
    );
    assert!(!steps.contains(&Enter(hidden)));
    assert!(!steps.contains(&Enter(inside)));
}

#[test]
fn walker_is_reused_across_walks() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let a = block(&mut ui, root, Some(1));
    let b = block(&mut ui, root, None);

    let mut f = Fixture::default();
    let start = f.build(&ui, root);

    // A walk dropped halfway leaves nothing behind.
    f.walker
        .walk(&ui, &f.inputs, &f.fragments, start)
        .next()
        .unwrap();
    let expected = [
        vec![Enter(root)],
        leaf(b).to_vec(),
        leaf(a).to_vec(),
        vec![Leave(root)],
    ]
    .concat();
    assert_eq!(f.steps(&ui, start), expected);
    assert_eq!(f.steps(&ui, start), expected);
}

#[test]
fn pieces_of_inline_elements_start_stacking_contexts() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let before = ui.create(Node::Text, (Text("before".into()),));
    ui.append(root, before);
    let span = ui.create(Node::Box, (bx::DisplayOuter::Inline, z(-1)));
    ui.append(root, span);
    let inside = ui.create(Node::Text, (Text("inside".into()),));
    ui.append(span, inside);

    let mut f = Fixture::default();
    let start = f.build(&ui, root);
    let steps = f.steps(&ui, start);

    let first = |step: Step| steps.iter().position(|&other| other == step).unwrap();
    // The piece and its text paint below the text before it.
    assert_eq!(steps[0], Enter(root));
    assert!(first(Enter(span)) < first(Enter(inside)));
    assert!(first(Leave(inside)) < first(Leave(span)));
    assert!(first(Leave(span)) < first(Enter(before)));
    assert_eq!(steps.last(), Some(&Leave(root)));
}

#[test]
fn skipping_after_stepping_out_does_nothing() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let a = block(&mut ui, root, None);
    let b = block(&mut ui, root, None);

    let mut f = Fixture::default();
    let start = f.build(&ui, root);
    let mut steps = vec![];
    let mut walk = f.walker.walk(&ui, &f.inputs, &f.fragments, start);
    while let Some(step) = walk.next() {
        steps.push(step);
        if let PaintStep::Leave(_) = step {
            walk.skip_children();
        }
    }
    let steps: Vec<_> = steps.into_iter().map(|step| f.step(step)).collect();

    // Leaving `a` keeps its sibling `b`.
    assert_eq!(
        steps,
        [
            vec![Enter(root)],
            leaf(a).to_vec(),
            leaf(b).to_vec(),
            vec![Leave(root)],
        ]
        .concat()
    );
}

#[test]
fn groups_hold_the_stacking_contexts_below_them_in_flow() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let group = ui.create(Node::Box, (Opacity(0.5),));
    ui.append(root, group);
    let raised = block(&mut ui, group, Some(1));
    let lowered = block(&mut ui, group, Some(-1));
    let plain = block(&mut ui, group, None);
    let after = block(&mut ui, root, None);
    let top = block(&mut ui, root, Some(0));

    let mut f = Fixture::default();
    let start = f.build(&ui, root);

    // The group keeps its place before `after`, and sorts the stacking
    // contexts inside it around its own fragments, apart from `top`.
    assert_eq!(
        f.steps(&ui, start),
        [
            vec![Enter(root), Enter(group)],
            leaf(lowered).to_vec(),
            leaf(plain).to_vec(),
            leaf(raised).to_vec(),
            vec![Leave(group)],
            leaf(after).to_vec(),
            leaf(top).to_vec(),
            vec![Leave(root)],
        ]
        .concat()
    );
}

#[test]
fn reusing_walks_search_again_only_where_marked() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let a = ui.create(Node::Box, ());
    ui.append(root, a);
    let a1 = block(&mut ui, a, Some(1));
    let a2 = block(&mut ui, a, None);
    let b = ui.create(Node::Box, (z(2),));
    ui.append(root, b);
    let b1 = block(&mut ui, b, Some(-1));
    let b2 = block(&mut ui, b, None);

    let mut f = Fixture::default();
    let start = f.build(&ui, root);
    let first = f.steps(&ui, start);
    assert_eq!(f.steps_reusing(&ui, start), first);
    assert_eq!(f.steps_reusing(&ui, start), first);

    // Marked changes are found inside nested stacking contexts.
    ui.set_props(b2, (z(-2),));
    f.dirty.mark_node(&f.inputs, b2, DirtyFlags::PAINT);
    let inside_b = [
        vec![Enter(b)],
        leaf(b2).to_vec(),
        leaf(b1).to_vec(),
        vec![Leave(b)],
    ]
    .concat();
    let steps = f.steps_reusing(&ui, start);
    assert_eq!(
        steps,
        [
            vec![Enter(root), Enter(a)],
            leaf(a2).to_vec(),
            vec![Leave(a)],
            leaf(a1).to_vec(),
            inside_b.clone(),
            vec![Leave(root)],
        ]
        .concat()
    );
    f.dirty
        .clear(&f.inputs, f.inputs.item_for_node(root).unwrap());

    // And in the root context.
    ui.set_props(a2, (z(3),));
    f.dirty.mark_node(&f.inputs, a2, DirtyFlags::PAINT);
    assert_eq!(
        f.steps_reusing(&ui, start),
        [
            vec![Enter(root)],
            leaf(a).to_vec(),
            leaf(a1).to_vec(),
            inside_b,
            leaf(a2).to_vec(),
            vec![Leave(root)],
        ]
        .concat()
    );
    assert_eq!(f.steps(&ui, start), f.steps_reusing(&ui, start));
}
