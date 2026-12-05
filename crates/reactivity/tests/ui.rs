use comet_content::manager::ContentManager;
use std::{cell::RefCell, rc::Rc};

use any_spawner::Executor;
use comet_geom::{
    AutoValue, Rect, Size, StyleUnit,
    unit::{auto, axis, percent, px, vh},
};
use comet_layout::{
    dirty::DirtyMap,
    fragment::{builder::FragmentTreeBuilder, tree::FragmentTree},
    input::{builder::LayoutInputTreeBuilder, tree::LayoutInputTree},
    style::{
        LayoutConstraint,
        bx::{DisplayInner, DisplayOuter, FontSize, MinSize, Padding},
    },
};
use comet_layout_flex::style::Gap;
use comet_paint::style::Background;
use comet_paint::style::Paint;
use comet_reactivity::{
    cx::UiCx,
    prelude::{FlexStyled, Styled},
    prop::{PropHint, ReactiveProp},
    tree::UiTree,
};
use comet_tree::node::{Node, NodeKey, Text};
use peniko::Color;
use reactive_graph::{
    owner::Owner,
    signal::{ReadSignal, signal},
    traits::{Get, Set},
    wrappers::read::Signal,
};
use tokio::task::LocalSet;

/// Run `test` on a local set with the tokio executor, under a root owner.
async fn run(test: impl AsyncFnOnce()) {
    // Only the first test of the process initializes it.
    let _ = Executor::init_tokio();
    let owner = Owner::new();
    owner.set();

    LocalSet::new().run_until(test()).await;
    owner.unset();
}

/// Let pending bindings run.
async fn settle() {
    for _ in 0..4 {
        Executor::tick().await;
        tokio::task::yield_now().await;
    }
}

fn shared() -> Rc<RefCell<UiTree>> {
    Rc::new(RefCell::new(UiTree::new()))
}

/// A context appending to a new top node of `tree`, as a root context.
fn root_cx(tree: &Rc<RefCell<UiTree>>) -> UiCx {
    let top = tree.borrow_mut().ui.create(Node::Box, ());
    UiCx::new(tree.clone(), top)
}

/// The layout steps of one UI, consuming the changes recorded in it.
#[derive(Default)]
struct Layout {
    inputs: LayoutInputTree,
    dirty: DirtyMap,
    fragments: FragmentTree,
}

impl Layout {
    fn layout(&mut self, tree: &mut UiTree, root: NodeKey) {
        let viewport = Size::new(800.0, 600.0);
        let Self {
            inputs,
            dirty,
            fragments,
        } = self;
        for (node, flags) in tree.take_changes() {
            dirty.mark_node(inputs, node, flags.layout());
        }

        let ui = &tree.ui;
        let input_root = LayoutInputTreeBuilder::new()
            .prepare(inputs, dirty)
            .ui(ui)
            .source(root)
            .root_font_size(16.0)
            .viewport(viewport)
            .build()
            .expect("input tree");
        FragmentTreeBuilder::new()
            .prepare(fragments, dirty)
            .ui(ui)
            .tree(inputs)
            .contents(&ContentManager::new())
            .fonts(&mut parley::FontContext::new())
            .root(input_root)
            .constraint(&LayoutConstraint::new_root(viewport, 16.0, 1.0))
            .build()
            .expect("fragment tree");
        dirty.clear(inputs, input_root);
    }
}

/// The flags recorded for `node` since the changes were last taken.
fn flags(tree: &UiTree, node: NodeKey) -> PropHint {
    tree.changes().get(&node).copied().unwrap_or_default()
}

#[tokio::test]
async fn builds_nodes_with_initial_values() {
    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);
        let (size, _) = signal(12.0);

        let root = cx.scope(|cx| {
            let built = cx
                .div()
                .style((Padding(Rect::new_all(StyleUnit::Px(4.0))),))
                .style_with(move || FontSize(StyleUnit::Px(size.get())));
            let built_key = built.append();
            let cx = &cx.within(built_key);
            cx.text("a").append();
            cx.text_with(|| "b".to_owned()).append();
            built_key
        });

        let tree = tree.borrow();
        let ui = &tree.ui;
        assert_eq!(ui.kind(root), Some(Node::Box));
        assert_eq!(ui.parent(root), Some(cx.parent()));
        assert_eq!(
            ui.prop::<FontSize>(root).as_deref(),
            Some(&FontSize(StyleUnit::Px(12.0)))
        );

        let children: Vec<_> = ui.children(root).collect();
        let texts: Vec<_> = children
            .iter()
            .map(|&child| ui.prop::<Text>(child).unwrap().0.clone())
            .collect();
        assert_eq!(texts, ["a", "b"]);
        // Initial values are not changes: only the new children are.
        assert_eq!(flags(&tree, root), PropHint::CHILDREN);
        assert!(children.iter().all(|&child| flags(&tree, child).is_empty()));
    })
    .await;
}

#[tokio::test]
async fn bindings_write_changes_and_mark_flags() {
    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);
        let (size, set_size) = signal(12.0);
        let (pad, set_pad) = signal(0.0);
        let (red, set_red) = signal(0u8);

        let mut text = None;
        let root = cx.scope(|cx| {
            let built = cx
                .div()
                .style_with(move || FontSize(StyleUnit::Px(size.get())))
                .style_with(move || Padding(Rect::new_all(StyleUnit::Px(pad.get()))));
            let built_key = built.append();
            let cx = &cx.within(built_key);
            text = Some(
                cx.text("text")
                    .style_with(move || Background(paint(red.get())))
                    .append(),
            );
            built_key
        });
        let text = text.unwrap();

        tree.borrow_mut().take_changes().for_each(drop);

        // Repaint only: no layout steps, only painted again.
        set_red.set(255);
        settle().await;
        {
            let mut tree = tree.borrow_mut();
            assert_eq!(
                *tree.ui.prop::<Background>(text).unwrap(),
                Background(paint(255))
            );
            assert_eq!(flags(&tree, text), PropHint::PAINT);
            assert_eq!(
                flags(&tree, text).layout(),
                comet_layout::dirty::DirtyFlags::PAINT
            );
            tree.take_changes().for_each(drop);
        }

        // Flags add up until taken.
        set_pad.set(8.0);
        set_red.set(0);
        settle().await;
        assert_eq!(flags(&tree.borrow(), root), PropHint::BOX_LAYOUT);
        set_size.set(20.0);
        settle().await;
        assert_eq!(
            flags(&tree.borrow(), root),
            PropHint::TEXT_STYLE | PropHint::BOX_LAYOUT
        );
        assert_eq!(flags(&tree.borrow(), text), PropHint::PAINT);
        assert_eq!(tree.borrow_mut().take_changes().count(), 2);

        // Equal values are skipped.
        set_size.set(20.0);
        settle().await;
        assert!(tree.borrow().changes().is_empty());
    })
    .await;
}

#[tokio::test]
async fn text_changes_relayout() {
    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);
        let (label, set_label) = signal("short".to_owned());

        let mut badge = None;
        cx.scope(|cx| {
            let built = cx.div();
            let built_key = built.append();
            let cx = &cx.within(built_key);
            badge = Some({
                let built = cx
                    .div()
                    .style((DisplayOuter::Inline, DisplayInner::FlowRoot));
                let built_key = built.append();
                let cx = &cx.within(built_key);
                cx.text_with(move || label.get()).append();
                built_key
            });
            built_key
        });
        let badge = badge.unwrap();

        let mut layout = Layout::default();
        let width = |layout: &Layout| {
            let item = layout.inputs.item_for_node(badge).unwrap();
            let fragments = &layout.fragments;
            fragments.boxes[fragments.box_fragment(item).unwrap()]
                .layout
                .geometry
                .size
                .width
        };

        layout.layout(&mut tree.borrow_mut(), cx.parent());
        let short = width(&layout);

        set_label.set("a much longer label".to_owned());
        settle().await;
        assert_eq!(flags(&tree.borrow(), badge), PropHint::empty());
        layout.layout(&mut tree.borrow_mut(), cx.parent());
        let long = width(&layout);

        assert!(long > short, "{long} > {short}");
    })
    .await;
}

#[tokio::test]
async fn helpers_bind_values_and_signals() {
    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);
        let (size, set_size) = signal(StyleUnit::Px(12.0));
        let gap = Size::new(StyleUnit::Px(4.0), StyleUnit::Px(4.0));

        let root = cx.scope(|cx| {
            cx.div()
                .flex()
                .gap(gap)
                .font_size(size)
                .padding(axis(px(2), percent(50)))
                .min_size(comet_geom::unit::size(auto(), vh(100)))
                .append()
        });

        let font_size = |tree: &UiTree| *tree.ui.prop::<FontSize>(root).unwrap();
        {
            let tree = tree.borrow();
            assert_eq!(*tree.ui.prop::<Gap>(root).unwrap(), Gap(gap));
            assert!(tree.ui.prop::<DisplayInner>(root).is_some());
            assert_eq!(font_size(&tree), FontSize(StyleUnit::Px(12.0)));
            assert_eq!(
                *tree.ui.prop::<Padding>(root).unwrap(),
                Padding(Rect::new_axis(StyleUnit::Px(2.0), StyleUnit::Percent(0.5)))
            );
            assert_eq!(
                *tree.ui.prop::<MinSize>(root).unwrap(),
                MinSize(Size::new(
                    AutoValue::Auto,
                    AutoValue::Value(StyleUnit::Vh(1.0))
                ))
            );
        }

        set_size.set(StyleUnit::Px(20.0));
        settle().await;
        assert_eq!(font_size(&tree.borrow()), FontSize(StyleUnit::Px(20.0)));
    })
    .await;
}

#[tokio::test]
async fn dropping_the_owner_stops_bindings() {
    run(async || {
        let tree = shared();
        let (size, set_size) = signal(12.0);

        let root = {
            let cx = root_cx(&tree);
            cx.scope(|cx| {
                cx.div()
                    .style_with(move || FontSize(StyleUnit::Px(size.get())))
                    .append()
            })
        };

        set_size.set(20.0);
        settle().await;

        let tree = tree.borrow();
        assert_eq!(
            *tree.ui.prop::<FontSize>(root).unwrap(),
            FontSize(StyleUnit::Px(12.0))
        );
    })
    .await;
}

#[tokio::test]
async fn unbuilt_nodes_are_released() {
    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);
        let (size, set_size): (ReadSignal<f64>, _) = signal(12.0);

        let key = {
            let build = cx
                .div()
                .style_with(move || FontSize(StyleUnit::Px(size.get())));
            build.key()
        };

        set_size.set(20.0);
        settle().await;
        assert_eq!(tree.borrow().ui.kind(key), None);
        assert!(tree.borrow().changes().is_empty());
    })
    .await;
}

#[tokio::test]
async fn nodes_attach_where_asked() {
    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);

        // Built detached.
        let a = cx.text("a").build();
        assert_eq!(tree.borrow().ui.parent(a), None);

        let list = cx.within(cx.div().append());
        let root = list.parent();
        let c = list.text("c").append();
        // Placed next to a sibling, or appended to a node built earlier.
        list.before(c, a);
        let b = list.text("b").after(a);
        let e = cx.within(root).text("e").append();
        let d = list.text("d").before(e);

        let tree = tree.borrow();
        assert_eq!(tree.ui.children(root).collect::<Vec<_>>(), [a, b, c, d, e]);
        assert_eq!(flags(&tree, root), PropHint::CHILDREN);
    })
    .await;
}

#[tokio::test]
async fn regions_replace_their_content_in_place() {
    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);

        let list = cx.within(cx.div().append());
        let root = list.parent();
        list.text("first").append();
        let region = list.region();
        region.build(&list, |cx| cx.text("a").append());
        list.text("last").append();
        let texts = || {
            let tree = tree.borrow();
            tree.ui
                .children(root)
                .filter_map(|child| tree.ui.prop::<Text>(child).map(|text| text.0.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(texts(), ["first", "a", "last"]);

        region.clear();
        region.build(&cx, |cx| {
            cx.text("b").append();
            cx.text("c").append();
        });
        assert_eq!(texts(), ["first", "b", "c", "last"]);

        let taken = region.take();
        assert_eq!(texts(), ["first", "last"]);
        region.push(taken.into_iter().rev());
        assert_eq!(texts(), ["first", "c", "b", "last"]);
    })
    .await;
}

#[tokio::test]
async fn contexts_within_nodes_keep_the_owner() {
    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);
        let (size, set_size) = signal(12.0);

        let child = cx.within(cx.div().append());
        assert!(*child.owner() == *cx.owner());
        let text = child
            .text("text")
            .style_with(move || FontSize(StyleUnit::Px(size.get())))
            .append();
        drop(child);
        let font_size = || *tree.borrow().ui.prop::<FontSize>(text).unwrap();

        // The owner outlives the context.
        set_size.set(20.0);
        settle().await;
        assert_eq!(font_size(), FontSize(StyleUnit::Px(20.0)));

        // And stops the bindings when cleaned up.
        cx.owner().cleanup();
        set_size.set(30.0);
        settle().await;
        assert_eq!(font_size(), FontSize(StyleUnit::Px(20.0)));
    })
    .await;
}

#[tokio::test]
async fn childless_nodes_mark_nothing() {
    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);

        let root = cx.scope(|cx| cx.div().append());

        let tree = tree.borrow();
        assert_eq!(tree.ui.children(root).count(), 0);
        assert!(flags(&tree, root).is_empty());
    })
    .await;
}

fn paint(red: u8) -> Paint {
    Paint::Solid(Color::from_rgb8(red, 0, 0))
}

#[tokio::test]
async fn moving_in_or_out_of_flow_lays_out_the_flow_again() {
    use comet_layout::style::bx::Position;

    run(async || {
        let tree = shared();
        let cx = root_cx(&tree);
        let (position, set_position) = signal(taffy::Position::Relative);
        let (top, set_top) = signal(0.0);

        let node = cx.scope(|cx| {
            cx.div()
                .position(position)
                .inset(Signal::derive(move || {
                    Rect::new_invidiual(
                        AutoValue::Value(StyleUnit::Px(top.get())),
                        AutoValue::Auto,
                        AutoValue::Auto,
                        AutoValue::Auto,
                    )
                }))
                .append()
        });
        tree.borrow_mut().take_changes().for_each(drop);

        // Out of flow.
        set_position.set(taffy::Position::Absolute);
        settle().await;
        assert_eq!(
            *tree.borrow().ui.prop::<Position>(node).unwrap(),
            Position(taffy::Position::Absolute)
        );
        assert_eq!(
            tree.borrow_mut().take_changes().collect::<Vec<_>>(),
            [(node, PropHint::BOX_LAYOUT | PropHint::CHILDREN)]
        );

        // Moving it inside its containing block keeps it out of flow.
        set_top.set(8.0);
        settle().await;
        assert_eq!(
            tree.borrow_mut().take_changes().collect::<Vec<_>>(),
            [(node, PropHint::BOX_LAYOUT)]
        );

        // Back in flow.
        set_position.set(taffy::Position::Relative);
        settle().await;
        assert_eq!(
            tree.borrow_mut().take_changes().collect::<Vec<_>>(),
            [(node, PropHint::BOX_LAYOUT | PropHint::CHILDREN)]
        );
    })
    .await;
}

#[test]
fn position_hints_compare_flow_with_the_default_when_missing() {
    use comet_layout::style::bx::Position;

    let mut tree = UiTree::new();
    let relative = tree.ui.create(Node::Box, ());
    let absolute = tree.ui.create(Node::Box, ());

    // Missing is relative: in flow either way.
    assert!(tree.set_prop(relative, Position(taffy::Position::Relative)));
    assert_eq!(flags(&tree, relative), PropHint::BOX_LAYOUT);
    assert!(tree.set_prop(absolute, Position(taffy::Position::Absolute)));
    assert_eq!(
        flags(&tree, absolute),
        PropHint::BOX_LAYOUT | PropHint::CHILDREN
    );
}

#[test]
fn transform_changes_only_resolve_layers() {
    use comet_layout::dirty::DirtyFlags;
    use comet_paint::style::Transform;

    let mut tree = UiTree::new();
    let node = tree.ui.create(Node::Box, ());

    // Setting a transform starts a layer, which resolves it.
    assert!(tree.set_prop(node, Transform(kurbo::Affine::translate((4.0, 0.0)))));
    assert_eq!(flags(&tree, node), PropHint::LAYER);
    tree.take_changes().for_each(drop);

    // Changing it only resolves the layer again, without pre-painting.
    assert!(tree.set_prop(node, Transform(kurbo::Affine::IDENTITY)));
    assert_eq!(flags(&tree, node), PropHint::LAYER);
    assert_eq!(flags(&tree, node).layout(), DirtyFlags::LAYER);
}

#[test]
fn hints_are_symmetric() {
    use comet_layout::style::bx::Position;
    use comet_paint::style::Transform;

    let positions = [
        Position(taffy::Position::Relative),
        Position(taffy::Position::Absolute),
    ];
    for a in &positions {
        for b in &positions {
            assert_eq!(a.hint(Some(b)), b.hint(Some(a)));
        }
    }
    assert_eq!(
        positions[0].hint(Some(&positions[1])),
        PropHint::BOX_LAYOUT | PropHint::CHILDREN
    );

    let a = Transform(kurbo::Affine::IDENTITY);
    let b = Transform(kurbo::Affine::translate((4.0, 0.0)));
    assert_eq!(a.hint(Some(&b)), b.hint(Some(&a)));
    // Transforms are resolved by the layer build, which also notices boxes
    // gaining or losing one.
    assert_eq!(a.hint(Some(&b)), PropHint::LAYER);
    assert_eq!(b.hint(None), PropHint::LAYER);
}

#[test]
fn overflow_changes_layers_only_when_scrolling_starts_or_stops() {
    use comet_geom::Point;
    use comet_layout::style::bx::Overflow;

    let overflow = |x, y| Overflow(Point::new(x, y));
    let visible = overflow(taffy::Overflow::Visible, taffy::Overflow::Visible);
    let clip = overflow(taffy::Overflow::Clip, taffy::Overflow::Visible);
    let scroll = overflow(taffy::Overflow::Visible, taffy::Overflow::Scroll);
    let hidden = overflow(taffy::Overflow::Hidden, taffy::Overflow::Hidden);

    let base = PropHint::BOX_LAYOUT | PropHint::PRE_PAINT;
    let all = [visible, clip, scroll, hidden];
    for a in &all {
        for b in &all {
            assert_eq!(a.hint(Some(b)), b.hint(Some(a)));
        }
    }

    assert_eq!(visible.hint(Some(&clip)), base);
    assert_eq!(scroll.hint(Some(&hidden)), base);
    assert_eq!(clip.hint(Some(&scroll)), base | PropHint::LAYER);
    assert_eq!(visible.hint(Some(&hidden)), base | PropHint::LAYER);
    // A node without the prop is visible.
    assert_eq!(clip.hint(None), base);
    assert_eq!(scroll.hint(None), base | PropHint::LAYER);
}
