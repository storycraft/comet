//! The frames transitions move on.

use core::time::Duration;

use reactive_graph::{
    signal::{ReadSignal, Trigger},
    traits::{Get, GetUntracked, Notify},
};

/// The frames that [`Transition`](crate::Transition)s move on, provided as
/// context by whatever draws them.
///
/// The driver sets the frame time before drawing each frame, and draws a
/// frame after the request trigger is notified. A transition notifies it
/// when it starts and on every frame until it ends.
///
/// A transition created where no context is provided does nothing: it keeps
/// its initial value.
#[derive(Debug, Clone, Copy)]
pub struct TransitionContext {
    /// Time of the current frame, from any fixed origin. Never goes back.
    frame: ReadSignal<Duration>,
    /// Notified when a transition needs another frame.
    request: Trigger,
}

impl TransitionContext {
    /// Transitions moving on `frame`, the time of the current frame, that
    /// notify `request` to ask for a frame.
    pub fn new(frame: ReadSignal<Duration>, request: Trigger) -> Self {
        Self { frame, request }
    }

    /// Time of the current frame. Tracked: changes every frame.
    pub(crate) fn time(&self) -> Duration {
        self.frame.get()
    }

    pub(crate) fn time_untracked(&self) -> Duration {
        self.frame.get_untracked()
    }

    /// Ask for a frame.
    pub(crate) fn request_frame(&self) {
        self.request.notify();
    }
}
