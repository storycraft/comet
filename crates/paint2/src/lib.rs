pub mod buffer;
pub mod composite;
pub mod damage;
pub mod draw;
pub mod hit;
pub mod painter;
pub mod resolve;
pub mod style;
pub mod walk;

use comet_content::manager::ContentManager;
use comet_layout::fragment::tree::FragmentTree;
use comet_prelayout::input::tree::LayoutInputTree;
use comet_prepaint::{
    selection::{caret::Caret, rects::SelectionRects},
    tree::PrepaintTree,
};
use comet_tree::ui::Ui;

/// What painting reads from.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub ui: &'a Ui,
    pub inputs: &'a LayoutInputTree,
    pub fragments: &'a FragmentTree,
    pub prepaint: &'a PrepaintTree,
    /// Rectangles behind the selected content of each inline layout.
    pub selection: &'a SelectionRects,
    /// The caret drawn over its text.
    pub caret: &'a Caret,
    /// Contents drawn by content paints and content boxes.
    pub contents: &'a ContentManager,
    /// Physical pixels per logical layout unit. Glyphs are recorded at
    /// their physical size.
    pub scale_factor: f64,
}
