//! Pre-formatted text.
//!
//! Each function builds a box, or an inline span for [`strong`],
//! [`emphasis`] and [`code`], holding one text node whose content follows
//! `text`, styled for its kind before the caller's `style`.

use comet_accesskit::reactivity::AxStyled;
use comet_geometry::{AutoValue, unit::*};
use comet_layout::style::bx;
use comet_reactivity::{
    cx::{NodeBuild, UiCx},
    style::Styled,
};
use comet_tree::node::NodeKey;
use reactive_graph::{traits::Get, wrappers::read::Signal};

use crate::common::palette::{self, solid};

/// Kinds of pre-formatted text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextStyle {
    /// A heading of `level` 1 to 6, the largest being 1.
    Heading(u8),
    /// A block of body text.
    Paragraph,
    /// A short semi-bold text naming a control.
    Label,
    /// A small muted text describing something.
    Caption,
    /// Monospace text on a tinted background, inline.
    Code,
    /// Bold text, inline.
    Strong,
    /// Italic text, inline.
    Emphasis,
}

impl TextStyle {
    /// Style `node` as this kind of text.
    pub fn apply(self, node: NodeBuild<'_>) -> NodeBuild<'_> {
        match self {
            Self::Heading(level) => {
                let size = match level {
                    0 | 1 => 32.0,
                    2 => 26.0,
                    3 => 22.0,
                    4 => 18.0,
                    5 => 16.0,
                    _ => 14.0,
                };

                node.role(accesskit::Role::Heading)
                    // Zero based.
                    .level(usize::from(level.max(1) - 1))
                    .font_size(px(size))
                    .font_weight(parley::FontWeight::BOLD)
                    .line_height(em(1.25))
            }
            Self::Paragraph => node.role(accesskit::Role::Paragraph).line_height(em(1.5)),
            Self::Label => node
                .role(accesskit::Role::Label)
                .font_weight(parley::FontWeight::SEMI_BOLD),
            Self::Caption => node
                .font_size(px(12))
                .color(AutoValue::Value(solid(palette::MUTED))),
            Self::Code => node
                .role(accesskit::Role::Code)
                .display_outer(bx::DisplayOuter::Inline)
                .font(parley::FontFamily::from("monospace"))
                .font_size(em(0.9))
                .padding(axis(px(1), px(4)))
                .border_radius(all(px(4)))
                .background(solid(palette::CODE_BACKGROUND)),
            Self::Strong => node
                .display_outer(bx::DisplayOuter::Inline)
                .font_weight(parley::FontWeight::BOLD),
            Self::Emphasis => node
                .display_outer(bx::DisplayOuter::Inline)
                .font_style(parley::FontStyle::Italic),
        }
    }
}

/// `text` in a node styled as `kind`, then by `style`.
fn styled_text<'a>(
    cx: &'a UiCx,
    kind: TextStyle,
    text: Signal<String>,
    style: impl FnOnce(NodeBuild<'a>) -> NodeBuild<'a>,
) -> NodeKey {
    let node = style(kind.apply(cx.div()));
    let node_key = node.append();
    let cx = &cx.within(node_key);
    cx.text_with(move || text.get()).append();
    node_key
}

/// A heading of `level` 1 to 6, the largest being 1.
#[bon::builder(finish_fn = build)]
pub fn heading<'a>(
    #[builder(start_fn)] cx: &'a UiCx,
    #[builder(start_fn)] level: u8,
    /// Styles the root node, after the component's own styles.
    #[builder(finish_fn)]
    style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
    #[builder(into)] text: Signal<String>,
) -> NodeKey {
    styled_text(cx, TextStyle::Heading(level), text, style)
}

macro_rules! text_kinds {
    ($($(#[$attr:meta])* $name:ident => $kind:ident;)*) => {$(
        $(#[$attr])*
        #[bon::builder(finish_fn = build)]
        pub fn $name<'a>(
            #[builder(start_fn)] cx: &'a UiCx,
            /// Styles the root node, after the component's own styles.
            #[builder(finish_fn)]
            style: impl for<'b> FnOnce(NodeBuild<'b>) -> NodeBuild<'b>,
            #[builder(into)] text: Signal<String>,
        ) -> NodeKey {
            styled_text(cx, TextStyle::$kind, text, style)
        }
    )*};
}

text_kinds! {
    /// A block of body text.
    paragraph => Paragraph;
    /// A short semi-bold text naming a control.
    label => Label;
    /// A small muted text describing something.
    caption => Caption;
    /// Monospace text on a tinted background, inline.
    code => Code;
    /// Bold text, inline.
    strong => Strong;
    /// Italic text, inline.
    emphasis => Emphasis;
}
