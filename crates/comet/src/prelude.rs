//! Everything needed to write components: the builder, style helpers and
//! units, handlers, and the `reactive_graph` signal API.

pub use comet_geom::unit::*;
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
    listeners::{Phase, WindowListener, on_window_key, on_window_pointer, on_window_text_input},
    style::*,
    view::state::{ViewState, use_view},
};
