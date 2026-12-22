//! A press on an assistant standing on your Mac, from the button going down until it's over: a click
//! where it was let go, or a drag the window server did. The release can be missed (the drag's own
//! loop takes it, and a check can fail to run), and an assistant left held shows its dangling
//! picture for good, so several things can each end a press, and the first one to see it over does.

use std::time::{Duration, Instant};

/// How far its window must have moved under a press for it to be a drag, not a click, in points.
pub const MOVED_AFTER: f32 = 3.;
/// How long a press stands still, with the button up, before it's taken as over even if nothing
/// else said so.
pub const STILL_FOR: Duration = Duration::from_secs(1);

/// What saw the press end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// The window server's drag returned, which it does when the button comes up.
    DragReturned,
    /// A check while it's held found the button up.
    ButtonUp,
    /// A mouse event in its window came with the button up.
    MouseEvent,
    /// It stood still with the button up for [`STILL_FOR`], and nothing else ended it.
    TimedOut,
}

/// How a press ended: what saw it, and whether it was a drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Over {
    pub by: Ended,
    pub dragged: bool,
}

/// A press going on: where its window was when the button went down, where it is now, and since
/// when it hasn't moved.
#[derive(Debug, Clone, Copy)]
pub struct Press {
    origin: [f32; 2],
    at: [f32; 2],
    still_since: Instant,
    lifted: bool,
}

impl Press {
    #[must_use]
    pub fn new(origin: [f32; 2], now: Instant) -> Self {
        Self { origin, at: origin, still_since: now, lifted: false }
    }

    /// Where its window is `now`. True the first time that's far enough from where it was to be a
    /// drag, when it's lifted.
    pub fn moved_to(&mut self, at: [f32; 2], now: Instant) -> bool {
        if far(self.at, at) > 0. {
            self.at = at;
            self.still_since = now;
        }
        if self.lifted || far(self.origin, at) < MOVED_AFTER {
            return false;
        }
        self.lifted = true;
        true
    }

    /// Whether it was lifted, and so shows being carried.
    #[must_use]
    pub fn lifted(&self) -> bool {
        self.lifted
    }

    /// Whether what saw it (`by`, with the button `down` or not then) ends it. A drag that came
    /// back to where it started is still a drag: it was picked up, so it's set down.
    #[must_use]
    pub fn ends(&self, by: Ended, down: bool, now: Instant) -> Option<Over> {
        let over = match by {
            Ended::DragReturned => true,
            Ended::ButtonUp | Ended::MouseEvent => !down,
            Ended::TimedOut => !down && now.duration_since(self.still_since) >= STILL_FOR,
        };
        over.then(|| Over { by, dragged: self.lifted || far(self.origin, self.at) >= MOVED_AFTER })
    }
}

fn far(from: [f32; 2], to: [f32; 2]) -> f32 {
    (to[0] - from[0]).hypot(to[1] - from[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn later(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    /// Pressed at 100,100 and dragged to 300,200, still held.
    fn dragged(start: Instant) -> Press {
        let mut press = Press::new([100., 100.], start);
        assert!(!press.moved_to([101., 100.], later(start, 16)), "a twitch isn't a drag");
        assert!(press.moved_to([150., 120.], later(start, 32)), "far enough is a drag");
        assert!(!press.moved_to([300., 200.], later(start, 48)), "it's lifted only once");
        press
    }

    #[test]
    fn a_drag_is_set_down_by_whichever_sees_the_release() {
        let start = Instant::now();
        let press = dragged(start);
        let now = later(start, 64);
        for by in [Ended::ButtonUp, Ended::MouseEvent] {
            assert_eq!(press.ends(by, true, now), None, "{by:?} with the button down goes on");
            assert_eq!(press.ends(by, false, now), Some(Over { by, dragged: true }));
        }
        // The drag's return is the drop, whatever the button seems to be.
        let returned = Some(Over { by: Ended::DragReturned, dragged: true });
        assert_eq!(press.ends(Ended::DragReturned, true, now), returned);
        assert_eq!(press.ends(Ended::DragReturned, false, now), returned);
    }

    #[test]
    fn a_press_let_go_where_it_was_is_a_click() {
        let start = Instant::now();
        let mut press = Press::new([100., 100.], start);
        press.moved_to([101., 101.], later(start, 16));
        let over = press.ends(Ended::ButtonUp, false, later(start, 32));
        assert_eq!(over, Some(Over { by: Ended::ButtonUp, dragged: false }));
        assert!(!press.lifted());
    }

    #[test]
    fn a_drag_brought_back_to_where_it_started_is_still_set_down() {
        let start = Instant::now();
        let mut press = dragged(start);
        press.moved_to([100., 100.], later(start, 64));
        let over = press.ends(Ended::DragReturned, false, later(start, 80));
        assert_eq!(over, Some(Over { by: Ended::DragReturned, dragged: true }));
    }

    #[test]
    fn a_missed_release_is_recovered_once_it_stands_still() {
        let start = Instant::now();
        let mut press = dragged(start);
        // No return, check or event saw the release; the last resort waits for it to be still.
        assert_eq!(press.ends(Ended::TimedOut, false, later(start, 500)), None);
        press.moved_to([310., 200.], later(start, 900));
        assert_eq!(press.ends(Ended::TimedOut, false, later(start, 1500)), None, "it moved at 900");
        assert_eq!(press.ends(Ended::TimedOut, true, later(start, 2000)), None, "held still isn't let go");
        let over = press.ends(Ended::TimedOut, false, later(start, 2000));
        assert_eq!(over, Some(Over { by: Ended::TimedOut, dragged: true }));
    }
}
