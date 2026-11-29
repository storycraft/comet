//! Reactive [accessibility props](crate::style), and [`AxStyled`] helpers
//! binding them on nodes built with `comet-reactivity`.
//!
//! The props are read by the accessibility build only: a change is no
//! layout change, and resolves the node's accessibility node again.

use comet_reactivity::{
    prop::{PropHint, ReactiveProp},
    style::Styled,
};
use comet_tree::node::NodeKey;
use reactive_graph::wrappers::read::Signal;

use crate::style::*;

macro_rules! reactive_props {
    ($($ty:ty),* $(,)?) => {
        $(impl ReactiveProp for $ty {
            fn hint(&self, _: Option<&Self>) -> PropHint {
                PropHint::A11Y
            }
        })*
    };
}

reactive_props!(
    Role,
    Value,
    Description,
    Label,
    LabelledBy,
    Checked,
    Placeholder,
    NumericValue,
    MinNumericValue,
    MaxNumericValue,
    NumericValueStep,
    NumericValueJump,
    Level,
    Disabled,
    Readonly,
);

/// Generate helpers binding `$prop` from a `Signal<$value>`.
macro_rules! ax_helpers {
    ($($(#[$attr:meta])* $name:ident: $prop:ty => $value:ty;)*) => {$(
        $(#[$attr])*
        fn $name(self, value: impl Into<Signal<$value>>) -> Self {
            self.bind::<$prop, $value>(value)
        }
    )*};
}

/// Accessibility helpers of a node being built, binding the
/// [accessibility props](crate::style).
pub trait AxStyled: Styled {
    ax_helpers! {
        /// Set the role of the node: see [`Role`].
        role: Role => accesskit::Role;
        /// Set the value of a text input: see [`Value`].
        value: Value => String;
        /// Set the description of the node: see [`Description`].
        description: Description => String;
        /// Set the accessible name of the node: see [`Label`].
        label: Label => String;
        /// Name the node with the text of another: see [`LabelledBy`].
        labelled_by: LabelledBy => NodeKey;
        /// Set whether the node is checked: see [`Checked`].
        checked: Checked => bool;
        /// Set the placeholder of an input: see [`Placeholder`].
        placeholder: Placeholder => String;
        /// Set the value of a numeric input: see [`NumericValue`].
        numeric_value: NumericValue => f64;
        /// Set the minimum numeric value: see [`MinNumericValue`].
        min_numeric_value: MinNumericValue => f64;
        /// Set the maximum numeric value: see [`MaxNumericValue`].
        max_numeric_value: MaxNumericValue => f64;
        /// Set the step of the numeric value: see [`NumericValueStep`].
        numeric_value_step: NumericValueStep => f64;
        /// Set the jump of the numeric value: see [`NumericValueJump`].
        numeric_value_jump: NumericValueJump => f64;
        /// Set the zero based level of the node: see [`Level`].
        level: Level => usize;
        /// Set whether the control is unavailable: see [`Disabled`].
        disabled: Disabled => bool;
        /// Set whether the control is read only: see [`Readonly`].
        readonly: Readonly => bool;
    }
}

impl<S: Styled> AxStyled for S {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_resolve_accessibility_only() {
        let hints = [
            Role(accesskit::Role::Button).hint(None),
            Value(String::new()).hint(None),
            Checked(true).hint(Some(&Checked(false))),
            NumericValue(1.0).hint(None),
            Disabled(true).hint(None),
        ];

        for hint in hints {
            assert_eq!(hint, PropHint::A11Y);
            assert!(hint.layout().is_empty());
        }
    }
}
