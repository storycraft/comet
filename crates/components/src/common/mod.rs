//! Logic shared by the components: callbacks, two-way values, and the
//! interaction states of controls.

use std::{fmt, rc::Rc};

use comet_geometry::{AutoValue, unit::px};
use comet_paint::style::UserSelect;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::{FlexStyled, Styled},
    view::IntoView,
};
use comet_shell::{
    cursor::CursorIcon,
    event::{ClickEvent, EventCx, Handler},
    listeners::on_frame_while,
    style::InputStyled,
};
use comet_tree::node::NodeKey;
use peniko::Color;
use reactive_graph::{
    computed::Memo,
    effect::RenderEffect,
    graph::untrack,
    owner::{Owner, StoredValue},
    signal::{ReadSignal, RwSignal, signal},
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

/// A value a control shows and changes: its own state, a signal of the
/// application, or a value the application controls.
///
/// Created from an [`RwSignal`], which the control reads and sets, with
/// [`Model::new`] for state of the control itself, or with
/// [`Model::controlled`] for a value the application sets itself when the
/// control asks.
pub struct Model<T: Send + Sync + 'static> {
    value: Signal<T>,
    set: Rc<dyn Fn(T)>,
}

impl<T: Clone + Send + Sync + 'static> Model<T> {
    /// State of the control, starting at `initial`.
    pub fn new(initial: T) -> Self {
        RwSignal::new(initial).into()
    }

    /// A value read from `value`, which the control asks to change by
    /// calling `set`.
    pub fn controlled(value: impl Into<Signal<T>>, set: impl Fn(T) + 'static) -> Self {
        Self {
            value: value.into(),
            set: Rc::new(set),
        }
    }

    /// The current value, tracked.
    pub fn get(&self) -> T {
        self.value.get()
    }

    pub fn get_untracked(&self) -> T {
        self.value.get_untracked()
    }

    /// Ask to change the value to `value`.
    pub fn set(&self, value: T) {
        (self.set)(value)
    }

    /// The value as a signal.
    pub fn signal(&self) -> Signal<T> {
        self.value
    }
}

impl<T: Send + Sync> Clone for Model<T> {
    fn clone(&self) -> Self {
        Self {
            value: self.value,
            set: self.set.clone(),
        }
    }
}

impl<T: Clone + Send + Sync + 'static> From<RwSignal<T>> for Model<T> {
    fn from(signal: RwSignal<T>) -> Self {
        Self {
            value: signal.into(),
            set: Rc::new(move |value| signal.set(value)),
        }
    }
}

impl<T: Send + Sync> fmt::Debug for Model<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Model").finish_non_exhaustive()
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

/// Fade `node` while `disabled`.
pub fn fade_disabled(node: NodeBuild<'_>, disabled: Signal<bool>) -> NodeBuild<'_> {
    node.opacity(Signal::derive(
        move || if disabled.get() { 0.5 } else { 1.0 },
    ))
}

/// A component function building a view, called again each time a control
/// flow component builds its content. Created from any
/// `Fn(&UiCx) -> impl IntoView` closure.
#[derive(Clone)]
pub struct ViewFn(Rc<ViewFnInner>);

type ViewFnInner = dyn Fn(&UiCx) -> Vec<NodeKey>;

impl ViewFn {
    pub fn new<V: IntoView>(f: impl Fn(&UiCx) -> V + 'static) -> Self {
        Self(Rc::new(move |cx| f(cx).into_iter().collect()))
    }

    pub fn call(&self, cx: &UiCx) -> Vec<NodeKey> {
        (self.0)(cx)
    }
}

impl<F, V> From<F> for ViewFn
where
    F: Fn(&UiCx) -> V + 'static,
    V: IntoView,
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

/// Content built under its own owner, cleaned up when it is replaced.
///
/// Control flow components build each piece of content under a child of
/// their own owner, outside of the effect deciding what to show: an
/// effect's owner is cleaned up every time it runs again.
pub(crate) struct Branch {
    cx: UiCx,
    owner: Option<Owner>,
}

impl Branch {
    pub fn new(cx: &UiCx) -> Self {
        Self {
            cx: cx.clone(),
            owner: None,
        }
    }

    /// Build the view of `f` under a new child owner, without tracking the
    /// signals it reads, replacing the earlier content's owner.
    pub fn build<V: IntoView>(&mut self, f: impl FnOnce(&UiCx) -> V) -> Vec<NodeKey> {
        self.dispose();
        let (owner, nodes) = build_owned(&self.cx, f);
        self.owner = Some(owner);
        nodes
    }

    /// Clean up the owner of the content.
    pub fn dispose(&mut self) {
        if let Some(owner) = self.owner.take() {
            owner.cleanup();
        }
    }
}

/// Build the view of `f` under a new child owner of `cx`, without tracking
/// the signals it reads. Returns the owner, to clean up with the view.
pub(crate) fn build_owned<V: IntoView>(
    cx: &UiCx,
    f: impl FnOnce(&UiCx) -> V,
) -> (Owner, Vec<NodeKey>) {
    let owner = cx.owner().child();
    let child = UiCx::with_owner(cx.tree().clone(), owner.clone());
    let nodes = untrack(|| owner.with(|| f(&child).into_iter().collect()));

    (owner, nodes)
}

/// Keep `effect` until the current owner is cleaned up.
pub(crate) fn keep<T: 'static>(effect: RenderEffect<T>) {
    StoredValue::new_local(effect);
}

/// A value following `target` over `duration` seconds for a change of 1,
/// moving at a constant speed, frame by frame.
pub fn tween(target: Signal<f64>, duration: f64) -> ReadSignal<f64> {
    let (value, set_value) = signal(target.get_untracked());
    let moving = Memo::new(move |_| value.get() != target.get());

    on_frame_while(moving, move |_, frame| {
        let (from, to) = (value.get_untracked(), target.get_untracked());
        let step = frame.delta.as_secs_f64() / duration.max(f64::EPSILON);
        let next = if from < to {
            (from + step).min(to)
        } else {
            (from - step).max(to)
        };
        set_value.set(next);
    });

    value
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

    style(node).children(move |cx| {
        let bar = |inset, size| {
            cx.div()
                .position(taffy::Position::Absolute)
                .inset(inset)
                .size(size)
                .background(solid(color))
                .build()
        };
        [
            bar(
                sides(px(0), px(0), auto(), auto()),
                size(px(thickness), percent(100)),
            ),
            bar(
                sides(auto(), auto(), px(0), px(0)),
                size(percent(100), px(thickness)),
            ),
        ]
    })
}
