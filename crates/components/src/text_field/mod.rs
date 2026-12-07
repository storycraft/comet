//! Text fields.
//!
//! A field shows its text in one text node, and its caret is the window's
//! collapsed selection in it, drawn natively while the field is focused,
//! with [`caret_visibility`](comet_reactivity::style::Styled::caret_visibility).
//! Pointer selection is the window's: a press in the field selects in its
//! text node, which the field takes as its caret, and a drag selects a
//! range the next edit replaces.
//!
//! Input methods are enabled while the field is focused. Their composition
//! shows underlined in the text at the caret, with the caret at its end,
//! without being part of the value until it is committed. The text is then
//! split around it, in a text node before and one after.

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
    traits::{Get, GetUntracked, Set, Track as _, Update, With, WithUntracked},
    wrappers::read::Signal,
};
use ui_events::{
    keyboard::{Key, Modifiers, NamedKey},
    text::{TextInputAction, TextInputEvent},
};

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
/// selects everything, and Enter calls `on_submit` with the text. Input
/// methods compose at the caret, replacing the selected range, and insert
/// what they commit.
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
    // The composition of an input method, shown in the text.
    let composition = RwSignal::new(None::<Composition>);

    // Children are built detached, before the node, whose handlers refer to
    // them, and placed in it once it is built.
    // The text, or its part before the composition.
    let field = cx
        .text_with(move || {
            let text = text.get();
            match composition.with(|composition| composition.as_ref().map(|c| c.at)) {
                Some(at) => text[..boundary(&text, at)].to_owned(),
                None => text,
            }
        })
        .append();
    let composing = cx
        .text_with(move || {
            composition.with(|composition| {
                composition
                    .as_ref()
                    .map(|composition| composition.text.clone())
                    .unwrap_or_default()
            })
        })
        .underline(true)
        .append();
    // The part of the text after the composition.
    let after = cx
        .text_with(move || {
            match composition.with(|composition| composition.as_ref().map(|c| c.at)) {
                Some(at) => text.with(|text| text[boundary(text, at)..].to_owned()),
                None => String::new(),
            }
        })
        .append();
    let hint = cx
        .text_with(move || match placeholder {
            Some(placeholder) if text.get().is_empty() && composition.with(Option::is_none) => {
                placeholder.get()
            }
            _ => String::new(),
        })
        .selectable(AutoValue::Value(UserSelect::None))
        .color(AutoValue::Value(solid(palette::MUTED)))
        .append();

    // A collapsed selection at `position` of the text.
    let at = move |position: usize| at_position(field, position);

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

    let editor = Editor {
        text,
        caret,
        range,
        place: place.clone(),
    };

    // Follow the window's selection while it is in the field, except during
    // a composition, which places it.
    if let Some(window) = use_view() {
        let effect = RenderEffect::new(move |_| {
            let selection = window.selection.get();
            if composition.with_untracked(Option::is_some) {
                return;
            }
            let length = text.get_untracked().len();
            let offset = |position: TextPosition| {
                if position.node == field {
                    Some(boundary(&text.get_untracked(), position.index.min(length)))
                } else if [composing, after, hint].contains(&position.node) {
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
            let inside = window.selection.get_untracked().is_some_and(|selection| {
                [field, composing, after, hint].contains(&selection.extent.node)
            });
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

    let ime = use_view();
    let blur_ime = ime.clone();
    let key_editor = editor.clone();
    let key_submit = on_submit.clone();
    let node = node
        .focusable(Signal::derive(move || !disabled.get()))
        .cursor(AutoValue::Value(Some(CursorIcon::Text)))
        .selectable(AutoValue::Value(UserSelect::Contain))
        .selection_fill(AutoValue::Value(solid(palette::SELECTION)))
        .on_focus(move |_, _| {
            if let Some(window) = &ime
                && !disabled.get_untracked()
            {
                window.ime.set(true);
            }
        })
        .on_blur(move |_, _| {
            // Commit what is being composed, as the input method no longer
            // edits the field.
            if let Some(composing) = composition.get_untracked() {
                composition.set(None);
                text.update(|text| *text = composing.splice(text));
                caret.set(composing.at + composing.text.len());
                range.set(None);
            }
            if let Some(window) = &blur_ime {
                window.ime.set(false);
            }
        })
        .on_key_down(move |cx, event| {
            // Keys belong to the input method while it composes.
            if disabled.get_untracked() || composition.with_untracked(Option::is_some) {
                return;
            }
            let editor = &key_editor;
            let shortcut = event
                .modifiers
                .intersects(Modifiers::CONTROL | Modifiers::META);
            let (current, start, end) = editor.target();
            let at = boundary(&current, caret.get_untracked());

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
                    editor.replace(&current, typed, start, end)
                }
                Key::Named(NamedKey::Backspace) => editor.delete_backward(),
                Key::Named(NamedKey::Delete) => editor.delete_forward(),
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
                Key::Named(NamedKey::Enter) => emit(&key_submit, cx, &current),
                _ => return,
            }
            cx.prevent_default();
        })
        .on_text_input(move |cx, event| {
            if disabled.get_untracked() {
                return;
            }

            match event {
                TextInputEvent::CompositionUpdate(state) => {
                    // A new composition replaces the selected range.
                    let at = match composition.get_untracked() {
                        Some(composing) => composing.at,
                        None => {
                            let (current, start, end) = editor.target();
                            if start != end {
                                editor.replace(&current, "", start, end);
                            }
                            start
                        }
                    };
                    composition.set(Some(Composition {
                        at,
                        text: state.text.clone(),
                    }));
                    caret.set(at);
                    range.set(None);
                    set_blink.set(0.0);
                    // The caret at the end of the composition, where the
                    // input method places its candidate window.
                    if let Some(window) = use_view() {
                        window
                            .selection
                            .set(Some(Selection::collapsed(TextPosition::new(
                                composing,
                                state.text.len(),
                                Affinity::Upstream,
                            ))));
                    }
                }
                TextInputEvent::CompositionEnd => match composition.get_untracked() {
                    Some(composing) => {
                        composition.set(None);
                        (editor.place)(composing.at);
                    }
                    None => return,
                },
                TextInputEvent::Insert(insert) => {
                    if let Some(composing) = composition.get_untracked() {
                        composition.set(None);
                        (editor.place)(composing.at);
                    }
                    let (current, start, end) = editor.target();
                    let (start, end) = insert
                        .replacement_range
                        .and_then(|range| range.to_range_in(&current))
                        .map_or((start, end), |range| (range.start, range.end));
                    // One line: line breaks and other controls are dropped.
                    let typed: String = insert.text.chars().filter(|c| !c.is_control()).collect();
                    if typed.is_empty() && start == end {
                        return;
                    }
                    editor.replace(&current, &typed, start, end);
                }
                TextInputEvent::DeleteBackward => editor.delete_backward(),
                TextInputEvent::DeleteForward => editor.delete_forward(),
                TextInputEvent::Action(
                    TextInputAction::Done
                    | TextInputAction::Go
                    | TextInputAction::Search
                    | TextInputAction::Send,
                ) => emit(&on_submit, cx, &text.get_untracked()),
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
            AutoValue::Value(state.focused.get() && blink.get() < 0.5)
        }))
        .caret_color(AutoValue::Value(palette::TEXT));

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
            composition.track();
            if state.focused.get() {
                window.reveal_caret.set(true);
            }
        });
        keep(effect);
    }

    let node = style(node);
    let node_key = node.append();
    let cx = &cx.within(node_key);
    for node in [field, composing, after, hint, strut] {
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

/// A collapsed selection at `position` of the text node `field`.
fn at_position(field: NodeKey, position: usize) -> Option<Selection> {
    Some(Selection::collapsed(TextPosition::new(
        field,
        position,
        Affinity::Downstream,
    )))
}

/// The composition of an input method, shown in the field's text without
/// being part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Composition {
    /// Byte offset into the text where it shows.
    at: usize,
    text: String,
}

impl Composition {
    /// `text` with the composition shown in it.
    fn splice(&self, text: &str) -> String {
        let at = boundary(text, self.at);
        let mut spliced = String::with_capacity(text.len() + self.text.len());
        spliced.push_str(&text[..at]);
        spliced.push_str(&self.text);
        spliced.push_str(&text[at..]);
        spliced
    }
}

/// Edits of the field's text, shared by its key and text input handlers.
#[derive(Clone)]
struct Editor {
    text: RwSignal<String>,
    /// The caret, a byte offset into the text.
    caret: RwSignal<usize>,
    /// The range selected in the field, if any.
    range: RwSignal<Option<(usize, usize)>>,
    /// Moves the caret, collapsing the window's selection there.
    place: Rc<dyn Fn(usize)>,
}

impl Editor {
    /// The text, and the range the next edit replaces: the selected range,
    /// or the empty range at the caret.
    fn target(&self) -> (String, usize, usize) {
        let text = self.text.get_untracked();
        let at = boundary(&text, self.caret.get_untracked());
        let (start, end) = self.range.get_untracked().unwrap_or((at, at));
        (text, start, end)
    }

    /// Replace `start..end` of `current`, the text, with `with`, placing the
    /// caret after it.
    fn replace(&self, current: &str, with: &str, start: usize, end: usize) {
        let mut edited = String::with_capacity(current.len() + with.len());
        edited.push_str(&current[..start]);
        edited.push_str(with);
        edited.push_str(&current[end..]);
        self.text.set(edited);
        (self.place)(start + with.len());
    }

    /// Erase the selected range, or the character before the caret.
    fn delete_backward(&self) {
        let (current, start, end) = self.target();
        if start != end {
            self.replace(&current, "", start, end);
        } else if let Some(previous) = previous(&current, start) {
            self.replace(&current, "", previous, start);
        }
    }

    /// Erase the selected range, or the character after the caret.
    fn delete_forward(&self) {
        let (current, start, end) = self.target();
        if start != end {
            self.replace(&current, "", start, end);
        } else if let Some(next) = next(&current, start) {
            self.replace(&current, "", start, next);
        }
    }
}
