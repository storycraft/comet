//! View state exposed to components as signals.

use comet_tree::node::NodeKey;
use dpi::PhysicalSize;
use kurbo::{Rect, Size};
use reactive_graph::{
    owner::use_context,
    signal::{ReadSignal, RwSignal, Trigger, WriteSignal, signal},
    traits::{GetUntracked, Set},
};

use comet_prepaint::selection::Selection;

use crate::cursor::CursorIcon;

/// View state as signals, for components to follow. Provided as context
/// to the window's components: see [`use_view`].
#[derive(Clone)]
pub struct ViewState {
    /// Size of the viewport, in logical units.
    pub size: ReadSignal<Size>,
    /// Size of the surface, in physical pixels.
    pub physical_size: ReadSignal<PhysicalSize<u32>>,
    pub scale_factor: ReadSignal<f64>,
    /// Whether the window has keyboard focus.
    pub focused: ReadSignal<bool>,
    /// Whether the window is hidden from view, such as when minimized.
    pub occluded: ReadSignal<bool>,
    /// Whether a pointer is over the window.
    pub pointer_inside: ReadSignal<bool>,
    /// The mouse cursor to show, `None` hiding it: the
    /// [`Cursor`](crate::style::Cursor) of the node under the pointer.
    pub cursor: ReadSignal<Option<CursorIcon>>,
    /// Notified when the user asks to close the window.
    pub close_requested: Trigger,
    /// Keep the window open when the user asks to close it.
    pub prevent_close: RwSignal<bool>,
    /// The focused node. Set it to move the focus, which runs the focus
    /// handlers on the next [`View::poll`](super::View::poll).
    pub focused_node: RwSignal<Option<NodeKey>>,
    /// The text selection. Set it to change the selection.
    pub selection: RwSignal<Option<Selection>>,
    /// Where the ends of the [selection](Self::selection) are, as of the
    /// last layout. `None` without a selection, or while an end is not laid
    /// out.
    pub selection_positions: ReadSignal<Option<SelectionPositions>>,
    /// Whether input methods are enabled, such as while an editable node is
    /// focused, `false` by default. Their candidate windows are placed at
    /// the caret at the extent of the
    /// [selection](Self::selection_positions).
    pub ime: RwSignal<bool>,
    /// A node to scroll into view after the next layout, scrolling the
    /// scroll containers holding it as little as possible. Taken by the
    /// window on the next [`View::poll`](super::View::poll).
    pub reveal: RwSignal<Option<NodeKey>>,
    /// Set to scroll the caret at the extent of the
    /// [selection](Self::selection) into view after the next layout, kept
    /// clear of the padding of the box holding its text, scrolling the
    /// scroll containers holding it as little as possible. Taken by the
    /// window on the next [`View::poll`](super::View::poll).
    pub reveal_caret: RwSignal<bool>,
}

/// The writing ends of the read-only signals of [`ViewState`], kept by
/// the window.
pub(super) struct StateWriters {
    pub size: WriteSignal<Size>,
    pub physical_size: WriteSignal<PhysicalSize<u32>>,
    pub scale_factor: WriteSignal<f64>,
    pub focused: WriteSignal<bool>,
    pub occluded: WriteSignal<bool>,
    pub pointer_inside: WriteSignal<bool>,
    pub cursor: WriteSignal<Option<CursorIcon>>,
    pub selection_positions: WriteSignal<Option<SelectionPositions>>,
}

/// Where the ends of a selection are, as the carets drawn there: each
/// [`CARET_WIDTH`](comet_prepaint::selection::caret::CARET_WIDTH) wide and
/// as tall as its line, in logical viewport coordinates, moved by the
/// scroll and transforms of the boxes holding them. A collapsed selection
/// has both at its caret.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionPositions {
    /// The caret at the anchor, where the selection started.
    pub anchor: Rect,
    /// The caret at the extent, where the selection ends.
    pub extent: Rect,
}

impl ViewState {
    pub(super) fn new() -> (Self, StateWriters) {
        let (size, set_size) = signal(Size::ZERO);
        let (physical_size, set_physical_size) = signal(PhysicalSize::new(0, 0));
        let (scale_factor, set_scale_factor) = signal(1.0);
        let (focused, set_focused) = signal(false);
        let (occluded, set_occluded) = signal(false);
        let (pointer_inside, set_pointer_inside) = signal(false);
        let (cursor, set_cursor) = signal(Some(CursorIcon::Default));
        let (selection_positions, set_selection_positions) = signal(None);

        (
            Self {
                size,
                physical_size,
                scale_factor,
                focused,
                occluded,
                pointer_inside,
                cursor,
                close_requested: Trigger::new(),
                prevent_close: RwSignal::new(false),
                focused_node: RwSignal::new(None),
                selection: RwSignal::new(None),
                selection_positions,
                ime: RwSignal::new(false),
                reveal: RwSignal::new(None),
                reveal_caret: RwSignal::new(false),
            },
            StateWriters {
                size: set_size,
                physical_size: set_physical_size,
                scale_factor: set_scale_factor,
                focused: set_focused,
                occluded: set_occluded,
                pointer_inside: set_pointer_inside,
                cursor: set_cursor,
                selection_positions: set_selection_positions,
            },
        )
    }
}

/// The state of the window the current component is built in.
pub fn use_view() -> Option<ViewState> {
    use_context()
}

/// Set a signal only when the value changes, so followers are not woken
/// for nothing.
pub(super) fn update<T: Clone + PartialEq + Send + Sync + 'static>(
    read: ReadSignal<T>,
    write: WriteSignal<T>,
    value: T,
) {
    if read.get_untracked() != value {
        write.set(value);
    }
}

/// Set a writable signal only when the value changes.
pub(super) fn update_rw<T: Clone + PartialEq + Send + Sync + 'static>(
    signal: RwSignal<T>,
    value: T,
) {
    if signal.get_untracked() != value {
        signal.set(value);
    }
}
