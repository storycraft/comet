//! Layers whose painted contents changed, for renderers keeping what each
//! layer paints between frames, such as in a texture.
//!
//! A layer's contents are what a
//! [`CometLayerPainter`](comet_paint::painter::CometLayerPainter) draws for
//! it: its owner and the fragments painting in it, in its owner's local
//! coordinates. The fragments of a scrolling layer are kept unscrolled, apart
//! from its owner. Where the layer is placed, its scroll offset, and its
//! transform, opacity, filters and blend mode, are applied when compositing
//! it, so changing them leaves its contents as they are.

use comet_layer::{PaintLayerKey, tree::PaintLayerTree};
use comet_layout::fragment::{BoxFragmentKey, FragmentRef, tree::FragmentTree};
use comet_prelayout::{
    dirty::{DirtyFlags, DirtyMap},
    input::{LayoutInputKey, tree::LayoutInputTree},
};
use comet_prepaint::selection::{caret::Caret, rects::SelectionRects};
use slotmap::SecondaryMap;

/// A layer as the last update saw it.
#[derive(Clone, Copy)]
struct Seen {
    owner: BoxFragmentKey,
    parent: Option<PaintLayerKey>,
    /// The last update reaching the layer.
    pass: u32,
}

/// Layers whose contents changed since the damage was last cleared.
#[derive(Default)]
pub(crate) struct LayerDamage {
    /// Every layer changed, such as after the viewport changed.
    all: bool,
    layers: SecondaryMap<PaintLayerKey, ()>,
    /// Layers of the last update.
    seen: SecondaryMap<PaintLayerKey, Seen>,
    pass: u32,
}

/// What an update reads from, after a successful layout.
pub(crate) struct DamageSources<'a> {
    pub inputs: &'a LayoutInputTree,
    pub dirty: &'a DirtyMap,
    pub fragments: &'a FragmentTree,
    pub layers: &'a PaintLayerTree,
    /// Selection rects of the previous layout and of this one.
    pub selection: (&'a SelectionRects, &'a SelectionRects),
    /// Carets of the previous layout and of this one.
    pub caret: (&'a Caret, &'a Caret),
    pub root: LayoutInputKey,
    pub root_layer: PaintLayerKey,
    /// The viewport or the scale factor changed: every layer changed.
    pub viewport_changed: bool,
}

impl LayerDamage {
    pub fn is_changed(&self, layer: PaintLayerKey) -> bool {
        self.all || self.layers.contains_key(layer)
    }

    /// Mark every layer changed.
    pub fn mark_all(&mut self) {
        self.all = true;
    }

    pub fn clear(&mut self) {
        self.all = false;
        self.layers.clear();
    }

    /// Find the layers changed by a layout, before its dirty flags are
    /// cleared.
    pub fn update(&mut self, sources: DamageSources<'_>) {
        if sources.viewport_changed {
            self.all = true;
        }

        self.mark_dirty(&sources);

        // The selection paints over the inline layouts holding it.
        let (previous, current) = sources.selection;
        for (owner, rects) in current.layouts() {
            if previous.get(owner) != rects {
                self.mark_selection(&sources, owner);
            }
        }
        for (owner, _) in previous.layouts() {
            if current.get(owner).is_empty() {
                self.mark_selection(&sources, owner);
            }
        }

        // The caret paints over the inline layout of its owner.
        let (previous, current) = sources.caret;
        if previous != current {
            for caret in [previous.get(), current.get()].into_iter().flatten() {
                self.mark_box(&sources, caret.owner);
            }
        }

        self.compare_layers(&sources);
    }

    /// Mark the layers enclosing the fragments of the items flagged
    /// [`DirtyFlags::PAINT`], walking down the items with flagged
    /// descendants. Layer changes alone only move or composite layers, and
    /// the layer structure is compared on its own.
    fn mark_dirty(&mut self, sources: &DamageSources<'_>) {
        let (inputs, dirty) = (sources.inputs, sources.dirty);
        let mut stack = vec![sources.root];

        while let Some(item) = stack.pop() {
            if inputs.items.get(item).is_none() {
                continue;
            }
            let entry = dirty.entry(item);

            if entry.flags.contains(DirtyFlags::PAINT) {
                self.mark_item(sources, item);
            }

            if entry.child_bits.contains(DirtyFlags::PAINT) {
                stack.extend(inputs.items.children(item));
            }
        }
    }

    /// Mark the layers the fragments of `item` paint in.
    fn mark_item(&mut self, sources: &DamageSources<'_>, item: LayoutInputKey) {
        let (fragments, layers) = (sources.fragments, sources.layers);

        for fragment in fragments.fragments(sources.inputs, item) {
            if let Some(layer) = layers.enclosing(fragments, fragment) {
                self.layers.insert(layer, ());
            }
        }
    }

    /// Mark the layers the selection of the inline layout of the box
    /// `owner` paints in: that of the owner, and those of the inline
    /// elements inside starting layers, which paint the selection over
    /// their pieces.
    fn mark_selection(&mut self, sources: &DamageSources<'_>, owner: BoxFragmentKey) {
        self.mark_box(sources, owner);

        let (fragments, layers) = (sources.fragments, sources.layers);
        let Some(inline) = fragments.inline_layout(owner) else {
            return;
        };
        for (index, item) in inline.items.iter().enumerate() {
            if item.is_line() || item.is_run() {
                continue;
            }
            let piece = FragmentRef::Inline {
                owner,
                index: index as u32,
            };
            if let Some(layer) = layers.enclosing(fragments, piece) {
                self.layers.insert(layer, ());
            }
        }
    }

    /// Mark the layer the box `key` paints in. Boxes no longer laid out
    /// are left out.
    fn mark_box(&mut self, sources: &DamageSources<'_>, key: BoxFragmentKey) {
        if sources.fragments.get(key).is_none() {
            return;
        }

        if let Some(layer) = sources
            .layers
            .enclosing(sources.fragments, FragmentRef::Box(key))
        {
            self.layers.insert(layer, ());
        }
    }

    /// Compare the layers with those of the last update. A layer gaining or
    /// losing a child layer paints the fragments of its child differently.
    /// Scrolling only moves contents when compositing, changing no layer.
    fn compare_layers(&mut self, sources: &DamageSources<'_>) {
        let tree = &sources.layers.layers;
        self.pass = self.pass.wrapping_add(1);
        let pass = self.pass;

        for layer in tree.descendants(sources.root_layer) {
            let item = &tree[layer];
            let parent = tree.parent(layer);
            let now = Seen {
                owner: item.owner,
                parent,
                pass,
            };

            match self.seen.insert(layer, now) {
                None => {
                    self.layers.insert(layer, ());
                    if let Some(parent) = parent {
                        self.layers.insert(parent, ());
                    }
                }
                Some(before) => {
                    if before.owner != now.owner || before.parent != now.parent {
                        self.layers.insert(layer, ());
                        for parent in [before.parent, parent].into_iter().flatten() {
                            self.layers.insert(parent, ());
                        }
                    }
                }
            }
        }

        // Layers not reached were deleted, or are outside the root.
        let layers = &mut self.layers;
        self.seen.retain(|_, seen| {
            let kept = seen.pass == pass;
            if !kept && let Some(parent) = seen.parent {
                layers.insert(parent, ());
            }
            kept
        });
    }
}
