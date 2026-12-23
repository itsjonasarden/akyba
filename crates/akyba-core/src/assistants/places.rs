//! Where assistants, their bubbles and their chats go in a window: side by side from the corner,
//! clear of each other and of the message box at every pane's foot, and always whole inside the
//! window. All in points from the window's top left.

/// A place in the window.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    #[must_use]
    pub fn at([left, top]: [f32; 2], [width, height]: [f32; 2]) -> Self {
        Self { left, top, width, height }
    }

    #[must_use]
    pub fn right(&self) -> f32 {
        self.left + self.width
    }

    #[must_use]
    pub fn bottom(&self) -> f32 {
        self.top + self.height
    }

    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.left < other.right() && other.left < self.right() && self.top < other.bottom() && other.top < self.bottom()
    }

    /// Whether `other` is whole inside it.
    #[must_use]
    pub fn holds(&self, other: &Self) -> bool {
        other.left >= self.left
            && other.top >= self.top
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    /// `other` moved as little as needed to be inside it; its top left first when it's too big.
    #[must_use]
    fn keep(&self, other: Self) -> Self {
        Self {
            left: other.left.min(self.right() - other.width).max(self.left),
            top: other.top.min(self.bottom() - other.height).max(self.top),
            ..other
        }
    }

    fn free_of(&self, taken: &[Self]) -> bool {
        !taken.iter().any(|other| self.overlaps(other))
    }
}

/// The places assistants `side` square stand in by default: from the bottom right of the `ground` on to
/// the left, `gap` apart, all on its bottom edge, whatever is under them; then in rows over that one,
/// where a place over a pane's message box (`feet`) is left out.
#[must_use]
pub fn seats(ground: Rect, feet: &[Rect], side: f32, gap: f32) -> Vec<[f32; 2]> {
    let mut seats = Vec::new();
    let line = ground.bottom() - side;
    let mut top = line;
    while top >= ground.top {
        let mut left = ground.right() - side;
        while left >= ground.left {
            if top >= line || Rect::at([left, top], [side, side]).free_of(feet) {
                seats.push([left, top]);
            }
            left -= side + gap;
        }
        top -= side + gap;
    }
    seats
}

/// How far in from a message box's right edge its words and buttons stay, clear of the assistants
/// standing over it (their `squares`): to the left of the leftmost one over it, and never more than
/// `most` of the box, so a narrow one keeps room to type. Zero when none stands over it.
#[must_use]
pub fn clear_of(message_box: Rect, squares: &[Rect], most: f32) -> f32 {
    let over = squares.iter().filter(|square| square.overlaps(&message_box));
    over.map(|square| message_box.right() - square.left).fold(0., f32::max).min(message_box.width * most)
}

/// One assistant to place.
#[derive(Debug, Clone, Copy, Default)]
pub struct Stands {
    /// Where you put it down.
    pub spot: Option<[f32; 2]>,
    /// Its place among the seats so far.
    pub seat: Option<usize>,
    /// It has your attention: something waits for a yes, or its chat is open. With too little room for
    /// all, it takes the place of one that hasn't.
    pub first: bool,
}

/// Where one stands, and in which seat, when not where you put it down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub at: [f32; 2],
    pub seat: Option<usize>,
}

/// Places each assistant: where you put it down, moved no further than it takes to be inside the
/// `window`, down to the line they stand on, and beside the others; else in the seat it has, else in the first free one, clear of what's
/// `taken` (open chats) while it can be. `None` for one there's no room for: it waits its turn, and
/// at least one always stands.
#[must_use]
pub fn place(all: &[Stands], window: Rect, seats: &[[f32; 2]], side: f32, taken: &[Rect]) -> Vec<Option<Place>> {
    let square = |at| Rect::at(at, [side, side]);
    let mut places: Vec<Option<Place>> = vec![None; all.len()];
    let stood = |places: &[Option<Place>]| places.iter().flatten().map(|place| square(place.at)).collect::<Vec<_>>();
    for (index, spot) in all.iter().enumerate().filter_map(|(index, one)| Some((index, one.spot?))) {
        let at = beside_others(spot, window, side, &stood(&places));
        places[index] = Some(Place { at, seat: None });
    }
    for (index, seat) in all.iter().enumerate().filter_map(|(index, one)| Some((index, one.seat?))) {
        if places[index].is_none()
            && let Some(at) = seats.get(seat).copied().filter(|at| square(*at).free_of(&stood(&places)))
        {
            places[index] = Some(Place { at, seat: Some(seat) });
        }
    }
    for index in 0..all.len() {
        if places[index].is_some() {
            continue;
        }
        let others = stood(&places);
        let mut free = seats.iter().copied().enumerate().filter(|(_, at)| square(*at).free_of(&others));
        let clear = free.clone().find(|(_, at)| square(*at).free_of(taken));
        places[index] = clear.or_else(|| free.next()).map(|(seat, at)| Place { at, seat: Some(seat) });
        if places[index].is_none() && all[index].first {
            let gives = (0..all.len())
                .rev()
                .find(|other| !all[*other].first && all[*other].spot.is_none() && places[*other].is_some());
            if let Some(gives) = gives {
                places[index] = places[gives].take();
            }
        }
    }
    // What needs you stands anyway, wherever it fits.
    for index in (0..all.len()).filter(|index| all[*index].first) {
        if places[index].is_none() {
            let at = beside_others([window.right(), window.bottom()], window, side, &stood(&places));
            places[index] = Some(Place { at, seat: None });
        }
    }
    if places.iter().all(Option::is_none)
        && let Some(first) = places.first_mut()
    {
        // Panes too small for even one: in the window's corner.
        let at = window.keep(square([window.right(), window.bottom()]));
        *first = Some(Place { at: [at.left, at.top], seat: None });
    }
    places
}

/// Where one put down at `spot` stands: there, inside the `window`; on the nearest free side of the
/// others when it would stand on one.
#[must_use]
pub fn beside_others(spot: [f32; 2], window: Rect, side: f32, others: &[Rect]) -> [f32; 2] {
    let wanted = window.keep(Rect::at(spot, [side, side]));
    if wanted.free_of(others) {
        return [wanted.left, wanted.top];
    }
    let far = |at: &Rect| (at.left - wanted.left).hypot(at.top - wanted.top);
    let nearest = others
        .iter()
        .flat_map(|other| {
            [
                Rect { left: other.left - side, ..wanted },
                Rect { left: other.right(), ..wanted },
                Rect { top: other.top - side, ..wanted },
                Rect { top: other.bottom(), ..wanted },
            ]
        })
        .filter(|at| window.holds(at) && at.free_of(others))
        .min_by(|one, other| far(one).total_cmp(&far(other)));
    nearest.map_or([wanted.left, wanted.top], |at| [at.left, at.top])
}

/// How close over the line one is set down to stand on it, in points.
const CLOSE: f32 = 24.;
/// How far down one that stands on the line is kept: past every window's foot, so it stands on the line
/// in a window of any height.
const ON_THE_LINE: f32 = 100_000.;

/// What's kept of where one was set down, at `spot`: beside the others, in the `window` down to the line
/// they stand on; on that line when it's close to it or past it.
#[must_use]
pub fn set_down([left, top]: [f32; 2], window: Rect, side: f32, others: &[Rect]) -> [f32; 2] {
    let line = window.bottom() - side;
    let top = if top > line - CLOSE { line } else { top };
    let [left, top] = beside_others([left, top], window, side, others);
    [left, if top >= line { ON_THE_LINE } else { top }]
}

/// The places round `one` for something `size` big, best first: over it, its edge on the one's nearer
/// the window's side; beside it, its foot on the one's; under it.
fn round(one: Rect, [width, height]: [f32; 2], inside: Rect, gap: f32) -> Vec<Rect> {
    let to_left = one.left + one.width / 2. > inside.left + inside.width / 2.;
    let (from_right, from_left) = (one.right() - width, one.left);
    let (near, far) = if to_left { (from_right, from_left) } else { (from_left, from_right) };
    let (before, after) = (one.left - gap - width, one.right() + gap);
    let (side, other) = if to_left { (before, after) } else { (after, before) };
    let (over, foot, under) = (one.top - gap - height, one.bottom() - height, one.bottom() + gap);
    [[near, over], [far, over], [side, foot], [other, foot], [near, under], [far, under]]
        .map(|at| Rect::at(at, [width, height]))
        .to_vec()
}

/// How many neighbours' bubbles one may stand over, still by its assistant.
const HIGHER: usize = 2;
/// How far over its assistant that may be, in points: two bubbles of three lines. Further off it would
/// look like somebody else's.
const FURTHEST: f32 = 200.;

/// Where the bubbles may stand.
#[derive(Debug, Clone, Copy)]
pub struct Room<'a> {
    /// The window, under its title bar: they're always whole inside it.
    pub inside: Rect,
    /// The panes, all of them together: a bubble that has to go away from its assistant goes over one.
    pub panes: Rect,
    /// The message box at each pane's foot, never under a bubble.
    pub feet: &'a [Rect],
    /// The pane you type in, clear while there's another place.
    pub typing: Option<Rect>,
    /// The lines round the cursor in it, clear when there isn't.
    pub lines: Option<Rect>,
    /// How far a bubble stands from what's beside it.
    pub gap: f32,
}

/// Where the bubble of the assistant at `one` goes: by it, or over its neighbours' bubbles, centred on
/// it, when those are in the way; clear of what's `taken` (the others, their bubbles and chats) and of
/// what's `kept` clear (the message boxes, the pane you type in).
fn bubble(one: Rect, size: [f32; 2], inside: Rect, taken: &[Rect], kept: &[Rect], gap: f32) -> Option<Rect> {
    // As far from what's beside it as from its own assistant.
    let around = |at: &Rect| Rect::at([at.left - gap, at.top - gap], [at.width + 2. * gap, at.height + 2. * gap]);
    let mut wanted = round(one, size, inside, gap);
    let centred = one.left + (one.width - size[0]) / 2.;
    let mut higher = Rect { left: centred.min(inside.right() - size[0]).max(inside.left), ..wanted[0] };
    for _ in 0..HIGHER {
        let in_the_way = taken.iter().filter(|other| around(&higher).overlaps(other)).map(|other| other.top);
        higher.top = in_the_way.fold(higher.top, |top, other| top.min(other - gap - size[1]));
        if one.top - higher.bottom() <= FURTHEST {
            wanted.push(higher);
        }
    }
    wanted.into_iter().find(|at| inside.holds(at) && at.free_of(kept) && around(at).free_of(taken))
}

/// The place nearest `one` for something `size` big, whole `inside` and clear of `clear_of`.
fn nearest(one: Rect, size: [f32; 2], inside: Rect, clear_of: &[Rect], gap: f32) -> Option<Rect> {
    let over = inside.keep(round(one, size, inside, gap)[0]);
    let far = |at: &Rect| {
        let across = at.left + at.width / 2. - one.left - one.width / 2.;
        across.hypot(at.top + at.height / 2. - one.top - one.height / 2.)
    };
    // The nearest one lies against the edges of what's in its way.
    let lefts = clear_of.iter().flat_map(|other| [other.left - gap - size[0], other.right() + gap]);
    let lefts: Vec<f32> = lefts.chain([over.left]).collect();
    let tops = clear_of.iter().flat_map(|other| [other.top - gap - size[1], other.bottom() + gap]);
    let tops: Vec<f32> = tops.chain([over.top]).collect();
    lefts
        .iter()
        .flat_map(|left| tops.iter().map(|top| Rect::at([*left, *top], size)))
        .filter(|at| inside.holds(at) && at.free_of(clear_of))
        .min_by(|at, other| far(at).total_cmp(&far(other)))
}

/// A bubble to place.
#[derive(Debug, Clone, Copy)]
pub struct Speaks<Matters> {
    /// Where its assistant stands.
    pub one: Rect,
    pub size: [f32; 2],
    /// Orders the bubbles, what matters most first.
    pub matters: Matters,
    /// It shows whatever is in the way: something held for a yes, or urgent.
    pub always: bool,
}

/// Where one bubble goes, among what's `taken`: by its assistant; when that's over the pane you type in,
/// over another pane, the nearest place there; when there's none, by its assistant after all, clear of
/// the lines round the cursor. One that can't wait (`over_panes`) then goes wherever it covers least.
fn stand_bubble<Matters>(it: &Speaks<Matters>, room: &Room, taken: &[Rect], over_panes: bool) -> Option<Rect> {
    let Speaks { one, size, .. } = *it;
    let Room { inside, panes, feet, typing, lines, gap } = *room;
    let others: Vec<Rect> = taken.iter().copied().filter(|other| *other != one).collect();
    let with = |more: Option<Rect>| feet.iter().copied().chain(more).collect::<Vec<Rect>>();
    let (off_pane, off_lines) = (with(typing), with(lines));
    if let Some(at) = bubble(one, size, inside, &others, &off_pane, gap) {
        return Some(at);
    }
    let by_its_own = bubble(one, size, inside, &others, &off_lines, gap);
    if by_its_own.is_none() && !over_panes {
        return None;
    }
    let all = |kept: &[Rect]| taken.iter().chain(kept).copied().collect::<Vec<Rect>>();
    nearest(one, size, panes, &all(&off_pane), gap).or(by_its_own).or_else(|| {
        // Over another's bubble only when nothing else is left.
        [all(&off_lines), off_lines, feet.to_vec()]
            .iter()
            .find_map(|clear_of| nearest(one, size, inside, clear_of, gap))
            .or_else(|| Some(inside.keep(round(one, size, inside, gap)[0])))
    })
}

/// Where the bubbles go ([`stand_bubble`]), in the order their assistants stand; when that leaves one
/// without a place, what matters most is placed first, what can't wait goes over a pane, and the others
/// wait (`None`): their pictures say they have something.
#[must_use]
pub fn bubbles<Matters: Ord + Copy>(all: &[Speaks<Matters>], room: &Room, taken: &[Rect]) -> Vec<Option<Rect>> {
    let placed = |order: &[usize], over_panes: bool| {
        let mut taken = taken.to_vec();
        let mut places = vec![None; all.len()];
        for &index in order {
            places[index] = stand_bubble(&all[index], room, &taken, over_panes && all[index].always);
            taken.extend(places[index]);
        }
        places
    };
    let mut order: Vec<usize> = (0..all.len()).collect();
    let standing = placed(&order, false);
    if standing.iter().all(Option::is_some) {
        return standing;
    }
    order.sort_by_key(|index| (!all[*index].always, all[*index].matters));
    placed(&order, true)
}

/// Where the chat of the assistant at `one` opens, `size` big, or shorter down to `least` high where that
/// finds room: beside it, clear of the other assistants and chats (`taken`) and of the message boxes
/// (`feet`) when it can be. Always whole `inside`, smaller than `least` only when that is.
#[must_use]
pub fn chat(one: Rect, size: [f32; 2], least: f32, inside: Rect, taken: &[Rect], feet: &[Rect], gap: f32) -> Rect {
    let width = size[0].min(inside.width);
    let tall = size[1].min(inside.height);
    let least = least.min(tall);
    // Whole, else as tall as the room over or under its assistant, else its least.
    let rooms = [one.top - gap - inside.top, inside.bottom() - one.bottom() - gap];
    let mut heights = [tall, rooms[0].clamp(least, tall), rooms[1].clamp(least, tall), least];
    heights.sort_by(|one, other| other.total_cmp(one));
    let everything: Vec<Rect> = taken.iter().chain(feet).copied().collect();
    for clear_of in [everything.as_slice(), taken, &[]] {
        let fits = |at: &Rect| inside.holds(at) && !at.overlaps(&one) && at.free_of(clear_of);
        // Right beside its assistant, shorter there rather than whole further off.
        if let Some(at) = heights.iter().flat_map(|height| round(one, [width, *height], inside, gap)).find(fits) {
            return at;
        }
        // Past what's in the way, at the same heights.
        for height in heights {
            let near = round(one, [width, height], inside, gap);
            let past = clear_of.iter().flat_map(|other| {
                [near[0].top, near[2].top].into_iter().flat_map(|top| {
                    [other.left - gap - width, other.right() + gap].map(|left| Rect::at([left, top], [width, height]))
                })
            });
            if let Some(at) = past.into_iter().find(|at| fits(at)) {
                return at;
            }
        }
    }
    inside.keep(round(one, [width, tall], inside, gap)[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIDE: f32 = 112.;
    const WINDOW: Rect = Rect { left: 0., top: 0., width: 1600., height: 1000. };
    const INSIDE: Rect = Rect { left: 4., top: 44., width: 1592., height: 952. };
    /// Where they stand: on the status bar's top edge, 4 in from the window's.
    const GROUND: Rect = Rect { left: 4., top: 40., width: 1592., height: 924. };
    /// One row of panes, from (4, 40) to the status bar at 960, and their message boxes.
    const AREA: Rect = Rect { left: 4., top: 40., width: 1592., height: 920. };
    const FEET: [Rect; 1] = [Rect { left: 4., top: 864., width: 1592., height: 96. }];

    fn square(at: [f32; 2]) -> Rect {
        Rect::at(at, [SIDE, SIDE])
    }

    fn no_two_overlap(places: &[Rect]) -> bool {
        places.iter().enumerate().all(|(index, one)| one.free_of(&places[index + 1..]))
    }

    #[test]
    fn they_stand_side_by_side_on_the_status_bar_from_the_corner() {
        let row = seats(GROUND, &FEET, SIDE, 8.);
        assert_eq!(row[..3], [[1484., 852.], [1364., 852.], [1244., 852.]]);
        // Two rows of panes: the upper ones' message boxes are in the middle of the area.
        let feet = [FEET[0], Rect { left: 4., top: 402., width: 1592., height: 96. }];
        let seats = seats(GROUND, &feet, SIDE, 8.);
        let over: Vec<&[f32; 2]> = seats.iter().filter(|at| at[1] < 852.).collect();
        assert!(!over.is_empty() && over.iter().all(|at| square(**at).free_of(&feet)));
        assert!(seats.iter().any(|at| at[1] < 402.), "the panes over them have places too");
    }

    #[test]
    fn a_message_box_keeps_its_words_clear_of_those_standing_over_it() {
        // The bottom pane's message box, 36 tall, and two standing on the status bar from the corner.
        let message_box = Rect { left: 804., top: 920., width: 788., height: 36. };
        let row = seats(GROUND, &FEET, SIDE, 8.);
        let two = [square(row[0]), square(row[1])];
        assert_eq!(clear_of(message_box, &two, 0.6), message_box.right() - row[1][0]);
        // One that stands higher up, over the pane's lines but not its box, takes nothing.
        assert_eq!(clear_of(message_box, &[square([1484., 700.])], 0.6), 0.);
        // A narrow box keeps most of itself.
        let narrow = Rect { width: 300., left: 1292., ..message_box };
        assert_eq!(clear_of(narrow, &two, 0.6), 180.);
    }

    #[test]
    fn each_keeps_its_place_while_others_come_and_go() {
        let row = seats(GROUND, &FEET, SIDE, 8.);
        let seated = |seat| Stands { seat, ..Stands::default() };
        let put_down = Stands { spot: Some([1368., 800.]), ..Stands::default() };
        // The first one left: the second stays in its seat, a new one takes the corner.
        let places = place(&[seated(Some(1)), seated(None)], WINDOW, &row, SIDE, &[]);
        assert_eq!(places, [Some(Place { at: row[1], seat: Some(1) }), Some(Place { at: row[0], seat: Some(0) })]);
        // One put down over a seat has it: whoever sat there moves on.
        let places = place(&[seated(Some(1)), put_down], WINDOW, &row, SIDE, &[]);
        assert_eq!(places[1], Some(Place { at: [1368., 800.], seat: None }));
        assert_eq!(places[0], Some(Place { at: row[0], seat: Some(0) }));
        // A new one doesn't come up under an open chat while another place is free.
        let chat = square(row[0]);
        assert_eq!(place(&[seated(None)], WINDOW, &row, SIDE, &[chat])[0].map(|place| place.at), Some(row[1]));
    }

    #[test]
    fn one_set_down_close_to_the_line_stands_on_it_in_a_window_of_any_height() {
        let down = |top, others: &[Rect]| {
            let spot = set_down([700., top], GROUND, SIDE, others);
            let stands = |window| {
                let one = Stands { spot: Some(spot), ..Stands::default() };
                place(&[one], window, &[], SIDE, &[])[0].expect("it stands").at
            };
            (stands(GROUND), stands(Rect { height: 1124., ..GROUND }))
        };
        assert_eq!(down(840., &[]), ([700., 852.], [700., 1052.]), "just over it");
        assert_eq!(down(880., &[]), ([700., 852.], [700., 1052.]), "over the status bar");
        assert_eq!(down(800., &[]), ([700., 800.], [700., 800.]), "where it was let go");
        assert_eq!(down(840., &[square([650., 852.])]).0, [762., 852.], "beside another, on the line");
    }

    #[test]
    fn a_window_made_smaller_brings_them_along_side_by_side() {
        let small = Rect { width: 700., height: 500., ..WINDOW };
        let spots =
            [[1400., 900.], [1300., 900.], [1450., 800.]].map(|spot| Stands { spot: Some(spot), ..Stands::default() });
        let stood: Vec<Rect> =
            place(&spots, small, &[], SIDE, &[]).into_iter().flatten().map(|place| square(place.at)).collect();
        assert_eq!(stood.len(), 3);
        assert_eq!([stood[0].left, stood[0].top], [588., 388.]);
        assert!(no_two_overlap(&stood) && stood.iter().all(|one| small.holds(one)), "{stood:?}");
    }

    #[test]
    fn with_too_little_room_what_needs_you_stands_and_one_always_does() {
        let room_for_one = [[0., 0.]];
        let waits = Stands::default();
        let needs_you = Stands { first: true, ..waits };
        let places = place(&[waits, needs_you], WINDOW, &room_for_one, SIDE, &[]);
        assert_eq!(places, [None, Some(Place { at: [0., 0.], seat: Some(0) })]);
        let places = place(&[needs_you, needs_you], WINDOW, &room_for_one, SIDE, &[]);
        let stood: Vec<Rect> = places.iter().flatten().map(|place| square(place.at)).collect();
        assert!(stood.len() == 2 && no_two_overlap(&stood), "both that need you stand: {places:?}");
        let places = place(&[waits, waits], Rect { width: 300., height: 200., ..WINDOW }, &[], SIDE, &[]);
        assert_eq!(places, [Some(Place { at: [188., 88.], seat: None }), None]);
    }

    fn room(feet: &[Rect]) -> Room<'_> {
        Room { inside: INSIDE, panes: AREA, feet, typing: None, lines: None, gap: 4. }
    }

    fn speaks(one: Rect, matters: u8, always: bool) -> Speaks<u8> {
        Speaks { one, size: [236., 76.], matters, always }
    }

    #[test]
    fn with_room_for_one_bubble_what_matters_most_has_it() {
        let ones = [square([140., 100.]), square([20., 100.])];
        let tight = Rect { left: 0., top: 0., width: 260., height: 220. };
        let shown = |first: u8, second: u8| {
            let all = [speaks(ones[0], first, false), speaks(ones[1], second, false)];
            bubbles(&all, &Room { inside: tight, panes: tight, ..room(&[]) }, &ones)
                .iter()
                .map(Option::is_some)
                .collect::<Vec<_>>()
        };
        assert_eq!(shown(0, 1), [true, false]);
        assert_eq!(shown(1, 0), [false, true]);
    }

    #[test]
    fn with_room_for_all_the_bubbles_stand_by_their_own_whatever_matters_most() {
        let ones = [square([1300., 700.]), square([1180., 700.])];
        let placed = |matters: [u8; 2]| {
            let all = [speaks(ones[0], matters[0], true), speaks(ones[1], matters[1], true)];
            bubbles(&all, &room(&[]), &ones)
        };
        assert!(placed([0, 1]).iter().all(Option::is_some));
        assert_eq!(placed([0, 1]), placed([1, 0]));
    }

    /// Two rows of two panes, and the message box at each one's foot.
    fn four_panes() -> ([Rect; 4], [Rect; 4]) {
        let pane = |left, top| Rect { left, top, width: 794., height: 458. };
        let panes = [pane(4., 40.), pane(802., 40.), pane(4., 502.), pane(802., 502.)];
        (panes, panes.map(|pane| Rect { top: pane.bottom() - 96., height: 96., ..pane }))
    }

    #[test]
    fn no_bubble_covers_the_pane_you_type_in_while_there_is_another_place() {
        let (panes, feet) = four_panes();
        // Three assistants in the lower right pane, which you type in.
        let ones = [1476., 1356., 1236.].map(|left| square([left, 560.]));
        for always in [true, false] {
            let all = ones.map(|one| speaks(one, 0, always));
            let by_their_own = bubbles(&all, &room(&feet), &ones);
            assert!(by_their_own.iter().flatten().any(|at| at.overlaps(&panes[3])), "the setup has one over it");
            let typing = Room { typing: Some(panes[3]), ..room(&feet) };
            let shown: Vec<Rect> = bubbles(&all, &typing, &ones).into_iter().flatten().collect();
            assert!(!always || shown.len() == 3, "what can't wait shows");
            assert!(!shown.is_empty() && shown.iter().all(|at| at.free_of(&[panes[3]])), "{shown:?}");
            assert!(shown.iter().all(|at| INSIDE.holds(at) && at.free_of(&feet) && at.free_of(&ones)), "{shown:?}");
            assert!(no_two_overlap(&shown), "{shown:?}");
        }
    }

    #[test]
    fn over_the_only_pane_a_bubble_leaves_the_lines_round_the_cursor() {
        let one = square([1476., 744.]);
        let lines = |top| Rect { left: 4., top, width: 1592., height: 112. };
        let at = |lines: Rect, always| {
            let typing = Room { typing: Some(AREA), lines: Some(lines), ..room(&FEET) };
            bubbles(&[speaks(one, 0, always)], &typing, &[one])[0]
        };
        let usual = bubbles(&[speaks(one, 0, false)], &room(&FEET), &[one])[0].expect("a place");
        assert_eq!(at(lines(60.), false), Some(usual), "the cursor is far from it: where it always is");
        for always in [true, false] {
            // The cursor on every line down the pane, the bubble in its way or not.
            for top in (40_u8..=250).step_by(10).map(|top| f32::from(top) * 3.) {
                let Some(at) = at(lines(top), always) else {
                    assert!(!always, "what can't wait shows with the cursor at {top}");
                    continue;
                };
                assert!(at.free_of(&[lines(top), one]) && at.free_of(&FEET) && INSIDE.holds(&at), "{top}: {at:?}");
            }
        }
    }

    #[test]
    fn a_bubble_over_its_neighbours_is_centred_on_its_own() {
        let ones = [1476., 1356., 1236.].map(|left| square([left, 744.]));
        let placed = bubbles(&ones.map(|one| speaks(one, 0, false)), &room(&FEET), &ones);
        let middle = placed[1].expect("a place");
        assert_eq!(middle.left + middle.width / 2., ones[1].left + SIDE / 2.);
        let beside = placed[0].expect("a place");
        assert_eq!(middle.bottom() + 4., beside.top, "right over its neighbour's, no further");
        // Not over a chat as tall as this one: there it would be nobody's.
        let mut taken = ones.to_vec();
        taken.push(Rect { left: 1100., top: 300., width: 492., height: 440. });
        assert_eq!(bubbles(&[speaks(ones[1], 0, false)], &room(&FEET), &taken), [None]);
    }

    #[test]
    fn bubbles_of_neighbours_stand_clear_of_each_other_and_of_message_boxes() {
        let row = seats(GROUND, &FEET, SIDE, 8.);
        let assistants: Vec<Rect> = row[..4].iter().map(|at| square(*at)).collect();
        let mut taken = assistants.clone();
        for one in &assistants {
            let others: Vec<Rect> = taken.iter().copied().filter(|other| other != one).collect();
            let at = bubble(*one, [236., 76.], INSIDE, &others, &FEET, 4.).expect("a place");
            assert!(INSIDE.holds(&at) && at.free_of(&FEET));
            taken.push(at);
        }
        assert!(no_two_overlap(&taken), "{taken:?}");
        let gap = |one: &Rect, other: &Rect| {
            let across = (one.left - other.right()).max(other.left - one.right());
            across.max((one.top - other.bottom()).max(other.top - one.bottom()))
        };
        let bubbles = &taken[4..];
        for (index, one) in bubbles.iter().enumerate() {
            assert!(bubbles[index + 1..].iter().all(|other| gap(one, other) >= 4.), "{bubbles:?}");
        }
        assert_eq!((taken[4].right(), taken[4].bottom()), (1596., 848.), "the corner's is right over it");
        // Put down at the window's top left, over a pane's foot: beside or under, never on the box.
        let foot = Rect { left: 0., top: 160., width: 400., height: 96. };
        let at = bubble(square([8., 44.]), [240., 76.], INSIDE, &[], &[foot], 4.).expect("a place");
        assert!(at.free_of(&[foot, square([8., 44.])]));
        let all = Rect { left: 0., top: 0., width: 1600., height: 1000. };
        assert_eq!(bubble(square([500., 500.]), [240., 76.], INSIDE, &[], &[all], 4.), None);
    }

    #[test]
    fn a_chat_is_whole_in_the_window_wherever_its_assistant_stands() {
        for spot in [[1476., 744.], [8., 44.], [8., 840.], [1480., 44.], [740., 440.]] {
            let one = square(spot);
            let at = chat(one, [340., 420.], 280., INSIDE, &[], &FEET, 4.);
            assert!(INSIDE.holds(&at) && !at.overlaps(&one), "{spot:?}: {at:?}");
            assert_eq!([at.width, at.height], [340., 420.]);
            assert!(at.free_of(&FEET), "{spot:?}");
        }
        // A small window: shorter before it covers its assistant.
        let small = Rect { left: 8., top: 44., width: 624., height: 392. };
        let one = square([510., 240.]);
        let at = chat(one, [340., 420.], 280., small, &[], &[], 4.);
        assert!(small.holds(&at) && !at.overlaps(&one), "{at:?}");
        // In a row, in a small window: right over its own, not off beside the others.
        let (one, row) = (square([776., 340.]), [square([656., 340.]), square([536., 340.])]);
        let small = Rect { left: 8., top: 44., width: 884., height: 548. };
        let at = chat(one, [340., 420.], 280., small, &row, &[], 4.);
        assert_eq!(at, Rect { left: 548., top: 44., width: 340., height: 292. });
        let tiny = Rect { left: 8., top: 44., width: 300., height: 200. };
        assert_eq!(chat(one, [340., 420.], 280., tiny, &[], &[], 4.), tiny);
    }

    #[test]
    fn chats_open_beside_each_other_and_beside_the_others() {
        let row = seats(GROUND, &FEET, SIDE, 8.);
        let assistants: Vec<Rect> = row[..3].iter().map(|at| square(*at)).collect();
        let mut chats: Vec<Rect> = Vec::new();
        for (index, one) in assistants.iter().enumerate() {
            let others = assistants.iter().enumerate().filter(|(other, _)| *other != index).map(|(_, other)| *other);
            let taken: Vec<Rect> = others.chain(chats.iter().copied()).collect();
            chats.push(chat(*one, [340., 420.], 280., INSIDE, &taken, &FEET, 4.));
        }
        assert!(no_two_overlap(&chats), "{chats:?}");
        assert!(chats.iter().all(|chat| chat.free_of(&assistants) && chat.free_of(&FEET)), "{chats:?}");
    }
}
