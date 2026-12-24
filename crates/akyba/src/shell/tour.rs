//! The tour of the window, after first run's setup and from Help → Take the tour: the window
//! dims and one part at a time stays lit, outlined in ink (blue means an agent works), with a card beside it saying what it
//! is. Parts say where they are with `target`, so the tour follows the window as it's laid out;
//! a stop whose part isn't on screen (no tracker, no Xcode) is left out. And the two hints, for
//! moments the tour can't show, each once.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;

use akyba_design::{color, space, text};
use gpui_kit::{
    AnyElement, App, Bounds, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement as _, Styled, Window, WindowId, canvas, div, px,
};

use crate::chrome;
use crate::shell::guide::{self, Beside, Pose};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// One stop: the part it lights (none for the last, which is about everything else), and what its
/// card says, in two lines or so.
struct Stop {
    target: Option<&'static str>,
    title: &'static str,
    body: &'static str,
}

const STOPS: [Stop; 14] = [
    Stop {
        target: Some("tabs"),
        title: "Your repositories",
        body: "Your other Macs' repositories follow, after the divider.",
    },
    Stop { target: Some("sidebar"), title: "Files and changes", body: "Your pull requests are at the foot." },
    Stop {
        target: Some("groups"),
        title: "Keep a task's panes together",
        body: "{+} makes a group; a pane's {⋯ > Add to group} puts it in one. ⌃⌘↑ and ⌃⌘↓ switch between groups.",
    },
    Stop {
        target: Some("new-agent"),
        title: "New agent",
        body: "On one of your issues or a task you type (⇧⌘N). The arrow beside it holds Best of N and more.",
    },
    Stop {
        target: Some("pane"),
        title: "An agent's pane",
        body: "Its square is the agent: blue while it works, orange when it needs you, green when it's your turn. {⋯} holds what you can do with it.",
    },
    Stop { target: Some(REVIEW_STOP), title: REVIEW_TITLE, body: REVIEW_BODY },
    Stop {
        target: Some("counts"),
        title: "Who needs you",
        body: "Counted on every Mac. Click one to go there; ⇧⌘A jumps to the next agent that needs you.",
    },
    Stop {
        target: Some("automations"),
        title: "Automations",
        body: "Agents that run on a schedule: every morning, on weekdays, every few hours.",
    },
    Stop {
        target: Some("assistants"),
        title: "Your assistants",
        body: "We keep an eye on what you ask us to, in your own words, and tell you what matters. Click here to meet us.",
    },
    Stop {
        target: None,
        title: "We each have a sound",
        body: "You'll hear which of us has news, even with the window closed. Settings turns our sounds off.",
    },
    Stop {
        target: Some("issues"),
        title: "Your issues",
        body: "Click one to start an agent on it, in a worktree of its own. ⌘I shows or hides this panel.",
    },
    Stop {
        target: Some("pane-menu"),
        title: "A simulator for your app",
        body: "A pane's {⋯} gives it one. Its agent taps and types in it; you watch it live in the side panel.",
    },
    Stop {
        target: Some("status-bar"),
        title: "The status bar",
        body: "The panels' switches, your plans' usage, your other Macs' load and the branch you're on.",
    },
    Stop {
        target: None,
        title: "Everything else",
        body: "⌘P finds any file, ⇧⌘P any command, and ⌘, opens Settings. {Help > Take the tour} shows this again.",
    },
];

/// The Review stop lights a pane header's "Review" chip, or, with none on screen, the first pull
/// request's Review button. Someone who took the tour before it had this stop sees it once on its
/// own, beside the first chip, as a hint.
const REVIEW_STOP: &str = akyba_core::onboarding::REVIEW_STOP;
const PULL_REQUEST_REVIEW: &str = "pull-request-review";
const REVIEW_TITLE: &str = "Review";
const REVIEW_BODY: &str =
    "Read an agent's work like a pull request. Send comments back to it, or ask another agent to review.";

/// The simulator stop is about Xcode's simulators: it shows only on a Mac that has Xcode.
const SIMULATOR_STOP: &str = "pane-menu";

/// The grid of panes: while it's drawn, the pane's stop is one of the tour's, wherever the pane is
/// scrolled to.
pub const GRID: &str = "grid";

/// How the outline meets a part: on the part's own edge (a card's, a button's), or 4px round a
/// part with no edge of its own (the tabs, the counts).
#[derive(Clone, Copy)]
enum Fit {
    Edge,
    Around,
}

/// The tour showing: its window, the stop it's on, and when it came to that stop.
#[derive(Clone, Copy)]
struct Showing {
    window: WindowId,
    stop: usize,
    since: std::time::Instant,
}

/// Where a part was drawn, how its outline meets it, and in which frame.
type Drawn = (Bounds<Pixels>, Fit, u64);

thread_local! {
    /// Where each part was last drawn, by window, how its outline meets it, and in which frame.
    static TARGETS: RefCell<HashMap<(WindowId, &'static str), Drawn>> = RefCell::new(HashMap::new());
    /// How many times each window's workspace has been drawn: its parts are noted with it.
    static FRAMES: RefCell<HashMap<WindowId, u64>> = RefCell::new(HashMap::new());
    static TOUR: Cell<Option<Showing>> = const { Cell::new(None) };
    /// The stop the pane was last brought into view for, by when the tour came to it.
    static BROUGHT: Cell<Option<std::time::Instant>> = const { Cell::new(None) };
    /// The hints seen, read once from settings.
    static SEEN: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// Whether this Mac has Xcode, asked once off the main thread.
static XCODE: OnceLock<bool> = OnceLock::new();

fn has_xcode() -> bool {
    XCODE.get().copied().unwrap_or(false)
}

/// Asks whether this Mac has Xcode, as Akyba starts, so the tour knows before it begins.
pub fn find_xcode() {
    std::thread::spawn(|| {
        let found = std::process::Command::new("xcrun")
            .args(["--find", "simctl"])
            .output()
            .is_ok_and(|output| output.status.success());
        let _ = XCODE.set(found);
    });
}

fn frame(window: WindowId) -> u64 {
    FRAMES.with_borrow(|frames| frames.get(&window).copied().unwrap_or(0))
}

/// Starts the tour in `window`, from its first stop.
pub fn start(window: &mut Window) {
    let id = window.window_handle().window_id();
    TOUR.set(Some(Showing { window: id, stop: 0, since: std::time::Instant::now() }));
    window.refresh();
}

/// A spike starts it on a stop (`AKYBA_TOUR=4`, counted from 1).
pub fn spike_start(window: &mut Window) {
    let Some(stop) = std::env::var("AKYBA_TOUR").ok().and_then(|stop| stop.parse::<usize>().ok()) else { return };
    start(window);
    TOUR.set(TOUR.get().map(|showing| Showing { stop: stop.clamp(1, STOPS.len()) - 1, ..showing }));
}

/// Whether the tour shows in `window`.
fn showing_in(window: &Window) -> Option<Showing> {
    TOUR.get().filter(|showing| showing.window == window.window_handle().window_id())
}

/// Whether the tour shows in `window`.
#[profiling::function]
pub fn is_showing(window: &Window) -> bool {
    showing_in(window).is_some()
}

/// The tour's keys: Esc ends it, ← and → step, Return goes on; Return also puts a hint away.
/// True when the key was the tour's.
pub fn key(key: &str, window: &mut Window) -> bool {
    if let Some(showing) = showing_in(window) {
        match key {
            "escape" => stop(window),
            "left" => step(showing, false, window),
            "right" | "enter" => step(showing, true, window),
            _ => return false,
        }
        return true;
    }
    if key == "enter"
        && let Some(hint) = HINT_SHOWN.get()
    {
        seen(hint);
        window.refresh();
        return true;
    }
    false
}

/// Whether the tour just came to the pane's stop in `window`: the grid scrolls it into view, once.
pub fn wants_pane(window: &Window) -> bool {
    let Some(showing) = showing_in(window).filter(|showing| STOPS[showing.stop].target == Some("pane")) else {
        return false;
    };
    BROUGHT.replace(Some(showing.since)) != Some(showing.since)
}

fn stop(window: &mut Window) {
    TOUR.set(None);
    window.refresh();
}

/// The next stop on screen (or the one before), or the end.
fn step(showing: Showing, forward: bool, window: &mut Window) {
    let on = available(showing.window, frame(showing.window));
    let at = on.iter().position(|stop| *stop == showing.stop);
    let next = match (at, forward) {
        (Some(at), true) => on.get(at + 1).copied(),
        (Some(at), false) => at.checked_sub(1).and_then(|at| on.get(at).copied()).or(Some(showing.stop)),
        (None, _) => on.first().copied(),
    };
    match next {
        Some(stop) => TOUR.set(Some(Showing { stop, since: std::time::Instant::now(), ..showing })),
        None => TOUR.set(None),
    }
    window.refresh();
}

/// The stops whose part is on screen in `window` in frame `now`, drawn then or in the one before.
fn available(window: WindowId, now: u64) -> Vec<usize> {
    STOPS
        .iter()
        .enumerate()
        .filter(|(_, stop)| match stop.target {
            Some(SIMULATOR_STOP) if !has_xcode() => false,
            None => true,
            Some("pane") => drawn(window, GRID, now).is_some(),
            Some(REVIEW_STOP) => {
                drawn(window, REVIEW_STOP, now).is_some() || drawn(window, PULL_REQUEST_REVIEW, now).is_some()
            }
            Some(key) => drawn(window, key, now).is_some(),
        })
        .map(|(index, _)| index)
        .collect()
}

fn drawn(window: WindowId, key: &'static str, now: u64) -> Option<(Bounds<Pixels>, Fit)> {
    TARGETS.with_borrow(|targets| {
        targets.get(&(window, key)).filter(|(_, _, at)| *at + 1 >= now).map(|(bounds, fit, _)| (*bounds, *fit))
    })
}

/// A hint for a moment the tour can't show: the part it's about, and what it says.
const HINTS: [(&str, &str, &str); 3] = [
    (
        "needs-you",
        "An agent needs you",
        "Answer in its pane. ⇧⌘A jumps to the next agent that needs you, wherever it is.",
    ),
    (
        "pull-request",
        "Your pull requests",
        "Click one to review it here. Right-click to start an agent on it; one already on it shows its state.",
    ),
    // The tour's Review stop, for those who took the tour before it had one.
    (REVIEW_STOP, REVIEW_TITLE, REVIEW_BODY),
];

thread_local! {
    /// The hint showing, if one is.
    static HINT_SHOWN: Cell<Option<&'static str>> = const { Cell::new(None) };
}

fn is_seen(key: &str) -> bool {
    SEEN.with_borrow_mut(|seen| {
        seen.get_or_insert_with(|| crate::settings::load().hints_seen).iter().any(|hint| hint == key)
    })
}

/// Puts a hint away for good.
fn seen(key: &'static str) {
    let mut settings = crate::settings::load();
    if akyba_core::onboarding::remember_seen(&mut settings.hints_seen, key) {
        crate::settings::save(&settings);
    }
    SEEN.with_borrow_mut(|seen| *seen = Some(settings.hints_seen));
    HINT_SHOWN.set(None);
}

/// A spike shows a hint whatever was seen (`AKYBA_HINT=needs-you`).
fn spike_hint() -> Option<&'static str> {
    let wanted = std::env::var("AKYBA_HINT").ok()?;
    HINTS.iter().map(|(key, _, _)| *key).find(|key| *key == wanted)
}

/// Laid over a part with no edge of its own (its parent `relative`), it notes where the part is,
/// for the tour. It draws nothing and takes no clicks.
pub fn target(key: &'static str) -> impl IntoElement {
    noted(key, Fit::Around)
}

/// The same, inside a card: the outline is the card's own edge.
pub fn on_panel(key: &'static str) -> impl IntoElement {
    noted(key, Fit::Edge)
}

/// The same, over a button: the outline is the button's own edge.
pub fn on_control(key: &'static str) -> impl IntoElement {
    noted(key, Fit::Edge)
}

fn noted(key: &'static str, fit: Fit) -> impl IntoElement {
    canvas(
        move |bounds, window: &mut Window, _: &mut App| {
            let id = window.window_handle().window_id();
            let now = frame(id);
            // Only what's in view: a pane wider than the window ends at its edge, and a button
            // scrolled out of it isn't on screen, so its stop is left out.
            let bounds = bounds.intersect(&window.content_mask().bounds);
            if bounds.is_empty() {
                return;
            }
            let moved = TARGETS.with_borrow_mut(|targets| {
                targets.insert((id, key), (bounds, fit, now)).is_none_or(|(was, _, at)| was != bounds || at + 1 < now)
            });
            // The card is placed from where the part was; a part that moved draws the tour again.
            if moved && (showing_in(window).is_some() || HINT_SHOWN.get().is_some() || spike_hint().is_some()) {
                window.refresh();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The workspace is being drawn again, and its parts noted again. A frame that reuses it as it was (an
/// assistant moved) leaves them where they are.
pub fn workspace_drawn(window: &Window) {
    let id = window.window_handle().window_id();
    FRAMES.with_borrow_mut(|frames| *frames.entry(id).or_default() += 1);
}

/// The tour's layer over the whole window while it shows there; else a hint, if one is due, with
/// nothing dimmed. The tour owns the screen: a hint never shows with it.
#[profiling::function]
pub fn overlay(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let id = window.window_handle().window_id();
    // The parts were noted as the workspace was last drawn, before this frame.
    let now = frame(id) + 1;
    let view = window.viewport_size();
    let Some(showing) = showing_in(window) else {
        return hint(id, now, view, window, cx);
    };
    HINT_SHOWN.set(None);
    let on = available(id, now);
    // A stop whose part isn't drawn yet (the window just opened) waits up to a second; after that
    // the tour goes on to the next it can show.
    if !on.contains(&showing.stop) {
        // The simulator stop also waits for macOS to say whether there's Xcode.
        let asking_xcode = STOPS[showing.stop].target == Some(SIMULATOR_STOP) && XCODE.get().is_none();
        if asking_xcode || showing.since.elapsed() < std::time::Duration::from_secs(1) {
            window.request_animation_frame();
            return None;
        }
        let next = on.iter().copied().find(|stop| *stop > showing.stop);
        TOUR.set(next.map(|stop| Showing { stop, since: std::time::Instant::now(), ..showing }));
        window.request_animation_frame();
        return None;
    }
    let number = on.iter().position(|stop| *stop == showing.stop).map_or(1, |at| at + 1);
    let (stop, key) = match STOPS[showing.stop].target {
        Some("pane") if drawn(id, "agent-pane", now).is_some() => (&STOPS[showing.stop], Some("agent-pane")),
        Some("pane") => (&PLAIN_PANE, Some("pane")),
        Some(REVIEW_STOP) if drawn(id, REVIEW_STOP, now).is_some() => (&STOPS[showing.stop], Some(REVIEW_STOP)),
        Some(REVIEW_STOP) => (&STOPS[showing.stop], Some(PULL_REQUEST_REVIEW)),
        target => (&STOPS[showing.stop], target),
    };
    let lit = match key {
        Some(key) => {
            let Some(drawn) = drawn(id, key, now) else {
                // The pane is on its way into view. One that doesn't come is passed over: the tour
                // never holds the keys without showing.
                if showing.since.elapsed() >= std::time::Duration::from_secs(1) {
                    let next = on.iter().copied().find(|stop| *stop > showing.stop);
                    TOUR.set(next.map(|stop| Showing { stop, since: std::time::Instant::now(), ..showing }));
                }
                window.request_animation_frame();
                return None;
            };
            Some(drawn)
        }
        None => None,
    };
    // Shown in the tour, the Review stop never comes back on its own as a hint.
    if stop.target == Some(REVIEW_STOP) && !is_seen(REVIEW_STOP) {
        seen(REVIEW_STOP);
    }
    let pose = match stop.target {
        _ if number == on.len() => Pose::Last,
        None => Pose::Sounds,
        Some(_) => Pose::Explaining,
    };
    let card = |beside| callout(stop.title, stop.body, Some((number, on.len(), showing)), beside, pose, window, cx);
    // A stop about no one part stands over the panes, where Yin covers the least.
    let room = drawn(id, GRID, now).map(|(grid, _)| grid);
    Some(lit_layer(card, lit, room, view))
}

/// The first hint due in this window: its part on screen, not seen, hints on.
fn hint(id: WindowId, now: u64, view: gpui_kit::Size<Pixels>, window: &Window, cx: &mut App) -> Option<AnyElement> {
    let forced = spike_hint();
    let (key, title, body) = *HINTS.iter().find(|(key, _, _)| {
        forced.map_or_else(|| !is_seen(key), |forced| forced == *key) && drawn(id, key, now).is_some()
    })?;
    // Read once a hint is due, which is seldom: every frame of the window comes by here.
    if forced.is_none() {
        let settings = crate::settings::load();
        let due = if key == REVIEW_STOP {
            akyba_core::onboarding::review_stop_due(
                settings.onboarding_seen,
                &settings.hints_seen,
                drawn(id, key, now).is_some(),
                settings.show_hints,
            )
        } else {
            settings.show_hints
        };
        if !due {
            return None;
        }
    }
    let (part, _) = drawn(id, key, now)?;
    HINT_SHOWN.set(Some(key));
    let card = |beside| callout(title, body, None, beside, Pose::Explaining, window, cx);
    Some(placed(card, Ok(part), view).into_any_element())
}

/// The dim round the lit part, its outline, and the card beside it.
fn lit_layer(
    card: impl FnOnce(Beside) -> AnyElement,
    lit: Option<(Bounds<Pixels>, Fit)>,
    room: Option<Bounds<Pixels>>,
    view: gpui_kit::Size<Pixels>,
) -> AnyElement {
    let scrim = theme::color(color::SCRIM);
    let mut layer = div().id("tour").absolute().top_0().left_0().size_full().occlude();
    let lit = lit.map(|(part, fit)| {
        // On the part's own edge, or a fixed 4px round it.
        let bounds = match fit {
            Fit::Edge => part,
            Fit::Around => {
                let room = px(space::SPACE_1);
                Bounds::from_corners(
                    gpui_kit::point(part.left() - room, part.top() - room),
                    gpui_kit::point(part.right() + room, part.bottom() + room),
                )
            }
        };
        layer = std::mem::replace(&mut layer, div().id("tour"))
            .child(div().absolute().left_0().top_0().w(view.width).h(bounds.top()).bg(scrim))
            .child(div().absolute().left_0().top(bounds.bottom()).w(view.width).bottom_0().bg(scrim))
            .child(div().absolute().left_0().top(bounds.top()).w(bounds.left()).h(bounds.size.height).bg(scrim))
            .child(div().absolute().left(bounds.right()).top(bounds.top()).right_0().h(bounds.size.height).bg(scrim))
            .child(
                div()
                    .absolute()
                    .left(bounds.left())
                    .top(bounds.top())
                    .w(bounds.size.width)
                    .h(bounds.size.height)
                    .child(chrome::surface(theme::color(color::INK), gpui_kit::transparent_black(), 2.)),
            );
        bounds
    });
    if lit.is_none() {
        layer = layer.child(div().absolute().top_0().left_0().size_full().bg(scrim));
    }
    layer.child(placed(card, lit.ok_or(room), view)).into_any_element()
}

/// Stop 4 when no pane has an agent yet.
const PLAIN_PANE: Stop = Stop {
    target: Some("pane"),
    title: "A pane",
    body: "A terminal. With an agent in it, its square says what the agent is doing: blue working, orange needs you, green your turn.",
};

/// How wide a card is, and how tall the longest is, for placing it.
const CARD_WIDTH: f32 = 352.;
const CARD_HEIGHT: f32 = 180.;

/// Which side of the part the card is on.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Side {
    Below,
    Above,
    Right,
    Left,
}

/// Where the card and Yin go: the side of the part, the left of the two together, which of the
/// card's sides she stands on, and the height they're placed by.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placement {
    side: Side,
    left: Pixels,
    beside: Beside,
    edge: Edge,
}

/// The height the card and Yin are placed by: the top of the card, or the foot line she stands on
/// (the card's foot too), whatever the card's words make its height.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Edge {
    Top(Pixels),
    Foot(Pixels),
}

impl Placement {
    /// How far down the window her square starts, for a card `card` tall: she stands on its foot.
    #[cfg(test)]
    fn her_top(self, card: Pixels) -> Pixels {
        let foot = match self.edge {
            Edge::Top(top) => top + card.max(px(STANDS)),
            Edge::Foot(foot) => foot,
        };
        foot - px(STANDS)
    }
}

/// How tall Yin stands.
const STANDS: f32 = crate::assistants::corner::STANDS;

/// Where the card and Yin go beside `part`: under or over a short part (the title bar's, the status
/// bar), to the side of anything else, flipping where there's no room. To the side, she has a slot
/// of her own: her feet are placed, not the card's top, so however tall its words make the card she
/// stands under the part's row, never over the buttons beside the part (a pane header's).
fn placement(part: Bounds<Pixels>, view: gpui_kit::Size<Pixels>) -> Placement {
    let gap = px(space::SPACE_4);
    let (width, height) = (px(CARD_WIDTH + guide::BESIDE), px(CARD_HEIGHT));
    let clamp_x = |x: Pixels| x.max(gap).min(view.width - width - gap);
    let centre = part.center();
    let tall = part.size.height > view.height / 3.;
    let right_room = part.right() + gap + width < view.width;
    let left_room = part.left() - gap - width > px(0.);
    // The title bar's parts get it below; the window's foot (the status bar), above; anything else
    // to its side, so it doesn't cover what's under or over it (a list's other rows).
    let side = if part.top() < view.height / 5. && part.bottom() + gap + height < view.height {
        Side::Below
    } else if !tall && part.bottom() > view.height * 4. / 5. && part.size.width > view.width / 2. {
        Side::Above
    } else if right_room {
        Side::Right
    } else if left_room {
        Side::Left
    } else {
        Side::Above
    };
    // A small part (a state square, a button) has the arrow near the card's start, so the card
    // runs on into the part's own space; a wide one has it in the middle.
    let start = if part.size.width < px(64.) { centre.x - px(space::SPACE_5) } else { centre.x - width / 2. };
    // To the side, her slot is under the part's row: the foot as low as centres the tallest card on
    // the part, but never so high that she'd reach up into the row. A part too near the window's
    // foot for that has the card centred on it instead, inside the window.
    let under_row = part.bottom() + gap + px(STANDS);
    let to_the_side = if under_row <= view.height - gap {
        Edge::Foot((centre.y + height / 2.).max(under_row).max(gap + height).min(view.height - gap))
    } else {
        Edge::Top((centre.y - height / 2.).max(gap).min(view.height - height - gap))
    };
    let (left, edge) = match side {
        Side::Below => (clamp_x(start), Edge::Top(part.bottom() + gap)),
        // Over a part it stands on its own foot, however tall its words make it.
        Side::Above => (clamp_x(start), Edge::Foot(part.top() - gap)),
        Side::Right => (part.right() + gap, to_the_side),
        Side::Left => (part.left() - gap - width, to_the_side),
    };
    // She stands toward the part: on the card's left when it's to the part's right, and over or
    // under it, on the side of the part's middle.
    let beside = match side {
        Side::Right => Beside::Left,
        Side::Below | Side::Above if centre.x < left + width / 2. => Beside::Left,
        Side::Left | Side::Below | Side::Above => Beside::Right,
    };
    Placement { side, left, beside, edge }
}

/// Yin and her card beside the part, in the dim, she on the side toward it: under or over a short part
/// (the title bar's, the status bar), to the side of a tall one, flipping where there's no room;
/// a stop about no one part in the middle of `room` (the panes), else of the window, she at the
/// card's right.
fn placed(
    card: impl FnOnce(Beside) -> AnyElement,
    lit: Result<Bounds<Pixels>, Option<Bounds<Pixels>>>,
    view: gpui_kit::Size<Pixels>,
) -> gpui_kit::Div {
    let width = px(CARD_WIDTH + guide::BESIDE);
    let height = px(CARD_HEIGHT);
    let part = match lit {
        Ok(part) => part,
        Err(room) => {
            let room = room.unwrap_or_else(|| Bounds::new(gpui_kit::point(px(0.), px(0.)), view));
            let centre = room.center();
            let card = card(Beside::Right);
            return div().absolute().left(centre.x - width / 2.).top(centre.y - height / 2.).child(card);
        }
    };
    let Placement { left, beside, edge, .. } = placement(part, view);
    // A spike says where the card went, for cropping its screenshot; a person's Akyba says nothing,
    // since this runs on every frame the card shows.
    if crate::spike::is_automated() {
        let (Edge::Top(at) | Edge::Foot(at)) = edge;
        eprintln!(
            "tour card at {} {} beside {} {} {} {}",
            f32::from(left),
            f32::from(at),
            f32::from(part.left()),
            f32::from(part.top()),
            f32::from(part.right()),
            f32::from(part.bottom())
        );
    }
    let place = div().absolute().left(left);
    let place = match edge {
        Edge::Top(top) => place.top(top),
        Edge::Foot(foot) => place.bottom(view.height - foot),
    };
    place.child(card(beside))
}

/// Text that wraps only between words. GPUI may break a line before any symbol, which splits a
/// shortcut (⌃ at a line's end, ⌘↑ on the next): each word here is whole, a shortcut included.
/// A shortcut in it ("⇧⌘N", "(⌘,)") is drawn as a key cap; a part of Akyba in braces, a button by
/// its symbol or a path to a menu item ("{⋯ > Add to group}", "{+}"), as `chrome::ui_path` draws it.
pub fn words(body: &str) -> gpui_kit::Div {
    div().flex().flex_wrap().items_center().children(pieces(body).into_iter().map(|piece| {
        match piece {
            Piece::Reference { items, after } => div()
                .flex()
                .items_center()
                .whitespace_nowrap()
                .child(chrome::ui_path(&items))
                .child(format!("{after} ")),
            Piece::Word(word) => match shortcut_in(word) {
                Some((before, keys, after)) => div()
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
                    .child(before.to_owned())
                    .child(chrome::key_caps(keys))
                    .child(format!("{after} ")),
                None => div().whitespace_nowrap().child(format!("{word} ")),
            },
        }
    }))
}

fn unbroken_words(body: &'static str) -> impl IntoElement {
    words(body)
}

/// A piece of a card's text: a word, or a part of Akyba named in braces with what follows it up
/// to the next space (a full stop).
#[derive(Debug, PartialEq, Eq)]
enum Piece<'a> {
    Word(&'a str),
    Reference { items: Vec<&'a str>, after: &'a str },
}

fn pieces(body: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    let mut rest = body;
    loop {
        let (plain, reference) = match rest.split_once('{') {
            Some((plain, after)) => (plain, after.split_once('}')),
            None => (rest, None),
        };
        found.extend(plain.split(' ').filter(|word| !word.is_empty()).map(Piece::Word));
        let Some((inside, tail)) = reference else { break };
        let end = tail.find(' ').unwrap_or(tail.len());
        found.push(Piece::Reference { items: inside.split(" > ").collect(), after: &tail[..end] });
        rest = &tail[end..];
    }
    found
}

/// A word's shortcut, if it has one: what comes before it (an opening bracket), its keys (the
/// modifiers and one key after them) and what follows (")." or ","). "⌘," is a shortcut whose key
/// is the comma.
fn shortcut_in(word: &str) -> Option<(&str, &str, &str)> {
    const MODIFIERS: [char; 4] = ['⌘', '⌃', '⌥', '⇧'];
    let start = word.find(|character: char| MODIFIERS.contains(&character))?;
    let (before, rest) = word.split_at(start);
    if !before.chars().all(|character| character == '(') {
        return None;
    }
    let modifiers = rest.find(|character: char| !MODIFIERS.contains(&character))?;
    let key = rest[modifiers..].chars().next()?;
    let end = modifiers + key.len_utf8();
    Some((before, &rest[..end], &rest[end..]))
}

/// The card: what the part is, and the way on: where the tour is (its stop among those on screen)
/// and its buttons, or a hint's "Got it" (`at` none).
fn callout(
    title: &'static str,
    body: &'static str,
    at: Option<(usize, usize, Showing)>,
    beside: Beside,
    pose: Pose,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    let card = div()
        // Clicks on the card stay on it.
        .occlude()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_3))
        .p(len(space::SPACE_5))
        .child(
            // As setup's steps are: the title, where the tour is at the end of its line, and the ways
            // on at the foot. Esc ends it too.
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(len(space::SPACE_3))
                .child(
                    div()
                        .text_scale(text::SUBTITLE)
                        .font_weight(theme::name_weight())
                        .text_color(theme::color(color::INK))
                        .child(title),
                )
                .children(at.map(|(number, of, _)| chrome::step_count(number, of))),
        )
        .child(chrome::over_buttons(
            div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(unbroken_words(body)),
            chrome::Above::Words,
            match at {
                // A hint: one way on, and it's gone for good.
                None => chrome::step_footer(
                    None,
                    None,
                    chrome::button("hint-got-it", "Got it", true).on_click(|_, window, _| {
                        if let Some(hint) = HINT_SHOWN.get() {
                            seen(hint);
                        }
                        window.refresh();
                    }),
                ),
                Some((number, of, showing)) => {
                    let last = number == of;
                    chrome::step_footer(
                        (number > 1).then(|| {
                            chrome::button("tour-back", "Back", false)
                                .on_click(move |_, window, _| step(showing, false, window))
                        }),
                        (!last).then(|| {
                            chrome::quiet_button("tour-skip", "Skip tour").on_click(|_, window, _| stop(window))
                        }),
                        chrome::button("tour-next", if last { "Done" } else { "Next" }, true)
                            .on_click(move |_, window, _| step(showing, true, window)),
                    )
                }
            },
        ));
    guide::says(card, px(CARD_WIDTH), beside, pose, window, cx).id("tour-card").into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Piece, Side, pieces, placement, shortcut_in};
    use gpui_kit::{Bounds, point, px, size};

    /// Beside a pane header's Review chip, she stands under the header's row, so she never covers
    /// the buttons beside the chip, however tall the card's words make it.
    #[test]
    fn beside_a_short_part_she_stands_clear_of_its_row() {
        let view = size(px(1600.), px(1000.));
        let chip = Bounds::new(point(px(400.), px(240.)), size(px(90.), px(28.)));
        let placed = placement(chip, view);
        assert_eq!(placed.side, Side::Right);
        for card in [120., 150., 180.] {
            assert!(placed.her_top(px(card)) >= chip.bottom(), "a card {card} tall puts her over the chip's row");
        }
        // Low in the window the card stays in it, and she still stands under the row.
        let low = Bounds::new(point(px(400.), px(700.)), size(px(90.), px(28.)));
        let placed = placement(low, view);
        assert!(placed.her_top(px(150.)) >= low.bottom());
        // A part in the title bar has the card below it, and her with it.
        let tab = Bounds::new(point(px(400.), px(10.)), size(px(90.), px(28.)));
        let placed = placement(tab, view);
        assert_eq!(placed.side, Side::Below);
        assert!(placed.her_top(px(150.)) >= tab.bottom());
    }

    #[test]
    fn a_part_of_akyba_in_braces_is_one_piece() {
        assert_eq!(
            pieces("a pane's {⋯ > Add to group} puts it"),
            [
                Piece::Word("a"),
                Piece::Word("pane's"),
                Piece::Reference { items: vec!["⋯", "Add to group"], after: "" },
                Piece::Word("puts"),
                Piece::Word("it"),
            ]
        );
        assert_eq!(pieces("its {⋯}."), [Piece::Word("its"), Piece::Reference { items: vec!["⋯"], after: "." }]);
    }

    #[test]
    fn a_shortcut_is_found_in_its_word() {
        assert_eq!(shortcut_in("(⇧⌘N)."), Some(("(", "⇧⌘N", ").")));
        assert_eq!(shortcut_in("⌘,"), Some(("", "⌘,", "")));
        assert_eq!(shortcut_in("⌃⌘↑"), Some(("", "⌃⌘↑", "")));
        assert_eq!(shortcut_in("⌘I"), Some(("", "⌘I", "")));
        assert_eq!(shortcut_in("panes."), None);
    }
}
