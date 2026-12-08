//! A set of rectangles to repaint, in physical pixels.

use arrayvec::ArrayVec;

/// A rectangle of physical pixels to repaint, from `(x0, y0)` to
/// `(x1, y1)`, ends excluded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct DamageRect {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}

impl DamageRect {
    pub const fn new(x0: u32, y0: u32, x1: u32, y1: u32) -> Self {
        Self { x0, y0, x1, y1 }
    }

    pub const fn width(self) -> u32 {
        self.x1.saturating_sub(self.x0)
    }

    pub const fn height(self) -> u32 {
        self.y1.saturating_sub(self.y0)
    }

    pub const fn area(self) -> u64 {
        self.width() as u64 * self.height() as u64
    }

    /// Whether the rectangle covers no area.
    pub const fn is_empty(self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }

    /// The smallest rectangle covering both.
    pub fn union(self, other: Self) -> Self {
        Self::new(
            self.x0.min(other.x0),
            self.y0.min(other.y0),
            self.x1.max(other.x1),
            self.y1.max(other.y1),
        )
    }

    /// The area both cover, empty when they do not overlap.
    pub fn intersect(self, other: Self) -> Self {
        let x0 = self.x0.max(other.x0);
        let y0 = self.y0.max(other.y0);

        Self::new(
            x0,
            y0,
            self.x1.min(other.x1).max(x0),
            self.y1.min(other.y1).max(y0),
        )
    }

    /// Whether `self` covers `other`.
    pub const fn contains(self, other: Self) -> bool {
        self.x0 <= other.x0 && self.y0 <= other.y0 && self.x1 >= other.x1 && self.y1 >= other.y1
    }

    /// Whether both share some area, not just an edge.
    pub const fn overlaps(self, other: Self) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
    }
}

/// The area of a scene to repaint, in physical pixels, as at most `N`
/// rectangles, or the whole scene.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DamageRegion<const N: usize = 8> {
    rects: ArrayVec<DamageRect, N>,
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
    pub fn rects(&self) -> &[DamageRect] {
        &self.rects
    }

    /// The union of the rectangles. `None` when the region is empty or
    /// [full](Self::is_full).
    pub fn bounds(&self) -> Option<DamageRect> {
        self.rects.iter().copied().reduce(DamageRect::union)
    }

    /// Add `rect` to the region. Rectangles without area are ignored.
    pub fn add(&mut self, rect: DamageRect) {
        if self.full || rect.is_empty() || self.contains(rect) {
            return;
        }

        self.rects.retain(|kept| !rect.contains(*kept));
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
    pub fn intersects(&self, rect: DamageRect) -> bool {
        self.full || self.rects.iter().any(|kept| kept.overlaps(rect))
    }

    /// Whether `rect` is inside one rectangle of the region. Always `true`
    /// for a full region.
    pub fn contains(&self, rect: DamageRect) -> bool {
        self.full || self.rects.iter().any(|kept| kept.contains(rect))
    }

    pub fn clear(&mut self) {
        self.rects.clear();
        self.full = false;
    }

    /// Insert `rect`, which no rectangle covers or is covered by, merging
    /// the cheapest pair of the rectangles and `rect` when all `N` slots
    /// are taken.
    fn insert(&mut self, rect: DamageRect) {
        if self.rects.try_push(rect).is_ok() {
            return;
        }

        if N == 0 {
            self.add_full();
            return;
        }

        // `rect` takes index `N`, after the kept rectangles.
        let at = |i: usize| if i == N { rect } else { self.rects[i] };
        let mut best = (0, N, u64::MAX);

        for i in 0..N {
            for j in i + 1..=N {
                let (a, b) = (at(i), at(j));
                // The union covers both, so it is never smaller.
                let waste = a.union(b).area().saturating_sub(a.area() + b.area());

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
            if !merged.contains(rect) {
                self.rects.push(rect);
            }
        } else {
            self.rects.swap_remove(i);
        }

        // Merging can swallow other rectangles.
        self.rects.retain(|kept| !merged.contains(*kept));
        self.rects.push(merged);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x0: u32, y0: u32, x1: u32, y1: u32) -> DamageRect {
        DamageRect::new(x0, y0, x1, y1)
    }

    #[test]
    fn rects_inside_others_are_dropped() {
        let mut region: DamageRegion = DamageRegion::new();
        region.add(r(10, 10, 20, 20));
        region.add(r(12, 12, 18, 18));
        assert_eq!(region.rects(), &[r(10, 10, 20, 20)]);

        region.add(r(0, 0, 30, 30));
        assert_eq!(region.rects(), &[r(0, 0, 30, 30)]);
    }

    #[test]
    fn empty_rects_are_ignored_and_full_regions_cover_all() {
        let mut region: DamageRegion = DamageRegion::new();
        region.add(r(5, 5, 5, 10));
        assert!(region.is_empty());

        region.add_full();
        assert!(region.is_full());
        assert!(region.intersects(r(100, 100, 101, 101)));
    }

    #[test]
    fn nearest_rects_merge_past_the_limit() {
        let mut region = DamageRegion::<4>::new();

        for i in 0..4 {
            let x = i * 100;
            region.add(r(x, 0, x + 10, 10));
        }
        assert_eq!(region.rects().len(), 4);

        // Next to the first rect, so they merge with the least waste.
        region.add(r(11, 0, 20, 10));
        assert_eq!(region.rects().len(), 4);
        assert!(region.contains(r(0, 0, 20, 10)));
        assert!(region.contains(r(300, 0, 310, 10)));

        // Far from every rect, so the nearest two kept ones merge instead.
        region.add(r(1000, 0, 1010, 10));
        assert_eq!(region.rects().len(), 4);
        assert!(region.contains(r(1000, 0, 1010, 10)));
        assert!(region.contains(r(0, 0, 110, 10)));
    }

    #[test]
    fn regions_without_slots_fill_at_once() {
        let mut region = DamageRegion::<0>::new();
        region.add(r(0, 0, 10, 10));

        assert!(region.is_full());
    }

    #[test]
    fn edges_touching_do_not_intersect() {
        let mut region: DamageRegion = DamageRegion::new();
        region.add(r(0, 0, 10, 10));

        assert!(!region.intersects(r(10, 0, 20, 10)));
        assert!(region.intersects(r(9, 0, 20, 10)));
    }
}
