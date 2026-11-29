//! Every component, with the types of their arguments.

pub use comet_shell::event::Handler;

pub use crate::common::Model;

#[cfg(feature = "text")]
pub use crate::text::{TextStyle, caption, code, emphasis, heading, label, paragraph, strong};
