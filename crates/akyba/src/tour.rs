//! The tour of the window, after first run's setup and from Help → Take the tour: the window
//! dims and one part at a time stays lit, outlined in blue, with a card beside it saying what it
//! is. Parts say where they are with `target`, so the tour follows the window as it's laid out;
//! a stop whose part isn't on screen (no tracker, no Xcode) is left out. And the two hints, for
//! moments the tour can't show, each once.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;

use akyba_design::{color, space, text};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Bounds, FontWeight, InteractiveElement as _, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement as _, Styled, Window, WindowId, canvas, div, px,
};

use crate::chrome::{self, Cut};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// One stop: the part it lights (none for the last, which is about everything else), and what its
/// card says, in two lines or so.
struct Stop {
    target: Option<&'static str>,
    title: &'static str,
    body: &'static str,
}

const STOPS: [Stop; 11] = [
    Stop {
        target: Some("tabs"),
        title: "Your repositories",
        body: "Each tab is a repository. Your other Macs' repositories follow, after the divider.",
    },
    Stop {
        target: Some("sidebar"),
        title: "The sidebar",
        body: "The repository's Files and Changes, and your pull requests at the foot.",
    },
    Stop {
        target: Some("groups"),
        title: "Groups",
        body: "Groups keep a task's panes together. {+} makes one; a pane's {⋯ > Add to group} puts it in one. ⌃⌘↑ and ⌃⌘↓ switch between them.",
    },
    Stop {
        target: Some("new-agent"),
        title: "New agent",
        body: "Starts an agent on a task (⌘⇧N). The arrow beside it starts one on an issue, Best of N and more.",
    },
    Stop {
        target: Some("pane"),
        title: "An agent's pane",
        body: "Its square is the agent: blue while it works, orange when it needs you, green when it's your turn. {⋯} holds what you can do with it.",
    },
    Stop {
        target: Some("counts"),
        title: "Who needs you",
        body: "How many agents need you, wait for your turn or work, on every Mac. Click one to go there; ⌘⇧A jumps to the next.",
    },
    Stop {
        target: Some("automations"),
        title: "Automations",
        body: "Agents that run on a schedule: every morning, on weekdays, every few hours.",
    },
    Stop {
        target: Some("issues"),
        title: "Your issues",
        body: "Your issues from your tracker. Click one to start an agent on it, in a worktree of its own. ⌘I shows or hides this panel.",
    },
    Stop {
        target: Some("pane-menu"),
        title: "A simulator for your app",
        body: "Building an iPhone app? Give a pane a simulator from its {⋯}. Its agent can tap and type in it, and you watch it live in the side panel.",
    },
    Stop {
        target: Some("status-bar"),
        title: "The status bar",
        body: "The panels' switches, your plans' usage, your other Macs' load and the branch you're on.",
    },
    Stop {
        target: None,
        title: "Everything else",
        body: "⌘P finds any file, ⌘⇧P any command, and ⌘, opens Settings. {Help > Take the tour} shows this again.",
    },
];

/// The simulator stop is about Xcode's simulators: it shows only on a Mac that has Xcode.
const SIMULATOR_STOP: &str = "pane-menu";

/// How the outline meets a part: on the part's own edge (a card's, a button's), with its cut, or
/// 4px round a part with no edge of its own (the tabs, the counts).
#[derive(Clone, Copy)]
enum Fit {
    Edge(f32, Cut),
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
    /// Each window's frame, counted as the tour's layer is built.
    static FRAMES: RefCell<HashMap<WindowId, u64>> = RefCell::new(HashMap::new());
    static TOUR: Cell<Option<Showing>> = const { Cell::new(None) };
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

fn stop(window: &mut Window) {
    TOUR.set(None);
    window.refresh();
}

/// The next stop on screen (or the one before), or the end.
fn step(showing: Showing, forward: bool, window: &mut Window) {
    let on = available(showing.window);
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

/// The stops whose part is on screen in `window`, drawn this frame or the last.
fn available(window: WindowId) -> Vec<usize> {
    let now = frame(window);
    STOPS
        .iter()
        .enumerate()
        .filter(|(_, stop)| match stop.target {
            Some(SIMULATOR_STOP) if !has_xcode() => false,
            None | Some("pane") => true,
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
const HINTS: [(&str, &str, &str); 2] = [
    (
        "needs-you",
        "An agent needs you",
        "It's waiting for your answer, in its pane. ⌘⇧A jumps to the next agent that needs you, wherever it is.",
    ),
    (
        "pull-request",
        "Your pull requests",
        "Click one to open it on GitHub. Its buttons start an agent on it, or take you to the one already on it.",
    ),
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
    if !settings.hints_seen.iter().any(|hint| hint == key) {
        settings.hints_seen.push(key.to_owned());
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

/// The same, inside a card cut at its top right: the outline is the card's own edge.
pub fn on_panel(key: &'static str) -> impl IntoElement {
    noted(key, Fit::Edge(chrome::panel_cut(), Cut::TopRight))
}

/// The same, inside the status bar's card, cut at its bottom right.
pub fn on_panel_at(key: &'static str, corner: Cut) -> impl IntoElement {
    noted(key, Fit::Edge(chrome::panel_cut(), corner))
}

/// The same, over a button: the outline is the button's own edge.
pub fn on_control(key: &'static str) -> impl IntoElement {
    noted(key, Fit::Edge(chrome::control_cut(), Cut::TopRight))
}

fn noted(key: &'static str, fit: Fit) -> impl IntoElement {
    canvas(
        move |bounds, window: &mut Window, _: &mut App| {
            let id = window.window_handle().window_id();
            let now = frame(id);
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

/// The tour's layer over the whole window while it shows there; else a hint, if one is due, with
/// nothing dimmed. The tour owns the screen: a hint never shows with it.
pub fn overlay(window: &mut Window) -> Option<AnyElement> {
    let id = window.window_handle().window_id();
    let now = FRAMES.with_borrow_mut(|frames| {
        let frame = frames.entry(id).or_default();
        *frame += 1;
        *frame
    });
    let view = window.viewport_size();
    let Some(showing) = showing_in(window) else {
        return hint(id, now, view);
    };
    HINT_SHOWN.set(None);
    let on = available(id);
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
        target => (&STOPS[showing.stop], target),
    };
    let lit = match key {
        Some(key) => {
            let Some(drawn) = drawn(id, key, now) else {
                window.request_animation_frame();
                return None;
            };
            Some(drawn)
        }
        None => None,
    };
    let card = callout(stop.title, stop.body, Some((number, on.len(), showing)));
    Some(lit_layer(card, lit, view))
}

/// The first hint due in this window: its part on screen, not seen, hints on.
fn hint(id: WindowId, now: u64, view: gpui_kit::Size<Pixels>) -> Option<AnyElement> {
    let forced = spike_hint();
    if forced.is_none() && !crate::settings::load().show_hints {
        return None;
    }
    let (key, title, body) = *HINTS.iter().find(|(key, _, _)| {
        forced.map_or_else(|| !is_seen(key), |forced| forced == *key) && drawn(id, key, now).is_some()
    })?;
    let (part, _) = drawn(id, key, now)?;
    HINT_SHOWN.set(Some(key));
    Some(placed(callout(title, body, None), Some(part), view).into_any_element())
}

/// The dim round the lit part, its outline, and the card beside it.
fn lit_layer(card: AnyElement, lit: Option<(Bounds<Pixels>, Fit)>, view: gpui_kit::Size<Pixels>) -> AnyElement {
    let scrim = theme::color(color::SCRIM);
    let mut layer = div().id("tour").absolute().top_0().left_0().size_full().occlude();
    let lit = lit.map(|(part, fit)| {
        // On the part's own edge, its cut and all; or a fixed 4px round it, the cut grown to match.
        let (bounds, cut, corner) = match fit {
            Fit::Edge(cut, corner) => (part, cut, corner),
            Fit::Around => {
                let room = px(space::SPACE_1);
                let grown = Bounds::from_corners(
                    gpui_kit::point(part.left() - room, part.top() - room),
                    gpui_kit::point(part.right() + room, part.bottom() + room),
                );
                (grown, chrome::control_cut() + (2. - std::f32::consts::SQRT_2) * space::SPACE_1, Cut::TopRight)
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
                    .child(corner_dim(cut, corner, scrim))
                    .child(chrome::cut_surface(
                        theme::color(color::BLUE),
                        gpui_kit::transparent_black(),
                        2.,
                        cut,
                        corner,
                    )),
            );
        bounds
    });
    if lit.is_none() {
        layer = layer.child(div().absolute().top_0().left_0().size_full().bg(scrim));
    }
    layer.child(placed(card, lit, view)).into_any_element()
}

/// The dim in the corner the outline cuts off, so everything outside the blue line is dimmed. It
/// reaches a pixel under the line, which covers the seam.
fn corner_dim(cut: f32, corner: Cut, scrim: gpui_kit::Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let cut = px(cut + 1.);
            let (right, top, bottom) = (bounds.right(), bounds.top(), bounds.bottom());
            let points = match corner {
                Cut::BottomRight => [
                    gpui_kit::point(right, bottom - cut),
                    gpui_kit::point(right, bottom),
                    gpui_kit::point(right - cut, bottom),
                ],
                _ => {
                    [gpui_kit::point(right - cut, top), gpui_kit::point(right, top), gpui_kit::point(right, top + cut)]
                }
            };
            let mut path = gpui_kit::PathBuilder::fill();
            path.move_to(points[0]);
            path.line_to(points[1]);
            path.line_to(points[2]);
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, scrim);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Stop 4 when no pane has an agent yet.
const PLAIN_PANE: Stop = Stop {
    target: Some("pane"),
    title: "A pane",
    body: "A terminal. With an agent in it, its square says what the agent is doing: blue working, orange needs you, green your turn.",
};

/// How wide a card is, and about how tall, for placing it; its arrow's length and half its width.
const CARD_WIDTH: f32 = 320.;
const CARD_HEIGHT: f32 = 150.;
const ARROW: f32 = 8.;

/// Which side of the part the card is on.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Below,
    Above,
    Right,
    Left,
}

/// The card beside the part, in the dim, with its arrow at the part: under or over a short part
/// (the title bar's, the status bar), to the side of a tall one, flipping where there's no room;
/// the last stop's in the window's middle.
fn placed(card: AnyElement, lit: Option<Bounds<Pixels>>, view: gpui_kit::Size<Pixels>) -> gpui_kit::Div {
    let gap = px(space::SPACE_4);
    let (width, height) = (px(CARD_WIDTH), px(CARD_HEIGHT));
    let clamp_x = |x: Pixels| x.max(gap).min(view.width - width - gap);
    let clamp_y = |y: Pixels| y.max(gap).min(view.height - height - gap);
    let Some(part) = lit else {
        return div().absolute().left((view.width - width) / 2.).top((view.height - height) / 2.).child(card);
    };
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
    let (left, top) = match side {
        Side::Below => (clamp_x(start), part.bottom() + gap),
        Side::Above => (clamp_x(start), part.top() - gap - height),
        Side::Right => (part.right() + gap, clamp_y(centre.y - height / 2.)),
        Side::Left => (part.left() - gap - width, clamp_y(centre.y - height / 2.)),
    };
    // A spike says where the card went, for cropping its screenshot.
    eprintln!(
        "tour card at {} {} beside {} {} {} {}",
        f32::from(left),
        f32::from(top),
        f32::from(part.left()),
        f32::from(part.top()),
        f32::from(part.right()),
        f32::from(part.bottom())
    );
    div().absolute().left(left).top(top).child(div().relative().child(card).child(arrow(side, centre)))
}

/// The card's arrow, on its edge facing the part, pointing at the part's middle (or as near as the
/// card's edge reaches): the card's fill, edged in its blue.
fn arrow(side: Side, at: gpui_kit::Point<Pixels>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |card: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let (half, length, margin) = (px(ARROW), px(ARROW), px(space::SPACE_5));
            let along_x = at.x.max(card.left() + margin).min(card.right() - margin);
            let along_y = at.y.max(card.top() + margin).min(card.bottom() - margin);
            // The base sits a pixel inside the card, over its edge, so the edge breaks for it.
            let inside = px(1.);
            let (one, tip, two) = match side {
                Side::Below => (
                    gpui_kit::point(along_x - half, card.top() + inside),
                    gpui_kit::point(along_x, card.top() - length),
                    gpui_kit::point(along_x + half, card.top() + inside),
                ),
                Side::Above => (
                    gpui_kit::point(along_x - half, card.bottom() - inside),
                    gpui_kit::point(along_x, card.bottom() + length),
                    gpui_kit::point(along_x + half, card.bottom() - inside),
                ),
                Side::Right => (
                    gpui_kit::point(card.left() + inside, along_y - half),
                    gpui_kit::point(card.left() - length, along_y),
                    gpui_kit::point(card.left() + inside, along_y + half),
                ),
                Side::Left => (
                    gpui_kit::point(card.right() - inside, along_y - half),
                    gpui_kit::point(card.right() + length, along_y),
                    gpui_kit::point(card.right() - inside, along_y + half),
                ),
            };
            let mut fill = gpui_kit::PathBuilder::fill();
            fill.move_to(one);
            fill.line_to(tip);
            fill.line_to(two);
            fill.close();
            if let Ok(path) = fill.build() {
                window.paint_path(path, chrome::floating_surface());
            }
            let mut edge = gpui_kit::PathBuilder::stroke(px(1.));
            edge.move_to(one);
            edge.line_to(tip);
            edge.line_to(two);
            if let Ok(path) = edge.build() {
                window.paint_path(path, theme::color(color::BLUE));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// Text that wraps only between words. GPUI may break a line before any symbol, which splits a
/// shortcut (⌃ at a line's end, ⌘↑ on the next): each word here is whole, a shortcut included.
/// A shortcut in it ("⌘⇧N", "(⌘,)") is drawn as a key cap; a part of Akyba in braces, a button by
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
fn callout(title: &'static str, body: &'static str, at: Option<(usize, usize, Showing)>) -> AnyElement {
    div()
        .id("tour-card")
        .w(px(CARD_WIDTH))
        .relative()
        // Clicks on the card stay on it.
        .occlude()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_3))
        .p(len(space::SPACE_5))
        .child(chrome::cut_surface(theme::color(color::BLUE), chrome::floating_surface(), 1., 9., Cut::TopRight))
        .child(
            // The usual tour card: its close at the top right, where it is at the bottom left, the
            // way on at the bottom right.
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_scale(text::SUBTITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::color(color::INK))
                        .child(title),
                )
                .children(at.map(|_| {
                    chrome::icon_button("tour-skip", "x", true)
                        .tooltip(chrome::tip("Skip tour"))
                        .on_click(|_, window, _| stop(window))
                })),
        )
        .child(div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(unbroken_words(body)))
        .child(div().flex().items_center().gap(len(space::SPACE_2)).pt(len(space::SPACE_1)).map(|row| {
            match at {
                // A hint: one way on, and it's gone for good.
                None => row.child(div().flex_1()).child(
                    chrome::button("hint-got-it", "Got it", Some("↩"), true).on_click(|_, window, _| {
                        if let Some(hint) = HINT_SHOWN.get() {
                            seen(hint);
                        }
                        window.refresh();
                    }),
                ),
                Some((number, of, showing)) => {
                    let last = number == of;
                    row.child(
                        div()
                            .text_scale(text::META)
                            .text_color(theme::color(color::INK_FAINT))
                            .child(format!("{number} of {of}")),
                    )
                    .child(div().flex_1())
                    .when(number > 1, |row| {
                        row.child(
                            chrome::button("tour-back", "← Back", None, false)
                                .on_click(move |_, window, _| step(showing, false, window)),
                        )
                    })
                    .child(
                        chrome::button(
                            "tour-next",
                            if last { "Done" } else { "Next" },
                            Some(if last { "↩" } else { "→" }),
                            true,
                        )
                        .on_click(move |_, window, _| step(showing, true, window)),
                    )
                }
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Piece, pieces, shortcut_in};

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
        assert_eq!(shortcut_in("(⌘⇧N)."), Some(("(", "⌘⇧N", ").")));
        assert_eq!(shortcut_in("⌘,"), Some(("", "⌘,", "")));
        assert_eq!(shortcut_in("⌃⌘↑"), Some(("", "⌃⌘↑", "")));
        assert_eq!(shortcut_in("⌘I"), Some(("", "⌘I", "")));
        assert_eq!(shortcut_in("panes."), None);
    }
}
