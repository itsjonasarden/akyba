//! Which of the Review page's side panels show in the room the window has. The middle's top row
//! holds the branch, its marks and the actions that never give way (the scope, Approve, Merge); when
//! the window can't give it that much, To send on the right hides itself first, and then the
//! sidebar. A panel hidden this way comes back as soon as the window is wide enough again, while one
//! the person hid with its shortcut stays hidden: that choice is theirs, kept apart from the room's.

/// One of the page's two side panels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The guide, files and turns, on the left (⌘B).
    Sidebar,
    /// To send, on the right (⌘I).
    Panel,
}

/// The widths the decision is made from, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// What the middle has with both side panels hidden: the window's work area.
    pub content: f32,
    /// What the sidebar takes from the middle when it shows, its gap included.
    pub sidebar: f32,
    /// What To send takes from the middle when it shows, its gap included.
    pub panel: f32,
    /// The top row's least width with both panels showing: its marks and actions, the review's
    /// control as its mark alone and a few letters of the branch.
    pub row: f32,
    /// What the "To send" chip adds to the row while To send is hidden for room.
    pub chip: f32,
    /// What the back button adds to the row while the sidebar is hidden.
    pub back: f32,
    /// Whether the editor shares the middle with the review (⌘E), which then has half of it, less
    /// the gap between them (`gap`).
    pub editor_beside: bool,
    pub gap: f32,
}

/// The panels the person keeps showing: not hidden by hand with ⌘B or ⌘I.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    pub sidebar: bool,
    pub panel: bool,
}

/// What the page draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fit {
    /// The sidebar shows beside the middle.
    pub sidebar: bool,
    /// To send shows beside the middle.
    pub panel: bool,
    /// To send is wanted but there's no room for it: the top row ends with its chip, and ⌘I opens
    /// it over the middle's right edge.
    pub chip: bool,
    /// The panel open over the middle, when one is.
    pub over: Option<Side>,
}

impl Fit {
    /// The sidebar doesn't show, so the top row starts with the way back to the agents.
    #[must_use]
    pub fn back(&self) -> bool {
        !self.sidebar
    }
}

impl Room {
    /// How wide the review's middle is with these panels showing.
    fn middle(&self, sidebar: bool, panel: bool) -> f32 {
        let beside = self.content - if sidebar { self.sidebar } else { 0. } - if panel { self.panel } else { 0. };
        if self.editor_beside { (beside - self.gap) / 2. } else { beside }
    }

    /// How wide the top row must be with these panels showing, `wanted` saying whether a hidden
    /// To send was hidden for room (its chip shows) or by hand (nothing shows).
    fn least(&self, sidebar: bool, panel: bool, wanted: Wanted) -> f32 {
        let chip = if wanted.panel && !panel { self.chip } else { 0. };
        let back = if sidebar { 0. } else { self.back };
        self.row + chip + back
    }

    fn fits(&self, sidebar: bool, panel: bool, wanted: Wanted) -> bool {
        self.middle(sidebar, panel) >= self.least(sidebar, panel, wanted)
    }
}

/// Which panels show: those wanted, To send dropped first and then the sidebar while the top row
/// doesn't fit. `over` is the panel opened over the middle, kept only while that panel is hidden
/// for room.
#[must_use]
pub fn fit(room: &Room, wanted: Wanted, over: Option<Side>) -> Fit {
    let mut sidebar = wanted.sidebar;
    let mut panel = wanted.panel;
    if panel && !room.fits(sidebar, panel, wanted) {
        panel = false;
    }
    if sidebar && !room.fits(sidebar, panel, wanted) {
        sidebar = false;
    }
    let hidden_for_room = |side: Side| match side {
        Side::Sidebar => wanted.sidebar && !sidebar,
        Side::Panel => wanted.panel && !panel,
    };
    Fit { sidebar, panel, chip: wanted.panel && !panel, over: over.filter(|side| hidden_for_room(*side)) }
}

/// ⌘B or ⌘I on the page (or the chip): a panel hidden for room opens over the middle, and again
/// closes; otherwise the shortcut hides or shows it by hand, as it always has. A panel shown by hand
/// that has no room opens over the middle at once, so the key never seems to do nothing. Gives what's
/// wanted then and the panel over the middle.
#[must_use]
pub fn toggle(room: &Room, wanted: Wanted, over: Option<Side>, side: Side) -> (Wanted, Option<Side>) {
    let now = fit(room, wanted, over);
    if now.over == Some(side) {
        return (wanted, None);
    }
    let shows = |fit: Fit| match side {
        Side::Sidebar => fit.sidebar,
        Side::Panel => fit.panel,
    };
    let wants = match side {
        Side::Sidebar => wanted.sidebar,
        Side::Panel => wanted.panel,
    };
    if wants && !shows(now) {
        return (wanted, Some(side));
    }
    let flipped = match side {
        Side::Sidebar => Wanted { sidebar: !wanted.sidebar, ..wanted },
        Side::Panel => Wanted { panel: !wanted.panel, ..wanted },
    };
    let after = fit(room, flipped, None);
    let over = (!wants && !shows(after)).then_some(side);
    (flipped, over)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sidebar of 274, To send of 304, a row needing 600, its chip 90 and the back button 32.
    fn room(content: f32) -> Room {
        Room { content, sidebar: 274., panel: 304., row: 600., chip: 90., back: 32., editor_beside: false, gap: 4. }
    }

    const BOTH: Wanted = Wanted { sidebar: true, panel: true };

    fn shown(fit: Fit) -> (bool, bool, bool, bool) {
        (fit.sidebar, fit.panel, fit.chip, fit.back())
    }

    #[test]
    fn to_send_gives_way_first_then_the_sidebar_and_both_come_back_as_the_window_grows() {
        // 1178 holds all three; one point less and To send goes, its chip taking 90 of the room.
        assert_eq!(shown(fit(&room(1178.), BOTH, None)), (true, true, false, false));
        assert_eq!(shown(fit(&room(1177.), BOTH, None)), (true, false, true, false));
        // With To send gone the middle needs 600 + 90 beside a 274 sidebar: 964.
        assert_eq!(shown(fit(&room(964.), BOTH, None)), (true, false, true, false));
        assert_eq!(shown(fit(&room(963.), BOTH, None)), (false, false, true, true));
        // Grown again, both are back, with nothing remembered of having hidden them.
        assert_eq!(shown(fit(&room(1600.), BOTH, None)), (true, true, false, false));
    }

    #[test]
    fn a_panel_hidden_by_hand_stays_hidden_and_leaves_its_room_to_the_other() {
        let no_panel = Wanted { sidebar: true, panel: false };
        // Hidden by hand: no chip, however wide, and the sidebar keeps room To send would have cost.
        assert_eq!(shown(fit(&room(1600.), no_panel, None)), (true, false, false, false));
        assert_eq!(shown(fit(&room(874.), no_panel, None)), (true, false, false, false));
        assert_eq!(shown(fit(&room(873.), no_panel, None)), (false, false, false, true));
        let no_sidebar = Wanted { sidebar: false, panel: true };
        assert_eq!(shown(fit(&room(1600.), no_sidebar, None)), (false, true, false, true));
        // 600 + 32 beside 304: To send stays down to 936.
        assert_eq!(shown(fit(&room(936.), no_sidebar, None)), (false, true, false, true));
        assert_eq!(shown(fit(&room(935.), no_sidebar, None)), (false, false, true, true));
    }

    #[test]
    fn the_editor_beside_the_review_halves_the_middle() {
        let beside = Room { editor_beside: true, ..room(1600.) };
        // (1600 - 274 - 304 - 4) / 2 = 509, short of 600; without To send 661, short of 690 with
        // the chip; alone, 798 holds the row with its chip and back button.
        assert_eq!(shown(fit(&beside, BOTH, None)), (false, false, true, true));
        let wide = Room { editor_beside: true, ..room(2400.) };
        assert_eq!(shown(fit(&wide, BOTH, None)), (true, true, false, false));
    }

    #[test]
    fn the_shortcut_opens_a_panel_hidden_for_room_over_the_middle_and_hides_one_that_shows() {
        let narrow = room(1000.);
        // To send has no room: ⌘I opens it over the middle and closes it again, still wanted.
        let (wanted, over) = toggle(&narrow, BOTH, None, Side::Panel);
        assert_eq!((wanted, over), (BOTH, Some(Side::Panel)));
        assert_eq!(fit(&narrow, wanted, over).over, Some(Side::Panel));
        assert_eq!(toggle(&narrow, wanted, over, Side::Panel), (BOTH, None));
        // With room, ⌘I hides it by hand, and again shows it.
        let wide = room(1600.);
        let hidden = Wanted { sidebar: true, panel: false };
        assert_eq!(toggle(&wide, BOTH, None, Side::Panel), (hidden, None));
        assert_eq!(toggle(&wide, hidden, None, Side::Panel), (BOTH, None));
        // Shown by hand where there's no room: over the middle at once.
        assert_eq!(toggle(&narrow, hidden, None, Side::Panel), (BOTH, Some(Side::Panel)));
        // The sidebar alike, once the window is too narrow for it.
        let narrowest = room(800.);
        assert_eq!(toggle(&narrowest, BOTH, None, Side::Sidebar), (BOTH, Some(Side::Sidebar)));
    }

    #[test]
    fn a_panel_open_over_the_middle_closes_once_it_has_room_again() {
        // Opened at 1000, the window grows: To send takes its place beside the middle, and shrunk
        // again it doesn't reopen over it by itself.
        assert_eq!(fit(&room(1600.), BOTH, Some(Side::Panel)).over, None);
        // Only one panel can be over the middle, and only one hidden for room.
        assert_eq!(fit(&room(1100.), BOTH, Some(Side::Sidebar)).over, None);
    }
}
