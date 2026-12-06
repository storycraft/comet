//! The caret drawn at the extent of a collapsed selection.

use core::iter::successors;

use comet_layout::fragment::{BoxFragmentKey, tree::FragmentTree};
use comet_prelayout::input::{LayoutInputKey, text::SpanStyle, tree::LayoutInputTree};
use comet_tree::ui::Ui;
use kurbo::Rect;

use crate::{
    selection::{Selection, TextPosition, layout_position},
    tree::PrepaintTree,
};

/// Width of the caret, in layout units.
pub const CARET_WIDTH: f64 = 1.0;

/// Where the caret is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CaretRect {
    /// The text item holding the caret, whose
    /// [caret paint](crate::LayoutInputData::caret_paint) it is drawn with.
    pub item: LayoutInputKey,
    /// The box owning the inline layout holding the caret.
    pub owner: BoxFragmentKey,
    /// The caret, in the coordinates of the inline layout of `owner`, as
    /// tall as its line. In an inline layout without lines, such as of
    /// empty text, at its start, as tall as a line of the item's text.
    pub rect: Rect,
}

/// The caret of a selection, built with [`Self::prepare`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Caret {
    current: Option<CaretRect>,
}

impl Caret {
    pub fn new() -> Self {
        Self::default()
    }

    /// Where the caret is drawn. `None` without one.
    pub fn get(&self) -> Option<&CaretRect> {
        self.current.as_ref()
    }

    pub fn clear(&mut self) {
        self.current = None;
    }
}

#[bon::bon]
impl Caret {
    /// Replace the caret with that of `selection` under `root`. A selection
    /// has a caret when it is collapsed, at its extent, in text that can be
    /// [selected](crate::LayoutInputData::selectable) and
    /// [shows a caret](crate::LayoutInputData::caret_visible) in
    /// `prepaint`, laid out under `root`. It is placed where parley puts the
    /// cursor at the extent, with its affinity, [`CARET_WIDTH`] wide.
    ///
    /// The caret follows the inline layouts, so build it after every layout
    /// while text is selected, and once more when the selection is cleared.
    /// `inputs` is the input tree `fragments` were built from, from the UI
    /// of `ui`, and `prepaint` is resolved for them.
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
        self.current = selection
            .filter(Selection::is_collapsed)
            .and_then(|selection| caret(ui, inputs, fragments, prepaint, root, selection));
    }
}

/// The caret of the collapsed `selection`, as [`Caret::prepare`] finds it.
fn caret(
    ui: &Ui,
    inputs: &LayoutInputTree,
    fragments: &FragmentTree,
    prepaint: &PrepaintTree,
    root: BoxFragmentKey,
    selection: Selection,
) -> Option<CaretRect> {
    let extent = selection.extent;
    let item = inputs.item_for_node(extent.node)?;
    if !prepaint.is_caret_visible(item) || !prepaint.is_selectable(item) {
        return None;
    }

    let (owner, rect) = caret_rect(ui, inputs, fragments, extent)?;
    successors(Some(owner), |&key| fragments.boxes.parent(key)).find(|&key| key == root)?;

    Some(CaretRect { item, owner, rect })
}

/// The box owning the inline layout holding `position`, and the caret at
/// `position` in the coordinates of its inline layout: where parley puts
/// the cursor there, with its affinity, [`CARET_WIDTH`] wide and as tall as
/// its line. In an inline layout without lines, such as of empty text, the
/// caret is at its start, as tall as a line of the text of `position`.
///
/// `inputs` is the input tree `fragments` were built from, from the UI of
/// `ui`.
pub fn caret_rect(
    ui: &Ui,
    inputs: &LayoutInputTree,
    fragments: &FragmentTree,
    position: TextPosition,
) -> Option<(BoxFragmentKey, Rect)> {
    let (owner, index) = layout_position(ui, inputs, fragments, position)?;
    let inline = fragments.inline_layout(owner)?;

    // Text left empty takes no line, as in CSS: the caret takes one of its
    // own at the start.
    if !inline.has_lines() {
        let item = inputs.item_for_node(position.node)?;
        let style = &inputs.items.get(item)?.text_style.span;

        return Some((owner, Rect::new(0.0, 0.0, CARET_WIDTH, line_height(style))));
    }

    let layout = &inline.layout;
    let rect = parley::Cursor::from_byte_index(layout, index, position.affinity.into())
        .geometry(layout, CARET_WIDTH as f32);

    Some((owner, Rect::new(rect.x0, rect.y0, rect.x1, rect.y1)))
}

/// Height of a line of text in `style`, without shaping any. Line heights
/// relative to the font metrics take the font's ascent and descent as
/// [`METRICS_HEIGHT`] times its size.
fn line_height(style: &SpanStyle) -> f64 {
    let font_size = f64::from(style.font_size);

    match style.line_height {
        parley::LineHeight::Absolute(height) => f64::from(height),
        parley::LineHeight::FontSizeRelative(scale) => f64::from(scale) * font_size,
        parley::LineHeight::MetricsRelative(scale) => f64::from(scale) * font_size * METRICS_HEIGHT,
    }
}

/// Ascent and descent of a font, in multiples of its size, taken for line
/// heights relative to the font metrics without a shaped line: about what
/// common fonts have.
const METRICS_HEIGHT: f64 = 1.2;
