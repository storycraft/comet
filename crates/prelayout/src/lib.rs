//! The steps before box layout: box styles, and the layout input tree
//! classifying the nodes of a UI and resolving their inherited text styles,
//! with the dirty flags tracking what changed for later steps.

pub mod dirty;
pub mod input;
pub mod prelude;
pub mod style;
