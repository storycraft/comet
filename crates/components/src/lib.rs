//! Basic UI components for comet.
//!
//! Every visual component is a function taking the [`UiCx`] to build in,
//! followed by a [`bon`] builder of its arguments. Its root node is
//! appended to the parent of the context. Its finishing `build` takes a
//! closure styling the component's root node, applied after the
//! component's own styles, so it can change any of them:
//!
//! ```ignore
//! use comet_components::prelude::*;
//!
//! button(cx)
//!     .label("Save")
//!     .on_click(Handler::new(move |_, _| save()))
//!     .build(|node| node.margin(all(px(8))))
//! ```
//!
//! A style bound to a signal by the component keeps following it: the
//! closure replaces the initial value, but the component's binding writes
//! again once its signal changes. Handlers set by the closure replace the
//! component's handlers of the same kind, such as a click handler.
//!
//! The control flow components, [`show`](show::show),
//! [`dynamic`](dynamic::dynamic) and [`index`](index::index), change which
//! nodes are attached in their place as signals change. They keep their
//! nodes between markers among the children of the parent they are built
//! in, so they need one.
//!
//! Components are grouped by features, all enabled by default:
//!
//! - `text`: pre-formatted text, see [`text`],
//! - `input`: [`button`](button::button), [`link`](link::link),
//!   [`text_field`](text_field::text_field),
//!   [`checkbox`](checkbox::checkbox), [`switch`](switch::switch),
//!   [`slider`](slider::slider) and [`select`](select::select),
//! - `media`: [`image`](image::image) and [`svg`](svg::svg),
//! - `feedback`: [`progress_bar`](progress::progress_bar) and
//!   [`spinner`](spinner::spinner),
//! - `scroll`: [`scrollbar`](scrollbar::scrollbar) and
//!   [`scroll_area`](scrollbar::scroll_area),
//! - `flow`: [`dynamic`](dynamic::dynamic), [`show`](show::show) and
//!   [`index`](index::index).
//!
//! [`UiCx`]: comet_reactivity::cx::UiCx

pub mod common;
pub mod prelude;

#[cfg(feature = "text")]
pub mod text;

#[cfg(feature = "input")]
pub mod button;
#[cfg(feature = "input")]
pub mod checkbox;
#[cfg(feature = "input")]
pub mod link;
#[cfg(feature = "input")]
pub mod select;
#[cfg(feature = "input")]
pub mod slider;
#[cfg(feature = "input")]
pub mod switch;
#[cfg(feature = "input")]
pub mod text_field;

#[cfg(feature = "media")]
pub mod image;
#[cfg(feature = "media")]
pub mod svg;

#[cfg(feature = "feedback")]
pub mod progress;
#[cfg(feature = "feedback")]
pub mod spinner;

#[cfg(feature = "scroll")]
pub mod scrollbar;

#[cfg(feature = "flow")]
pub mod dynamic;
#[cfg(feature = "flow")]
pub mod index;
#[cfg(feature = "flow")]
pub mod show;
