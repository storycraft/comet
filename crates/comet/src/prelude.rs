//! Everything needed to write components: the builder, style helpers and
//! units, handlers, and the `reactive_graph` signal API.

pub use comet_geometry::unit::*;
pub use comet_reactivity::{
    prelude::*,
    prop::{MergeProp, ReactiveProp},
};
pub use reactive_graph::{prelude::*, signal::signal, wrappers::read::Signal};

pub use accesskit::Role;
pub use comet_accesskit::reactivity::AxStyled;

pub use comet_shell::{
    animation::{animate, animate_while},
    event::{ClickEvent, EventCx, FocusEvent, Handler},
    listeners::{Phase, WindowListener, on_window_key, on_window_pointer},
    style::*,
    window::state::{WindowState, use_window},
};
