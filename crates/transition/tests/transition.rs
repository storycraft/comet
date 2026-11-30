//! Transitions driven by a window's frames.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    thread,
    time::Duration,
};

use comet_reactivity::style::Styled;
use comet_shell::window::Window;
use comet_transition::{Transition, easing};
use dpi::PhysicalSize;
use kurbo::Affine;
use reactive_graph::{
    effect::RenderEffect,
    signal::RwSignal,
    traits::{Get, GetUntracked, Set, Track},
    wrappers::read::Signal,
};

/// Watches the redraw trigger of a window: whether it was notified since
/// the last [`take`](Self::take), seen when the window is polled.
struct Redraws {
    notified: Rc<Cell<bool>>,
    _effect: RenderEffect<()>,
}

impl Redraws {
    fn new(window: &Window) -> Self {
        let notified = Rc::new(Cell::new(false));
        let trigger = window.redraw_trigger();
        // The first run only subscribes.
        let effect = RenderEffect::new({
            let notified = notified.clone();
            move |previous: Option<()>| {
                trigger.track();
                if previous.is_some() {
                    notified.set(true);
                }
            }
        });

        Self {
            notified,
            _effect: effect,
        }
    }

    fn take(&self) -> bool {
        self.notified.replace(false)
    }
}

/// A window holding a transition of `target`, with a watch of its redraw
/// trigger.
fn window(target: RwSignal<f64>, duration: Duration) -> (Window, Transition<f64>, Redraws) {
    let out = Rc::new(RefCell::new(None));
    let mut window = Window::new({
        let out = out.clone();
        move |cx| {
            let transition = Transition::new(target, duration, easing::ease_in_out);
            *out.borrow_mut() = Some(transition);
            cx.div()
                .transform(Signal::derive(move || {
                    Affine::translate((transition.get(), 0.0))
                }))
                .append()
        }
    });
    window.resize(PhysicalSize::new(100, 100), 1.0);
    window.poll();
    window.layout();

    let transition = out.take().expect("the transition is built");
    let redraws = Redraws::new(&window);
    (window, transition, redraws)
}

/// Draw frames until nothing animates, returning the value of each.
fn run(window: &mut Window, redraws: &Redraws, transition: Transition<f64>) -> Vec<f64> {
    let mut values = Vec::new();
    for _ in 0..1000 {
        window.poll();
        if !redraws.take() {
            return values;
        }
        window.layout();
        window.poll();
        values.push(transition.get_untracked());
        thread::sleep(Duration::from_millis(2));
    }
    panic!("the transition never ends");
}

#[test]
fn moves_to_the_target_over_frames() {
    let target = RwSignal::new(0.0);
    let (mut window, transition, redraws) = window(target, Duration::from_millis(60));
    assert_eq!(transition.get_untracked(), 0.0);
    assert!(!transition.running().get_untracked());

    target.set(10.0);
    window.poll();
    assert!(transition.running().get_untracked());

    let values = run(&mut window, &redraws, transition);
    assert_eq!(values.last(), Some(&10.0));
    assert!(values.len() > 2, "frames in between: {values:?}");
    assert!(values.iter().any(|value| *value > 0.0 && *value < 10.0));
    assert!(
        values.windows(2).all(|pair| pair[0] <= pair[1]),
        "{values:?}"
    );
    assert!(!transition.running().get_untracked());
}

#[test]
fn a_change_midway_starts_from_the_current_value() {
    let target = RwSignal::new(0.0);
    let (mut window, transition, redraws) = window(target, Duration::from_millis(200));

    target.set(10.0);
    window.poll();
    for _ in 0..5 {
        thread::sleep(Duration::from_millis(10));
        window.layout();
        window.poll();
    }
    let midway = transition.get_untracked();
    assert!(midway > 0.0 && midway < 10.0, "{midway}");

    target.set(-10.0);
    window.poll();
    window.layout();
    window.poll();
    assert!(transition.get_untracked() <= midway);

    let values = run(&mut window, &redraws, transition);
    assert_eq!(values.last(), Some(&-10.0));
}

#[test]
fn jumps_with_a_zero_duration() {
    let target = RwSignal::new(0.0);
    let (mut window, transition, redraws) = window(target, Duration::ZERO);
    target.set(3.0);
    window.poll();
    assert_eq!(transition.get_untracked(), 3.0);
    assert!(!transition.running().get_untracked());
    assert!(redraws.take(), "the jump is painted");
    window.layout();
    window.poll();
    assert!(!redraws.take(), "no frame after the jump");
}

#[test]
fn does_nothing_without_a_context() {
    comet_shell::runtime::init_executor();
    let owner = reactive_graph::owner::Owner::new();
    owner.with(|| {
        let target = RwSignal::new(0.0);
        let transition = Transition::new(target, Duration::from_millis(10), easing::linear);
        target.set(5.0);
        any_spawner::Executor::poll_local();
        assert_eq!(transition.get_untracked(), 0.0);
        assert!(!transition.running().get_untracked());
    });
}
