//! Hit testing a [`PaintBuffer`], finding the fragment painted on top under
//! a point.
//!
//! Chunks are in paint order, so walking them backwards, and the
//! [records](crate::buffer::HitRecord) of each chunk backwards, finds the
//! fragment painted last under the point first: a fragment draws itself
//! before its children, so they are tested before it.
//!
//! [`PaintHitTester::cursor`] walks the path to that fragment, from the
//! root down through its [paint parents](paint_parent), with the point in
//! the local coordinates of each fragment on it, such as for dispatching an
//! event through it.

use comet_layout::fragment::{FragmentRef, tree::FragmentTree};
use comet_prepaint::{
    fragment::{paint_parent, part_of_piece},
    tree::PrepaintTree,
};
use kurbo::{Point, Rect, Shape, Vec2};

use crate::{
    buffer::{HitRecord, PaintBuffer, PaintChunk, PaintChunkType},
    resolve::{anchor, offset},
};

/// The fragment found under a point by [`PaintHitTester::hit`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitTestResult {
    /// The fragment hit: a box, or an inline item, such as a glyph run or a
    /// piece of an inline element.
    pub fragment: FragmentRef,
    /// The point in the local coordinates of [`Self::fragment`]: those of
    /// its border box for a box, or those an inline item is placed in, with
    /// its location at the origin.
    pub position: Point,
}

/// Finds the fragment painted on top under a point in a [`PaintBuffer`].
/// Keep it to reuse its buffers across hit tests.
#[derive(Debug, Default)]
pub struct PaintHitTester {
    /// The point in each chunk: see [`chunk_points`].
    points: Vec<Option<Point>>,
    /// Chunks holding the fragment hit, from it up to the root chunk.
    chain: Vec<usize>,
    /// Fragments on the path to the fragment hit, from it up to the root.
    fragments: Vec<FragmentRef>,
    /// What is left of the path walked by a [`PaintHitCursor`], with the
    /// point local to each fragment, innermost first.
    path: Vec<HitTestResult>,
}

/// What hit testing reads from.
#[derive(Clone, Copy)]
struct Sources<'a> {
    buffer: &'a PaintBuffer,
    fragments: &'a FragmentTree,
    prepaint: &'a PrepaintTree,
}

impl PaintHitTester {
    pub fn new() -> Self {
        Self::default()
    }

    /// The topmost fragment painted in `buffer` under `point`, in scene
    /// coordinates before the display scale, with `point` in its local
    /// coordinates. `None` if no fragment is under it.
    ///
    /// Principal boxes are hit by their rounded border boxes, glyph runs by
    /// their border boxes, and pieces of inline elements by their inline
    /// part boxes. Anonymous boxes are never hit, and clips leave out what
    /// they hide, but transparent fragments are hit.
    ///
    /// `buffer` must be painted from `fragments` and `prepaint`.
    pub fn hit(
        &mut self,
        buffer: &PaintBuffer,
        fragments: &FragmentTree,
        prepaint: &PrepaintTree,
        point: Point,
    ) -> Option<HitTestResult> {
        let sources = Sources {
            buffer,
            fragments,
            prepaint,
        };

        self.topmost(sources, point).map(|(_, hit)| hit)
    }

    /// A cursor walking the path to the topmost fragment painted under
    /// `point`, in scene coordinates before the display scale: the root
    /// fragment, then each fragment down to the one hit, through its paint
    /// parents, whether or not they are under the point themselves. The
    /// buffer and trees are passed to [`PaintHitCursor::hit_next`].
    pub fn cursor(&mut self, point: Point) -> PaintHitCursor<'_> {
        PaintHitCursor {
            tester: self,
            point,
            started: false,
        }
    }

    /// Fill [`Self::path`] with the path to the topmost fragment under
    /// `point`, innermost first. Empty if no fragment is under it, or if the
    /// fragment hit is not under the root of the buffer.
    fn search_path(&mut self, sources: Sources<'_>, point: Point) {
        self.path.clear();
        let Some((index, hit)) = self.topmost(sources, point) else {
            return;
        };
        let chunks = &sources.buffer.chunks;
        let fragments = sources.fragments;
        let Some(root) = chunks.first().map(|chunk| chunk.source) else {
            return;
        };

        self.fragments.clear();
        let mut next = Some(hit.fragment);
        loop {
            let Some(fragment) = next else {
                return;
            };
            self.fragments.push(fragment);
            if fragment == root {
                break;
            }
            next = paint_parent(fragments, fragment);
        }

        self.chain.clear();
        let mut next = Some(index);
        while let Some(index) = next {
            self.chain.push(index);
            next = chunks[index].parent.map(|parent| parent as usize);
        }

        // Down from the root, in the chunk holding each fragment.
        let mut chain = self.chain.iter().rev().copied().peekable();
        let mut current = chain.next();
        let opens = |index: Option<&usize>, fragment, kind| {
            index.is_some_and(|&index| {
                let chunk = &chunks[index];
                chunk.source == fragment && chunk.kind == kind
            })
        };

        for &fragment in self.fragments.iter().rev() {
            if opens(chain.peek(), fragment, PaintChunkType::Fragment) {
                current = chain.next();
            }
            let Some(index) = current else {
                self.path.clear();
                return;
            };
            let Some(point) = self.points[index] else {
                self.path.clear();
                return;
            };
            let base = Some(anchor(chunks[index].source));

            let position = match fragment {
                FragmentRef::Box(key) => point - offset(fragments, key, base),
                FragmentRef::Inline { owner, .. } => {
                    let Some(geometry) = fragments.geometry(fragment) else {
                        self.path.clear();
                        return;
                    };
                    let location = Vec2::new(geometry.location.x, geometry.location.y);

                    point - offset(fragments, owner, base) - location
                }
            };
            self.path.push(HitTestResult { fragment, position });

            if opens(chain.peek(), fragment, PaintChunkType::Contents) {
                current = chain.next();
            }
        }

        // The fragment hit keeps the position it was hit at.
        if let Some(last) = self.path.last_mut() {
            *last = hit;
        }
        self.path.reverse();
    }

    /// The topmost fragment under `point`, with the index of the chunk
    /// drawing it.
    fn topmost(&mut self, sources: Sources<'_>, point: Point) -> Option<(usize, HitTestResult)> {
        let buffer = sources.buffer;
        chunk_points(&buffer.chunks, point, &mut self.points);

        buffer
            .chunks
            .iter()
            .zip(&self.points)
            .enumerate()
            .rev()
            .find_map(|(index, (chunk, point))| {
                let point = (*point).filter(|&point| contains(chunk.hit_bounds, point))?;

                buffer
                    .hits
                    .get(chunk.hits.clone())?
                    .iter()
                    .rev()
                    .find_map(|record| sources.hit_record(record, point))
                    .map(|hit| (index, hit))
            })
    }
}

/// Walks the path from the root of a [`PaintBuffer`] to the fragment painted
/// on top under a point: see [`PaintHitTester::cursor`].
pub struct PaintHitCursor<'a> {
    tester: &'a mut PaintHitTester,
    /// The point in scene coordinates.
    point: Point,
    /// Whether the path was searched.
    started: bool,
}

impl PaintHitCursor<'_> {
    /// The next fragment on the path, from the root down to the topmost
    /// fragment under the point, with the point in its local coordinates.
    /// `None` past the end, or if no fragment is under the point.
    ///
    /// The first call searches the path, in the buffer and trees, which must
    /// be the same for every call: see [`PaintHitTester::hit`].
    pub fn hit_next(
        &mut self,
        buffer: &PaintBuffer,
        fragments: &FragmentTree,
        prepaint: &PrepaintTree,
    ) -> Option<HitTestResult> {
        if !std::mem::replace(&mut self.started, true) {
            let sources = Sources {
                buffer,
                fragments,
                prepaint,
            };
            self.tester.search_path(sources, self.point);
        }

        self.tester.path.pop()
    }
}

impl Sources<'_> {
    /// The fragment of `record`, if `point`, in the coordinates of the chunk
    /// recording it, hits it.
    fn hit_record(&self, record: &HitRecord, point: Point) -> Option<HitTestResult> {
        let fragments = self.fragments;

        match record.fragment {
            FragmentRef::Box(key) => {
                let position = point - record.offset;

                self.prepaint
                    .hit_local(fragments, key, position)
                    .then_some(HitTestResult {
                        fragment: record.fragment,
                        position,
                    })
            }
            FragmentRef::Inline { owner, index } => {
                let inline = fragments.inline_layout(owner)?;
                let location = inline.items.get(index as usize)?.geometry.location;
                let placed = point - record.origin;
                let hit = match part_of_piece(fragments, record.fragment) {
                    Some(part) => self
                        .prepaint
                        .hit_local(fragments, part, point - record.offset),
                    None => inline.hit_local(index as usize, placed),
                };

                hit.then(|| HitTestResult {
                    fragment: record.fragment,
                    position: placed - Vec2::new(location.x, location.y),
                })
            }
        }
    }
}

/// Whether `rect` contains `point`, edges included.
fn contains(rect: Rect, point: Point) -> bool {
    (rect.x0..=rect.x1).contains(&point.x) && (rect.y0..=rect.y1).contains(&point.y)
}

/// Map `point`, in scene coordinates before the display scale, into each
/// chunk of `chunks`, in the coordinates its commands record in: the local
/// coordinates of a [`Fragment`](PaintChunkType::Fragment) chunk, or the
/// scrolled contents of a [`Contents`](PaintChunkType::Contents) chunk.
///
/// `None` for chunks nothing of which is under the point: those collapsing
/// an axis, those whose clip leaves the point out, and the chunks inside
/// them. Opacity and filters do not change what can be hit.
pub fn chunk_points(chunks: &[PaintChunk], point: Point, points: &mut Vec<Option<Point>>) {
    points.clear();
    points.reserve(chunks.len());

    for chunk in chunks {
        // Parents come before the chunks inside them.
        let placed = match chunk.parent {
            Some(parent) => points.get(parent as usize).copied().flatten(),
            None => Some(point),
        };
        points.push(placed.and_then(|placed| chunk_point(chunk, placed)));
    }
}

/// `point`, in the coordinates the parent of `chunk` records in, in those
/// the chunk records in: see [`chunk_points`].
fn chunk_point(chunk: &PaintChunk, point: Point) -> Option<Point> {
    let properties = &chunk.properties;
    let local = properties.inverse_transform? * point;

    match chunk.kind {
        PaintChunkType::Fragment => Some(local),
        PaintChunkType::Contents => {
            if let Some(clip) = &properties.clip
                && !clip.contains(local)
            {
                return None;
            }

            Some(local + properties.scroll.unwrap_or(Vec2::ZERO))
        }
    }
}
