//! How far fragments paint past their layout rects: the ink they draw
//! outside their border boxes and line boxes.
//!
//! Paint layers grow their ink margins with it, and painters bound what they
//! cull with it, so every step agrees on where a fragment paints.

use comet_layout::fragment::{
    BoxFragmentKey, FragmentRef, inline::InlineItemKind, tree::FragmentTree,
};
use parley::PositionedLayoutItem;

use crate::{fragment::BoxRole, tree::PrepaintTree};

impl PrepaintTree {
    /// How far `fragment` of `fragments` paints past its layout rect,
    /// without its descendants: the [box ink reach](Self::box_ink_reach) of
    /// a box, or of the box an inline item places, and the
    /// [glyph overhang](glyph_overhang) of a glyph run past its line box. 0
    /// for other inline items, such as lines, and fragments not in
    /// `fragments`.
    pub fn ink_reach(&self, fragments: &FragmentTree, fragment: FragmentRef) -> f64 {
        let (owner, index) = match fragment {
            FragmentRef::Box(key) => return self.box_ink_reach(fragments, key),
            FragmentRef::Inline { owner, index } => (owner, index),
        };
        let Some(inline) = fragments.inline_layout(owner) else {
            return 0.0;
        };

        match inline.items.get(index as usize).map(|item| item.kind) {
            Some(InlineItemKind::Run { line, run }) => inline
                .layout
                .get(line as usize)
                .and_then(|line| line.items().nth(run as usize))
                .map_or(0.0, |item| match item {
                    PositionedLayoutItem::GlyphRun(glyph_run) => glyph_overhang(glyph_run.run()),
                    _ => 0.0,
                }),
            Some(InlineItemKind::Box { child: Some(part) }) => self.box_ink_reach(fragments, part),
            _ => 0.0,
        }
    }

    /// How far the box `key` of `fragments` paints past its border box: the
    /// [ink reach](crate::LayoutInputData::ink_reach) of its item's border
    /// and outline. 0 for boxes painting nothing, which are
    /// [anonymous](BoxRole::Anonymous) or whose item has no data, and for
    /// boxes not in `fragments`.
    pub fn box_ink_reach(&self, fragments: &FragmentTree, key: BoxFragmentKey) -> f64 {
        fragments
            .get(key)
            .filter(|fragment| BoxRole::of(fragment).decorates())
            .and_then(|fragment| {
                let data = self.get(fragment.source)?;

                Some(data.ink_reach(&fragment.layout.geometry))
            })
            .unwrap_or(0.0)
    }
}

/// How far the glyphs of `run` can paint past its line box: accents above a
/// tight line height or italic overhangs. One em bounds them.
pub fn glyph_overhang<B: parley::Brush>(run: &parley::Run<'_, B>) -> f64 {
    f64::from(run.font_size())
}
