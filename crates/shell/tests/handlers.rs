//! Handler props holding several listeners.

use std::{cell::RefCell, rc::Rc};

use comet_geometry::unit::*;
use comet_reactivity::{cx::UiCx, style::Styled};
use comet_shell::{event::Handler, style::InputStyled, style::OnPointerDown, window::Window};
use dpi::{PhysicalPosition, PhysicalSize};
use ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerEvent, PointerId, PointerInfo, PointerState,
    PointerType,
};

type Log = Rc<RefCell<Vec<&'static str>>>;

fn down(x: f64, y: f64) -> PointerEvent {
    PointerEvent::Down(PointerButtonEvent {
        button: Some(PointerButton::Primary),
        pointer: PointerInfo {
            pointer_id: Some(PointerId::PRIMARY),
            persistent_device_id: None,
            pointer_type: PointerType::Mouse,
        },
        state: PointerState {
            position: PhysicalPosition::new(x, y),
            count: 1,
            ..Default::default()
        },
    })
}

fn listener(
    log: &Log,
    entry: &'static str,
) -> impl FnMut(&mut comet_shell::event::EventCx, &PointerButtonEvent) + 'static {
    let log = log.clone();
    move |_, _| log.borrow_mut().push(entry)
}

#[test]
fn default_handler_is_empty() {
    let handler = Handler::<PointerButtonEvent>::default();
    assert!(handler.is_empty());
    assert!(handler.is_disposed());
}

#[test]
fn helpers_add_listeners_in_order() {
    let log = Log::default();
    let mut window = Window::new({
        let log = log.clone();
        move |cx: &UiCx| {
            cx.div()
                .size(size(px(100), px(100)))
                // A prop set directly is kept, and the helpers add to it.
                .style((OnPointerDown(Handler::new(listener(&log, "prop"))),))
                .on_pointer_down(listener(&log, "first"))
                .on_pointer_down(listener(&log, "second"))
                .append()
        }
    });
    window.resize(PhysicalSize::new(400, 300), 1.0);
    window.poll();
    window.layout();

    window.pointer_event(&down(10.0, 10.0));

    assert_eq!(*log.borrow(), ["prop", "first", "second"]);
}
