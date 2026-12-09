//! Recording fragments into a [`PaintBuffer`], in paint order, reusing what
//! did not change since the last paint.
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
//!
//! # Reuse
//!
//! Chunks are matched with those of the last paint by their source, type
//! and the number of chunks of both recorded before them. Only items marked
//! [`DirtyFlags::PAINT`] changed:
//!
//! - A chunk records its commands again when a fragment it draws itself,
//!   not through a nested chunk, belongs to a marked item, or the chunk a
//!   marked fragment draws in changed. Otherwise its commands and bounds
//!   are moved over from its match. Marked items are found along the items
//!   whose descendants are marked.
//! - A chunk resolves its properties again when its source's item or an
//!   item below changed, or one of the boxes placing it in its parent.
//!   Otherwise they are copied from its match.

use std::collections::{HashMap, HashSet};

use comet_damage::DamageRegion;
use comet_layout::fragment::{BoxFragmentKey, FragmentRef, inline::InlineItemKind};
use comet_prelayout::{
    dirty::{DirtyFlags, DirtyMap},
    input::LayoutInputKey,
};
use comet_prepaint::fragment::{BoxRole, paint_parent, part_of_piece};
use kurbo::{Affine, Rect, Vec2};

use crate::{
    Sources,
    buffer::{HitRecord, PaintBuffer, PaintChunk, PaintChunkType, PaintProperties},
    damage::{backdrop_rect, damage_rect, scene_rects},
    draw::{Canvas, Drawer, GlyphSide, draw_caret},
    resolve::{anchor, local_rect, location, offset},
    walk::{PaintStep, PaintWalker},
};

/// What matches a chunk with one of the last paint: its source, type, and
/// the number of chunks of both recorded before it.
type ChunkKey = (FragmentRef, PaintChunkType, u32);

/// How many chunks the last paint recorded and reused.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaintStats {
    /// Chunks whose commands were recorded.
    pub recorded: usize,
    /// Chunks whose commands were moved over from the last paint.
    pub reused: usize,
}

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
    /// Whether nothing its chunks draw changed, so their commands can be
    /// moved over from the last paint.
    clean: bool,
}

/// A fragment stepped into, with the chunks it opened.
#[derive(Debug, Clone, Copy)]
struct Entered {
    fragment: FragmentRef,
    scopes: usize,
}

/// The chunks open while walking, the one being recorded, and the chunks
/// of the last paint they match.
#[derive(Debug, Default)]
struct Recorder {
    scopes: Vec<Scope>,
    /// Whether the last chunk of the buffer is still recording.
    recording: bool,
    /// Whether the chunk recording reuses commands of the last paint, so
    /// nothing draws into it.
    reusing: bool,
    /// Bounds of what the recording chunk painted.
    bounds: Option<Rect>,
    /// Bounds of the areas hitting what the recording chunk drew.
    hit_bounds: Option<Rect>,
    /// Chunks recorded so far of each source and type.
    segments: HashMap<(FragmentRef, PaintChunkType), u32>,
    /// What the last paint recorded.
    previous: PaintBuffer,
    /// Chunks of [`Self::previous`] by their key.
    old: HashMap<ChunkKey, u32>,
    /// For each chunk recorded, the index of its match in
    /// [`Self::previous`], and whether it reused its commands.
    matches: Vec<(Option<u32>, bool)>,
    stats: PaintStats,
}

impl Recorder {
    /// Keep `buffer`'s chunks as the last paint when `reuse`, and clear it.
    fn start(&mut self, buffer: &mut PaintBuffer, reuse: bool) {
        self.scopes.clear();
        self.recording = false;
        self.reusing = false;
        self.bounds = None;
        self.hit_bounds = None;
        self.segments.clear();
        self.stats = PaintStats::default();
        self.old.clear();
        self.matches.clear();

        std::mem::swap(&mut self.previous, buffer);
        buffer.clear();
        if !reuse {
            self.previous.clear();
            return;
        }

        let mut segments = HashMap::new();
        for (index, chunk) in self.previous.chunks.iter().enumerate() {
            let segment = segments.entry((chunk.source, chunk.kind)).or_insert(0);
            self.old
                .insert((chunk.source, chunk.kind, *segment), index as u32);
            *segment += 1;
        }
    }

    /// The chunk of the last paint that the next chunk of `source` and
    /// `kind` matches.
    fn matching(&self, source: FragmentRef, kind: PaintChunkType) -> Option<&PaintChunk> {
        self.previous
            .chunks
            .get(self.matching_index(source, kind)? as usize)
    }

    /// Index of [`Self::matching`] in the last paint.
    fn matching_index(&self, source: FragmentRef, kind: PaintChunkType) -> Option<u32> {
        let segment = self.segments.get(&(source, kind)).copied().unwrap_or(0);

        self.old.get(&(source, kind, segment)).copied()
    }

    /// Open a chunk of `kind` for `source` inside the chunk open innermost,
    /// with the properties of its match when `same` and it has one, else
    /// with `resolve`d ones. Its commands are reused when `clean`.
    fn open(
        &mut self,
        source: FragmentRef,
        kind: PaintChunkType,
        same: bool,
        clean: bool,
        resolve: impl FnOnce() -> PaintProperties,
        buffer: &mut PaintBuffer,
    ) {
        self.finish(buffer);

        let properties = match self.matching(source, kind) {
            Some(old) if same => old.properties.clone(),
            _ => resolve(),
        };
        let parent = self.scopes.last().map(|scope| scope.opener);
        self.scopes.push(Scope {
            source,
            kind,
            anchor: anchor(source),
            opener: buffer.chunks.len() as u32,
            parent,
            properties,
            clean,
        });
        self.begin(buffer);
    }

    /// Close the chunk open innermost.
    fn close(&mut self, buffer: &mut PaintBuffer) {
        self.finish(buffer);
        self.scopes.pop();
    }

    /// Start a chunk of the scope open innermost, moving the commands of its
    /// match over when nothing it draws changed.
    fn begin(&mut self, buffer: &mut PaintBuffer) {
        let Some(scope) = self.scopes.last() else {
            return;
        };

        let start = buffer.ops.commands.len();
        let hits = buffer.hits.len();
        let mut chunk = PaintChunk {
            source: scope.source,
            kind: scope.kind,
            range: start..start,
            bounds: Rect::ZERO,
            properties: scope.properties.clone(),
            hits: hits..hits,
            hit_bounds: Rect::ZERO,
            parent: scope.parent,
        };

        let matched = self.matching_index(scope.source, scope.kind);
        let old = scope
            .clean
            .then(|| self.matching(scope.source, scope.kind))
            .flatten()
            .map(|old| {
                (
                    old.range.clone(),
                    old.bounds,
                    old.hits.clone(),
                    old.hit_bounds,
                )
            });
        self.reusing = old.is_some();
        self.matches.push((matched, self.reusing));
        if let Some((range, bounds, hits, hit_bounds)) = old {
            chunk.bounds = bounds;
            chunk.hit_bounds = hit_bounds;
            buffer.hits.extend_from_slice(&self.previous.hits[hits]);
            buffer
                .ops
                .commands
                .extend(self.previous.ops.commands[range].iter_mut().map(|command| {
                    std::mem::replace(command, anyrender::recording::RenderCommand::PopLayer)
                }));
            self.stats.reused += 1;
        } else {
            self.stats.recorded += 1;
        }

        let segment = self.segments.entry((chunk.source, chunk.kind)).or_insert(0);
        if *segment == 0 {
            buffer
                .openers
                .insert((chunk.source, chunk.kind), buffer.chunks.len() as u32);
        }
        *segment += 1;
        buffer.chunks.push(chunk);
        self.recording = true;
        self.bounds = None;
        self.hit_bounds = None;
    }

    /// Stop recording the chunk being recorded, if any.
    fn finish(&mut self, buffer: &mut PaintBuffer) {
        if !std::mem::take(&mut self.recording) {
            return;
        }
        let end = buffer.ops.commands.len();
        let reused = std::mem::take(&mut self.reusing);
        let bounds = self.bounds.take();
        let hit_bounds = self.hit_bounds.take();
        if let Some(chunk) = buffer.chunks.last_mut() {
            chunk.range.end = end;
            chunk.hits.end = buffer.hits.len();
            if !reused {
                chunk.bounds = bounds.unwrap_or(Rect::ZERO);
                chunk.hit_bounds = hit_bounds.unwrap_or(Rect::ZERO);
            }
        }
    }

    /// Record that the chunk being recorded draws a fragment hit in `area`,
    /// in its local coordinates, continuing the scope open innermost in a
    /// new chunk if none is. Nothing is recorded while the chunk reuses the
    /// records of the last paint.
    fn hit(&mut self, buffer: &mut PaintBuffer, record: HitRecord, area: Rect) {
        if !self.recording {
            self.begin(buffer);
        }
        if self.reusing {
            return;
        }

        buffer.hits.push(record);
        self.hit_bounds = Some(self.hit_bounds.map_or(area, |bounds| bounds.union(area)));
    }

    /// The canvas of the chunk being recorded, continuing the scope open
    /// innermost in a new chunk if none is. `None` while the chunk reuses
    /// the commands of the last paint.
    fn canvas<'a>(&'a mut self, buffer: &'a mut PaintBuffer) -> Option<Canvas<'a>> {
        if !self.recording {
            self.begin(buffer);
        }
        if self.reusing {
            return None;
        }

        Some(Canvas {
            scene: &mut buffer.ops,
            bounds: &mut self.bounds,
        })
    }

    /// The box the chunk open innermost records in the coordinates of.
    fn anchor(&self) -> Option<BoxFragmentKey> {
        self.scopes.last().map(|scope| scope.anchor)
    }
}

/// Records fragment trees into [`PaintBuffer`]s, reusing what did not
/// change. Keep it, and the buffer it painted, to paint again
/// incrementally.
#[derive(Debug, Default)]
pub struct PaintBufferPainter {
    walker: PaintWalker,
    drawer: Drawer,
    recorder: Recorder,
    entered: Vec<Entered>,
    /// Ancestors whose chunks open again around a stacking context.
    chain: Vec<FragmentRef>,
    /// The root and scale factor of the last paint, which chunks are only
    /// reused with.
    last: Option<(BoxFragmentKey, f64)>,
    /// Chunks whose commands may have changed since the last paint, by
    /// source and type.
    stale: HashSet<(FragmentRef, PaintChunkType)>,
    /// Items left to visit for [`Self::stale`].
    items: Vec<LayoutInputKey>,
    damage: DamageScratch,
}

/// Buffers for marking damage.
#[derive(Debug, Default)]
struct DamageScratch {
    /// Scene areas of the chunks of the last paint.
    old_rects: Vec<Option<Rect>>,
    /// Scene areas of the chunks recorded.
    new_rects: Vec<Option<Rect>>,
    /// Whether each chunk of the last paint was matched.
    matched: Vec<bool>,
    /// Whether each chunk recorded paints with other properties, its own or
    /// its ancestors'.
    changed: Vec<bool>,
}

impl PaintBufferPainter {
    pub fn new() -> Self {
        Self::default()
    }

    /// How many chunks the last paint recorded and reused.
    pub fn stats(&self) -> PaintStats {
        self.recorder.stats
    }

    /// Record the fragments under the box `root` into `buffer`, reusing the
    /// chunks it holds from the last paint of this painter where `dirty`
    /// marks nothing they paint with [`DirtyFlags::PAINT`]. Records nothing
    /// for an invalid scale factor.
    ///
    /// Adds the scene area that paints differently since the last paint to
    /// `damage`, in physical pixels: scaled by the scale factor of `sources`
    /// and grown out to whole pixels. All of it without a last paint of the same root at the same scale factor.
    ///
    /// `dirty` is only read: clear it once every step consumed it.
    pub fn paint<const N: usize>(
        &mut self,
        sources: Sources<'_>,
        dirty: &DirtyMap,
        root: BoxFragmentKey,
        buffer: &mut PaintBuffer,
        damage: &mut DamageRegion<N>,
    ) {
        let scale_factor = sources.scale_factor;
        let reuse = self.last == Some((root, scale_factor));
        self.recorder.start(buffer, reuse);
        self.entered.clear();
        self.last = None;
        if !reuse {
            damage.add_full();
        }

        if !(scale_factor > 0.0 && scale_factor.is_finite()) {
            return;
        }
        self.last = Some((root, scale_factor));

        let painting = Painting {
            sources,
            dirty,
            root,
        };
        self.stale.clear();
        if reuse {
            self.collect_stale(painting);
        }

        // The walker is taken out so the steps can borrow the painter.
        let mut walker = std::mem::take(&mut self.walker);
        // The stacking contexts found by the last walk are reused with its
        // chunks.
        let mut walk = if reuse {
            walker.walk_reusing(sources.ui, sources.inputs, sources.fragments, dirty, root)
        } else {
            walker.walk(sources.ui, sources.inputs, sources.fragments, root)
        };
        while let Some(step) = walk.next() {
            match step {
                PaintStep::Enter(fragment) => {
                    if self.enter(painting, fragment, buffer) {
                        walk.skip_children();
                    }
                }
                PaintStep::Leave(fragment) => self.leave(painting, fragment, buffer),
            }
        }
        self.walker = walker;

        self.recorder.finish(buffer);
        if reuse {
            self.mark_damage(buffer, scale_factor, damage);
        }
    }

    /// Find the chunks whose commands may have changed: those that the
    /// fragments of the items marked [`DirtyFlags::PAINT`] draw in, found
    /// along the items with marked descendants.
    ///
    /// A marked fragment starting or stopping to open chunks moves what it
    /// draws between chunks, so the chunk it drew in stales too. A marked
    /// box opening a [`Contents`](PaintChunkType::Contents) chunk stales it
    /// when its children changed, or when it draws the selection and caret
    /// of its inline layout there.
    fn collect_stale(&mut self, painting: Painting<'_>) {
        let Painting { sources, dirty, .. } = painting;
        let Some(root_item) = sources.fragments.get(painting.root).map(|root| root.source) else {
            return;
        };

        self.items.clear();
        self.items.push(root_item);

        while let Some(item) = self.items.pop() {
            let entry = dirty.entry(item);

            if entry.flags.contains(DirtyFlags::PAINT) {
                for fragment in sources.fragments.fragments(sources.inputs, item) {
                    self.stale.insert(painting.holder(fragment));

                    let fragment_opened =
                        self.recorder
                            .old
                            .contains_key(&(fragment, PaintChunkType::Fragment, 0));
                    let contents_opened =
                        self.recorder
                            .old
                            .contains_key(&(fragment, PaintChunkType::Contents, 0));
                    let opens_contents = sources.opens_contents(fragment);
                    if fragment_opened != sources.opens_fragment(fragment)
                        || contents_opened != opens_contents
                    {
                        self.stale.insert((fragment, PaintChunkType::Fragment));
                        self.stale.insert(painting.enclosing(fragment));
                    }

                    if let FragmentRef::Box(key) = fragment
                        && opens_contents
                        && (entry.flags.contains(DirtyFlags::CHILDREN)
                            || sources.fragments.inline_layout(key).is_some())
                    {
                        self.stale.insert((fragment, PaintChunkType::Contents));
                    }
                }
            }

            if entry.child_bits.contains(DirtyFlags::PAINT) {
                self.items.extend(sources.inputs.items.children(item));
            }
        }
    }

    /// Add to `damage` where `buffer` paints differently from the last
    /// paint: chunks added or removed, recorded to different commands,
    /// painting with different properties or inside chunks that do, and
    /// painting in a different order. Backdrop filters reading from damaged
    /// areas are damaged too.
    fn mark_damage<const N: usize>(
        &mut self,
        buffer: &PaintBuffer,
        scale_factor: f64,
        damage: &mut DamageRegion<N>,
    ) {
        let recorder = &self.recorder;
        let previous = &recorder.previous;
        let scratch = &mut self.damage;

        scene_rects(&previous.chunks, &mut scratch.old_rects);
        scene_rects(&buffer.chunks, &mut scratch.new_rects);
        scratch.matched.clear();
        scratch.matched.resize(previous.chunks.len(), false);
        scratch.changed.clear();

        let mut add = |rect: Option<Rect>| {
            if let Some(rect) = rect {
                match damage_rect(rect.scale_from_origin(scale_factor)) {
                    Some(rect) => damage.add(rect),
                    None => damage.add_full(),
                }
            }
        };
        let mut last = None;

        for (index, chunk) in buffer.chunks.iter().enumerate() {
            let new_rect = scratch.new_rects[index];
            let parent_changed = chunk
                .parent
                .is_some_and(|parent| scratch.changed[parent as usize]);
            let (Some(old_index), reused) = recorder.matches[index] else {
                scratch.changed.push(true);
                add(new_rect);
                continue;
            };

            let old_index = old_index as usize;
            let old = &previous.chunks[old_index];
            scratch.matched[old_index] = true;

            let changed = parent_changed || old.properties != chunk.properties;
            scratch.changed.push(changed);

            let reordered = last.is_some_and(|last| old_index < last);
            last = Some(last.map_or(old_index, |last: usize| last.max(old_index)));

            let recorded_differently = !reused
                && (old.bounds != chunk.bounds
                    || previous.ops.commands[old.range.clone()]
                        != buffer.ops.commands[chunk.range.clone()]);

            if changed || reordered || recorded_differently {
                add(scratch.old_rects[old_index]);
                add(new_rect);
            }
        }

        for (index, matched) in scratch.matched.iter().enumerate() {
            if !matched {
                add(scratch.old_rects[index]);
            }
        }

        // What is painted behind a backdrop filter shows through it.
        for index in 0..buffer.chunks.len() {
            let Some(rect) = backdrop_rect(&buffer.chunks, index) else {
                continue;
            };

            match damage_rect(rect.scale_from_origin(scale_factor)) {
                Some(rect) if damage.intersects(rect) => damage.add(rect),
                Some(_) => {}
                // Unbounded, so it reads from any damage.
                None if !damage.is_empty() => damage.add_full(),
                None => {}
            }
        }
    }

    /// Step into `fragment`: open the chunks around it, draw it, and open
    /// the chunk of its contents.
    ///
    /// Returns whether the walk skips its children, which [`Self::kept`]
    /// decides.
    fn enter(
        &mut self,
        painting: Painting<'_>,
        fragment: FragmentRef,
        buffer: &mut PaintBuffer,
    ) -> bool {
        let sources = painting.sources;
        let mut scopes = self.reopen(painting, fragment, buffer);

        if self.kept(painting, fragment) {
            self.entered.push(Entered { fragment, scopes });
            return true;
        }

        // The root always opens a chunk, holding the others.
        if sources.opens_fragment(fragment) || self.recorder.scopes.is_empty() {
            self.open(painting, fragment, PaintChunkType::Fragment, buffer);
            scopes += 1;
        }

        self.draw(sources, fragment, buffer);

        if sources.opens_contents(fragment) {
            self.open(painting, fragment, PaintChunkType::Contents, buffer);
            scopes += 1;
        }

        self.entered.push(Entered { fragment, scopes });
        false
    }

    /// Whether everything `fragment` and its children draw is already moved
    /// over with the chunk being recorded.
    fn kept(&self, painting: Painting<'_>, fragment: FragmentRef) -> bool {
        let recorder = &self.recorder;
        if !(recorder.recording && recorder.reusing) {
            return false;
        }

        let Some(scope) = recorder.scopes.last() else {
            return false;
        };
        if painting.changed(scope.source).1 {
            return false;
        }

        // The chunk being recorded is the last one, with the last match.
        let Some(&(Some(index), true)) = recorder.matches.last() else {
            return false;
        };
        let Some(next) = recorder.previous.chunks.get(index as usize + 1) else {
            return true;
        };
        // One opened inside the fragment would be nested in the chunk being
        // recorded, its parent the first chunk of the scope.
        let opener = recorder
            .matches
            .get(scope.opener as usize)
            .and_then(|&(opener, _)| opener);
        next.parent != opener || !painting.holds(fragment, next.source)
    }

    /// Step out of `fragment`: draw the selection and caret over the inline
    /// layout it owns, then close the chunks it opened.
    fn leave(&mut self, painting: Painting<'_>, fragment: FragmentRef, buffer: &mut PaintBuffer) {
        let sources = painting.sources;
        if let FragmentRef::Box(owner) = fragment
            && sources.fragments.inline_layout(owner).is_some()
        {
            let transform = self.place(sources, owner);
            if let Some(mut canvas) = self.recorder.canvas(buffer) {
                self.drawer
                    .draw_selection(sources, &mut canvas, owner, transform);
                draw_caret(sources, &mut canvas, owner, transform);
            }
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
        painting: Painting<'_>,
        fragment: FragmentRef,
        buffer: &mut PaintBuffer,
    ) -> usize {
        let sources = painting.sources;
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
                self.open(painting, ancestor, PaintChunkType::Fragment, buffer);
                opened += 1;
            }
            if sources.opens_contents(ancestor) {
                self.open(painting, ancestor, PaintChunkType::Contents, buffer);
                opened += 1;
            }
        }

        opened
    }

    /// Open a chunk of `kind` for `source`, inside the chunk open innermost.
    fn open(
        &mut self,
        painting: Painting<'_>,
        source: FragmentRef,
        kind: PaintChunkType,
        buffer: &mut PaintBuffer,
    ) {
        let sources = painting.sources;
        let (offset, moved) = painting.offset(anchor(source), self.recorder.anchor());
        let (own, below) = painting.changed(source);
        let clean = !self.stale.contains(&(source, kind));
        let same = !own && !below && !moved;

        self.recorder.open(
            source,
            kind,
            same,
            clean,
            || sources.resolve(source, kind, offset),
            buffer,
        );
    }

    /// The transform placing the box `key` in the chunk open innermost.
    fn place(&self, sources: Sources<'_>, key: BoxFragmentKey) -> Affine {
        Affine::translate(offset(sources.fragments, key, self.recorder.anchor()))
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
                if BoxRole::of(box_fragment).is_principal() {
                    let offset = transform.translation();
                    self.recorder.hit(
                        buffer,
                        HitRecord {
                            fragment,
                            offset,
                            origin: offset,
                        },
                        local_rect(&box_fragment.layout.geometry) + offset,
                    );
                }
                if let Some(mut canvas) = self.recorder.canvas(buffer) {
                    self.drawer.draw_box_fragment(
                        sources,
                        &mut canvas,
                        key,
                        box_fragment,
                        transform,
                    );
                }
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
                        let origin = transform.translation();
                        self.recorder.hit(
                            buffer,
                            HitRecord {
                                fragment,
                                offset: origin,
                                origin,
                            },
                            item_rect(&item.geometry) + origin,
                        );
                        if let Some(mut canvas) = self.recorder.canvas(buffer) {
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
                        let offset = transform.translation();
                        self.recorder.hit(
                            buffer,
                            HitRecord {
                                fragment,
                                offset,
                                origin: self.place(sources, owner).translation(),
                            },
                            local_rect(&part_fragment.layout.geometry) + offset,
                        );
                        if let Some(mut canvas) = self.recorder.canvas(buffer) {
                            self.drawer.draw_box_fragment(
                                sources,
                                &mut canvas,
                                part,
                                part_fragment,
                                transform,
                            );
                        }
                    }
                    InlineItemKind::Line { .. } => {}
                }
            }
        }
    }
}

/// What a paint reads from, with the changes since the last one.
#[derive(Clone, Copy)]
struct Painting<'a> {
    sources: Sources<'a>,
    dirty: &'a DirtyMap,
    /// The box painted from, which always opens a chunk.
    root: BoxFragmentKey,
}

impl Painting<'_> {
    /// The chunk `fragment` draws itself in: its own
    /// [`Fragment`](PaintChunkType::Fragment) chunk if it opens one, else
    /// the chunk of its nearest ancestor holding it.
    fn holder(&self, fragment: FragmentRef) -> (FragmentRef, PaintChunkType) {
        if fragment == FragmentRef::Box(self.root) || self.sources.opens_fragment(fragment) {
            return (fragment, PaintChunkType::Fragment);
        }

        self.enclosing(fragment)
    }

    /// The chunk holding the descendants of the nearest paint ancestor of
    /// `fragment` opening one: its [`Contents`](PaintChunkType::Contents)
    /// chunk, else its [`Fragment`](PaintChunkType::Fragment) chunk.
    fn enclosing(&self, fragment: FragmentRef) -> (FragmentRef, PaintChunkType) {
        let root = FragmentRef::Box(self.root);
        let mut next = paint_parent(self.sources.fragments, fragment);

        while let Some(ancestor) = next {
            if self.sources.opens_contents(ancestor) {
                return (ancestor, PaintChunkType::Contents);
            }
            if ancestor == root || self.sources.opens_fragment(ancestor) {
                return (ancestor, PaintChunkType::Fragment);
            }
            next = paint_parent(self.sources.fragments, ancestor);
        }

        (root, PaintChunkType::Fragment)
    }

    /// Whether `fragment` is `ancestor` or one of its paint descendants.
    fn holds(&self, ancestor: FragmentRef, fragment: FragmentRef) -> bool {
        let fragments = self.sources.fragments;
        let mut next = Some(fragment);

        while let Some(fragment) = next {
            if fragment == ancestor {
                return true;
            }
            next = paint_parent(fragments, fragment);
        }

        false
    }

    /// Whether the item of `source` changed, and whether an item below it
    /// did.
    fn changed(&self, source: FragmentRef) -> (bool, bool) {
        let Some(item) = source_item(self.sources, source) else {
            return (true, true);
        };
        let entry = self.dirty.entry(item);

        (
            entry.flags.contains(DirtyFlags::PAINT),
            entry.child_bits.contains(DirtyFlags::PAINT),
        )
    }

    /// The location of the box `key` in the local coordinates of `anchor`,
    /// as [`offset`], and whether a box placing it there changed: `key` or
    /// one of its ancestors below `anchor`.
    fn offset(&self, key: BoxFragmentKey, anchor: Option<BoxFragmentKey>) -> (Vec2, bool) {
        let fragments = self.sources.fragments;
        let mut offset = Vec2::ZERO;
        let mut moved = false;
        let mut next = Some(key);

        while let Some(key) = next {
            if Some(key) == anchor {
                break;
            }
            offset += location(fragments, key);
            moved |= fragments.get(key).is_none_or(|fragment| {
                self.dirty
                    .entry(fragment.source)
                    .flags
                    .contains(DirtyFlags::PAINT)
            });
            next = fragments.boxes.parent(key);
        }

        (offset, moved)
    }
}

/// The item a fragment paints.
fn source_item(sources: Sources<'_>, fragment: FragmentRef) -> Option<LayoutInputKey> {
    match fragment {
        FragmentRef::Box(key) => Some(sources.fragments.get(key)?.source),
        FragmentRef::Inline { owner, index } => Some(
            sources
                .fragments
                .inline_layout(owner)?
                .items
                .get(index as usize)?
                .source,
        ),
    }
}

/// The border box of an inline item, in the local coordinates of the box
/// owning its inline layout.
fn item_rect(geometry: &comet_layout::fragment::FragmentGeometry) -> Rect {
    let location = Vec2::new(geometry.location.x, geometry.location.y);

    local_rect(geometry) + location
}
