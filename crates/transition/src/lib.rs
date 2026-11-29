//! Easing functions and signals that transition between values.
//!
//! An easing function maps the progress of a transition, a fraction from
//! `0.0` to `1.0`, to how far the value has moved, where `0.0` is the start
//! and `1.0` the end. See [`easing`].
//!
//! A [`Transition`] follows a target signal: when the target changes, it
//! moves from its current value to the new one over a duration, frame by
//! frame, shaped by an easing function. Values interpolate through [`Lerp`].
//!
//! Frames come from a [`TransitionContext`], which `comet-shell` windows
//! provide. Without one, transitions do nothing.
//!
//! ```no_run
//! use std::time::Duration;
//!
//! use comet_transition::{Transition, easing};
//! use reactive_graph::{signal::RwSignal, traits::{Get, Set}};
//!
//! let open = RwSignal::new(0.0);
//! let height = Transition::new(open, Duration::from_millis(200), easing::ease_out);
//!
//! open.set(1.0);
//! // `height.get()` moves towards 1.0 over the next frames.
//! # let _ = height.get();
//! ```

pub mod context;
pub mod easing;
pub mod lerp;
pub mod transition;

pub use context::TransitionContext;
pub use lerp::Lerp;
pub use transition::Transition;
