//! Default colors and metrics of the components.
//!
//! Components only apply them to props their caller did not set on the
//! node they were given.

use comet_prepaint::style::Paint;
use peniko::Color;

pub const ACCENT: Color = Color::from_rgb8(96, 125, 240);
pub const ACCENT_HOVER: Color = Color::from_rgb8(76, 106, 228);
pub const ACCENT_PRESSED: Color = Color::from_rgb8(58, 86, 206);
pub const ON_ACCENT: Color = Color::WHITE;
pub const SURFACE: Color = Color::WHITE;
pub const SURFACE_HOVER: Color = Color::from_rgb8(244, 246, 250);
pub const SURFACE_PRESSED: Color = Color::from_rgb8(232, 236, 244);
pub const BORDER: Color = Color::from_rgb8(200, 207, 220);
pub const BORDER_HOVER: Color = Color::from_rgb8(150, 160, 180);
pub const TEXT: Color = Color::from_rgb8(36, 46, 63);
pub const MUTED: Color = Color::from_rgb8(97, 109, 128);
pub const LINK: Color = Color::from_rgb8(52, 84, 209);
pub const LINK_HOVER: Color = Color::from_rgb8(30, 56, 160);
pub const LINK_TINT: Color = Color::from_rgba8(52, 84, 209, 28);
pub const TRACK: Color = Color::from_rgb8(220, 225, 235);
pub const FOCUS_RING: Color = Color::from_rgb8(36, 46, 63);
pub const SELECTION: Color = Color::from_rgb8(190, 206, 255);
pub const CODE_BACKGROUND: Color = Color::from_rgb8(234, 237, 243);
pub const SCROLLBAR: Color = Color::from_rgba8(36, 46, 63, 90);
pub const SCROLLBAR_HOVER: Color = Color::from_rgba8(36, 46, 63, 150);
/// Corner radius of controls, in pixels.
pub const RADIUS: f64 = 8.0;

/// A solid paint of `color`.
pub fn solid(color: Color) -> Paint {
    Paint::Solid(color)
}
