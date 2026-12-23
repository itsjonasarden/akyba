//! When a click on a link in a terminal opens it: which presses may, and when a press that moved
//! has become a drag that selects text instead.
//!
//! A program that turned mouse reporting on (vim, tmux, htop, Claude Code's full-screen view) gets
//! plain clicks, link or not: it asked for them, and may use a click there to move its cursor,
//! pick a line or start its own selection, which Akyba can't see from outside. ⌘-click still
//! opens the link, and ⇧ or ⌥ still selects with Akyba. Modern terminals agree: `WezTerm` opens a
//! link on a plain click only while no program reports the mouse, and Ghostty and iTerm2 keep links
//! to ⌘-click. So a plain click opens links in a shell, in Claude Code and Codex as they usually
//! run, and in any program that leaves the mouse alone, and nowhere the click belongs to someone else.

/// How far the mouse may move between press and release, in points, and still be a click. Any
/// further and the press selects text, so a link can still be selected by dragging across it.
pub const CLICK_SLOP: f32 = 4.0;

/// The modifier keys held with a press, as far as links care.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Nothing,
    /// ⌘, with or without others.
    Command,
    /// ⇧, ⌥ or ⌃ without ⌘: selecting with Akyba, or a click meant for the program.
    Other,
}

/// Whether clicking a link with `held` opens it: ⌘ always does; a plain click does when the
/// setting is on and the program isn't reporting the mouse (see the top of this file).
pub fn opens_link(held: Held, plain_clicks_open: bool, program_reports_mouse: bool) -> bool {
    match held {
        Held::Command => true,
        Held::Nothing => plain_clicks_open && !program_reports_mouse,
        Held::Other => false,
    }
}

/// A press on a link that opens it when let go, unless the mouse moved away first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinkPress {
    from: (f32, f32),
    dragged: bool,
}

impl LinkPress {
    /// A press at `from`, in points.
    pub fn new(from: (f32, f32)) -> Self {
        Self { from, dragged: false }
    }

    /// The mouse is now at `to`. Returns whether the press is still a click: once it has gone
    /// further than [`CLICK_SLOP`] it stays a drag, even if it comes back.
    pub fn moved_to(&mut self, to: (f32, f32)) -> bool {
        let distance = (to.0 - self.from.0).hypot(to.1 - self.from.1);
        self.dragged |= distance > CLICK_SLOP;
        !self.dragged
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_clicks_open_a_link() {
        // A plain click opens, unless the setting is off or the program takes the mouse.
        assert!(opens_link(Held::Nothing, true, false));
        assert!(!opens_link(Held::Nothing, false, false));
        assert!(!opens_link(Held::Nothing, true, true));
        // ⌘-click opens whatever the setting and the program.
        assert!(opens_link(Held::Command, false, true));
        // ⇧ and ⌥ select with Akyba, and ⌃ is the program's: neither opens.
        assert!(!opens_link(Held::Other, true, false));
    }

    #[test]
    fn a_press_that_moves_becomes_a_drag_for_good() {
        let mut press = LinkPress::new((100.0, 50.0));
        // A hand's wobble is still a click.
        assert!(press.moved_to((102.0, 52.0)));
        assert!(press.moved_to((104.0, 50.0)));
        // Past the slop it's a drag, and coming back to the start doesn't make it a click again.
        assert!(!press.moved_to((103.0, 54.0)));
        assert!(!press.moved_to((100.0, 50.0)));
    }
}
