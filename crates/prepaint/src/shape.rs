//! Shapes of rounded boxes, in the simplest form that draws them.

use anyrender::{NonUniformRoundedRect, NonUniformRoundedRectPathIter, NonUniformRoundedRectRadii};
use kurbo::{PathEl, Point, Rect, RectPathIter, RoundedRect, RoundedRectPathIter, Shape};

/// A box rounded with elliptical corner radii, kept as a [`Rect`] when no
/// corner is rounded and as a [`RoundedRect`] when every corner is circular,
/// so that painting and hit testing take their faster paths.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BoxShape {
    Rect(Rect),
    RoundedRect(RoundedRect),
    NonUniform(NonUniformRoundedRect),
}

impl BoxShape {
    /// `rect` rounded with `radii`, scaled down as CSS does so that the radii
    /// of adjacent corners fit along the side between them.
    pub fn new(rect: Rect, radii: NonUniformRoundedRectRadii) -> Self {
        Self::from(NonUniformRoundedRect::new(rect, radii).scale_overlapping_radii())
    }
}

impl From<NonUniformRoundedRect> for BoxShape {
    fn from(shape: NonUniformRoundedRect) -> Self {
        if let Some(rect) = shape.as_rect() {
            Self::Rect(rect)
        } else if let Some(rounded) = shape.as_rounded_rect() {
            Self::RoundedRect(rounded)
        } else {
            Self::NonUniform(shape)
        }
    }
}

impl From<Rect> for BoxShape {
    fn from(rect: Rect) -> Self {
        Self::Rect(rect)
    }
}

/// Path elements of a [`BoxShape`].
pub enum BoxShapePathIter {
    Rect(RectPathIter),
    RoundedRect(RoundedRectPathIter),
    NonUniform(NonUniformRoundedRectPathIter),
}

impl Iterator for BoxShapePathIter {
    type Item = PathEl;

    fn next(&mut self) -> Option<PathEl> {
        match self {
            Self::Rect(iter) => iter.next(),
            Self::RoundedRect(iter) => iter.next(),
            Self::NonUniform(iter) => iter.next(),
        }
    }
}

macro_rules! dispatch {
    ($self:ident, $shape:ident => $expr:expr) => {
        match $self {
            BoxShape::Rect($shape) => $expr,
            BoxShape::RoundedRect($shape) => $expr,
            BoxShape::NonUniform($shape) => $expr,
        }
    };
}

impl Shape for BoxShape {
    type PathElementsIter<'iter> = BoxShapePathIter;

    fn path_elements(&self, tolerance: f64) -> BoxShapePathIter {
        match self {
            Self::Rect(shape) => BoxShapePathIter::Rect(shape.path_elements(tolerance)),
            Self::RoundedRect(shape) => {
                BoxShapePathIter::RoundedRect(shape.path_elements(tolerance))
            }
            Self::NonUniform(shape) => BoxShapePathIter::NonUniform(shape.path_elements(tolerance)),
        }
    }

    fn area(&self) -> f64 {
        dispatch!(self, shape => shape.area())
    }

    fn perimeter(&self, accuracy: f64) -> f64 {
        dispatch!(self, shape => shape.perimeter(accuracy))
    }

    fn winding(&self, pt: Point) -> i32 {
        dispatch!(self, shape => shape.winding(pt))
    }

    fn contains(&self, pt: Point) -> bool {
        dispatch!(self, shape => shape.contains(pt))
    }

    fn bounding_box(&self) -> Rect {
        dispatch!(self, shape => shape.bounding_box())
    }

    fn as_rect(&self) -> Option<Rect> {
        match self {
            Self::Rect(rect) => Some(*rect),
            _ => None,
        }
    }

    fn as_rounded_rect(&self) -> Option<RoundedRect> {
        match self {
            Self::Rect(rect) => Some(rect.to_rounded_rect(0.0)),
            Self::RoundedRect(rounded) => Some(*rounded),
            Self::NonUniform(_) => None,
        }
    }
}
