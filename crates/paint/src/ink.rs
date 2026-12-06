//! How far painted fragments reach past their layout boxes.

use comet_layout::fragment::FragmentGeometry;

use crate::prepaint::LayoutInputData;

/// How far the background, border and outline of a box, with its item's
/// `data`, paint past its border box: the border is stroked outside the
/// box, up to its widest side, and the outline past its offset.
pub fn box_ink_reach(geometry: &FragmentGeometry, data: Option<&LayoutInputData>) -> f64 {
    let outline = data
        .filter(|data| data.outline_width > 0.0)
        .map_or(0.0, |data| data.outline_offset + data.outline_width);

    border_width(geometry).max(outline)
}

/// How far the glyphs of a run of `font_size` can paint past its line box,
/// such as accents above a tight line height or italic overhangs: one em on
/// each side bounds it.
pub fn glyph_overhang(font_size: f32) -> f64 {
    f64::from(font_size)
}

/// The width of the widest border side of a box.
pub fn border_width(geometry: &FragmentGeometry) -> f64 {
    let border = geometry.border;

    border
        .left_top
        .x
        .max(border.left_top.y)
        .max(border.right_bottom.x)
        .max(border.right_bottom.y)
}
