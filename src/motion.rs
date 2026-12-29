//! Every spring the interface moves on. Rune settles them all at once under Reduce Motion.

use rune::{Cycle, Spring, SpringPair, Transition};

/// Buttons, chips, toggles and row hover.
pub const SPRING_SNAP: Spring = Spring::new(0.16, 0.0);
/// The rail indicator, the drawer, dialogs, and rows that come, go or change places.
pub const SPRING_LAYOUT: Spring = Spring::new(0.34, 0.0);
/// The breathing of a dot whose client is about to change, and of the watcher's switch.
/// Runs for as long as the window is open, so it draws only 20 times a second.
pub const SPRING_PULSE: Cycle = Cycle {
    period: 1.6,
    phase: 0.0,
    stops: &[
        (0.0, 1.0),
        (0.125, 0.905),
        (0.25, 0.675),
        (0.375, 0.445),
        (0.5, 0.35),
        (0.625, 0.445),
        (0.75, 0.675),
        (0.875, 0.905),
        (1.0, 1.0),
    ],
    still: 1.0,
    fps: 20.0,
};

/// How far a pressed button gives way.
pub const PRESS_SCALE: f32 = 0.975;

/// Dialogs rise into place and leave a little faster than they came.
pub fn dialog() -> Transition {
    Transition::opacity()
        .combined(Transition::scale(0.96))
        .combined(Transition::offset(0.0, 8.0))
        .springs(SpringPair::new(SPRING_LAYOUT, SPRING_SNAP))
}

pub fn fade() -> Transition {
    Transition::opacity().springs(SpringPair::new(SPRING_LAYOUT, SPRING_SNAP))
}

/// Toasts come in from the right edge.
pub fn toast() -> Transition {
    Transition::opacity()
        .combined(Transition::offset(32.0, 8.0))
        .springs(SpringPair::new(SPRING_LAYOUT, SPRING_SNAP))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_never_overshoot() {
        for spring in [SPRING_SNAP, SPRING_LAYOUT] {
            let furthest = (0..200)
                .map(|step| spring.sample(0.0, 0.0, 1.0, step as f32 * 0.005).0)
                .fold(0.0, f32::max);
            assert!(furthest <= 1.0005, "{furthest}");
        }
        assert!(SPRING_SNAP.settling_duration(0.01) < SPRING_LAYOUT.settling_duration(0.01));
    }
}
