//! Where an assistant stands when it stands on your Mac, over every app, rather than in Akyba's
//! windows, and where what it shows beside it goes: its reply card, its chat or its menu, each in a
//! window of its own as big as it is. It's dragged anywhere on any display, and stays where it was put down on each one: kept from the top left of the part of the
//! display windows may use (`visible`), so it's found again when the Dock or the displays' places
//! change. What it shows opens over it, or under it when there's no room above, along the side of
//! the display it's nearer.

use super::places::Rect;

/// How far the pointer goes with the button down before a press carries the assistant, in points: less
/// is a click.
pub const LIFT: f32 = 3.;

/// What a press on the assistant comes to when the button comes up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Release {
    /// It was carried: it's set down where it is now.
    SetDown,
    /// The pointer stayed within `LIFT` of where it went down: a click.
    Click,
}

/// A press on the assistant, followed by Akyba itself: where the pointer went down and where its window
/// was then, both on the desktop in the same coordinates, and whether it has been carried. The window
/// keeps the pointer's offset from it, so it moves with the pointer as if held there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Carry {
    from: [f32; 2],
    origin: [f32; 2],
    lifted: bool,
}

impl Carry {
    #[must_use]
    pub fn new(pointer: [f32; 2], origin: [f32; 2]) -> Self {
        Self { from: pointer, origin, lifted: false }
    }

    /// Where its window goes with the pointer at `pointer`: none while it's still a click. Once past
    /// `LIFT` it's carried until the button comes up, also when the pointer comes back.
    pub fn follow(&mut self, pointer: [f32; 2]) -> Option<[f32; 2]> {
        let (dx, dy) = (pointer[0] - self.from[0], pointer[1] - self.from[1]);
        if !self.lifted && dx.hypot(dy) < LIFT {
            return None;
        }
        self.lifted = true;
        Some([self.origin[0] + dx, self.origin[1] + dy])
    }

    /// Whether it's being carried.
    #[must_use]
    pub fn lifted(&self) -> bool {
        self.lifted
    }

    /// What the press comes to when the button comes up.
    #[must_use]
    pub fn release(&self) -> Release {
        if self.lifted { Release::SetDown } else { Release::Click }
    }
}

/// Where it stands, and what it shows, in a window that holds them both.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// The window, on the display.
    pub window: Rect,
    /// The assistant, in the window.
    pub one: Rect,
    /// Its card, chat or menu, in the window.
    pub card: Option<Rect>,
}

/// Where an assistant `side` points big stands on a display: where it was put down (`kept`, from
/// `visible`'s top left), moved in as far as it must to be whole there; else in its bottom right
/// corner, `margin` from its edges.
#[must_use]
pub fn spot(kept: Option<[f32; 2]>, visible: Rect, side: f32, margin: f32) -> [f32; 2] {
    let [x, y] = kept.unwrap_or([visible.width - side - margin, visible.height - side - margin]);
    let (most_x, most_y) = ((visible.width - side).max(0.), (visible.height - side).max(0.));
    [visible.left + x.clamp(0., most_x), visible.top + y.clamp(0., most_y)]
}

/// What's kept of where it stands (`at`, on the display): how far it is from `visible`'s top left.
#[must_use]
pub fn kept(at: [f32; 2], visible: Rect) -> [f32; 2] {
    [at[0] - visible.left, at[1] - visible.top]
}

/// The window for an assistant `side` points big standing `at` (its top left, on the display),
/// showing a card of `card` (width, height) or nothing. The card opens over it, `gap` apart, or
/// under it when there's no room above, else on the side with more room, as tall as fits; it lines up
/// with the assistant's right edge on the display's right half and its left edge on the left half,
/// and stays inside `visible`.
#[must_use]
pub fn lay_out(at: [f32; 2], side: f32, card: Option<[f32; 2]>, visible: Rect, gap: f32) -> Layout {
    let one = Rect::at(at, [side, side]);
    let Some([width, height]) = card else {
        return Layout { window: one, one: Rect::at([0., 0.], [side, side]), card: None };
    };
    let width = width.min(visible.width);
    let (above, below) = (one.top - gap - visible.top, visible.bottom() - one.bottom() - gap);
    let (top, height) = if height <= above {
        (one.top - gap - height, height)
    } else if height <= below || below > above {
        (one.bottom() + gap, height.min(below.max(0.)))
    } else {
        let height = above.max(0.);
        (one.top - gap - height, height)
    };
    let right_half = one.left + side / 2. > visible.left + visible.width / 2.;
    let left = if right_half { one.right() - width } else { one.left };
    let left = left.clamp(visible.left, visible.right() - width);
    let card = Rect { left, top, width, height };
    let window_left = one.left.min(card.left);
    let window_top = one.top.min(card.top);
    let window = Rect {
        left: window_left,
        top: window_top,
        width: one.right().max(card.right()) - window_left,
        height: one.bottom().max(card.bottom()) - window_top,
    };
    let inside = |rect: Rect| Rect { left: rect.left - window.left, top: rect.top - window.top, ..rect };
    Layout { window, one: inside(one), card: Some(inside(card)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_that_stays_within_three_points_is_a_click() {
        let mut press = Carry::new([500., 300.], [440., 240.]);
        assert_eq!(press.follow([501., 302.]), None, "a hand's tremble");
        assert!(!press.lifted());
        assert_eq!(press.release(), Release::Click);
    }

    #[test]
    fn a_carried_window_keeps_the_pointers_offset_and_is_set_down_where_it_is() {
        let mut press = Carry::new([500., 300.], [440., 240.]);
        assert_eq!(press.follow([503., 300.]), Some([443., 240.]), "at three points it's carried");
        assert_eq!(press.follow([300., 700.5]), Some([240., 640.5]));
        assert_eq!(press.follow([-200., 1500.]), Some([-260., 1440.]), "onto another display");
        // Brought back to where it was pressed, it's still carried: set down there, not a click.
        assert_eq!(press.follow([500., 300.]), Some([440., 240.]));
        assert_eq!(press.release(), Release::SetDown);
    }

    #[test]
    fn set_down_where_its_window_is_whole_it_stays_exactly_there() {
        let visible = Rect { left: 0., top: 25., width: 1512., height: 900. };
        let other = Rect { left: 1512., top: -200., width: 2560., height: 1415. };
        for (display, at) in [(visible, [300.5, 400.]), (visible, [0., 25.]), (other, [3000., 1000.])] {
            let kept = kept(at, display);
            assert_eq!(spot(Some(kept), display, 112., 0.), at, "{at:?} on {display:?}");
        }
    }

    const SIDE: f32 = 100.;
    const GAP: f32 = 4.;

    /// A display's usable part under a 30 point menu bar.
    fn visible() -> Rect {
        Rect::at([0., 30.], [1000., 700.])
    }

    #[test]
    fn it_first_stands_in_the_bottom_right_corner_and_then_where_it_was_put_down() {
        assert_eq!(spot(None, visible(), SIDE, 20.), [880., 610.]);
        let put_down = [200., 300.];
        let at = spot(Some(kept(put_down, visible())), visible(), SIDE, 20.);
        assert_eq!(at, put_down);
    }

    #[test]
    fn where_it_was_put_down_moves_in_when_the_display_is_smaller_now() {
        let small = Rect::at([0., 30.], [600., 400.]);
        assert_eq!(spot(Some([900., 650.]), small, SIDE, 20.), [500., 330.]);
        assert_eq!(spot(Some([-40., -10.]), small, SIDE, 20.), [0., 30.]);
    }

    #[test]
    fn alone_the_window_is_the_assistant() {
        let layout = lay_out([300., 400.], SIDE, None, visible(), GAP);
        assert_eq!(layout.window, Rect::at([300., 400.], [SIDE, SIDE]));
        assert_eq!(layout.one, Rect::at([0., 0.], [SIDE, SIDE]));
    }

    #[test]
    fn a_card_opens_over_it_on_the_side_of_the_display_it_is_nearer() {
        // On the right half its right edge lines up with the assistant's.
        let layout = lay_out([800., 500.], SIDE, Some([300., 200.]), visible(), GAP);
        assert_eq!(layout.window, Rect::at([600., 296.], [300., 304.]));
        assert_eq!(layout.card, Some(Rect::at([0., 0.], [300., 200.])));
        assert_eq!(layout.one, Rect::at([200., 204.], [SIDE, SIDE]));
        // On the left half its left edge does.
        let layout = lay_out([100., 500.], SIDE, Some([300., 200.]), visible(), GAP);
        assert_eq!(layout.window.left, 100.);
        assert_eq!(layout.one.left, 0.);
    }

    #[test]
    fn without_room_above_it_opens_under_it_and_a_tall_one_fits_on_the_roomier_side() {
        let layout = lay_out([800., 60.], SIDE, Some([300., 200.]), visible(), GAP);
        assert_eq!(layout.one.top, 0.);
        assert_eq!(layout.card, Some(Rect::at([0., 104.], [300., 200.])));
        // Taller than either side: on the side with more room, as tall as there is.
        let layout = lay_out([800., 400.], SIDE, Some([300., 900.]), visible(), GAP);
        assert_eq!(layout.window.top, 30.);
        assert_eq!(layout.card.map(|card| card.height), Some(366.));
        assert!(visible().holds(&layout.window));
    }

    #[test]
    fn a_card_wider_than_the_space_beside_it_stays_on_the_display() {
        let layout = lay_out([40., 500.], SIDE, Some([520., 200.]), Rect::at([0., 30.], [500., 700.]), GAP);
        assert_eq!(layout.window.left, 0.);
        assert_eq!(layout.card.map(|card| card.width), Some(500.));
    }
}
