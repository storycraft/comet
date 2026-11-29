//! Selects: a button opening a list of options to choose from.

use comet_geometry::{AutoValue, unit::*};
use comet_layout::style::bx;
use comet_paint::style::UserSelect;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::{FlexStyled, Styled},
};
use comet_shell::{
    cursor::CursorIcon,
    listeners::{Phase, on_window_pointer},
    style::InputStyled,
};
use comet_tree::node::NodeKey;
use reactive_graph::{
    signal::signal,
    traits::{Get, GetUntracked, Set},
    wrappers::read::Signal,
};
use ui_events::{
    keyboard::{Key, NamedKey},
    pointer::PointerEvent,
};

use crate::{
    common::{
        Model, Track, activatable, corner_mark, fade_disabled, focus_ring, interaction,
        palette::{self, solid},
    },
    index::index,
    show::show,
};

/// An option of a [`select`]: a value and the label showing it.
#[derive(Debug, Clone, PartialEq)]
pub struct SelectOption<T> {
    pub value: T,
    pub label: String,
}

impl<T> SelectOption<T> {
    pub fn new(value: T, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
        }
    }
}

/// A button showing the label of the option `value` holds, or
/// `placeholder` if none does, opening the list of `options` below it.
/// Choosing an option sets `value` and closes the list, as does a press
/// outside of it, or Escape.
///
/// While focused and closed, Up and Down choose the previous or next
/// option; Enter or Space opens the list.
///
/// The node is an inline block, positioned relative, holding the button
/// and, while open, the list.
#[bon::builder(finish_fn = build)]
pub fn select<'a, T>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    /// The chosen value, `None` while none is.
    #[builder(into)]
    value: Model<Option<T>>,
    #[builder(into)] options: Signal<Vec<SelectOption<T>>>,
    /// Text shown while no option is chosen.
    #[builder(into, default = Signal::stored(String::new()))]
    placeholder: Signal<String>,
    /// Ignore input, faded.
    #[builder(into, default)]
    disabled: Signal<bool>,
) -> NodeKey
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let node = cx.div();
    let (open, set_open) = signal(false);
    let root = node.key();

    // A press outside of the select closes it.
    on_window_pointer(Phase::Capture, {
        let cx = cx.clone();
        move |event, pointer| {
            if !matches!(pointer, PointerEvent::Down(_)) || !open.get_untracked() {
                return;
            }
            let tree = cx.tree().borrow();
            let mut node = event.target();
            while let Some(current) = node {
                if current == root {
                    return;
                }
                node = tree.ui.parent(current);
            }
            set_open.set(false);
        }
    });

    let current = {
        let value = value.signal();
        Signal::derive(move || {
            let value = value.get();
            options
                .get()
                .into_iter()
                .find(|option| Some(&option.value) == value.as_ref())
                .map(|option| option.label)
        })
    };

    let node = node.role(accesskit::Role::ComboBox);
    let (node, state) = interaction(node, Track::HOVER_FOCUS);
    let node = activatable(node, disabled, move |_, _| {
        set_open.set(!open.get_untracked())
    });
    let node = fade_disabled(node, disabled);

    let keys = value.clone();
    let node = node.on_key_down(move |cx, event| {
        if disabled.get_untracked() {
            return;
        }
        let step: isize = match &event.key {
            Key::Named(NamedKey::Escape) if open.get_untracked() => {
                cx.prevent_default();
                set_open.set(false);
                return;
            }
            Key::Named(NamedKey::ArrowDown) => 1,
            Key::Named(NamedKey::ArrowUp) => -1,
            // Enter and Space activate.
            Key::Named(NamedKey::Enter) => {
                cx.prevent_default();
                set_open.set(!open.get_untracked());
                return;
            }
            Key::Character(text) if text == " " => {
                cx.prevent_default();
                return;
            }
            _ => return,
        };
        cx.prevent_default();

        let options = options.get_untracked();
        if options.is_empty() {
            return;
        }
        let chosen = keys.get_untracked();
        let position = options
            .iter()
            .position(|option| Some(&option.value) == chosen.as_ref());
        let next = match position {
            Some(position) => (position as isize + step).clamp(0, options.len() as isize - 1),
            None if step > 0 => 0,
            None => options.len() as isize - 1,
        };
        keys.set(Some(options[next as usize].value.clone()));
    });

    let (border, border_hover) = (palette::BORDER, palette::BORDER_HOVER);
    let node = node
        .display_outer(bx::DisplayOuter::Inline)
        .display_inner(bx::DisplayInner::FlowRoot)
        .min_size(size(px(160), auto()))
        .position(taffy::Position::Relative);

    style(node).children(move |cx| {
        let trigger = focus_ring(cx.div(), state.focused)
            .flex()
            .align_items(taffy::AlignItems::CENTER)
            .justify_content(taffy::JustifyContent::SPACE_BETWEEN)
            .gap(size(px(8), px(8)))
            .padding(axis(px(8), px(12)))
            .border(all(px(1)))
            .border_radius(all(px(palette::RADIUS)))
            .border_fill(Signal::derive(move || {
                solid(if state.hovered.get() || open.get() {
                    border_hover
                } else {
                    border
                })
            }))
            .background(solid(palette::SURFACE))
            .children(move |cx| {
                [
                    cx.text_with(move || current.get().unwrap_or_else(|| placeholder.get()))
                        .color(Signal::derive(move || {
                            AutoValue::Value(solid(if current.get().is_some() {
                                palette::TEXT
                            } else {
                                palette::MUTED
                            }))
                        }))
                        .build(),
                    // A chevron: an L pointing down, or up while open.
                    corner_mark(cx, (7.0, 7.0), 1.5, palette::MUTED, |node| {
                        node.margin(Signal::derive(move || {
                            let top = if open.get() { 3.0 } else { -3.0 };
                            sides(px(top), px(2), px(0), px(0))
                        }))
                        .transform(Signal::derive(move || {
                            kurbo::Affine::rotate(if open.get() {
                                -3.0 * core::f64::consts::FRAC_PI_4
                            } else {
                                core::f64::consts::FRAC_PI_4
                            })
                        }))
                    }),
                ]
            });

        let list = show(cx)
            .when(open)
            .children(move |cx: &comet_reactivity::cx::UiCx| {
                let value = value.clone();
                cx.div()
                    .role(accesskit::Role::ListBox)
                    .position(taffy::Position::Absolute)
                    .inset(sides(percent(100), auto(), auto(), px(0)))
                    .min_size(size(percent(100), auto()))
                    .margin(sides(px(4), px(0), px(0), px(0)))
                    .padding(axis(px(4), px(0)))
                    .z_index(AutoValue::Value(10))
                    .background(solid(palette::SURFACE))
                    .border(all(px(1)))
                    .border_fill(solid(palette::BORDER))
                    .border_radius(all(px(palette::RADIUS)))
                    .selectable(AutoValue::Value(UserSelect::None))
                    .children(move |cx| {
                        index(cx)
                            .each(options)
                            .children(
                                move |cx: &comet_reactivity::cx::UiCx,
                                      option: SelectOption<T>,
                                      _| {
                                    option_row(cx.div(), &value, option, set_open)
                                },
                            )
                            .build()
                    })
            })
            .build();

        std::iter::once(trigger).chain(list)
    })
}

/// The row of `option` in the list, choosing it when pressed.
fn option_row<T>(
    node: NodeBuild<'_>,
    value: &Model<Option<T>>,
    option: SelectOption<T>,
    set_open: reactive_graph::signal::WriteSignal<bool>,
) -> NodeKey
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    let (node, state) = interaction(
        node,
        Track {
            hover: true,
            ..Track::default()
        },
    );
    let chosen = {
        let value = value.signal();
        let option = option.value.clone();
        Signal::derive(move || value.get().as_ref() == Some(&option))
    };
    let value = value.clone();
    let label = option.label.clone();

    node.role(accesskit::Role::ListBoxOption)
        .cursor(AutoValue::Value(Some(CursorIcon::Pointer)))
        .padding(axis(px(6), px(12)))
        .font_weight(Signal::derive(move || {
            if chosen.get() {
                parley::FontWeight::SEMI_BOLD
            } else {
                parley::FontWeight::NORMAL
            }
        }))
        .background(Signal::derive(move || {
            solid(if state.hovered.get() {
                palette::SURFACE_PRESSED
            } else if chosen.get() {
                palette::SURFACE_HOVER
            } else {
                peniko::Color::TRANSPARENT
            })
        }))
        .on_click(move |cx, _| {
            cx.stop_propagation();
            value.set(Some(option.value.clone()));
            set_open.set(false);
        })
        .children(move |cx| cx.text(label).build())
}
