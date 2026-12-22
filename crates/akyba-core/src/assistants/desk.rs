//! Where an assistant stands when it stands on your Mac, over every app, rather than in Akyba's
//! windows: in a window of its own that keeps room beside it for what it shows, its reply card, its
//! chat or its menu (the biggest of them, so the window stays as they open and close), and lets the
//! pointer through everywhere else. It's dragged anywhere on any
//! display, and stays where it was put down on each one: kept from the top left of the part of the
//! display windows may use (`visible`), so it's found again when the Dock or the displays' places
//! change. What it shows opens over it, or under it when there's no room above, along the side of
//! the display it's nearer.

use super::places::Rect;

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

impl Layout {
    /// Whether the window catches the pointer at `point` (in the window): over the assistant or what
    /// it shows, and nowhere else.
    #[must_use]
    pub fn catches(&self, [x, y]: [f32; 2]) -> bool {
        let inside = |rect: &Rect| x >= rect.left && x <= rect.right() && y >= rect.top && y <= rect.bottom();
        inside(&self.one) || self.card.as_ref().is_some_and(inside)
    }

    /// The same window, its card's room holding one of `size` (width, height), or nothing: the window
    /// never changes for what it shows, so nothing moves on screen as a card opens or closes. The card
    /// stands in its room by the assistant: at its bottom over it, at its top under it, and on the
    /// side the room lines up with the assistant.
    #[must_use]
    pub fn holding(&self, size: Option<[f32; 2]>) -> Self {
        let card = self.card.zip(size).map(|(room, [width, height])| {
            let (width, height) = (width.min(room.width), height.min(room.height));
            let top = if room.bottom() <= self.one.top { room.bottom() - height } else { room.top };
            let left = if (room.left - self.one.left).abs() < 0.5 { room.left } else { room.right() - width };
            Rect { left, top, width, height }
        });
        Self { card, ..*self }
    }

    /// Where the assistant is on the display, once the window is at `window` (its top left).
    #[must_use]
    pub fn stands_at(&self, [left, top]: [f32; 2]) -> [f32; 2] {
        [left + self.one.left, top + self.one.top]
    }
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
        assert!(layout.catches([50., 50.]));
        assert!(!layout.catches([150., 50.]));
    }

    #[test]
    fn a_card_opens_over_it_on_the_side_of_the_display_it_is_nearer() {
        // On the right half its right edge lines up with the assistant's.
        let layout = lay_out([800., 500.], SIDE, Some([300., 200.]), visible(), GAP);
        assert_eq!(layout.window, Rect::at([600., 296.], [300., 304.]));
        assert_eq!(layout.card, Some(Rect::at([0., 0.], [300., 200.])));
        assert_eq!(layout.one, Rect::at([200., 204.], [SIDE, SIDE]));
        assert_eq!(layout.stands_at([600., 296.]), [800., 500.]);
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
    fn the_window_catches_the_pointer_over_the_assistant_and_its_card_only() {
        let layout = lay_out([800., 500.], SIDE, Some([300., 200.]), visible(), GAP);
        assert!(layout.catches([10., 10.]), "on the card");
        assert!(layout.catches([250., 250.]), "on the assistant");
        assert!(!layout.catches([50., 250.]), "beside the assistant, under the card");
        assert!(!layout.catches([250., 202.]), "in the gap between them");
    }

    #[test]
    fn a_card_wider_than_the_space_beside_it_stays_on_the_display() {
        let layout = lay_out([40., 500.], SIDE, Some([520., 200.]), Rect::at([0., 30.], [500., 700.]), GAP);
        assert_eq!(layout.window.left, 0.);
        assert_eq!(layout.card.map(|card| card.width), Some(500.));
    }

    #[test]
    fn a_card_smaller_than_its_room_stands_by_the_assistant_and_the_window_stays() {
        // On the right half, room above: the card at the room's bottom right.
        let room = lay_out([800., 500.], SIDE, Some([300., 200.]), visible(), GAP);
        let held = room.holding(Some([120., 50.]));
        assert_eq!(held.window, room.window);
        assert_eq!(held.one, room.one);
        let card = held.card.expect("a card");
        assert_eq!((card.right(), card.bottom()), (room.one.right(), room.one.top - GAP));
        assert_eq!((card.width, card.height), (120., 50.));
        // On the left half, no room above: under it, at the room's top left.
        let room = lay_out([100., 40.], SIDE, Some([300., 200.]), visible(), GAP);
        let card = room.holding(Some([120., 50.])).card.expect("a card");
        assert_eq!((card.left, card.top), (room.one.left, room.one.bottom() + GAP));
        assert_eq!(room.holding(None).card, None);
    }
}
