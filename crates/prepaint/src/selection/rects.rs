//! The rectangles painted behind the selection, per inline layout.

use core::ops::Range;

use comet_layout::fragment::{
    BoxFragmentKey, inline::InlineLayout, inline::inline_box_source, tree::FragmentTree,
};
use comet_prelayout::input::{LayoutInputKey, tree::LayoutInputTree};
use comet_tree::ui::Ui;
use kurbo::Rect;
use slotmap::SparseSecondaryMap;

use crate::{
    fragment::paint_props,
    selection::{
        Selection,
        order::{LayoutEnd, SelectedRange, SelectedRanges},
        text::next_text_item,
    },
    style::AntiAliasing,
    tree::PrepaintTree,
};

/// A rectangle painted behind selected content of an inline layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionRect {
    /// The item whose
    /// [selection background](crate::LayoutInputData::selection_background)
    /// fills the rectangle: the first of the text items and atomic inline
    /// boxes it covers, which all paint it alike.
    pub item: LayoutInputKey,
    /// Index in the text of the inline layout where the covered content
    /// starts.
    pub start: usize,
    /// The rectangle, in the coordinates of the inline layout, as tall as
    /// the line box it is on.
    pub rect: Rect,
}

/// The rectangles behind the selected content of each inline layout, built
/// from a selection with [`Self::prepare`].
///
/// Selected content is the selectable text items and atomic inline boxes,
/// such as images, between the ends of the selection. Each line of it gets
/// a rectangle as tall as its line box, split where the selection
/// background or anti-aliasing of the content changes.
///
/// The rectangles of each inline layout are stored next to each other in one
/// vector, in text order, the layouts in tree order, and found by the box
/// owning it. Few layouts are
/// selected, so they are kept in a sparse map. Keys are generational, so
/// boxes deleted since the last build are never returned for the boxes
/// reusing their slots.
#[derive(Debug, Default, Clone)]
pub struct SelectionRects {
    /// Every rectangle, grouped by the box owning its inline layout.
    rects: Vec<SelectionRect>,
    layouts: SparseSecondaryMap<BoxFragmentKey, Range<usize>>,
    /// The boxes owning inline layouts with selected content, in tree
    /// order.
    owners: Vec<BoxFragmentKey>,
    /// Rectangles with their owners while they are built.
    unsorted: Vec<(BoxFragmentKey, SelectionRect)>,
}

impl SelectionRects {
    pub fn new() -> Self {
        Self::default()
    }

    /// The rectangles of the inline layout of the box `owner`, in text
    /// order. Empty if none of its content is selected.
    pub fn get(&self, owner: BoxFragmentKey) -> &[SelectionRect] {
        self.layouts
            .get(owner)
            .and_then(|range| self.rects.get(range.clone()))
            .unwrap_or_default()
    }

    /// The boxes owning inline layouts with selected content, with their
    /// rectangles, in tree order.
    pub fn layouts(&self) -> impl Iterator<Item = (BoxFragmentKey, &[SelectionRect])> {
        self.owners.iter().map(|&owner| (owner, self.get(owner)))
    }

    /// Every rectangle, grouped by the box owning its inline layout, in tree
    /// order.
    pub fn all(&self) -> &[SelectionRect] {
        &self.rects
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    pub fn clear(&mut self) {
        self.rects.clear();
        self.layouts.clear();
        self.owners.clear();
        self.unsorted.clear();
    }
}

#[bon::bon]
impl SelectionRects {
    /// Replace the rectangles with those of `selection` under `root`, from
    /// scratch, keeping the buffers. The text items and atomic inline boxes
    /// `selection` covers that can be
    /// [selected](crate::LayoutInputData::selectable) in `prepaint` get the
    /// rectangles parley highlights for them, stretched to the line boxes
    /// they are on. Without a selection, or with a collapsed one, nothing
    /// has any.
    ///
    /// Rectangles follow the inline layouts, so build them after every
    /// layout while text is selected, and once more when the selection is
    /// cleared. `inputs` is the input tree `fragments` were built from, from
    /// the UI of `ui`, and `prepaint` is resolved for them.
    #[builder(finish_fn = build)]
    pub fn prepare(
        &mut self,
        ui: &Ui,
        inputs: &LayoutInputTree,
        fragments: &FragmentTree,
        prepaint: &PrepaintTree,
        root: BoxFragmentKey,
        selection: Option<Selection>,
    ) {
        self.clear();
        let Some(ranges) = selection
            .and_then(|selection| SelectedRanges::new(ui, inputs, fragments, root, selection))
        else {
            return;
        };
        // The content painting the same selection background alike.
        let paints = |item: LayoutInputKey| {
            let data = prepaint.get(item)?;
            let anti_aliasing = paint_props(ui, inputs, item)
                .is_none_or(|props| props.get_or_default::<AntiAliasing>().0);

            Some((&data.selection_background, anti_aliasing))
        };

        for range in ranges {
            let owner = range.owner;
            let Some(inline) = fragments.inline_layout(owner) else {
                continue;
            };

            // Runs of selected content painting alike, each highlighted
            // at once.
            let mut run: Option<(LayoutInputKey, Range<usize>)> = None;
            for (item, content) in selected_content(inline, range.start.0, range.end.0) {
                if !prepaint.is_selectable(item) {
                    continue;
                }

                match &mut run {
                    Some((first, span))
                        if span.end == content.start && paints(*first) == paints(item) =>
                    {
                        span.end = content.end;
                    }
                    _ => {
                        if let Some((first, span)) = run.take() {
                            push_rects(&mut self.unsorted, owner, inline, first, span, range);
                        }
                        run = Some((item, content));
                    }
                }
            }
            if let Some((first, span)) = run {
                push_rects(&mut self.unsorted, owner, inline, first, span, range);
            }
        }

        // An inline layout is split into several ranges around the inline
        // boxes holding other inline layouts: group its rectangles, keeping
        // the order of the layouts and of their rectangles.
        let Self {
            rects,
            layouts,
            owners,
            unsorted,
        } = self;
        for &(owner, _) in unsorted.iter() {
            if !layouts.contains_key(owner) {
                layouts.insert(owner, 0..0);
                owners.push(owner);
            }
        }
        for &owner in owners.iter() {
            let start = rects.len();
            rects.extend(
                unsorted
                    .iter()
                    .filter(|&&(key, _)| key == owner)
                    .map(|&(_, rect)| rect),
            );
            layouts.insert(owner, start..rects.len());
        }
        unsorted.clear();
    }
}

/// Push the rectangles highlighting `span` of the text of `inline`, owned
/// by `owner`, filled with the selection background of `item`. The ends of
/// `span` take the affinities of the ends of `range` they meet.
fn push_rects(
    rects: &mut Vec<(BoxFragmentKey, SelectionRect)>,
    owner: BoxFragmentKey,
    inline: &InlineLayout,
    item: LayoutInputKey,
    span: Range<usize>,
    range: SelectedRange,
) {
    let layout = &inline.layout;
    let start: LayoutEnd = if span.start <= range.start.0 {
        range.start
    } else {
        (span.start, parley::Affinity::Downstream)
    };
    let end: LayoutEnd = if span.end >= range.end.0 {
        range.end
    } else {
        (span.end, parley::Affinity::Upstream)
    };
    // Indices past the text, such as of text edited since, end it.
    let cursor =
        |(index, affinity): LayoutEnd| parley::Cursor::from_byte_index(layout, index, affinity);

    parley::Selection::new(cursor(start), cursor(end)).geometry_with(layout, |rect, line| {
        let Some(line) = layout.get(line) else {
            return;
        };
        let metrics = line.metrics();
        let top = f64::from(metrics.block_min_coord);
        let bottom = top + f64::from(metrics.line_height);

        rects.push((
            owner,
            SelectionRect {
                item,
                start: span.start,
                rect: Rect::new(rect.x0, top, rect.x1, bottom),
            },
        ));
    });
}

/// The text items and atomic inline boxes of `inline` overlapping `from..to`
/// in its text, with their ranges clamped to it, by their start.
fn selected_content(
    inline: &InlineLayout,
    from: usize,
    to: usize,
) -> impl Iterator<Item = (LayoutInputKey, Range<usize>)> + '_ {
    let mut text_from = from;
    let mut text = core::iter::from_fn(move || {
        let (item, range) = next_text_item(inline, text_from, to)?;
        let range = range.start.max(text_from)..range.end.min(to);
        text_from = range.end;
        Some((item, range))
    })
    .peekable();

    // Inline boxes in flow are U+FFFC characters. Those of empty inline
    // elements have no box, and those of boxes holding inline layouts are
    // never selected whole: their text is.
    let mut boxes = inline
        .layout
        .inline_boxes()
        .filter(move |inline_box| (from..to).contains(&inline_box.index))
        .filter_map(|inline_box| {
            let source = inline_box_source(inline_box.id);
            inline.atomics.contains_key(&source).then(|| {
                let start = inline_box.index;
                (source, start..start + '\u{FFFC}'.len_utf8())
            })
        })
        .peekable();

    core::iter::from_fn(move || match (text.peek(), boxes.peek()) {
        (Some((_, text_range)), Some((_, box_range))) if box_range.start < text_range.start => {
            boxes.next()
        }
        (Some(_), _) => text.next(),
        (None, _) => boxes.next(),
    })
}
