//! A platform independent window showing a reactive UI.
//!
//! [`View`] owns a UI built with [`comet_reactivity`] components and the
//! [pipeline](pipeline::Pipeline) laying it out and painting it. The
//! platform layer feeds it [`ui_events`] input and window events, and draws
//! the frames it asks for into an [`anyrender`] scene.
//!
//! Input is dispatched to the node under the pointer, or the focused node
//! for keyboard events, and its ancestors, calling the handlers registered
//! with the [`styles`] props. View state is exposed to components as
//! signals through [`use_view`]. Window-wide input listeners are
//! registered with the [`listeners`] functions, such as [`on_window_key`].
//! Animations move nodes on the window's frames with [`animate`], marking
//! them to be painted again, which notifies the window's
//! [redraw trigger](view::View::redraw_trigger).
//!
//! Signals are only expected to be set on the thread running the window.
//!
//! [`View`]: view::View
//! [`use_view`]: view::state::use_view
//! [`on_window_key`]: listeners::on_window_key
//! [`animate`]: animation::animate

pub mod animation;
pub mod cursor;
mod damage;
pub mod event;
pub mod listeners;
pub mod measure;
pub mod pipeline;
pub mod runtime;
pub mod style;
pub mod view;
