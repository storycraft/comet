use std::{fmt, sync::Arc};

use comet_geom::{Size, UnitResolveContext};
use comet_tree::style::StyleProp;

use crate::container::ContainerAlgorithm;

#[derive(Debug, Clone, PartialEq)]
pub struct LayoutConstraint {
    /// Viewport and font sizes resolving relative units.
    pub units: UnitResolveContext,

    pub parent_size: Size<f64>,
    pub available_size: Size<f64>,

    /// Physical pixels per logical unit of the display. Layout works in
    /// logical units: a physical size is the logical size times this, and a
    /// logical size the physical size divided by it. Contents use it to
    /// measure their physical sizes, such as the pixels of an image, in
    /// logical units.
    pub scale_factor: f64,

    /// Whether the viewport or the scale factor differs from the previous
    /// layout. Boxes depending on the viewport then resolve their styles and
    /// are laid out again, and so are boxes displaying a content.
    pub viewport_changed: bool,
}

impl LayoutConstraint {
    /// The constraint of the root box: laid out in `root_size`, the
    /// viewport, with the root `font_size`, on a display of `scale_factor`
    /// physical pixels per logical unit.
    pub const fn new_root(root_size: Size<f64>, font_size: f64, scale_factor: f64) -> Self {
        Self {
            units: UnitResolveContext {
                root_font_size: font_size,
                font_size,
                viewport: root_size,
            },

            parent_size: root_size,
            available_size: root_size,
            scale_factor,
            viewport_changed: false,
        }
    }

    /// Set [`Self::viewport_changed`].
    pub const fn with_viewport_changed(mut self, viewport_changed: bool) -> Self {
        self.viewport_changed = viewport_changed;
        self
    }

    pub const fn child(
        &self,
        available_size: Size<f64>,
        percentage_resolution_size: Size<f64>,
        font_size: f64,
    ) -> Self {
        Self {
            units: UnitResolveContext {
                root_font_size: self.units.root_font_size,
                font_size,
                viewport: self.units.viewport,
            },

            parent_size: percentage_resolution_size,
            available_size,
            scale_factor: self.scale_factor,
            viewport_changed: self.viewport_changed,
        }
    }
}

/// The algorithm laying out the children of a box with
/// [`DisplayInner::Container`]. Containers without one are empty leaves.
///
/// Values are equal when they share the same algorithm instance, so setting
/// the same shared instance again does not lay the box out again.
///
/// [`DisplayInner::Container`]: comet_prelayout::style::bx::DisplayInner::Container
#[derive(Clone)]
pub struct ContainerLayout(pub Arc<dyn ContainerAlgorithm>);

impl ContainerLayout {
    pub fn new(algorithm: impl ContainerAlgorithm + 'static) -> Self {
        Self(Arc::new(algorithm))
    }
}

impl From<Arc<dyn ContainerAlgorithm>> for ContainerLayout {
    fn from(algorithm: Arc<dyn ContainerAlgorithm>) -> Self {
        Self(algorithm)
    }
}

impl PartialEq for ContainerLayout {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for ContainerLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ContainerLayout")
            .field(&Arc::as_ptr(&self.0))
            .finish()
    }
}

impl StyleProp for ContainerLayout {}
