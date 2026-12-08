//! Hit testing painted buffers, ported from the hit tests of comet-layer.

mod common;

use comet_damage::region::DamageRegion;
use comet_layout::fragment::FragmentRef;
use comet_paint2::{buffer::PaintBuffer, painter::PaintBufferPainter, style::Opacity};
use comet_tree::{
    node::{Node, NodeKey},
    ui::Ui,
};
use kurbo::{Rect, Vec2};

use common::*;

impl Fixture {
    /// Record the whole tree into a buffer.
    fn record(&self, ui: &Ui) -> PaintBuffer {
        let mut buffer = PaintBuffer::new();
        PaintBufferPainter::new().paint(
            self.sources(ui, 1.0),
            &self.dirty,
            self.root.unwrap(),
            &mut buffer,
            &mut DamageRegion::<8>::new(),
        );
        buffer
    }
}

fn boxed(ui: &mut Ui, parent: NodeKey, props: impl comet_tree::style::StyleProps) -> NodeKey {
    let node = ui.create(Node::Box, props);
    ui.append(parent, node);
    node
}

#[test]
fn chunks_record_the_fragments_they_draw_even_without_painting_them() {
    let mut ui = Ui::new();
    let root = ui.create(Node::Box, (padding(5.0),));
    let empty = boxed(&mut ui, root, (fixed(20.0, 10.0),));
    let group = boxed(
        &mut ui,
        root,
        (fixed(30.0, 30.0), padding(4.0), Opacity(0.5)),
    );
    let inner = boxed(&mut ui, group, (fixed(10.0, 10.0),));

    let mut f = Fixture::default();
    f.build(&ui, root);
    let buffer = f.record(&ui);

    let records = |index: usize| -> Vec<(FragmentRef, Vec2)> {
        buffer.hits[buffer.chunks[index].hits.clone()]
            .iter()
            .map(|record| (record.fragment, record.offset))
            .collect()
    };
    let at = |node| FragmentRef::Box(f.box_of(node));

    // The root chunk holds the root and the box drawing nothing; the group's
    // chunk records in the group's coordinates.
    assert_eq!(
        records(0),
        [(at(root), Vec2::ZERO), (at(empty), Vec2::new(5.0, 5.0)),]
    );
    assert_eq!(buffer.chunks[0].bounds, Rect::ZERO);
    assert_eq!(
        buffer.chunks[0].hit_bounds,
        Rect::new(0.0, 0.0, 120.0, 50.0)
    );
    assert_eq!(
        records(1),
        [(at(group), Vec2::ZERO), (at(inner), Vec2::new(4.0, 4.0))]
    );
    assert_eq!(buffer.chunks[1].hit_bounds, Rect::new(0.0, 0.0, 30.0, 30.0));
}
