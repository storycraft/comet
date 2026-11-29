//! Signals that transition to their target.

use core::{cell::RefCell, panic::Location, time::Duration};
use std::rc::Rc;

use reactive_graph::{
    effect::RenderEffect,
    graph::untrack,
    owner::{StoredValue, use_context},
    signal::{ReadSignal, WriteSignal, signal},
    traits::{DefinedAt, Get, GetUntracked, ReadUntracked, Set, Track},
    wrappers::read::Signal,
};

use crate::{Lerp, TransitionContext};

/// A read-only signal following `target`: when the target changes, the value
/// moves from where it is to the new target over a duration, shaped by an
/// easing function from [`easing`](crate::easing).
///
/// A change during a transition starts a new one from the current value, for
/// the whole duration. With a zero duration the value jumps to the target.
///
/// The value moves on the frames of the [`TransitionContext`] provided where
/// the transition is created. Without one, the transition does nothing and
/// keeps its initial value.
///
/// The transition lives until the current owner is cleaned up. Read it like
/// any signal, or turn it into a [`Signal`].
#[derive(Debug)]
pub struct Transition<T: 'static> {
    value: ReadSignal<T>,
    running: ReadSignal<bool>,
    #[cfg(debug_assertions)]
    defined_at: &'static Location<'static>,
}

impl<T: 'static> Clone for Transition<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T: 'static> Copy for Transition<T> {}

/// A transition in progress.
struct Run<T> {
    from: T,
    to: T,
    /// Time of the first frame, or of the frame before it while waiting.
    start: Start,
}

#[derive(Clone, Copy)]
enum Start {
    /// The transition starts on the first frame after this time.
    After(Duration),
    At(Duration),
}

impl<T> Transition<T>
where
    T: Lerp + Clone + PartialEq + Send + Sync + 'static,
{
    /// Follow `target`, any readable signal, taking `duration` for each
    /// change, with progress mapped through `easing`. Starts at the target's
    /// current value.
    #[track_caller]
    pub fn new(
        target: impl Get<Value = T> + Send + Sync + 'static,
        duration: Duration,
        easing: impl Fn(f64) -> f64 + 'static,
    ) -> Self {
        let (value, set_value) = signal(untrack(|| target.get()));
        let (running, set_running) = signal(false);

        if let Some(context) = use_context::<TransitionContext>() {
            drive(
                context,
                target,
                value,
                set_value,
                running,
                set_running,
                duration,
                easing,
            );
        }

        Self {
            value,
            running,
            #[cfg(debug_assertions)]
            defined_at: Location::caller(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn drive<T>(
    context: TransitionContext,
    target: impl Get<Value = T> + Send + Sync + 'static,
    value: ReadSignal<T>,
    set_value: WriteSignal<T>,
    running: ReadSignal<bool>,
    set_running: WriteSignal<bool>,
    duration: Duration,
    easing: impl Fn(f64) -> f64 + 'static,
) where
    T: Lerp + Clone + PartialEq + Send + Sync + 'static,
{
    let run = Rc::new(RefCell::new(None::<Run<T>>));

    // Start a run on each change of the target.
    let start = RenderEffect::new({
        let run = run.clone();
        move |previous: Option<()>| {
            let to = target.get();
            // The first run only subscribes: the value starts at the target.
            if previous.is_none() {
                return;
            }

            let from = value.get_untracked();
            if duration.is_zero() || from == to {
                *run.borrow_mut() = None;
                if from != to {
                    set_value.set(to);
                }
                set_running.set(false);
                return;
            }

            *run.borrow_mut() = Some(Run {
                from,
                to,
                start: Start::After(context.time_untracked()),
            });
            set_running.set(true);
            // The first frame starts the run.
            context.request_frame();
        }
    });

    // Move the value on each frame while running.
    let step = RenderEffect::new({
        move |_| {
            if !running.get() {
                return;
            }
            let time = context.time();

            let mut current = run.borrow_mut();
            let Some(state) = current.as_mut() else {
                return;
            };
            let start = match state.start {
                Start::After(last) if time <= last => return,
                Start::After(_) => {
                    state.start = Start::At(time);
                    time
                }
                Start::At(start) => start,
            };

            let progress = (time - start).as_secs_f64() / duration.as_secs_f64();
            if progress >= 1.0 {
                let to = current.take().map(|state| state.to);
                drop(current);
                if let Some(to) = to {
                    set_value.set(to);
                }
                set_running.set(false);
            } else {
                set_value.set(state.from.lerp(&state.to, easing(progress)));
                // Changes made in a frame are drawn in that frame, so each
                // step asks for the next one.
                context.request_frame();
            }
        }
    });

    // Kept until the owner is cleaned up, which stops a run in progress.
    StoredValue::new_local(start);
    StoredValue::new_local(step);
}

impl<T: Send + Sync + 'static> Transition<T> {
    /// Whether a transition is in progress. Tracked.
    pub fn is_running(&self) -> bool {
        self.running.get()
    }

    /// Whether a transition is in progress, as a signal.
    pub fn running(&self) -> ReadSignal<bool> {
        self.running
    }
}

impl<T: 'static> DefinedAt for Transition<T> {
    fn defined_at(&self) -> Option<&'static Location<'static>> {
        #[cfg(debug_assertions)]
        {
            Some(self.defined_at)
        }
        #[cfg(not(debug_assertions))]
        {
            None
        }
    }
}

impl<T: Send + Sync + 'static> Track for Transition<T> {
    fn track(&self) {
        self.value.track();
    }
}

impl<T: Send + Sync + 'static> ReadUntracked for Transition<T> {
    type Value = <ReadSignal<T> as ReadUntracked>::Value;

    fn try_read_untracked(&self) -> Option<Self::Value> {
        self.value.try_read_untracked()
    }
}

impl<T: Send + Sync + 'static> From<Transition<T>> for ReadSignal<T> {
    fn from(transition: Transition<T>) -> Self {
        transition.value
    }
}

impl<T: Send + Sync + 'static> From<Transition<T>> for Signal<T> {
    #[track_caller]
    fn from(transition: Transition<T>) -> Self {
        transition.value.into()
    }
}
