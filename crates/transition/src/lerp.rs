//! Interpolation between values.

use kurbo::{Affine, Insets, Point, Rect, RoundedRectRadii, Size, Vec2};
use peniko::color::{AlphaColor, ColorSpace};

/// A value that can be interpolated, for [`Transition`](crate::Transition).
pub trait Lerp {
    /// The value `amount` of the way from `self` to `to`. `amount` is `0.0`
    /// at `self` and `1.0` at `to`, and may go past either end when an easing
    /// function overshoots.
    fn lerp(&self, to: &Self, amount: f64) -> Self;
}

impl Lerp for f64 {
    fn lerp(&self, to: &Self, amount: f64) -> Self {
        self + (to - self) * amount
    }
}

impl Lerp for f32 {
    fn lerp(&self, to: &Self, amount: f64) -> Self {
        (*self as f64).lerp(&(*to as f64), amount) as f32
    }
}

macro_rules! fields {
    ($($ty:ty { $($field:ident),* })*) => {$(
        impl Lerp for $ty {
            fn lerp(&self, to: &Self, amount: f64) -> Self {
                Self { $($field: self.$field.lerp(&to.$field, amount)),* }
            }
        }
    )*};
}

fields! {
    Point { x, y }
    Vec2 { x, y }
    Size { width, height }
    Rect { x0, y0, x1, y1 }
    Insets { x0, y0, x1, y1 }
    RoundedRectRadii { top_left, top_right, bottom_right, bottom_left }
}

/// Interpolates the coefficients, which suits translations and scales. Use
/// separate rotation angles to rotate.
impl Lerp for Affine {
    fn lerp(&self, to: &Self, amount: f64) -> Self {
        let (from, to) = (self.as_coeffs(), to.as_coeffs());
        Affine::new(core::array::from_fn(|i| from[i].lerp(&to[i], amount)))
    }
}

/// Interpolates in the colour's own space, with premultiplied alpha so a
/// transparent end takes no colour.
impl<CS: ColorSpace> Lerp for AlphaColor<CS> {
    fn lerp(&self, to: &Self, amount: f64) -> Self {
        let (from, to) = (self.premultiply(), to.premultiply());
        let components =
            core::array::from_fn(|i| from.components[i].lerp(&to.components[i], amount));
        let mut color = peniko::color::PremulColor::<CS>::new(components).un_premultiply();
        color.components[3] = color.components[3].clamp(0.0, 1.0);
        color
    }
}

impl<T: Lerp, const N: usize> Lerp for [T; N] {
    fn lerp(&self, to: &Self, amount: f64) -> Self {
        core::array::from_fn(|i| self[i].lerp(&to[i], amount))
    }
}

macro_rules! tuples {
    ($(($($name:ident $index:tt),*))*) => {$(
        impl<$($name: Lerp),*> Lerp for ($($name,)*) {
            fn lerp(&self, to: &Self, amount: f64) -> Self {
                ($(self.$index.lerp(&to.$index, amount),)*)
            }
        }
    )*};
}

tuples! {
    (A 0, B 1)
    (A 0, B 1, C 2)
    (A 0, B 1, C 2, D 3)
}

#[cfg(test)]
mod tests {
    use peniko::color::{Srgb, palette::css};

    use super::*;

    #[test]
    fn numbers_and_geometry() {
        assert_eq!(2.0.lerp(&4.0, 0.5), 3.0);
        assert_eq!(0f32.lerp(&10.0, 1.5), 15.0);
        assert_eq!(
            Rect::new(0.0, 0.0, 10.0, 10.0).lerp(&Rect::new(10.0, 10.0, 30.0, 30.0), 0.5),
            Rect::new(5.0, 5.0, 20.0, 20.0)
        );
        assert_eq!(
            (1.0, [0.0, 2.0]).lerp(&(3.0, [4.0, 2.0]), 0.5),
            (2.0, [2.0, 2.0])
        );
    }

    #[test]
    fn colors_keep_hue_towards_transparent() {
        let red: AlphaColor<Srgb> = css::RED;
        let middle = Lerp::lerp(&red, &css::TRANSPARENT, 0.5);
        assert!((middle.components[0] - 1.0).abs() < 1e-5);
        assert!((middle.components[3] - 0.5).abs() < 1e-5);

        let gray = Lerp::lerp(&css::BLACK, &css::WHITE, 0.5);
        assert!((gray.components[1] - 0.5).abs() < 1e-5);
    }
}
