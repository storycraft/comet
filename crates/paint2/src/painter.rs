//! Recording fragments into a [`PaintBuffer`], in paint order.
//!
//! A [`PaintBufferPainter`] walks the fragments with a [`PaintWalker`]. A
//! fragment opening a [`Fragment`](PaintChunkType::Fragment) chunk opens it
//! before drawing itself, and one opening a
//! [`Contents`](PaintChunkType::Contents) chunk opens it after; both close
//! once the walk steps out of the fragment. Everything else draws into the
//! chunk open innermost, cut into a new chunk whenever a nested chunk
//! interrupts it.
//!
//! A stacking context paints out of the subtree of its paint parent: when
//! the walk steps into one, the chunks its ancestors open below the fragment
//! last stepped into are opened again around it.

use comet_layout::fragment::{BoxFragmentKey, FragmentRef, inline::InlineItemKind};
use comet_prepaint::fragment::{paint_parent, part_of_piece};
use kurbo::{Affine, Rect, Vec2};

use crate::{
    Sources,
    buffer::{PaintBuffer, PaintChunk, PaintChunkType, PaintProperties},
    draw::{Canvas, Drawer, GlyphSide, draw_caret},
    resolve::{anchor, location},
    walk::{PaintStep, PaintWalker},
};

/// A chunk open while walking.
#[derive(Debug, Clone)]
struct Scope {
    source: FragmentRef,
    kind: PaintChunkType,
    /// Box whose local coordinates the chunk records in.
    anchor: BoxFragmentKey,
    /// Index of the chunk opening it, the parent of the chunks it holds.
    opener: u32,
    parent: Option<u32>,
    properties: PaintProperties,
}

/// A fragment stepped into, with the chunks it opened.
#[derive(Debug, Clone, Copy)]
struct Entered {
    fragment: FragmentRef,
    scopes: usize,
}

/// The chunks open while walking, and the one being recorded.
#[derive(Debug, Default)]
struct Recorder {
    scopes: Vec<Scope>,
    /// Whether the last chunk of the buffer is still recording.
    recording: bool,
    /// Bounds of what the recording chunk painted.
    bounds: Option<Rect>,
}

impl Recorder {
    fn clear(&mut self) {
        self.scopes.clear();
        self.recording = false;
        self.bounds = None;
    }

    /// Open a chunk of `kind` for `source`, placed at `offset` in the chunk
    /// open innermost, with `properties`.
    fn open(
        &mut self,
        source: FragmentRef,
        kind: PaintChunkType,
        properties: PaintProperties,
        buffer: &mut PaintBuffer,
    ) {
        self.finish(buffer);

        let parent = self.scopes.last().map(|scope| scope.opener);
        self.scopes.push(Scope {
            source,
            kind,
            anchor: anchor(source),
            opener: buffer.chunks.len() as u32,
            parent,
            properties,
        });
        self.begin(buffer);
    }

    /// Close the chunk open innermost.
    fn close(&mut self, buffer: &mut PaintBuffer) {
        self.finish(buffer);
        self.scopes.pop();
    }

    /// Start recording a chunk of the scope open innermost.
    fn begin(&mut self, buffer: &mut PaintBuffer) {
        let Some(scope) = self.scopes.last() else {
            return;
        };

        let start = buffer.ops.commands.len();
        buffer.chunks.push(PaintChunk {
            source: scope.source,
            kind: scope.kind,
            range: start..start,
            bounds: Rect::ZERO,
            properties: scope.properties.clone(),
            parent: scope.parent,
        });
        self.recording = true;
        self.bounds = None;
    }

    /// Stop recording the chunk being recorded, if any.
    fn finish(&mut self, buffer: &mut PaintBuffer) {
        if !std::mem::take(&mut self.recording) {
            return;
        }
        let end = buffer.ops.commands.len();
        if let Some(chunk) = buffer.chunks.last_mut() {
            chunk.range.end = end;
            chunk.bounds = self.bounds.take().unwrap_or(Rect::ZERO);
        }
    }

    /// The canvas of the chunk being recorded, continuing the scope open
    /// innermost in a new chunk if none is.
    fn canvas<'a>(&'a mut self, buffer: &'a mut PaintBuffer) -> Canvas<'a> {
        if !self.recording {
            self.begin(buffer);
        }

        Canvas {
            scene: &mut buffer.ops,
            bounds: &mut self.bounds,
        }
    }

    /// The box the chunk open innermost records in the coordinates of.
    fn anchor(&self) -> Option<BoxFragmentKey> {
        self.scopes.last().map(|scope| scope.anchor)
    }
}

/// Records fragment trees into [`PaintBuffer`]s. Keep it to reuse its
/// buffers across paints.
#[derive(Debug, Default)]
pub struct PaintBufferPainter {
    walker: PaintWalker,
    drawer: Drawer,
    recorder: Recorder,
    entered: Vec<Entered>,
    /// Ancestors whose chunks open again around a stacking context.
    chain: Vec<FragmentRef>,
}

impl PaintBufferPainter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the fragments under the box `root` into `buffer`, replacing
    /// what it held. Records nothing for an invalid scale factor or a
    /// missing root.
    pub fn paint(&mut self, sources: Sources<'_>, root: BoxFragmentKey, buffer: &mut PaintBuffer) {
        buffer.clear();
        self.recorder.clear();
        self.entered.clear();

        let scale_factor = sources.scale_factor;
        if !(scale_factor > 0.0 && scale_factor.is_finite()) {
            return;
        }

        // The walker is taken out so the steps can borrow the painter.
        let mut walker = std::mem::take(&mut self.walker);
        for step in walker.walk(sources.fragments, sources.prepaint, root) {
            match step {
                PaintStep::Enter(fragment) => self.enter(sources, fragment, buffer),
                PaintStep::Leave(fragment) => self.leave(sources, fragment, buffer),
            }
        }
        self.walker = walker;

        self.recorder.finish(buffer);
    }

    /// Step into `fragment`: open the chunks around it, draw it, and open
    /// the chunk of its contents.
    fn enter(&mut self, sources: Sources<'_>, fragment: FragmentRef, buffer: &mut PaintBuffer) {
        let mut scopes = self.reopen(sources, fragment, buffer);

        // The root always opens a chunk, holding the others.
        if sources.opens_fragment(fragment) || self.recorder.scopes.is_empty() {
            self.open(sources, fragment, PaintChunkType::Fragment, buffer);
            scopes += 1;
        }

        self.draw(sources, fragment, buffer);

        if sources.opens_contents(fragment) {
            self.open(sources, fragment, PaintChunkType::Contents, buffer);
            scopes += 1;
        }

        self.entered.push(Entered { fragment, scopes });
    }

    /// Step out of `fragment`: draw the selection and caret over the inline
    /// layout it owns, then close the chunks it opened.
    fn leave(&mut self, sources: Sources<'_>, fragment: FragmentRef, buffer: &mut PaintBuffer) {
        if let FragmentRef::Box(owner) = fragment
            && sources.fragments.inline_layout(owner).is_some()
        {
            let transform = self.place(sources, owner);
            let mut canvas = self.recorder.canvas(buffer);
            self.drawer
                .draw_selection(sources, &mut canvas, owner, transform);
            draw_caret(sources, &mut canvas, owner, transform);
        }

        let scopes = match self.entered.pop() {
            Some(entered) if entered.fragment == fragment => entered.scopes,
            _ => 0,
        };
        for _ in 0..scopes {
            self.recorder.close(buffer);
        }
    }

    /// Open again the chunks the ancestors of `fragment` open, below the
    /// fragment last stepped into, when it paints out of their subtree as a
    /// stacking context. Returns how many were opened.
    fn reopen(
        &mut self,
        sources: Sources<'_>,
        fragment: FragmentRef,
        buffer: &mut PaintBuffer,
    ) -> usize {
        let Some(top) = self.entered.last().map(|entered| entered.fragment) else {
            return 0;
        };

        self.chain.clear();
        let mut next = paint_parent(sources.fragments, fragment);
        loop {
            match next {
                Some(ancestor) if ancestor == top => break,
                Some(ancestor) => {
                    self.chain.push(ancestor);
                    next = paint_parent(sources.fragments, ancestor);
                }
                // Not under the fragment last stepped into: nothing to reopen.
                None => return 0,
            }
        }

        let mut opened = 0;
        for index in (0..self.chain.len()).rev() {
            let ancestor = self.chain[index];
            if sources.opens_fragment(ancestor) {
                self.open(sources, ancestor, PaintChunkType::Fragment, buffer);
                opened += 1;
            }
            if sources.opens_contents(ancestor) {
                self.open(sources, ancestor, PaintChunkType::Contents, buffer);
                opened += 1;
            }
        }

        opened
    }

    /// Open a chunk of `kind` for `source`, inside the chunk open innermost.
    fn open(
        &mut self,
        sources: Sources<'_>,
        source: FragmentRef,
        kind: PaintChunkType,
        buffer: &mut PaintBuffer,
    ) {
        let offset = offset(sources, anchor(source), self.recorder.anchor());
        let properties = sources.resolve(source, kind, offset);

        self.recorder.open(source, kind, properties, buffer);
    }

    /// The transform placing the box `key` in the chunk open innermost.
    fn place(&self, sources: Sources<'_>, key: BoxFragmentKey) -> Affine {
        Affine::translate(offset(sources, key, self.recorder.anchor()))
    }

    /// Draw what `fragment` paints behind its children: the background,
    /// border and outline of a box or of the inline part box of a piece, or
    /// the glyphs of a glyph run.
    fn draw(&mut self, sources: Sources<'_>, fragment: FragmentRef, buffer: &mut PaintBuffer) {
        let fragments = sources.fragments;

        match fragment {
            FragmentRef::Box(key) => {
                let Some(box_fragment) = fragments.get(key) else {
                    return;
                };
                let transform = self.place(sources, key);
                let mut canvas = self.recorder.canvas(buffer);
                self.drawer
                    .draw_box_fragment(sources, &mut canvas, key, box_fragment, transform);
            }
            FragmentRef::Inline { owner, index } => {
                let Some(item) = fragments
                    .inline_layout(owner)
                    .and_then(|inline| inline.items.get(index as usize))
                else {
                    return;
                };

                match item.kind {
                    InlineItemKind::Run { line, run } => {
                        let transform = self.place(sources, owner);
                        let mut canvas = self.recorder.canvas(buffer);
                        self.drawer.draw_glyph_run(
                            sources,
                            &mut canvas,
                            owner,
                            item,
                            (line as usize, run as usize),
                            GlyphSide::Unselected,
                            transform,
                        );
                    }
                    InlineItemKind::Box { .. } => {
                        // A piece of an inline element paints its inline
                        // part box under its items.
                        let Some((part, part_fragment)) = part_of_piece(fragments, fragment)
                            .and_then(|part| Some((part, fragments.get(part)?)))
                        else {
                            return;
                        };
                        let transform = self.place(sources, part);
                        let mut canvas = self.recorder.canvas(buffer);
                        self.drawer.draw_box_fragment(
                            sources,
                            &mut canvas,
                            part,
                            part_fragment,
                            transform,
                        );
                    }
                    InlineItemKind::Line { .. } => {}
                }
            }
        }
    }
}

/// The location of the box `key` in the local coordinates of the box
/// `anchor`, one of its ancestors, or in the coordinates its root is placed
/// in without one.
fn offset(sources: Sources<'_>, key: BoxFragmentKey, anchor: Option<BoxFragmentKey>) -> Vec2 {
    let fragments = sources.fragments;
    let mut offset = Vec2::ZERO;
    let mut next = Some(key);

    while let Some(key) = next {
        if Some(key) == anchor {
            break;
        }
        offset += location(fragments, key);
        next = fragments.boxes.parent(key);
    }

    offset
}
