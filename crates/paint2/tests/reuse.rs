//! Painting again after changes, reusing the chunks that did not change.

mod common;

use comet_layout::fragment::FragmentRef;
use comet_paint2::{
    buffer::PaintBuffer,
    painter::{PaintBufferPainter, PaintStats},
    style::{Opacity, ScrollLeft, ScrollTop},
};
use comet_prelayout::dirty::DirtyFlags;
use comet_prepaint::style::{Background, Paint};
use comet_tree::{
    node::{Node, NodeKey},
    ui::Ui,
};
use kurbo::{Affine, Vec2};

use common::*;

/// A fixture painted incrementally by one painter into one buffer.
#[derive(Default)]
struct Incremental {
    f: Fixture,
    painter: PaintBufferPainter,
    buffer: PaintBuffer,
}

impl Incremental {
    /// Build `node` and paint it from scratch.
    fn new(ui: &Ui, node: NodeKey) -> Self {
        let mut this = Self::default();
        this.f.update(ui, node);
        this.paint(ui);
        this
    }

    /// Paint the fixture as it is, then clear its flags.
    fn paint(&mut self, ui: &Ui) -> PaintStats {
        self.painter.paint(
            self.f.sources(ui, 1.0),
            &self.f.dirty,
            self.f.root.unwrap(),
            &mut self.buffer,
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

    // The root holds a changed item, so it records again with the second
    // box; the first box's chunk moves over.
    assert_eq!(
        stats,
        PaintStats {
            recorded: 2,
            reused: 1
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
