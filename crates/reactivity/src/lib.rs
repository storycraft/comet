//! Fine-grained reactive UI building on top of `reactive_graph`.
//!
//! Components are functions of a [`UiCx`] that build nodes once, appending
//! them to the parent of the context; [`NodeBuild::open`] appends a node
//! and returns a context to build its children with. Props bound with
//! [`NodeBuild::style_with`] are written into the shared [`UiTree`] when the
//! signals they read change, recording what the change invalidates for the
//! application to take.
//!
//! [`UiCx`]: cx::UiCx
//! [`NodeBuild::open`]: cx::NodeBuild::open
//! [`NodeBuild::style_with`]: cx::NodeBuild::style_with
//! [`UiTree`]: tree::UiTree
//!
//! Setting up `reactive_graph` (the `any_spawner` executor and a root
//! [`Owner`](reactive_graph::owner::Owner)) and driving layout and paint are
//! left to the application.

pub mod cx;
pub mod prelude;
pub mod prop;
pub mod region;
pub mod style;
pub mod tree;
