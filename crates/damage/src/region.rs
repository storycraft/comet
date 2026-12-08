//! A set of rectangles to repaint.

use arrayvec::ArrayVec;
use kurbo::{Affine, Rect};

/// The area of a scene to repaint, as at most `N` rectangles, or the whole
/// scene.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DamageRegion<const N: usize = 8> {
    rects: ArrayVec<Rect, N>,
    full: bool,
}

impl<const N: usize> DamageRegion<N> {
    pub const fn new() -> Self {
        Self {
            rects: ArrayVec::new_const(),
            full: false,
        }
    }

    /// A region covering the whole scene.
    pub const fn full() -> Self {
        Self {
            rects: ArrayVec::new_const(),
            full: true,
        }
    }

    /// Whether the whole scene is to be repainted.
    pub fn is_full(&self) -> bool {
        self.full
    }

    /// Whether nothing is to be repainted.
    pub fn is_empty(&self) -> bool {
        !self.full && self.rects.is_empty()
    }

    /// The rectangles to repaint. Empty when the region is
    /// [full](Self::is_full).
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    /// The union of the rectangles. `None` when the region is empty or
    /// [full](Self::is_full).
    pub fn bounds(&self) -> Option<Rect> {
        self.rects.iter().copied().reduce(|a, b| a.union(b))
    }

    /// Add `rect` to the region. Rectangles without area are ignored, and
    /// those that are not finite make the region full, as nothing bounds
    /// them.
    pub fn add(&mut self, rect: Rect) {
        if self.full {
            return;
        }

        if !(rect.x0.is_finite()
            && rect.y0.is_finite()
            && rect.x1.is_finite()
            && rect.y1.is_finite())
        {
            self.add_full();
            return;
        }

        let rect = rect.abs();
        if rect.is_zero_area() || self.contains(rect) {
            return;
        }

        self.rects.retain(|kept| !contains(rect, *kept));
        self.insert(rect);
    }

    /// Repaint the whole scene.
    pub fn add_full(&mut self) {
        self.full = true;
        self.rects.clear();
    }

    /// Add every rectangle of `other`.
    pub fn union<const M: usize>(&mut self, other: &DamageRegion<M>) {
        if other.full {
            self.add_full();
            return;
        }

        for &rect in &other.rects {
            self.add(rect);
        }
    }

    /// Whether `rect` overlaps the region with some area. Always `true`
    /// for a full region.
    pub fn intersects(&self, rect: Rect) -> bool {
        self.full || self.rects.iter().any(|&kept| overlaps(kept, rect))
    }

    /// Whether `rect` is inside one rectangle of the region. Always `true`
    /// for a full region.
    pub fn contains(&self, rect: Rect) -> bool {
        self.full || self.rects.iter().any(|&kept| contains(kept, rect))
    }

    pub fn clear(&mut self) {
        self.rects.clear();
        self.full = false;
    }

    /// The region in physical pixels: each rectangle scaled by
    /// `scale_factor`, the physical pixels per logical unit, grown out to
    /// whole pixels and cut to `viewport`, in physical pixels. Rectangles
    /// outside it are dropped. A full region stays full.
    pub fn to_physical(&self, scale_factor: f64, viewport: Rect) -> Self {
        if self.full {
            return Self::full();
        }

        let mut physical = Self::new();

        for &rect in &self.rects {
            let scaled = Affine::scale(scale_factor)
                .transform_rect_bbox(rect)
                .expand()
                .intersect(viewport);

            if scaled.width() > 0.0 && scaled.height() > 0.0 {
                physical.add(scaled);
            }
        }

        physical
    }

    /// Insert `rect`, which no rectangle covers or is covered by, merging
    /// the cheapest pair of the rectangles and `rect` when all `N` slots
    /// are taken.
    fn insert(&mut self, rect: Rect) {
        if self.rects.try_push(rect).is_ok() {
            return;
        }

        if N == 0 {
            self.add_full();
            return;
        }

        // `rect` takes index `N`, after the kept rectangles.
        let at = |i: usize| if i == N { rect } else { self.rects[i] };
        let mut best = (0, N, f64::INFINITY);

        for i in 0..N {
            for j in i + 1..=N {
                let (a, b) = (at(i), at(j));
                let waste = a.union(b).area() - a.area() - b.area();

                if waste < best.2 {
                    best = (i, j, waste);
                }
            }
        }

        let (i, j, _) = best;
        let merged = at(i).union(at(j));

        // `j` is after `i`, so removing it first keeps `i` in place.
        if j < N {
            self.rects.swap_remove(j);
            self.rects.swap_remove(i);
            if !contains(merged, rect) {
                self.rects.push(rect);
            }
        } else {
            self.rects.swap_remove(i);
        }

        // Merging can swallow other rectangles.
        self.rects.retain(|kept| !contains(merged, *kept));
        self.rects.push(merged);
    }
}

/// Whether `outer` covers `inner`.
fn contains(outer: Rect, inner: Rect) -> bool {
    outer.x0 <= inner.x0 && outer.y0 <= inner.y0 && outer.x1 >= inner.x1 && outer.y1 >= inner.y1
}

/// Whether `a` and `b` share some area, not just an edge.
fn overlaps(a: Rect, b: Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rects_inside_others_are_dropped() {
        let mut region: DamageRegion = DamageRegion::new();
        region.add(Rect::new(10.0, 10.0, 20.0, 20.0));
        region.add(Rect::new(12.0, 12.0, 18.0, 18.0));
        assert_eq!(region.rects(), &[Rect::new(10.0, 10.0, 20.0, 20.0)]);

        region.add(Rect::new(0.0, 0.0, 30.0, 30.0));
        assert_eq!(region.rects(), &[Rect::new(0.0, 0.0, 30.0, 30.0)]);
    }

    #[test]
    fn empty_rects_are_ignored_and_unbounded_ones_fill() {
        let mut region: DamageRegion = DamageRegion::new();
        region.add(Rect::new(5.0, 5.0, 5.0, 10.0));
        assert!(region.is_empty());

        region.add(Rect::new(0.0, 0.0, f64::INFINITY, 1.0));
        assert!(region.is_full());
        assert!(region.intersects(Rect::new(100.0, 100.0, 101.0, 101.0)));
    }

    #[test]
    fn nearest_rects_merge_past_the_limit() {
        let mut region = DamageRegion::<4>::new();

        for i in 0..4 {
            let x = f64::from(i) * 100.0;
            region.add(Rect::new(x, 0.0, x + 10.0, 10.0));
        }
        assert_eq!(region.rects().len(), 4);

        // Next to the first rect, so they merge with the least waste.
        region.add(Rect::new(11.0, 0.0, 20.0, 10.0));
        assert_eq!(region.rects().len(), 4);
        assert!(region.contains(Rect::new(0.0, 0.0, 20.0, 10.0)));
        assert!(region.contains(Rect::new(300.0, 0.0, 310.0, 10.0)));

        // Far from every rect, so the nearest two kept ones merge instead.
        region.add(Rect::new(1000.0, 0.0, 1010.0, 10.0));
        assert_eq!(region.rects().len(), 4);
        assert!(region.contains(Rect::new(1000.0, 0.0, 1010.0, 10.0)));
        assert!(region.contains(Rect::new(0.0, 0.0, 110.0, 10.0)));
    }

    #[test]
    fn regions_without_slots_fill_at_once() {
        let mut region = DamageRegion::<0>::new();
        region.add(Rect::new(0.0, 0.0, 10.0, 10.0));

        assert!(region.is_full());
    }

    #[test]
    fn physical_rects_grow_to_whole_pixels_inside_the_viewport() {
        let mut region: DamageRegion = DamageRegion::new();
        region.add(Rect::new(0.25, 0.5, 10.25, 10.75));
        region.add(Rect::new(500.0, 0.0, 510.0, 10.0));

        let physical = region.to_physical(2.0, Rect::new(0.0, 0.0, 200.0, 200.0));

        assert_eq!(physical.rects(), &[Rect::new(0.0, 1.0, 21.0, 22.0)]);
    }

    #[test]
    fn edges_touching_do_not_intersect() {
        let mut region: DamageRegion = DamageRegion::new();
        region.add(Rect::new(0.0, 0.0, 10.0, 10.0));

        assert!(!region.intersects(Rect::new(10.0, 0.0, 20.0, 10.0)));
        assert!(region.intersects(Rect::new(9.0, 0.0, 20.0, 10.0)));
    }
}
