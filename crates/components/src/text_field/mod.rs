//! Text fields.
//!
//! A field shows its text in one text node, and its caret is the window's
//! collapsed selection in it, drawn natively while the field is focused,
//! with [`caret_visibility`](comet_reactivity::style::Styled::caret_visibility).
//! Pointer selection is the window's: a press in the field selects in its
//! text node, which the field takes as its caret, and a drag selects a
//! range the next edit replaces.

use comet_accesskit::reactivity::AxStyled;
use std::rc::Rc;

use comet_geom::{AutoValue, Point, unit::*};
use comet_prelayout::style::bx;
use comet_prepaint::{
    selection::{Affinity, Selection, TextPosition},
    style::UserSelect,
};
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::Styled,
};
use comet_shell::{
    animation::animate_while, cursor::CursorIcon, event::Handler, style::InputStyled,
    view::state::use_view,
};
use comet_tree::node::NodeKey;
use reactive_graph::{
    effect::RenderEffect,
    signal::{RwSignal, signal},
    traits::{Get, GetUntracked, Set, Track as _, Update},
    wrappers::read::Signal,
};
use ui_events::keyboard::{Key, Modifiers, NamedKey};

use crate::common::{
    Track, emit, fade, focus_ring, interaction, keep, mark_disabled,
    palette::{self, solid},
};

/// Seconds the caret takes to blink on and off.
const BLINK: f64 = 1.0;

/// Padding left and right of the text.
const PADDING_X: f64 = 10.0;

/// A field editing the text of `value`, showing `placeholder` while empty.
/// Typing inserts at the caret, replacing the selected range; Backspace and
/// Delete erase, the arrow keys, Home and End move the caret, Ctrl+A
/// selects everything, and Enter calls `on_submit` with the text.
///
/// The node is an inline block 200px wide, showing its text on one line
/// that scrolls horizontally to keep the caret in view.
#[bon::builder(finish_fn = build)]
pub fn text_field<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    /// The text, starting empty by default.
    #[builder(default = RwSignal::new(String::new()))]
    value: RwSignal<String>,
    #[builder(into)] placeholder: Option<Signal<String>>,
    /// Ignore input, faded.
    #[builder(into, default)]
    disabled: Signal<bool>,
    /// Called with the text when Enter is pressed.
    on_submit: Option<Handler<String>>,
) -> NodeKey {
    let node = cx.div();
    let window = use_view();
    let text = value;

    // The caret, a byte offset into the text.
    let caret = RwSignal::new(text.get_untracked().len());
    // The range selected in the field with the pointer, if any.
    let range = RwSignal::new(None::<(usize, usize)>);
    let (blink, set_blink) = signal(0.0);

    // Children are built detached, before the node, whose handlers refer to
    // them, and placed in it once it is built.
    let field = cx.text_with(move || text.get()).append();
    let hint = cx
        .text_with(move || match placeholder {
            Some(placeholder) if text.get().is_empty() => placeholder.get(),
            _ => String::new(),
        })
        .selectable(AutoValue::Value(UserSelect::None))
        .color(AutoValue::Value(solid(palette::MUTED)))
        .append();

    // A collapsed selection at `position` of the text.
    let at = move |position: usize| {
        Some(Selection::collapsed(TextPosition::new(
            field,
            position,
            Affinity::Downstream,
        )))
    };

    // Moves the caret to `position`, collapsing the window's selection
    // there.
    let place = Rc::new(move |position: usize| {
        caret.set(position);
        range.set(None);
        set_blink.set(0.0);
        if let Some(window) = &window {
            window.selection.set(at(position));
        }
    });

    // Follow the window's selection while it is in the field.
    if let Some(window) = use_view() {
        let effect = RenderEffect::new(move |_| {
            let selection = window.selection.get();
            let length = text.get_untracked().len();
            let offset = |position: TextPosition| {
                if position.node == field {
                    Some(boundary(&text.get_untracked(), position.index.min(length)))
                } else if position.node == hint {
                    // After the text, past its end.
                    Some(length)
                } else {
                    None
                }
            };
            let Some((anchor, extent)) = selection
                .and_then(|selection| Some((offset(selection.anchor)?, offset(selection.extent)?)))
            else {
                range.set(None);
                return;
            };

            if anchor == extent {
                range.set(None);
                if anchor != caret.get_untracked() {
                    caret.set(anchor);
                    set_blink.set(0.0);
                }
                // Kept in the text, at a character boundary within it.
                if selection.is_some_and(|selection| {
                    selection.extent.node != field || selection.extent.index != anchor
                }) {
                    window.selection.set(at(anchor));
                }
            } else {
                range.set(Some((anchor.min(extent), anchor.max(extent))));
            }
        });
        keep(effect);
    }

    let node = node.role(accesskit::Role::TextInput).value(text);
    let node = match placeholder {
        Some(placeholder) => node.placeholder(placeholder),
        None => node,
    };
    let (node, state) = interaction(node, Track::HOVER_FOCUS);
    let node = focus_ring(node, state.focused);
    let node = mark_disabled(node, disabled);

    // Gaining the focus puts the caret back where it was, unless the
    // selection is already in the field, such as from the press focusing it.
    if let Some(window) = use_view() {
        let effect = RenderEffect::new(move |_| {
            if !state.focused.get() {
                return;
            }
            let inside = window
                .selection
                .get_untracked()
                .is_some_and(|selection| [field, hint].contains(&selection.extent.node));
            if !inside {
                set_blink.set(0.0);
                window.selection.set(at(caret.get_untracked()));
            }
        });
        keep(effect);
    }

    // Blinks while focused, shown at the start of each period.
    animate_while(cx, node.key(), state.focused, move |delta| {
        set_blink.update(|blink| *blink = (*blink + delta.as_secs_f64() / BLINK).fract())
    });

    let model = value;
    let node = node
        .focusable(Signal::derive(move || !disabled.get()))
        .cursor(AutoValue::Value(Some(CursorIcon::Text)))
        .selectable(AutoValue::Value(UserSelect::Contain))
        .selection_fill(AutoValue::Value(solid(palette::SELECTION)))
        .on_key_down(move |cx, event| {
            if disabled.get_untracked() {
                return;
            }
            let shortcut = event
                .modifiers
                .intersects(Modifiers::CONTROL | Modifiers::META);
            let current = model.get_untracked();
            let at = boundary(&current, caret.get_untracked());
            let (start, end) = range.get_untracked().unwrap_or((at, at));
            let replace = |with: &str, start: usize, end: usize| {
                let mut edited = String::with_capacity(current.len() + with.len());
                edited.push_str(&current[..start]);
                edited.push_str(with);
                edited.push_str(&current[end..]);
                model.set(edited);
                place(start + with.len());
            };

            match &event.key {
                Key::Character(typed) if shortcut => {
                    if typed.eq_ignore_ascii_case("a") {
                        // Select everything.
                        if let Some(window) = use_view() {
                            window.selection.set(Some(Selection::new(
                                TextPosition::new(field, 0, Affinity::Downstream),
                                TextPosition::new(field, current.len(), Affinity::Upstream),
                            )));
                        }
                    } else {
                        return;
                    }
                }
                Key::Character(typed) if !typed.chars().any(char::is_control) => {
                    replace(typed, start, end)
                }
                Key::Named(NamedKey::Backspace) => {
                    if start != end {
                        replace("", start, end);
                    } else if let Some(previous) = previous(&current, at) {
                        replace("", previous, at);
                    }
                }
                Key::Named(NamedKey::Delete) => {
                    if start != end {
                        replace("", start, end);
                    } else if let Some(next) = next(&current, at) {
                        replace("", at, next);
                    }
                }
                Key::Named(NamedKey::ArrowLeft) => match range.get_untracked() {
                    Some((start, _)) => place(start),
                    None => place(previous(&current, at).unwrap_or(at)),
                },
                Key::Named(NamedKey::ArrowRight) => match range.get_untracked() {
                    Some((_, end)) => place(end),
                    None => place(next(&current, at).unwrap_or(at)),
                },
                Key::Named(NamedKey::Home | NamedKey::ArrowUp) => place(0),
                Key::Named(NamedKey::End | NamedKey::ArrowDown) => place(current.len()),
                Key::Named(NamedKey::Enter) => emit(&on_submit, cx, &current),
                _ => return,
            }
            cx.prevent_default();
        });

    let (border, border_hover, accent) = (palette::BORDER, palette::BORDER_HOVER, palette::ACCENT);
    let node = node
        .display_outer(bx::DisplayOuter::Inline)
        .display_inner(bx::DisplayInner::FlowRoot)
        .size(size(px(200), auto()))
        .overflow(Point::new(taffy::Overflow::Scroll, taffy::Overflow::Hidden))
        .text_wrap_mode(parley::TextWrapMode::NoWrap)
        .padding(axis(px(8), px(PADDING_X)))
        .border(all(px(1)))
        .border_radius(all(px(palette::RADIUS)))
        .background(solid(palette::SURFACE))
        .border_fill(fade(move || {
            if state.focused.get() {
                accent
            } else if state.hovered.get() {
                border_hover
            } else {
                border
            }
        }));

    // The caret shows while focused, at the start of each blink period.
    // Only a collapsed selection has one.
    let node = node
        .caret_visibility(Signal::derive(move || {
            state.focused.get() && blink.get() < 0.5
        }))
        .caret_color(palette::TEXT);

    // Holds a line open while the text is empty, as tall as the caret was
    // when it was a box, reaching below the baseline.
    let strut = cx
        .div()
        .display_outer(bx::DisplayOuter::Inline)
        .display_inner(bx::DisplayInner::FlowRoot)
        .size(size(px(0), em(1.2)))
        .margin(sides(px(0), px(0), em(-0.25), px(0)))
        .selectable(AutoValue::Value(UserSelect::None))
        .build();

    // Scroll the caret into view when it moves or the text changes, while
    // focused, clear of the side padding.
    if let Some(window) = use_view() {
        let effect = RenderEffect::new(move |_| {
            caret.track();
            text.track();
            if state.focused.get() {
                window.reveal_caret.set(true);
            }
        });
        keep(effect);
    }

    let node = style(node);
    let node_key = node.append();
    let cx = &cx.within(node_key);
    for node in [field, hint, strut] {
        cx.append(node);
    }
    node_key
}

/// `index` clamped to the text and moved back to a character boundary.
fn boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// The boundary of the character before `index`, if any.
fn previous(text: &str, index: usize) -> Option<usize> {
    text[..index]
        .char_indices()
        .next_back()
        .map(|(index, _)| index)
}

/// The boundary after the character at `index`, if any.
fn next(text: &str, index: usize) -> Option<usize> {
    text[index..].chars().next().map(|c| index + c.len_utf8())
}
