//! The frame hold: a window keeps its display clock on while input is recent.
//!
//! Rune stops a window's display link after each frame that leaves nothing in motion. A hand
//! scroll leaves nothing in motion: each wheel event moves the content once. So the link stops
//! after each scroll frame, and its restart for the next wheel event takes one to two
//! refreshes. On a 60 Hz display a scroll then shows at 30 frames a second, with frames that
//! cost under a millisecond (measured with `framelog` on 2026-11-10; Rune at revision
//! `a5e45a4`). While the hold is on, the window has one invisible loop, so the link stays on
//! and each wheel event gets the next refresh. The hold ends shortly after the last input, and
//! a window at rest still does no work.

use rune::{Cycle, El, el};
use std::time::{Duration, Instant};

/// How long after the last input the hold stays on.
pub const HOLD: Duration = Duration::from_millis(300);

/// Whether the hold is on: an input came at most `HOLD` before `now`.
pub fn held(last_input: Option<Instant>, now: Instant) -> bool {
    last_input.is_some_and(|at| now.saturating_duration_since(at) <= HOLD)
}

/// The hold for one window: `poll` asks it each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameHold {
    on: bool,
}

impl FrameHold {
    pub fn on(self) -> bool {
        self.on
    }

    /// Follows the input clock; true when the hold changed, so the view must run once.
    pub fn follow(&mut self, last_input: Option<Instant>, now: Instant) -> bool {
        let on = held(last_input, now);
        let changed = on != self.on;
        self.on = on;
        changed
    }
}

/// A loop that changes nothing on screen. Its rate is above each display's, so the window
/// draws on each refresh while it is mounted.
const KEEPER: Cycle = Cycle {
    period: 1.0,
    phase: 0.0,
    stops: &[(0.0, 0.0), (1.0, 0.0)],
    still: 0.0,
    fps: 240.0,
};

/// The invisible element that keeps the display link on, for the window's layer.
pub fn keeper() -> El {
    el().key("frame-hold")
        .absolute(0.0, 0.0)
        .size(1.0, 1.0)
        .cycle(KEEPER)
        .a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hold_is_on_only_while_input_is_recent() {
        let now = Instant::now();
        assert!(!held(None, now), "a window with no input holds nothing");
        assert!(held(Some(now), now));
        assert!(held(Some(now - Duration::from_millis(299)), now));
        assert!(!held(Some(now - Duration::from_millis(301)), now));
        let mut hold = FrameHold::default();
        assert!(!hold.follow(None, now), "no change, no view run");
        assert!(hold.follow(Some(now), now), "the first input turns it on");
        assert!(hold.on());
        assert!(!hold.follow(Some(now), now), "it stays on with no view run");
        assert!(hold.follow(Some(now), now + Duration::from_secs(1)));
        assert!(!hold.on(), "it ends after the last input");
    }
}
