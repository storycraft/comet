//! Input event handlers and their context.
//!
//! Handlers are registered as [style props](crate::styles) holding a
//! [`Handler`]: handles to listener closures, each stored under the reactive
//! owner current when it was created and dropped once that owner is cleaned
//! up. Handlers run on the event loop thread, without borrows of the tree,
//! so they may set signals and build nodes.

use core::fmt;

use comet_tree::node::NodeKey;
use kurbo::Point;
use reactive_graph::{
    owner::{LocalStorage, Owner, StoredValue, WeakOwner},
    traits::{IsDisposed, UpdateValue},
};
use smallvec::SmallVec;
use ui_events::pointer::PointerButton;

type HandlerFn<E> = dyn FnMut(&mut EventCx, &E);

struct HandlerInner<E: 'static> {
    handler: Box<HandlerFn<E>>,
    /// Owner it was created under, current while it runs. Weak, as the
    /// owner holds the handler.
    owner: Option<WeakOwner>,
}

/// Listeners of events `E`, called in the order they were added.
///
/// Each listener is stored under the owner current when it was created and
/// dropped with it. It runs under that owner, so it can read its context.
/// The default handler has no listeners.
///
/// It is `Send` and `Sync`, so it can be held by style props, but the
/// closures themselves stay on the thread that created them. Listeners are
/// equal only to themselves.
pub struct Handler<E: 'static>(SmallVec<[StoredValue<HandlerInner<E>, LocalStorage>; 2]>);

impl<E: 'static> Handler<E> {
    /// A handler with the single listener `handler`, stored under the
    /// current owner.
    #[track_caller]
    pub fn new(handler: impl FnMut(&mut EventCx, &E) + 'static) -> Self {
        let mut listeners = SmallVec::new();
        listeners.push(StoredValue::new_local(HandlerInner {
            handler: Box::new(handler),
            owner: Owner::current().map(|owner| owner.downgrade()),
        }));
        Self(listeners)
    }

    /// Whether it has no listeners.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Add the listeners of `other` after its own.
    pub fn append(&mut self, other: Self) {
        self.0.extend(other.0);
    }

    /// Whether every listener's owner was cleaned up, so none runs again.
    /// True without listeners.
    pub fn is_disposed(&self) -> bool {
        self.0.iter().all(IsDisposed::is_disposed)
    }

    /// Run the listeners in order with `cx`, such as from another handler
    /// forwarding its event, until one
    /// [stops immediate propagation](EventCx::stop_immediate_propagation).
    /// Returns whether any ran: listeners disposed, or already running
    /// further up the stack, are skipped.
    pub fn call(&self, cx: &mut EventCx, event: &E) -> bool {
        let mut ran = false;
        for listener in &self.0 {
            if cx.stopped == Stop::Immediate {
                break;
            }
            ran |= listener
                .try_update_value(
                    |inner| match inner.owner.as_ref().and_then(WeakOwner::upgrade) {
                        Some(owner) => owner.with(|| (inner.handler)(cx, event)),
                        None => (inner.handler)(cx, event),
                    },
                )
                .is_some();
        }
        ran
    }
}

impl<E> Default for Handler<E> {
    fn default() -> Self {
        Self(SmallVec::new())
    }
}

impl<E> Clone for Handler<E> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<E> Extend<Handler<E>> for Handler<E> {
    fn extend<I: IntoIterator<Item = Handler<E>>>(&mut self, iter: I) {
        for handler in iter {
            self.append(handler);
        }
    }
}

impl<E> PartialEq for Handler<E> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<E> Eq for Handler<E> {}

impl<E> fmt::Debug for Handler<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handler")
            .field("listeners", &self.0.len())
            .finish()
    }
}

/// A click: a press and release of a pointer button over the same node, or
/// an activation from an assistive technology.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClickEvent {
    /// `None` for activations without a pointer.
    pub button: Option<PointerButton>,
    /// Clicks in a row, from 1.
    pub count: u8,
}

/// A node gaining or losing focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FocusEvent {
    /// The node losing focus for a focus event, or gaining it for a blur.
    pub related: Option<NodeKey>,
}

/// Something a handler asked of the window, applied once dispatch is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Request {
    Focus(Option<NodeKey>),
    CapturePointer(NodeKey),
    ReleasePointer,
}

/// How far the propagation of an event was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stop {
    /// Every handler is called.
    None,
    /// The listeners of the current node still run; the ancestors' do not.
    Propagation,
    /// No other listener runs, not even of the current node.
    Immediate,
}

/// Context of an event being dispatched to its handlers.
#[derive(Debug)]
pub struct EventCx {
    target: Option<NodeKey>,
    current: Option<NodeKey>,
    position: Option<Point>,
    local_position: Option<Point>,
    stopped: Stop,
    default_prevented: bool,
    pub(crate) requests: Vec<Request>,
}

impl EventCx {
    pub(crate) fn new(
        target: Option<NodeKey>,
        position: Option<Point>,
        local: Option<Point>,
    ) -> Self {
        Self {
            target,
            current: None,
            position,
            local_position: local,
            stopped: Stop::None,
            default_prevented: false,
            requests: Vec::new(),
        }
    }

    pub(crate) fn set_current(&mut self, node: Option<NodeKey>) {
        self.current = node;
    }

    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped != Stop::None
    }

    /// The node the event was dispatched to. `None` for pointer events
    /// over no node, which only window listeners receive.
    pub fn target(&self) -> Option<NodeKey> {
        self.target
    }

    /// The node whose handler is running: the target or one of its
    /// ancestors. `None` while a window listener runs.
    pub fn current_target(&self) -> Option<NodeKey> {
        self.current
    }

    /// Pointer position in the window, in logical units. `None` for events
    /// without a pointer.
    pub fn position(&self) -> Option<Point> {
        self.position
    }

    /// Pointer position in the local coordinates of the fragment hit in
    /// [`target`](Self::target), with its border box's top-left corner at
    /// the origin. `None` when the target was not hit, such as for captured
    /// pointers or keyboard events.
    pub fn local_position(&self) -> Option<Point> {
        self.local_position
    }

    /// Do not call the remaining handlers: those of the ancestors, and the
    /// bubbling window listeners. The other listeners of the current node
    /// still run. Stopped by a capturing window listener, the nodes get no
    /// handler call.
    pub fn stop_propagation(&mut self) {
        self.stopped = self.stopped.max(Stop::Propagation);
    }

    /// Like [`stop_propagation`](Self::stop_propagation), and do not call the
    /// remaining listeners of the current node either.
    pub fn stop_immediate_propagation(&mut self) {
        self.stopped = Stop::Immediate;
    }

    /// Skip the window's default action, such as focusing on press or
    /// scrolling on wheel.
    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }

    pub fn is_default_prevented(&self) -> bool {
        self.default_prevented
    }

    /// Focus `node`, or clear the focus with `None`, once dispatch is done.
    pub fn request_focus(&mut self, node: Option<NodeKey>) {
        self.requests.push(Request::Focus(node));
    }

    /// Send the pointer's events to the current target until it is
    /// released, wherever it moves. Ignored in window listeners, which get
    /// every event anyway.
    pub fn capture_pointer(&mut self) {
        if let Some(node) = self.current {
            self.requests.push(Request::CapturePointer(node));
        }
    }

    pub fn release_pointer(&mut self) {
        self.requests.push(Request::ReleasePointer);
    }
}
