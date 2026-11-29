//! Accessibility properties of the controls, from the window's tree.

use accesskit::{Node, NodeId, Role, Toggled};
use comet_components::prelude::*;
use comet_shell::window::Window;
use dpi::PhysicalSize;
use reactive_graph::{signal::RwSignal, traits::Set};

/// The nodes of the window's accessibility tree, after building it.
fn nodes(window: &mut Window) -> Vec<(NodeId, Node)> {
    window.set_accessibility(true);
    window.poll();
    window.layout();
    window
        .take_accessibility_update()
        .expect("the tree is built")
        .nodes
}

fn with_role(nodes: &[(NodeId, Node)], role: Role) -> &Node {
    &nodes
        .iter()
        .find(|(_, node)| node.role() == role)
        .unwrap_or_else(|| panic!("a {role:?} node"))
        .1
}

#[test]
fn controls_expose_their_state() {
    let checked = RwSignal::new(true);
    let mut window = Window::new(move |cx| {
        cx.div().children(move |cx| {
            [
                heading(cx, 2).text("Title").build(|node| node),
                checkbox(cx)
                    .checked(checked)
                    .label("Agree")
                    .disabled(true)
                    .build(|node| node),
                slider(cx)
                    .value(RwSignal::new(0.5))
                    .step(0.25)
                    .build(|node| node),
                text_field(cx)
                    .value(RwSignal::new("typed".to_owned()))
                    .placeholder("Name")
                    .build(|node| node),
                progress_bar(cx).value(0.3).build(|node| node),
            ]
        })
    });
    window.resize(PhysicalSize::new(600, 400), 1.0);
    let nodes = nodes(&mut window);

    assert_eq!(with_role(&nodes, Role::Heading).level(), Some(1));

    let checkbox = with_role(&nodes, Role::CheckBox);
    assert_eq!(checkbox.toggled(), Some(Toggled::True));
    assert!(checkbox.is_disabled());
    let label = checkbox.labelled_by()[0];
    let (_, label) = nodes.iter().find(|(id, _)| *id == label).unwrap();
    assert_eq!(label.role(), Role::Label);

    let slider = with_role(&nodes, Role::Slider);
    assert_eq!(slider.numeric_value(), Some(0.5));
    assert_eq!(slider.min_numeric_value(), Some(0.0));
    assert_eq!(slider.max_numeric_value(), Some(1.0));
    assert_eq!(slider.numeric_value_step(), Some(0.25));
    assert_eq!(slider.numeric_value_jump(), Some(2.5));
    assert!(!slider.is_disabled());

    let field = with_role(&nodes, Role::TextInput);
    assert_eq!(field.value(), Some("typed"));
    assert_eq!(field.placeholder(), Some("Name"));

    let progress = with_role(&nodes, Role::ProgressIndicator);
    assert_eq!(progress.numeric_value(), Some(0.3));

    // Following the state.
    checked.set(false);
    window.poll();
    window.layout();
    let update = window.take_accessibility_update().expect("changes");
    let (_, checkbox) = update
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::CheckBox)
        .expect("the checkbox changed");
    assert_eq!(checkbox.toggled(), Some(Toggled::False));
}
