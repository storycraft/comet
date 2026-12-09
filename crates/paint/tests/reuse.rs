//! Painting again after changes, reusing the chunks that did not change
//! and damaging only what paints differently.

mod common;

use comet_damage::{DamageRect, DamageRegion};
use comet_geom::AutoValue;
use comet_layout::fragment::FragmentRef;
use comet_paint::style::ZIndex;
use comet_paint::{
    buffer::PaintBuffer,
    painter::{PaintBufferPainter, PaintStats},
    style::{BackdropFilter, Opacity, ScrollLeft, ScrollTop, Transform},
};
use comet_prelayout::dirty::DirtyFlags;
use comet_prepaint::style::{Background, Paint};
use comet_tree::{
    node::{Node, NodeKey},
    ui::Ui,
};
use kurbo::{Affine, Vec2};
use peniko::Color;

use common::*;

/// A fixture painted incrementally by one painter into one buffer.
#[derive(Default)]
struct Incremental {
    f: Fixture,
    painter: PaintBufferPainter,
    buffer: PaintBuffer,
    /// What the last paint damaged.
    damage: DamageRegion,
}

impl Incremental {
    /// Build `node` and paint it from scratch.
    fn new(ui: &Ui, node: NodeKey) -> Self {
        let mut this = Self::default();
        this.f.update(ui, node);
        this.paint(ui);
        assert!(this.damage.is_full(), "a first paint damages everything");
        this
    }

    /// Paint the fixture as it is, then clear its flags.
    fn paint(&mut self, ui: &Ui) -> PaintStats {
        self.damage.clear();
        self.painter.paint(
            self.f.sources(ui, 1.0),
            &self.f.dirty,
            self.f.root.unwrap(),
            &mut self.buffer,
            &mut self.damage,
        );
        self.f.clear_flags();
        self.painter.stats()
    }

    /// Update the layout and pre-paint tree after changes to `ui`, then
    /// paint, checking the buffer matches a paint from scratch.
    fn repaint(&mut self, ui: &Ui, node: NodeKey) -> PaintStats {
        self.f.update(ui, node);

        let mut fresh = PaintBuffer::new();
        PaintBufferPainter::new().paint(
            self.f.sources(ui, 1.0),
            &self.f.dirty,
            self.f.root.unwrap(),
            &mut fresh,
            &mut DamageRegion::<8>::new(),
        );

        let stats = self.paint(ui);
        assert_eq!(
            self.buffer, fresh,
            "an incremental paint matches a full one"
        );
        stats
    }
}

fn boxed(ui: &mut Ui, parent: NodeKey, props: impl comet_tree::style::StyleProps) -> NodeKey {
    let node = ui.create(Node::Box, props);
    ui.append(parent, node);
    node
}

#[test]
fn painting_unchanged_trees_reuses_every_chunk() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    boxed(
        &mut ui,
        root,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    text(&mut ui, root, "text");

    let mut t = Incremental::new(&ui, root);
    let before = t.buffer.clone();
    let stats = t.repaint(&ui, root);

    assert_eq!(
        stats,
        PaintStats {
            recorded: 0,
            reused: before.chunks.len()
        }
    );
    assert_eq!(t.buffer, before);
}

#[test]
fn changed_boxes_record_their_chunks_again() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let first = boxed(
        &mut ui,
        root,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    let second = boxed(
        &mut ui,
        root,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );

    let mut t = Incremental::new(&ui, root);
    let first_ops = t.buffer.chunks[1].range.clone();
    let first_ops = t.buffer.ops.commands[first_ops].to_vec();

    ui.set_props(second, (Background(Paint::Solid(BLUE)),));
    t.f.mark(second, DirtyFlags::PAINT);
    let stats = t.repaint(&ui, root);

    // Only the second box's chunk records again: the root and the first
    // box's chunk move over.
    assert_eq!(
        stats,
        PaintStats {
            recorded: 1,
            reused: 2
        }
    );
    let chunk = &t.buffer.chunks[1];
    assert_eq!(chunk.source, FragmentRef::Box(t.f.box_of(first)));
    assert_eq!(t.buffer.ops.commands[chunk.range.clone()], first_ops[..]);
}

#[test]
fn scrolling_only_resolves_the_scrolled_contents_again() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let scroller = boxed(
        &mut ui,
        root,
        (
            fixed(50.0, 30.0),
            border(2.0),
            hidden(),
            Background(Paint::Solid(RED)),
            ScrollLeft(0.0),
            ScrollTop(10.0),
        ),
    );
    for color in [GREEN, BLUE, RED] {
        boxed(
            &mut ui,
            scroller,
            (fixed(40.0, 20.0), Background(Paint::Solid(color))),
        );
    }

    let mut t = Incremental::new(&ui, root);

    ui.set_props(scroller, (ScrollTop(20.0),));
    t.f.mark(scroller, DirtyFlags::PAINT);
    let stats = t.repaint(&ui, root);

    // The container itself records again in the root chunk, and its
    // contents only move.
    assert_eq!(
        stats,
        PaintStats {
            recorded: 1,
            reused: 1
        }
    );
    assert_eq!(
        t.buffer.chunks[1].properties.scroll,
        Some(Vec2::new(0.0, 20.0))
    );
}

#[test]
fn moving_a_box_moves_the_chunks_inside_without_recording_them() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let spacer = boxed(&mut ui, root, (fixed(10.0, 10.0),));
    let wrapper = boxed(&mut ui, root, (padding(3.0),));
    let inner = boxed(
        &mut ui,
        wrapper,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );

    let mut t = Incremental::new(&ui, root);
    assert_affine(
        t.buffer.chunks[1].properties.transform,
        Affine::translate((3.0, 13.0)),
    );

    ui.set_props(spacer, (fixed(10.0, 30.0),));
    t.f.mark(spacer, DirtyFlags::BOX_LAYOUT);
    let stats = t.repaint(&ui, root);

    let chunk = &t.buffer.chunks[1];
    assert_eq!(chunk.source, FragmentRef::Box(t.f.box_of(inner)));
    assert_affine(chunk.properties.transform, Affine::translate((3.0, 33.0)));
    assert_eq!(stats.reused, 1, "{stats:?}");
}

#[test]
fn unchanged_trees_damage_nothing() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    boxed(
        &mut ui,
        root,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );

    let mut t = Incremental::new(&ui, root);
    t.repaint(&ui, root);

    assert!(t.damage.is_empty(), "{:?}", t.damage);
}

#[test]
fn moved_boxes_damage_where_they_were_and_are() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let spacer = boxed(&mut ui, root, (fixed(10.0, 10.0),));
    let wrapper = boxed(&mut ui, root, (padding(3.0),));
    boxed(
        &mut ui,
        wrapper,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );

    let mut t = Incremental::new(&ui, root);
    ui.set_props(spacer, (fixed(10.0, 30.0),));
    t.f.mark(spacer, DirtyFlags::BOX_LAYOUT);
    t.repaint(&ui, root);

    assert_eq!(
        t.damage.rects(),
        [
            DamageRect::new(3, 13, 23, 23),
            DamageRect::new(3, 33, 23, 43)
        ]
    );
}

#[test]
fn recolored_boxes_damage_only_themselves() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    boxed(
        &mut ui,
        root,
        (fixed(20.0, 10.0), Background(Paint::Solid(GREEN))),
    );
    let second = boxed(
        &mut ui,
        root,
        (fixed(20.0, 10.0), Background(Paint::Solid(RED))),
    );

    let mut t = Incremental::new(&ui, root);
    ui.set_props(second, (Background(Paint::Solid(BLUE)),));
    t.f.mark(second, DirtyFlags::PAINT);
    t.repaint(&ui, root);

    // Both boxes record again in the root chunk, but only the second
    // differs.
    assert_eq!(t.damage.bounds(), Some(DamageRect::new(0, 0, 20, 20)));
}

#[test]
fn opacity_changes_damage_the_chunks_inside() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let outer = boxed(&mut ui, root, (fixed(40.0, 40.0), Opacity(0.5)));
    boxed(
        &mut ui,
        outer,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    boxed(
        &mut ui,
        root,
        (fixed(20.0, 10.0), Background(Paint::Solid(BLUE))),
    );

    let mut t = Incremental::new(&ui, root);
    ui.set_props(outer, (Opacity(0.8),));
    t.f.mark(outer, DirtyFlags::PAINT);
    t.repaint(&ui, root);

    // The inner box paints in the outer group; the box after it is kept.
    assert_eq!(t.damage.rects(), [DamageRect::new(0, 0, 20, 10)]);
}

#[test]
fn scrolling_damages_inside_the_container_only() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let scroller = boxed(
        &mut ui,
        root,
        (
            fixed(50.0, 30.0),
            border(2.0),
            hidden(),
            Background(Paint::Solid(RED)),
            ScrollLeft(0.0),
            ScrollTop(10.0),
        ),
    );
    for color in [GREEN, BLUE, RED] {
        boxed(
            &mut ui,
            scroller,
            (fixed(40.0, 20.0), Background(Paint::Solid(color))),
        );
    }

    let mut t = Incremental::new(&ui, root);
    ui.set_props(scroller, (ScrollTop(20.0),));
    t.f.mark(scroller, DirtyFlags::PAINT);
    t.repaint(&ui, root);

    // The rows move inside the container's clip, its border box.
    assert_eq!(t.damage.bounds(), Some(DamageRect::new(7, 5, 47, 35)));
}

#[test]
fn reordered_chunks_damage_where_they_paint() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let first = boxed(
        &mut ui,
        root,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    boxed(
        &mut ui,
        root,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(BLUE)),
        ),
    );

    let mut t = Incremental::new(&ui, root);
    ui.set_props(first, (ZIndex(AutoValue::Value(1)),));
    // As reactivity marks a z index change.
    t.f.mark(first, DirtyFlags::PAINT);
    t.repaint(&ui, root);

    // The first box now paints after the second, which is kept with the
    // root. The first records again, as its item changed, to the same
    // commands.
    assert_eq!(t.painter.stats().reused, 2);
    assert_eq!(t.damage.rects(), [DamageRect::new(0, 0, 20, 10)]);
}

#[test]
fn removed_chunks_damage_where_they_were() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    boxed(&mut ui, root, (fixed(20.0, 10.0),));
    let removed = boxed(
        &mut ui,
        root,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );

    let mut t = Incremental::new(&ui, root);
    ui.delete(removed);
    t.f.mark(root, DirtyFlags::CHILDREN | DirtyFlags::PAINT);
    t.repaint(&ui, root);

    assert_eq!(t.damage.rects(), [DamageRect::new(0, 10, 20, 20)]);
}

#[test]
fn backdrop_filters_over_damage_are_damaged() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let behind = boxed(
        &mut ui,
        root,
        (fixed(20.0, 10.0), Background(Paint::Solid(RED))),
    );
    // Moved up over the box behind, blurring it.
    boxed(
        &mut ui,
        root,
        (
            fixed(40.0, 40.0),
            Transform(Affine::translate((0.0, -10.0))),
            BackdropFilter(vec![anyrender::filters::FilterEffect::blur(1.0)]),
        ),
    );

    let mut t = Incremental::new(&ui, root);
    ui.set_props(behind, (Background(Paint::Solid(BLUE)),));
    t.f.mark(behind, DirtyFlags::PAINT);
    t.repaint(&ui, root);

    // The filtered area, grown by the blur's reach of 3.
    assert_eq!(t.damage.bounds(), Some(DamageRect::new(0, 0, 43, 43)));
}

#[test]
fn changes_inside_nested_chunks_keep_the_chunks_around_them() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (Background(Paint::Solid(GREEN)),));
    let outer = boxed(
        &mut ui,
        root,
        (
            fixed(40.0, 40.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    let inner = boxed(
        &mut ui,
        outer,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );

    let mut t = Incremental::new(&ui, root);
    ui.set_props(inner, (Background(Paint::Solid(BLUE)),));
    t.f.mark(inner, DirtyFlags::PAINT);
    let stats = t.repaint(&ui, root);

    assert_eq!(
        stats,
        PaintStats {
            recorded: 1,
            reused: 2
        }
    );
    assert_eq!(t.damage.rects(), [DamageRect::new(0, 0, 20, 10)]);
}

#[test]
fn boxes_starting_to_open_chunks_record_the_chunk_they_drew_in() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let outer = boxed(&mut ui, root, (fixed(40.0, 40.0), Opacity(0.5)));
    let inner = boxed(
        &mut ui,
        outer,
        (fixed(20.0, 10.0), Background(Paint::Solid(RED))),
    );

    let mut t = Incremental::new(&ui, root);
    assert_eq!(t.buffer.chunks.len(), 2);

    // The inner box moves out of the outer chunk into its own.
    ui.set_props(inner, (Opacity(0.5),));
    t.f.mark(inner, DirtyFlags::PAINT);
    let stats = t.repaint(&ui, root);

    assert_eq!(t.buffer.chunks.len(), 3);
    assert_eq!(
        stats,
        PaintStats {
            recorded: 2,
            reused: 1
        }
    );

    // And back.
    ui.remove_prop::<Opacity>(inner);
    t.f.mark(inner, DirtyFlags::PAINT);
    t.repaint(&ui, root);
    assert_eq!(t.buffer.chunks.len(), 2);
}

#[test]
fn removing_children_of_scroll_containers_records_their_contents() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let scroller = boxed(&mut ui, root, (fixed(50.0, 30.0), hidden()));
    boxed(
        &mut ui,
        scroller,
        (fixed(40.0, 10.0), Background(Paint::Solid(GREEN))),
    );
    let removed = boxed(
        &mut ui,
        scroller,
        (fixed(40.0, 10.0), Background(Paint::Solid(RED))),
    );

    let mut t = Incremental::new(&ui, root);
    ui.delete(removed);
    t.f.mark(scroller, DirtyFlags::CHILDREN | DirtyFlags::PAINT);
    t.repaint(&ui, root);

    // The contents chunk records again without the removed row, damaging
    // what it painted before and after.
    assert_eq!(t.damage.rects(), [DamageRect::new(0, 0, 40, 20)]);
}

#[test]
fn selecting_text_split_by_blocks_repaints_its_group() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    // The block splits the card's text into an anonymous run box, drawing
    // in the card's chunk.
    let card = ui.create(Node::Box, (fixed(110.0, 60.0), Opacity(0.5)));
    ui.append(root, card);
    let label = text(&mut ui, card, "hello world");
    let block = ui.create(
        Node::Box,
        (fixed(28.0, 20.0), Background(Paint::Solid(RED))),
    );
    ui.append(card, block);

    let mut t = Incremental::new(&ui, root);
    // Selections mark the item of the box owning the text, as the shell
    // does.
    t.f.select(&ui, Some(selection((label, 0), (label, 5))));
    t.f.mark(card, DirtyFlags::PAINT);
    t.repaint(&ui, root);

    assert!(!t.damage.is_empty(), "the selection damages the card");
}

/// A wrapper holding plain boxes and a text, which open no chunk and draw
/// into the chunk around them.
fn plain_wrapper(ui: &mut Ui, parent: NodeKey, color: Color) -> NodeKey {
    let wrapper = boxed(ui, parent, (padding(2.0),));
    boxed(
        ui,
        wrapper,
        (fixed(20.0, 10.0), Background(Paint::Solid(color))),
    );
    boxed(
        ui,
        wrapper,
        (fixed(30.0, 10.0), Background(Paint::Solid(color))),
    );
    text(ui, wrapper, "plain");
    wrapper
}

#[test]
fn unchanged_plain_subtrees_move_over_with_their_chunk() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    plain_wrapper(&mut ui, root, GREEN);
    let changed = boxed(
        &mut ui,
        root,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    // Drawn into the root chunk continued after the box's chunk.
    plain_wrapper(&mut ui, root, BLUE);
    plain_wrapper(&mut ui, root, GREEN);

    let mut t = Incremental::new(&ui, root);
    ui.set_props(changed, (Background(Paint::Solid(BLUE)),));
    t.f.mark(changed, DirtyFlags::PAINT);
    let stats = t.repaint(&ui, root);

    assert_eq!(stats.recorded, 1, "{stats:?}");
    // Only the changed box, below the first wrapper.
    let damage = t.damage.bounds().unwrap();
    assert_eq!((damage.x0, damage.width()), (0, 20), "{damage:?}");
    assert!(damage.y0 > 20 && damage.height() <= 11, "{damage:?}");

    // Painting again unchanged keeps the buffer.
    let before = t.buffer.clone();
    t.repaint(&ui, root);
    assert_eq!(t.buffer, before);
    assert!(t.damage.is_empty(), "{:?}", t.damage);
}

#[test]
fn plain_boxes_gaining_a_chunk_inside_kept_subtrees_paint_it() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let wrapper = plain_wrapper(&mut ui, root, GREEN);
    let inner = boxed(
        &mut ui,
        wrapper,
        (fixed(20.0, 10.0), Background(Paint::Solid(RED))),
    );
    boxed(&mut ui, root, (fixed(20.0, 10.0), Opacity(0.5)));

    let mut t = Incremental::new(&ui, root);
    ui.set_props(inner, (Opacity(0.5),));
    t.f.mark(inner, DirtyFlags::PAINT);
    t.repaint(&ui, root);

    assert!(
        t.buffer
            .chunks
            .iter()
            .any(|chunk| chunk.source == FragmentRef::Box(t.f.box_of(inner)))
    );
}

#[test]
fn boxes_losing_their_chunk_inside_plain_subtrees_paint_in_the_chunk_around() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let wrapper = plain_wrapper(&mut ui, root, GREEN);
    let inner = boxed(
        &mut ui,
        wrapper,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    plain_wrapper(&mut ui, root, BLUE);

    let mut t = Incremental::new(&ui, root);
    ui.remove_prop::<Opacity>(inner);
    t.f.mark(inner, DirtyFlags::PAINT);
    t.repaint(&ui, root);

    // And the wrapper, holding no chunk any more, is kept next time.
    t.repaint(&ui, root);
    assert!(t.damage.is_empty(), "{:?}", t.damage);
}

#[test]
fn chunks_appended_inside_plain_subtrees_paint() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let wrapper = plain_wrapper(&mut ui, root, GREEN);
    plain_wrapper(&mut ui, root, BLUE);

    let mut t = Incremental::new(&ui, root);
    boxed(
        &mut ui,
        wrapper,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    t.f.mark(wrapper, DirtyFlags::CHILDREN | DirtyFlags::PAINT);
    t.repaint(&ui, root);
}

#[test]
fn stacking_contexts_inside_kept_subtrees_paint_in_their_order() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let wrapper = plain_wrapper(&mut ui, root, GREEN);
    // Painted behind the root's flow, and over it, out of the wrapper.
    boxed(
        &mut ui,
        wrapper,
        (
            fixed(20.0, 10.0),
            ZIndex(AutoValue::Value(-1)),
            Background(Paint::Solid(RED)),
        ),
    );
    boxed(
        &mut ui,
        wrapper,
        (
            fixed(20.0, 10.0),
            ZIndex(AutoValue::Value(1)),
            Opacity(0.5),
            Background(Paint::Solid(BLUE)),
        ),
    );
    let changed = boxed(
        &mut ui,
        root,
        (
            fixed(20.0, 10.0),
            Opacity(0.5),
            Background(Paint::Solid(RED)),
        ),
    );
    plain_wrapper(&mut ui, root, BLUE);

    let mut t = Incremental::new(&ui, root);
    ui.set_props(changed, (Background(Paint::Solid(GREEN)),));
    t.f.mark(changed, DirtyFlags::PAINT);
    t.repaint(&ui, root);

    let before = t.buffer.clone();
    t.repaint(&ui, root);
    assert_eq!(t.buffer, before);
}

#[test]
fn changes_inside_plain_subtrees_record_their_chunk_again() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, ());
    let wrapper = plain_wrapper(&mut ui, root, GREEN);
    let inner = boxed(
        &mut ui,
        wrapper,
        (fixed(20.0, 10.0), Background(Paint::Solid(RED))),
    );
    plain_wrapper(&mut ui, root, BLUE);

    let mut t = Incremental::new(&ui, root);
    ui.set_props(inner, (Background(Paint::Solid(BLUE)),));
    t.f.mark(inner, DirtyFlags::PAINT);
    let stats = t.repaint(&ui, root);

    assert_eq!(stats.recorded, 1, "{stats:?}");
    assert!(!t.damage.is_empty());
}
