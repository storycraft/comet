//! Accessibility props of nodes, resolved into their accessibility nodes by
//! the [`AxTreeBuilder`](crate::builder::AxTreeBuilder).
//!
//! Each prop sets the matching property of [`accesskit::Node`]. Text nodes
//! take them like other nodes, except [`Role`].

use comet_tree::{node::NodeKey, style::define_style_props};

define_style_props!(
    /// Role of the node of a box. Without it, boxes laying out inline
    /// content, such as text, without blocks splitting it, are
    /// [groups](accesskit::Role::Group), and other boxes
    /// [generic containers](accesskit::Role::GenericContainer). Text nodes
    /// cannot have one: they are always [labels](accesskit::Role::Label),
    /// and a role set on them is ignored.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Role: accesskit::Role;

    /// Value of a text input: its text.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub Value: String;
    /// Description of the node, read after its name.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub Description: String;
    /// Accessible name of the node, such as the label of a control.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub Label: String;
    /// Node whose text names this node, such as the label of an input. A
    /// node not laid out is left out.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub LabelledBy: NodeKey;
    /// Whether the node, such as a checkbox or a switch, is checked.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Checked: bool;
    /// Placeholder text of an input, shown while it is empty.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub Placeholder: String;

    /// Value of a numeric input, such as a slider or a progress bar.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub NumericValue: f64;
    /// Minimum of the range of [`NumericValue`].
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub MinNumericValue: f64;
    /// Maximum of the range of [`NumericValue`].
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub MaxNumericValue: f64;
    /// Amount [`NumericValue`] changes by in one step.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub NumericValueStep: f64;
    /// Amount [`NumericValue`] jumps by in a large change, such as with
    /// Page Up and Page Down.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub NumericValueJump: f64;

    /// Zero based hierarchical level of the node in a structure, such as a
    /// heading level or the depth of a tree item.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Level: usize;
    /// Whether this control, or group of controls, is unavailable for
    /// interaction.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Disabled: bool;
    /// Whether this control can be read but not changed.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub Readonly: bool;
);
