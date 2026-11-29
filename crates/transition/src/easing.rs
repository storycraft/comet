//! Easing functions.
//!
//! Each function maps the progress of a transition, from `0.0` to `1.0`, to
//! the progress of its value. Every function maps `0.0` to `0.0` and `1.0` to
//! `1.0`. Progress outside that range is clamped. Between the ends, the
//! [`back`](ease_in_back) and [`elastic`](ease_in_elastic) families go
//! past the range on purpose.
//!
//! Any `Fn(f64) -> f64` works as an easing function, so these can be passed
//! by name, and [`cubic_bezier`] and [`steps`] build more of them.

use core::f64::consts::{PI, TAU};

/// Constant speed.
pub fn linear(t: f64) -> f64 {
    t.clamp(0.0, 1.0)
}

/// The CSS `ease` curve: a quick start that slows down.
pub fn ease(t: f64) -> f64 {
    CubicBezier::EASE.ease(t)
}

/// The CSS `ease-in` curve: starts slowly.
pub fn ease_in(t: f64) -> f64 {
    CubicBezier::EASE_IN.ease(t)
}

/// The CSS `ease-out` curve: ends slowly.
pub fn ease_out(t: f64) -> f64 {
    CubicBezier::EASE_OUT.ease(t)
}

/// The CSS `ease-in-out` curve: starts and ends slowly.
pub fn ease_in_out(t: f64) -> f64 {
    CubicBezier::EASE_IN_OUT.ease(t)
}

/// Run `ease_in` on the first half and its mirror on the second half.
fn in_out(t: f64, ease_in: impl Fn(f64) -> f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        ease_in(t * 2.0) / 2.0
    } else {
        1.0 - ease_in((1.0 - t) * 2.0) / 2.0
    }
}

/// Mirror `ease_in` so it ends slowly instead.
fn out(t: f64, ease_in: impl Fn(f64) -> f64) -> f64 {
    1.0 - ease_in(1.0 - t.clamp(0.0, 1.0))
}

macro_rules! power {
    ($($power:literal: $name:literal, $ease_in:ident, $ease_out:ident, $ease_in_out:ident;)*) => {$(
        #[doc = concat!("Starts slowly, ", $name, ".")]
        pub fn $ease_in(t: f64) -> f64 {
            t.clamp(0.0, 1.0).powi($power)
        }

        #[doc = concat!("Ends slowly, ", $name, ".")]
        pub fn $ease_out(t: f64) -> f64 {
            out(t, $ease_in)
        }

        #[doc = concat!("Starts and ends slowly, ", $name, ".")]
        pub fn $ease_in_out(t: f64) -> f64 {
            in_out(t, $ease_in)
        }
    )*};
}

power! {
    2: "quadratic", ease_in_quad, ease_out_quad, ease_in_out_quad;
    3: "cubic", ease_in_cubic, ease_out_cubic, ease_in_out_cubic;
    4: "quartic", ease_in_quart, ease_out_quart, ease_in_out_quart;
    5: "quintic", ease_in_quint, ease_out_quint, ease_in_out_quint;
}

/// Starts slowly, along a sine.
pub fn ease_in_sine(t: f64) -> f64 {
    1.0 - (t.clamp(0.0, 1.0) * PI / 2.0).cos()
}

/// Ends slowly, along a sine.
pub fn ease_out_sine(t: f64) -> f64 {
    out(t, ease_in_sine)
}

/// Starts and ends slowly, along a sine.
pub fn ease_in_out_sine(t: f64) -> f64 {
    in_out(t, ease_in_sine)
}

/// Starts very slowly, exponentially.
pub fn ease_in_expo(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 {
        0.0
    } else {
        2f64.powf(10.0 * t - 10.0)
    }
}

/// Ends very slowly, exponentially.
pub fn ease_out_expo(t: f64) -> f64 {
    out(t, ease_in_expo)
}

/// Starts and ends very slowly, exponentially.
pub fn ease_in_out_expo(t: f64) -> f64 {
    in_out(t, ease_in_expo)
}

/// Starts slowly, along a quarter circle.
pub fn ease_in_circ(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t * t).sqrt()
}

/// Ends slowly, along a quarter circle.
pub fn ease_out_circ(t: f64) -> f64 {
    out(t, ease_in_circ)
}

/// Starts and ends slowly, along quarter circles.
pub fn ease_in_out_circ(t: f64) -> f64 {
    in_out(t, ease_in_circ)
}

const BACK: f64 = 1.70158;

/// Pulls back below the start before moving.
pub fn ease_in_back(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    (BACK + 1.0) * t * t * t - BACK * t * t
}

/// Overshoots the end before settling.
pub fn ease_out_back(t: f64) -> f64 {
    out(t, ease_in_back)
}

/// Pulls back at the start and overshoots the end.
pub fn ease_in_out_back(t: f64) -> f64 {
    in_out(t, ease_in_back)
}

/// Swings around the start with growing amplitude before moving.
pub fn ease_in_elastic(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    if t == 0.0 || t == 1.0 {
        t
    } else {
        -(2f64.powf(10.0 * t - 10.0)) * ((t * 10.0 - 10.75) * TAU / 3.0).sin()
    }
}

/// Springs past the end and swings around it until it settles.
pub fn ease_out_elastic(t: f64) -> f64 {
    out(t, ease_in_elastic)
}

/// Swings around the start, then springs around the end.
pub fn ease_in_out_elastic(t: f64) -> f64 {
    in_out(t, ease_in_elastic)
}

/// Bounces off the end like a dropped ball.
pub fn ease_out_bounce(t: f64) -> f64 {
    const N: f64 = 7.5625;
    const D: f64 = 2.75;

    let t = t.clamp(0.0, 1.0);
    if t < 1.0 / D {
        N * t * t
    } else if t < 2.0 / D {
        let t = t - 1.5 / D;
        N * t * t + 0.75
    } else if t < 2.5 / D {
        let t = t - 2.25 / D;
        N * t * t + 0.9375
    } else {
        let t = t - 2.625 / D;
        N * t * t + 0.984375
    }
}

/// Bounces off the start before moving.
pub fn ease_in_bounce(t: f64) -> f64 {
    out(t, ease_out_bounce)
}

/// Bounces off the start, then off the end.
pub fn ease_in_out_bounce(t: f64) -> f64 {
    in_out(t, ease_in_bounce)
}

/// A CSS cubic Bézier curve from `(0, 0)` to `(1, 1)`, with control points
/// `(x1, y1)` and `(x2, y2)`. `x1` and `x2` are clamped to `0.0..=1.0`.
pub fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64) -> impl Fn(f64) -> f64 + Copy {
    let curve = CubicBezier::new(x1, y1, x2, y2);
    move |t| curve.ease(t)
}

/// Where a [`steps`] function jumps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepPosition {
    /// Jump at the start of each step, so the first step is already moved.
    Start,
    /// Jump at the end of each step, so the last step reaches the end.
    #[default]
    End,
    /// Jump at both ends: `count` steps make `count + 1` jumps.
    Both,
    /// Jump at neither end: `count` steps make `count - 1` jumps.
    None,
}

/// Move in `count` equal jumps instead of continuously, like CSS `steps()`.
/// `count` is at least 1, or 2 for [`StepPosition::None`].
pub fn steps(count: u32, position: StepPosition) -> impl Fn(f64) -> f64 + Copy {
    let count = count.max(if position == StepPosition::None { 2 } else { 1 });
    let jumps = match position {
        StepPosition::Start | StepPosition::End => count,
        StepPosition::Both => count + 1,
        StepPosition::None => count - 1,
    } as f64;
    let count = count as f64;

    move |t| {
        let t = t.clamp(0.0, 1.0);
        let mut step = (t * count).floor();
        if matches!(position, StepPosition::Start | StepPosition::Both) {
            step += 1.0;
        }
        // The end lands on the last jump.
        if t == 1.0 {
            step = jumps;
        }
        (step / jumps).clamp(0.0, 1.0)
    }
}

/// A CSS cubic Bézier timing curve from `(0, 0)` to `(1, 1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

impl CubicBezier {
    /// The CSS `ease` curve.
    pub const EASE: Self = Self::new(0.25, 0.1, 0.25, 1.0);
    /// The CSS `ease-in` curve.
    pub const EASE_IN: Self = Self::new(0.42, 0.0, 1.0, 1.0);
    /// The CSS `ease-out` curve.
    pub const EASE_OUT: Self = Self::new(0.0, 0.0, 0.58, 1.0);
    /// The CSS `ease-in-out` curve.
    pub const EASE_IN_OUT: Self = Self::new(0.42, 0.0, 0.58, 1.0);

    /// A curve with control points `(x1, y1)` and `(x2, y2)`. `x1` and `x2`
    /// are clamped to `0.0..=1.0` so the curve is a function of time.
    pub const fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        Self {
            x1: x1.clamp(0.0, 1.0),
            y1,
            x2: x2.clamp(0.0, 1.0),
            y2,
        }
    }

    /// The curve's value at progress `t`, clamped to `0.0..=1.0`.
    pub fn ease(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        Self::sample(self.y1, self.y2, self.solve_x(t))
    }

    /// The coordinate at `s` of a curve from 0 to 1 with controls `a`, `b`.
    fn sample(a: f64, b: f64, s: f64) -> f64 {
        let r = 1.0 - s;
        3.0 * r * r * s * a + 3.0 * r * s * s * b + s * s * s
    }

    fn slope(a: f64, b: f64, s: f64) -> f64 {
        let r = 1.0 - s;
        3.0 * r * r * a + 6.0 * r * s * (b - a) + 3.0 * s * s * (1.0 - b)
    }

    /// The curve parameter where x is `x`.
    fn solve_x(&self, x: f64) -> f64 {
        const EPSILON: f64 = 1e-7;

        // Newton's method converges fast where the curve is not flat.
        let mut s = x;
        for _ in 0..8 {
            let error = Self::sample(self.x1, self.x2, s) - x;
            if error.abs() < EPSILON {
                return s;
            }
            let slope = Self::slope(self.x1, self.x2, s);
            if slope.abs() < 1e-6 {
                break;
            }
            s -= error / slope;
        }

        // Bisection always converges: x grows with s.
        let (mut low, mut high) = (0.0, 1.0);
        s = x;
        for _ in 0..64 {
            let sampled = Self::sample(self.x1, self.x2, s);
            if (sampled - x).abs() < EPSILON {
                break;
            }
            if sampled < x {
                low = s;
            } else {
                high = s;
            }
            s = (low + high) / 2.0;
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Easing = fn(f64) -> f64;

    const ALL: &[(&str, Easing)] = &[
        ("linear", linear),
        ("ease", ease),
        ("ease_in", ease_in),
        ("ease_out", ease_out),
        ("ease_in_out", ease_in_out),
        ("ease_in_quad", ease_in_quad),
        ("ease_out_quad", ease_out_quad),
        ("ease_in_out_quad", ease_in_out_quad),
        ("ease_in_cubic", ease_in_cubic),
        ("ease_out_cubic", ease_out_cubic),
        ("ease_in_out_cubic", ease_in_out_cubic),
        ("ease_in_quart", ease_in_quart),
        ("ease_out_quart", ease_out_quart),
        ("ease_in_out_quart", ease_in_out_quart),
        ("ease_in_quint", ease_in_quint),
        ("ease_out_quint", ease_out_quint),
        ("ease_in_out_quint", ease_in_out_quint),
        ("ease_in_sine", ease_in_sine),
        ("ease_out_sine", ease_out_sine),
        ("ease_in_out_sine", ease_in_out_sine),
        ("ease_in_expo", ease_in_expo),
        ("ease_out_expo", ease_out_expo),
        ("ease_in_out_expo", ease_in_out_expo),
        ("ease_in_circ", ease_in_circ),
        ("ease_out_circ", ease_out_circ),
        ("ease_in_out_circ", ease_in_out_circ),
        ("ease_in_back", ease_in_back),
        ("ease_out_back", ease_out_back),
        ("ease_in_out_back", ease_in_out_back),
        ("ease_in_elastic", ease_in_elastic),
        ("ease_out_elastic", ease_out_elastic),
        ("ease_in_out_elastic", ease_in_out_elastic),
        ("ease_in_bounce", ease_in_bounce),
        ("ease_out_bounce", ease_out_bounce),
        ("ease_in_out_bounce", ease_in_out_bounce),
    ];

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn ends_are_fixed() {
        for (name, f) in ALL {
            assert!(close(f(0.0), 0.0), "{name}(0) = {}", f(0.0));
            assert!(close(f(1.0), 1.0), "{name}(1) = {}", f(1.0));
            assert!(close(f(-1.0), 0.0), "{name} clamps below");
            assert!(close(f(2.0), 1.0), "{name} clamps above");
        }
    }

    #[test]
    fn in_out_is_symmetric() {
        for (name, f) in ALL.iter().filter(|(name, _)| name.contains("in_out")) {
            assert!(close(f(0.5), 0.5), "{name}(0.5) = {}", f(0.5));
            for i in 0..=10 {
                let t = i as f64 / 10.0;
                assert!(close(f(t), 1.0 - f(1.0 - t)), "{name} at {t}");
            }
        }
    }

    #[test]
    fn monotonic_curves_grow() {
        let monotonic = ALL.iter().filter(|(name, _)| {
            !["back", "elastic", "bounce"]
                .iter()
                .any(|kind| name.contains(kind))
        });
        for (name, f) in monotonic {
            let mut previous = 0.0;
            for i in 0..=100 {
                let value = f(i as f64 / 100.0);
                assert!(value + 1e-9 >= previous, "{name} shrinks at {i}%");
                previous = value;
            }
        }
    }

    #[test]
    fn cubic_bezier_matches_known_points() {
        // A linear curve.
        let straight = cubic_bezier(0.25, 0.25, 0.75, 0.75);
        for i in 0..=10 {
            let t = i as f64 / 10.0;
            assert!(close(straight(t), t));
        }
        // Values from browsers' `ease`.
        assert!((ease(0.25) - 0.4094).abs() < 1e-3);
        assert!((ease(0.5) - 0.8024).abs() < 1e-3);
        assert!((ease_in_out(0.25) - 0.1291).abs() < 1e-3);
        // A flat start still solves.
        assert!(close(ease_in(1e-9), 0.0));
    }

    #[test]
    fn steps_jump() {
        let end = steps(4, StepPosition::End);
        assert_eq!(
            [end(0.0), end(0.24), end(0.25), end(0.99), end(1.0)],
            [0.0, 0.0, 0.25, 0.75, 1.0]
        );

        let start = steps(4, StepPosition::Start);
        assert_eq!(
            [start(0.0), start(0.25), start(0.99), start(1.0)],
            [0.25, 0.5, 1.0, 1.0]
        );

        let both = steps(3, StepPosition::Both);
        assert_eq!([both(0.0), both(0.5), both(1.0)], [0.25, 0.5, 1.0]);

        let none = steps(3, StepPosition::None);
        assert_eq!(
            [none(0.0), none(0.5), none(0.9), none(1.0)],
            [0.0, 0.5, 1.0, 1.0]
        );
    }
}
