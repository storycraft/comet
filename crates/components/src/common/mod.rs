//! Logic shared by the components: callbacks and the
//! interaction states of controls.

use std::{fmt, rc::Rc, time::Duration};

use comet_accesskit::reactivity::AxStyled;
use comet_geometry::{AutoValue, unit::px};
use comet_paint::style::{Paint, UserSelect};
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    region::Region,
    style::{FlexStyled, Styled},
};
use comet_shell::{
    cursor::CursorIcon,
    event::{ClickEvent, EventCx, Handler},
    style::InputStyled,
};
use comet_transition::{Transition, easing};
use comet_tree::node::NodeKey;
use peniko::Color;
use reactive_graph::{
    effect::RenderEffect,
    graph::untrack,
    owner::{Owner, StoredValue},
    signal::{ReadSignal, signal},
    traits::{Get, GetUntracked, Set},
    wrappers::read::Signal,
};
use ui_events::keyboard::{Key, KeyboardEvent, NamedKey};

pub(crate) mod palette;

use self::palette::solid;

/// Run `handler`, if any, with `cx` and `event`, forwarding an event from
/// a handler of the component.
pub(crate) fn emit<E>(handler: &Option<Handler<E>>, cx: &mut EventCx, event: &E) {
    if let Some(handler) = handler {
        handler.call(cx, event);
    }
}

/// Interaction states of a control, followed by handlers registered with
/// [`interaction`].
#[derive(Debug, Clone, Copy)]
pub struct Interaction {
    /// Whether a pointer is over the control.
    pub hovered: ReadSignal<bool>,
    /// Whether the control has focus.
    pub focused: ReadSignal<bool>,
    /// Whether a pointer button is held down on the control. Always `false`
    /// without [`Track::press`].
    pub pressed: ReadSignal<bool>,
}

/// Which states [`interaction`] follows, each registering its own handlers.
#[derive(Debug, Clone, Copy, Default)]
pub struct Track {
    /// Pointer enter and leave handlers.
    pub hover: bool,
    /// Focus and blur handlers.
    pub focus: bool,
    /// Pointer down and up handlers.
    pub press: bool,
}

impl Track {
    pub const ALL: Self = Self {
        hover: true,
        focus: true,
        press: true,
    };

    /// Hover and focus, leaving the pointer buttons to the control.
    pub const HOVER_FOCUS: Self = Self {
        hover: true,
        focus: true,
        press: false,
    };
}

/// Follow the interaction states `track` asks for on `node`, registering
/// their handlers.
pub fn interaction(node: NodeBuild<'_>, track: Track) -> (NodeBuild<'_>, Interaction) {
    let (hovered, set_hovered) = signal(false);
    let (focused, set_focused) = signal(false);
    let (pressed, set_pressed) = signal(false);

    let mut node = node;
    if track.hover {
        node = node.on_hover(move |hovered| {
            set_hovered.set(hovered);
            if !hovered {
                set_pressed.set(false);
            }
        });
    }
    if track.focus {
        node = node
            .on_focus(move |_, _| set_focused.set(true))
            .on_blur(move |_, _| set_focused.set(false));
    }
    if track.press {
        node = node
            .on_pointer_down(move |_, _| set_pressed.set(true))
            .on_pointer_up(move |_, _| set_pressed.set(false));
    }

    (
        node,
        Interaction {
            hovered,
            focused,
            pressed,
        },
    )
}

/// Make `node` a focusable control the pointer and keys activate, calling
/// `activate` on clicks, on Enter when pressed and on Space when released,
/// unless `disabled`.
pub fn activatable<'a>(
    node: NodeBuild<'a>,
    disabled: Signal<bool>,
    activate: impl Fn(&mut EventCx, &ClickEvent) + 'static,
) -> NodeBuild<'a> {
    let activate = Rc::new(activate);
    let key_down = activate.clone();
    let key_up = activate.clone();

    node.focusable(Signal::derive(move || !disabled.get()))
        .cursor(Signal::derive(move || {
            AutoValue::Value(Some(if disabled.get() {
                CursorIcon::NotAllowed
            } else {
                CursorIcon::Pointer
            }))
        }))
        // Pressing the label activates, without selecting it.
        .selectable(AutoValue::Value(UserSelect::None))
        .on_click(move |cx, event| {
            if !disabled.get_untracked() {
                activate(cx, event)
            }
        })
        .on_key_down(move |cx, event| {
            if disabled.get_untracked() {
                return;
            }
            match activation_key(event) {
                Some(Activation::Enter) => {
                    cx.prevent_default();
                    key_down(cx, &KEY_CLICK);
                }
                // Activated on release, like a pointer button.
                Some(Activation::Space) => cx.prevent_default(),
                None => {}
            }
        })
        .on_key_up(move |cx, event| {
            if !disabled.get_untracked() && activation_key(event) == Some(Activation::Space) {
                cx.prevent_default();
                key_up(cx, &KEY_CLICK);
            }
        })
}

/// The click of an activation from the keyboard.
pub const KEY_CLICK: ClickEvent = ClickEvent {
    button: None,
    count: 1,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Activation {
    Enter,
    Space,
}

fn activation_key(event: &KeyboardEvent) -> Option<Activation> {
    match &event.key {
        Key::Named(NamedKey::Enter) => Some(Activation::Enter),
        Key::Character(text) if text == " " => Some(Activation::Space),
        _ => None,
    }
}

/// Draw a focus ring around `node` while `focused`.
pub fn focus_ring(node: NodeBuild<'_>, focused: ReadSignal<bool>) -> NodeBuild<'_> {
    let ring = palette::FOCUS_RING;

    node.outline_width(px(2))
        .outline_offset(px(2))
        .outline_fill(Signal::derive(move || {
            solid(if focused.get() {
                ring
            } else {
                Color::TRANSPARENT
            })
        }))
}

/// Fade `node` while `disabled`, and mark it [disabled](AxStyled::disabled).
pub fn mark_disabled(node: NodeBuild<'_>, disabled: Signal<bool>) -> NodeBuild<'_> {
    node.opacity(Signal::derive(
        move || if disabled.get() { 0.5 } else { 1.0 },
    ))
    .disabled(disabled)
}

/// A component function building nodes, called again each time a control
/// flow component builds its content. Created from any `Fn(&UiCx)`
/// closure; the value it returns is dropped.
#[derive(Clone)]
pub struct ViewFn(Rc<dyn Fn(&UiCx)>);

impl ViewFn {
    pub fn new<R>(f: impl Fn(&UiCx) -> R + 'static) -> Self {
        Self(Rc::new(move |cx| {
            f(cx);
        }))
    }

    pub fn call(&self, cx: &UiCx) {
        (self.0)(cx)
    }
}

impl<F, R> From<F> for ViewFn
where
    F: Fn(&UiCx) -> R + 'static,
{
    fn from(f: F) -> Self {
        Self::new(f)
    }
}

impl fmt::Debug for ViewFn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ViewFn").finish_non_exhaustive()
    }
}

/// Content of a region built under its own owner, cleaned up when it is
/// replaced.
///
/// Control flow components build each piece of content under a child of
/// their own owner, outside of the effect deciding what to show: an
/// effect's owner is cleaned up every time it runs again.
pub(crate) struct Branch {
    cx: UiCx,
    region: Region,
    owner: Option<Owner>,
}

impl Branch {
    /// A branch building into a new region appended to the parent of `cx`.
    pub fn new(cx: &UiCx) -> Self {
        Self {
            region: cx.region(),
            cx: cx.clone(),
            owner: None,
        }
    }

    /// Delete the content and clean up its owner, then build `f` at the
    /// end of the region under a new child owner, without tracking the
    /// signals it reads.
    pub fn replace<R>(&mut self, f: impl FnOnce(&UiCx) -> R) -> R {
        self.clear();
        let region = self.region.clone();
        let (owner, value) = build_owned(&self.cx, |cx| region.build(cx, f));
        self.owner = Some(owner);
        value
    }

    /// Delete the content and clean up its owner.
    pub fn clear(&mut self) {
        self.region.clear();
        if let Some(owner) = self.owner.take() {
            owner.cleanup();
        }
    }
}

/// Run `f` with `cx` under a new child owner of its owner, without tracking
/// the signals it reads. Returns the owner, to clean up with the nodes `f`
/// built.
pub(crate) fn build_owned<R>(cx: &UiCx, f: impl FnOnce(&UiCx) -> R) -> (Owner, R) {
    let owner = cx.owner().child();
    let mut child = UiCx::with_owner(cx.tree().clone(), owner.clone());
    if let Some(parent) = cx.parent() {
        child = child.within(parent);
    }
    let value = untrack(|| owner.with(|| f(&child)));

    (owner, value)
}

/// Keep `effect` until the current owner is cleaned up.
pub(crate) fn keep<T: 'static>(effect: RenderEffect<T>) {
    StoredValue::new_local(effect);
}

/// How long interaction states take to change colours and positions.
pub(crate) const TRANSITION: Duration = Duration::from_millis(120);

/// A solid paint of `color`, fading to each new colour over [`TRANSITION`].
pub(crate) fn fade(color: impl Fn() -> Color + Send + Sync + 'static) -> Signal<Paint> {
    let color = Transition::new(Signal::derive(color), TRANSITION, easing::ease_out);
    Signal::derive(move || solid(color.get()))
}

/// Add `content` to the contents of `cx`'s tree, removed once the current
/// owner is cleaned up.
pub fn own_content(
    cx: &UiCx,
    content: impl comet_content::Content + 'static,
) -> comet_content::ContentId {
    struct Owned {
        tree: std::rc::Weak<std::cell::RefCell<comet_reactivity::tree::UiTree>>,
        id: comet_content::ContentId,
    }

    impl Drop for Owned {
        fn drop(&mut self) {
            if let Some(tree) = self.tree.upgrade()
                && let Ok(mut tree) = tree.try_borrow_mut()
            {
                tree.contents.remove(self.id);
            }
        }
    }

    let id = cx.tree().borrow_mut().contents.insert(content);
    StoredValue::new_local(Owned {
        tree: Rc::downgrade(cx.tree()),
        id,
    });
    id
}

/// An L of two bars `thickness` wide along the right and bottom edges of
/// a `width` by `height` box, styled by `style`, such as turned into a
/// check mark or a chevron. Drawn with bars, as borders are stroked as wide
/// as their widest side on every side.
pub(crate) fn corner_mark<'a>(
    cx: &'a UiCx,
    (width, height): (f64, f64),
    thickness: f64,
    color: Color,
    style: impl FnOnce(NodeBuild<'a>) -> NodeBuild<'a>,
) -> NodeKey {
    use comet_geometry::unit::{auto, percent, sides, size};

    let node = cx
        .div()
        .size(size(px(width), px(height)))
        .position(taffy::Position::Relative)
        .flex_shrink(0.0);

    let node = style(node);
    let node_key = node.append();
    let cx = &cx.within(node_key);
    let bar = |inset, size| {
        cx.div()
            .position(taffy::Position::Absolute)
            .inset(inset)
            .size(size)
            .background(solid(color))
            .append()
    };
    bar(
        sides(px(0), px(0), auto(), auto()),
        size(px(thickness), percent(100)),
    );
    bar(
        sides(auto(), auto(), px(0), px(0)),
        size(percent(100), px(thickness)),
    );
    node_key
}
