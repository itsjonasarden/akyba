//! The assistants on screen: those that always stand there and those that have something for you
//! ([`super::on_screen`]), side by side on the status bar from the window's right edge, each in its persona's
//! picture for what it's doing now. One can be carried anywhere in the window: picked up as the
//! pointer leaves with it, carried while it moves, set down where it's let go, and it stays there
//! from then on, across launches. A click without carrying it opens its chat ([`super::chat`]), a
//! right click its menu; what it has for you shows by itself in a bubble. Which stand and what they
//! say is decided in `akyba_core::assistants::on_screen`, and where in `places`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use akyba_core::agents::state::AgentState;
use akyba_core::assistants::on_screen::{self as rules, Fade, Kind, Stack, Stage, When, Words};
use akyba_core::assistants::persona;
use akyba_core::assistants::places::{self, Rect, Room, Speaks, Stands};
use akyba_core::assistants::service::Row;
use akyba_core::assistants::sounds::Sound;
use akyba_design::{size, space};
use akyba_terminal::view::TerminalView;
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Global, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement as _, Pixels, Point, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity, Window, WindowId, div,
    prelude::FluentBuilder as _, px,
};

use super::chat::{self, CHAT, CHAT_LEAST, CHAT_NARROWEST};
use super::conversation::{Conversation, Wrote};
use super::pictures::{Pictures, Shows};
use super::sprites::{self, Picture};
use crate::chrome;
use crate::shell::status_bar;
use crate::theme::len;

/// How big an assistant stands, in points.
pub const STANDS: f32 = 112.;
/// How far the pointer moves with the button down before a press carries it, in points.
const CARRY_AFTER: f32 = 4.;
/// How long being picked up and set down take when their pictures aren't read yet.
const PICKUP: Duration = Duration::from_millis(420);
const LAND: Duration = Duration::from_millis(600);
/// How much of a pane's foot its message box takes, in either mode: a few lines of words, and the
/// agent's own line under them in a terminal. Bubbles and chats stay clear of it.
const FOOT: f32 = 96.; // off-scale: a message box's height, not a gap
/// How many lines over and under the cursor's no bubble covers.
const ROUND_CURSOR: usize = 3;
/// A click on the ⋯ that closed its menu, by being outside it, doesn't open it again.
const SAME_CLICK: Duration = Duration::from_millis(400);
/// How often a card's time on screen is counted.
const TICK: Duration = Duration::from_millis(250);

/// A reply card: what an assistant said, whole, with the message box under it.
pub(super) struct ReplyCard {
    pub(super) conversation: Entity<Conversation>,
    /// What it steps through, oldest first, and what each is, as it was when it came: once read, a
    /// message isn't among what the assistant has for you, and still shows here.
    messages: Vec<u64>,
    known: HashMap<u64, Words>,
    /// Brought back by a click: it shows what's unread.
    clicked: bool,
    /// What's left of its time, and the message that time is for.
    fade: Fade,
    fading: Option<u64>,
    /// The pointer is over it; once it has been, what it shows is read.
    pub(super) over: bool,
    looked: bool,
    /// Its menu was opened: the person is doing something with it, so it stays until its ✕, also
    /// while what the menu opened is in front.
    pub(super) time: Time,
    /// What had the keyboard when it came, which has it again once its chat closes.
    before: Option<FocusHandle>,
    _wrote: Subscription,
}

/// Whether a card's time runs, or it stays until its ✕.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Time {
    Runs,
    Stays,
}

impl ReplyCard {
    /// A card for `stack` of what assistant `id` said, with what was `typed` in its message box
    /// before; `wrote` is called when something is sent from it. None when the assistant is gone.
    pub(super) fn new<T: 'static>(
        id: &str,
        stack: Stack,
        typed: Option<String>,
        window: &mut Window,
        cx: &mut Context<T>,
        wrote: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Option<Self> {
        let name = super::shown(cx).0.iter().find(|row| row.id == id).map(|row| row.name.clone())?;
        let clicked = stack.oldest_first;
        let messages = stack.messages.clone();
        let conversation = cx.new(|cx| Conversation::card(id.to_owned(), name, stack, window, cx));
        if let Some(typed) = typed {
            conversation.update(cx, |conversation, cx| conversation.put_back(typed, window, cx));
        }
        let wrote =
            cx.subscribe_in(&conversation, window, move |this, _, _: &Wrote, window, cx| wrote(this, window, cx));
        let known = super::has_said(id, cx).words.into_iter().map(|words| (words.message, words)).collect();
        Some(Self {
            conversation,
            messages,
            known,
            clicked,
            fade: Fade::default(),
            fading: None,
            over: false,
            looked: clicked,
            time: Time::Runs,
            before: window.focused(cx),
            _wrote: wrote,
        })
    }

    /// Keeps it up to date with what its assistant has for you; false when nothing's left to show.
    pub(super) fn sync(&mut self, kept: &rules::Kept, said: &rules::Said, cx: &mut App) -> bool {
        for words in &said.words {
            self.known.insert(words.message, words.clone());
        }
        // A yes that's been answered leaves; what's been read stays until it's put away.
        let waiting = |message: &u64| said.words.iter().any(|words| words.message == *message);
        let answered =
            |message: &u64| self.known.get(message).is_some_and(|words| words.kind == Kind::Held) && !waiting(message);
        let mut messages: Vec<u64> = self.messages.iter().copied().filter(|message| !answered(message)).collect();
        let came = if self.clicked { said.unread_card() } else { said.card(kept.put_away) };
        messages.extend(came.into_iter().filter(|message| !self.messages.contains(message)));
        messages.sort_unstable();
        messages.dedup();
        self.messages.clone_from(&messages);
        if messages.is_empty() {
            return false;
        }
        self.conversation.update(cx, |conversation, cx| conversation.update_card(&messages, cx));
        true
    }

    /// What the message it shows now is.
    pub(super) fn words(&self, cx: &App) -> Option<Words> {
        let shown = self.conversation.read(cx).shown_card()?;
        self.known.get(&shown).cloned()
    }

    /// Whether it shows more than one message.
    pub(super) fn steps(&self) -> bool {
        self.messages.len() > 1
    }

    /// The pointer came over it or left; true the first time it came, when what it shows is read.
    pub(super) fn pointed(&mut self, over: bool) -> bool {
        self.over = over;
        over && !std::mem::replace(&mut self.looked, true)
    }

    /// Counts `tick` of its time, which goes by while it's `seen` and let be; true when it's up.
    pub(super) fn passes(&mut self, tick: Duration, seen: bool, window: &Window, cx: &App) -> bool {
        let conversation = self.conversation.read(cx);
        let shown = conversation.shown_card();
        if shown != self.fading {
            self.fading = shown;
            self.fade = Fade::default();
        }
        let fades = shown.and_then(|shown| self.known.get(&shown)).is_some_and(|words| words.kind.fades());
        let let_be = !self.over
            && self.time == Time::Runs
            && !conversation.holds_focus(window, cx)
            && conversation.typed(cx).trim().is_empty();
        fades && self.fade.pass(tick, seen && let_be)
    }
}

/// A press on an assistant: whose, where the pointer went down, where the assistant stood, and whether
/// it's being carried.
struct Press {
    id: String,
    from: Point<Pixels>,
    stood: [f32; 2],
    carried: bool,
}

/// Which of the carrying pictures shows, whose, and since when.
struct Carrying {
    id: String,
    picture: Picture,
    since: Instant,
    /// What turns it into the next.
    _next: Option<Task<()>>,
}

/// An open chat.
pub(super) struct OpenChat {
    id: String,
    pub(super) conversation: Entity<Conversation>,
    /// Where it is from its assistant's top left, and how big, once placed: it stays there as the
    /// assistant is carried, while that's whole in the window.
    from: Option<Rect>,
    /// Its place among the open ones, front last.
    front: u64,
    /// What had the keyboard before it, which has it again after.
    before: Option<FocusHandle>,
    /// When its assistant stands on screen, as last read: choosing Never closes the chat, while one
    /// that was never there already is on screen for it.
    when: When,
}

/// A card's left edge being dragged: where its right edge stays, and how wide it is now.
#[derive(Clone, Copy)]
struct Resizing {
    right: f32,
    width: f32,
}

/// An assistant's open menu, where it hangs.
pub(super) struct OpenMenu {
    pub(super) id: String,
    pub(super) at: Point<Pixels>,
    pub(super) from_chat: bool,
}

/// One on screen, as last drawn.
struct Standing {
    row: Row,
    at: [f32; 2],
    words: Option<Words>,
}

/// The bubbles as last placed: each one, what was in their way, and where they went.
#[derive(Default)]
struct Placed {
    speaks: Vec<Speaks<rules::Kind>>,
    taken: Vec<Rect>,
    at: Vec<Option<Rect>>,
}

/// Each window's corner, for a click on a notification.
#[derive(Default)]
struct Corners(HashMap<WindowId, WeakEntity<Corner>>);

impl Global for Corners {}

/// Where the assistants stand in `window` now, each its square, for a pane's message box to keep its
/// words clear of them (`places::clear_of`).
pub fn standing_in(window: &Window, cx: &App) -> Vec<Rect> {
    let corners = cx.try_global::<Corners>();
    let corner = corners.and_then(|corners| corners.0.get(&window.window_handle().window_id())?.upgrade());
    corner.map_or_else(Vec::new, |corner| {
        corner.read(cx).standing.iter().map(|one| Rect::at(one.at, [STANDS, STANDS])).collect()
    })
}

/// Opens an assistant's chat in `window` for a click on its notification, on screen for it whatever
/// was chosen; false when it can't: the window has no corner, a dialog is over it, or the assistant is
/// gone. Before the assistants are read it waits for them.
pub fn open_clicked(id: &str, window: &mut Window, cx: &mut App) -> bool {
    let corners = cx.try_global::<Corners>();
    let corner = corners.and_then(|corners| corners.0.get(&window.window_handle().window_id())?.upgrade());
    let Some(corner) = corner else { return false };
    if window.has_active_dialog(cx) {
        return false;
    }
    corner.update(cx, |corner, cx| {
        if cx.try_global::<super::Shown>().is_none() {
            corner.clicked = Some(id.to_owned());
            return true;
        }
        corner.open_chat(id, window, cx);
        corner.chats.iter().any(|chat| chat.id == id)
    })
}

pub struct Corner {
    /// Which seat each one on screen has, by its id.
    seats: HashMap<String, usize>,
    standing: Vec<Standing>,
    press: Option<Press>,
    /// Where the one being carried is.
    carried_to: [f32; 2],
    carrying: Option<Carrying>,
    /// In the order they were opened.
    chats: Vec<OpenChat>,
    /// The reply cards showing, by their assistants' ids.
    pub(super) cards: HashMap<String, ReplyCard>,
    resizing: Option<Resizing>,
    /// What was typed in chats since closed, not sent.
    typed: HashMap<String, String>,
    pub(super) menu: Option<OpenMenu>,
    menu_closed: Option<Instant>,
    /// Counts the chats brought forward.
    fronts: u64,
    /// The window's size when it was last drawn.
    room: [f32; 2],
    /// Where the panes were when they were last drawn, and the message box at each one's foot.
    area: Option<Rect>,
    feet: Vec<Rect>,
    /// The pane with the keyboard, and the lines round the cursor in it.
    typing: Option<Rect>,
    lines: Option<Rect>,
    /// The bubbles as last placed.
    placed: Placed,
    /// Whose notification was clicked before the assistants were read.
    clicked: Option<String>,
    /// The one the pointer is over: one that napped is awake while it is.
    pointed: Option<String>,
    pictures: Entity<Pictures>,
    _changed: [Subscription; 2],
    _ticking: Task<()>,
}

impl Corner {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        super::on_screen::load(cx);
        let (id, corner) = (window.window_handle().window_id(), cx.weak_entity());
        cx.default_global::<Corners>().0.insert(id, corner);
        let changed = [
            cx.observe_global_in::<super::Shown>(window, Self::changed),
            cx.observe_global_in::<super::on_screen::Choices>(window, Self::changed),
        ];
        // Counts the cards' time on screen.
        let ticking = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update_in(cx, Self::tick).is_err() {
                    break;
                }
            }
        });
        Self {
            seats: HashMap::new(),
            standing: Vec::new(),
            press: None,
            carried_to: [0., 0.],
            carrying: None,
            chats: Vec::new(),
            cards: HashMap::new(),
            resizing: None,
            typed: HashMap::new(),
            menu: None,
            menu_closed: None,
            fronts: 0,
            room: [0., 0.],
            area: None,
            feet: Vec::new(),
            typing: None,
            lines: None,
            placed: Placed::default(),
            clicked: None,
            pointed: None,
            pictures: cx.new(|cx| Pictures::new(window, cx)),
            _changed: changed,
            _ticking: ticking,
        }
    }

    /// Their pictures, drawn over the window's own view (`shell/app_view.rs`).
    pub fn pictures(&self) -> Entity<Pictures> {
        self.pictures.clone()
    }

    /// The assistants or their choices changed: a chat closes with an assistant that's gone or that
    /// you no longer want on screen.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = super::shown(cx).0;
        let mut gone = Vec::new();
        for chat in &mut self.chats {
            let when = super::on_screen::of(&chat.id, cx).when;
            let chosen = std::mem::replace(&mut chat.when, when) != when;
            // One you moved onto the Mac has its chat there.
            let elsewhere = super::on_screen::of(&chat.id, cx).stage == Stage::OnMyMac;
            if !rows.iter().any(|row| row.id == chat.id) || (chosen && when == When::Never) || elsewhere {
                gone.push(chat.id.clone());
            }
        }
        for id in gone {
            self.close_chat(&id, window, cx);
        }
        if cx.try_global::<super::Shown>().is_some()
            && let Some(id) = self.clicked.take()
        {
            window.defer(cx, move |window, cx| super::open_chat_or_window(Some(id), window, cx));
        }
        cx.notify();
    }

    /// Those on screen now and where each stands, the ones always there first, so the others coming
    /// and going don't move them.
    fn stand(&mut self, cx: &App) {
        let mut on: Vec<(Row, rules::Kept, rules::Said)> = super::shown(cx)
            .0
            .iter()
            .filter_map(|row| {
                let (kept, said) = (super::on_screen::of(&row.id, cx), super::has_said(&row.id, cx));
                let open = self.chats.iter().any(|chat| chat.id == row.id)
                    || self.cards.contains_key(&row.id)
                    || self.menu.as_ref().is_some_and(|menu| menu.id == row.id)
                    || self.press.as_ref().is_some_and(|press| press.id == row.id)
                    || self.carrying.as_ref().is_some_and(|carrying| carrying.id == row.id);
                // One on the Mac stands in a window of its own (`super::floating`).
                let here = kept.stage == Stage::InAkyba;
                (here && rules::stands(&kept, &said, row.working, open)).then(|| (row.clone(), kept, said))
            })
            .collect();
        on.sort_by_key(|(_, kept, _)| kept.when != When::Always);
        let carried = self.press.as_ref().filter(|press| press.carried).map(|press| press.id.clone());
        let window = self.standing_room();
        let area = self.area.unwrap_or(window);
        // From the panes' left edge to the window's right one, over a panel there too.
        let ground = Rect {
            left: area.left,
            top: area.top.min(window.bottom() - STANDS),
            width: window.right() - chrome::pane_gap() - area.left,
            ..window
        };
        let ground = Rect { height: window.bottom() - ground.top, ..ground };
        let seats = places::seats(ground, &self.feet, STANDS, space::SPACE_3);
        let is_open = |id: &str| self.chats.iter().any(|chat| chat.id == id);
        // The one being carried is over the others, not among them.
        let still: Vec<&(Row, rules::Kept, rules::Said)> =
            on.iter().filter(|(row, ..)| Some(&row.id) != carried.as_ref()).collect();
        let all: Vec<Stands> = still
            .iter()
            .map(|(row, kept, said)| Stands {
                spot: kept.spot,
                seat: self.seats.get(&row.id).copied(),
                first: said.holds()
                    || is_open(&row.id)
                    || said.bubble(kept.put_away).is_some_and(|words| words.kind.cannot_wait()),
            })
            .collect();
        let chats = self.chat_places(None);
        let placed = places::place(&all, window, &seats, STANDS, &chats);
        self.seats = still
            .iter()
            .zip(&placed)
            .filter_map(|((row, ..), place)| Some((row.id.clone(), (*place)?.seat?)))
            .collect();
        let mut standing: Vec<Standing> = still
            .iter()
            .zip(&placed)
            // What each says is its card's ([`Self::sync_cards`]).
            .filter_map(|((row, ..), place)| Some(Standing { row: row.clone(), at: (*place)?.at, words: None }))
            .collect();
        if let Some((row, ..)) = on.iter().find(|(row, ..)| Some(&row.id) == carried.as_ref()) {
            standing.push(Standing { row: row.clone(), at: self.carried_to, words: None });
        }
        self.standing = standing;
    }

    fn at(&self, id: &str) -> Option<[f32; 2]> {
        self.standing.iter().find(|one| one.row.id == id).map(|one| one.at)
    }

    /// Where the open chats are, by where their assistants last stood, `but` that one's.
    fn chat_places(&self, but: Option<&str>) -> Vec<Rect> {
        self.chats
            .iter()
            .filter(|chat| Some(chat.id.as_str()) != but)
            .filter_map(|chat| {
                let (from, [x, y]) = (chat.from?, self.at(&chat.id)?);
                Some(Rect { left: x + from.left, top: y + from.top, ..from })
            })
            .collect()
    }

    /// Where they may stand: the window down to the status bar's top edge, the line their feet are on.
    fn standing_room(&self) -> Rect {
        Rect::at([0., 0.], [self.room[0], status_bar::top(self.room[1])])
    }

    /// What a bubble and a chat stay inside: the window, under its title bar, as far in as the panes.
    fn inside(&self) -> Rect {
        let edge = chrome::pane_gap();
        let top = size::TITLEBAR + space::SPACE_1;
        Rect { left: edge, top, width: self.room[0] - 2. * edge, height: self.room[1] - top - edge }
    }

    /// How wide the chats and cards are: as dragged, or being dragged, as far as there's room.
    fn chat_width(&self, cx: &App) -> f32 {
        let wanted = self.resizing.map_or_else(|| super::on_screen::chat_width(cx).unwrap_or(CHAT[0]), |one| one.width);
        wanted.min(self.inside().width).max(CHAT_NARROWEST.min(self.inside().width))
    }

    /// A drag of a card's left edge begins: `at` is where the card is.
    pub(super) fn start_resizing(&mut self, at: Rect, cx: &mut Context<Self>) {
        self.resizing = Some(Resizing { right: at.right(), width: at.width });
        cx.notify();
    }

    /// Places each open chat by its assistant, those opened first first, `width` wide; one that was
    /// made wider or narrower keeps its right edge.
    fn place_chats(&mut self, width: f32) -> Vec<(String, Rect)> {
        let inside = self.inside();
        let mut placed: Vec<(String, Rect)> = Vec::new();
        for index in 0..self.chats.len() {
            let id = self.chats[index].id.clone();
            let Some([x, y]) = self.at(&id) else { continue };
            let one = Rect::at([x, y], [STANDS, STANDS]);
            let stayed = self.chats[index].from.map(|from| Rect {
                left: x + from.right() - width,
                top: y + from.top,
                width,
                height: from.height,
            });
            let at = stayed.filter(|at| inside.holds(at)).unwrap_or_else(|| {
                let others = self.standing.iter().filter(|other| other.row.id != id);
                let taken: Vec<Rect> = others
                    .map(|other| Rect::at(other.at, [STANDS, STANDS]))
                    .chain(placed.iter().map(|(_, chat)| *chat))
                    .collect();
                places::chat(one, [width, CHAT[1]], CHAT_LEAST, inside, &taken, &self.feet, space::SPACE_1)
            });
            self.chats[index].from = Some(Rect { left: at.left - x, top: at.top - y, ..at });
            placed.push((id, at));
        }
        placed
    }

    /// Shows one of the carrying pictures from its start, then `then` once it has played
    /// (`fallback` when its length isn't known yet): the next picture, or its mood again.
    fn show(
        &mut self,
        id: &str,
        picture: Picture,
        then: Option<Picture>,
        fallback: Duration,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let persona = self.standing.iter().find(|one| one.row.id == id).map(|one| one.row.persona.clone());
        let length = persona.and_then(|persona| sprites::length(&persona, picture, STANDS, window.scale_factor(), cx));
        let since = Instant::now();
        let next = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(length.unwrap_or(fallback)).await;
            let _ = this.update(cx, |this, cx| {
                // Still that picture: a new press may have come meanwhile.
                if let Some(carrying) = &mut this.carrying
                    && carrying.since == since
                {
                    match then {
                        Some(then) => {
                            carrying.picture = then;
                            carrying.since = Instant::now();
                        }
                        None => this.carrying = None,
                    }
                    cx.notify();
                }
            });
        });
        self.carrying = Some(Carrying { id: id.to_owned(), picture, since, _next: Some(next) });
        cx.notify();
    }

    fn pressed(&mut self, id: &str, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The keyboard stays where it is until its chat opens.
        window.prevent_default();
        cx.stop_propagation();
        let Some(stood) = self.at(id) else { return };
        self.press = Some(Press { id: id.to_owned(), from: event.position, stood, carried: false });
        cx.notify();
    }

    fn moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = &mut self.press else { return };
        let (dx, dy) = (f32::from(event.position.x - press.from.x), f32::from(event.position.y - press.from.y));
        if !press.carried && dx.hypot(dy) < CARRY_AFTER {
            return;
        }
        let picked_up = !press.carried;
        press.carried = true;
        let ([x, y], id) = (press.stood, press.id.clone());
        self.carried_to = places::beside_others([x + dx, y + dy], Rect::at([0., 0.], self.room), STANDS, &[]);
        if picked_up {
            self.menu = None;
            self.show(&id, Picture::Pickup, Some(Picture::Drag), PICKUP, window, cx);
            super::sounds::play(&id, Sound::Pickup, cx);
        }
        cx.notify();
    }

    /// The button came up: set down where it is, on the status bar when that's close, beside any other it would stand on, or a click, which
    /// opens its chat and closes an open one.
    fn released(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        if !press.carried {
            let unread = super::has_said(&press.id, cx).unread_card();
            if self.chats.iter().any(|chat| chat.id == press.id) {
                self.close_chat(&press.id, window, cx);
            } else if self.cards.contains_key(&press.id) || unread.is_empty() {
                self.open_chat(&press.id, window, cx);
            } else {
                // What's unread comes back, oldest first; read there, it's read.
                self.open_card(&press.id, Stack::new(unread, true), window, cx);
                super::read(&press.id, cx);
            }
            return;
        }
        let others: Vec<Rect> = self
            .standing
            .iter()
            .filter(|one| one.row.id != press.id)
            .map(|one| Rect::at(one.at, [STANDS, STANDS]))
            // Nor under an open chat, its own aside: that one moves along.
            .chain(self.chat_places(Some(&press.id)))
            .collect();
        let spot = places::set_down(self.carried_to, self.standing_room(), STANDS, &others);
        self.show(&press.id, Picture::Land, None, LAND, window, cx);
        super::sounds::play(&press.id, Sound::Land, cx);
        super::on_screen::change(&press.id, |kept| kept.spot = Some(spot), cx);
    }

    /// Opens an assistant's chat, the keyboard in its message box; one that's open comes to the front.
    pub fn open_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        super::stir(id, cx);
        if let Some(card) = self.cards.remove(id) {
            // Its reply card becomes its chat, where it is, the keyboard where it was.
            card.conversation.update(cx, Conversation::open_up);
            let when = super::on_screen::of(id, cx).when;
            let chat = OpenChat {
                id: id.to_owned(),
                conversation: card.conversation,
                from: None,
                front: 0,
                before: card.before,
                when,
            };
            self.chats.push(chat);
        }
        if !self.chats.iter().any(|chat| chat.id == id) {
            let Some(name) = super::shown(cx).0.iter().find(|row| row.id == id).map(|row| row.name.clone()) else {
                return;
            };
            let conversation = cx.new(|cx| Conversation::new(id.to_owned(), name, window, cx));
            if let Some(typed) = self.typed.remove(id) {
                conversation.update(cx, |conversation, cx| conversation.put_back(typed, window, cx));
            }
            let before = window.focused(cx);
            let when = super::on_screen::of(id, cx).when;
            self.chats.push(OpenChat { id: id.to_owned(), conversation, from: None, front: 0, before, when });
        }
        self.menu = None;
        self.bring_forward(id, window, cx);
    }

    pub(super) fn bring_forward(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.fronts += 1;
        let front = self.fronts;
        let Some(chat) = self.chats.iter_mut().find(|chat| chat.id == id) else { return };
        chat.front = front;
        if !chat.conversation.read(cx).holds_focus(window, cx) {
            chat.conversation.update(cx, |conversation, cx| conversation.focus(window, cx));
        }
        cx.notify();
    }

    /// Closes a chat: what it showed is seen, what was typed is kept, and the keyboard goes back.
    pub(super) fn close_chat(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.chats.iter().position(|chat| chat.id == id) else { return };
        let chat = self.chats.remove(index);
        let typed = chat.conversation.read(cx).typed(cx);
        if !typed.trim().is_empty() {
            self.typed.insert(id.to_owned(), typed);
        }
        if chat.conversation.read(cx).holds_focus(window, cx) {
            // Another chat opened after it may have what it had before.
            let before = chat.before.clone();
            match before {
                Some(before) => window.focus(&before, cx),
                None => window.blur(cx),
            }
        }
        for other in &mut self.chats {
            if other.before.as_ref().is_some_and(|before| chat.conversation.read(cx).is_message_box(before, cx)) {
                other.before.clone_from(&chat.before);
            }
        }
        if self.menu.as_ref().is_some_and(|menu| menu.id == id && menu.from_chat) {
            self.menu = None;
        }
        Self::put_away(id, cx);
    }

    /// Puts away what an assistant shows by itself, up to its newest message.
    pub(super) fn put_away(id: &str, cx: &mut Context<Self>) {
        // It counts again from here before it naps.
        super::stir(id, cx);
        let newest = super::has_said(id, cx).newest;
        super::on_screen::change(id, |kept| kept.put_away = kept.put_away.max(newest), cx);
        cx.notify();
    }

    /// Shows an assistant's reply card. It never takes the keyboard: only a click into its field does.
    fn open_card(&mut self, id: &str, stack: Stack, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed.remove(id);
        let opens = id.to_owned();
        let card = ReplyCard::new(id, stack, typed, window, cx, move |this: &mut Self, window, cx| {
            this.open_chat(&opens, window, cx);
        });
        if let Some(card) = card {
            self.cards.insert(id.to_owned(), card);
        }
        cx.notify();
    }

    /// Puts a reply card away; `read` when you did (its ✕), not when its time ran out.
    pub(super) fn close_card(&mut self, id: &str, read: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.cards.remove(id) else { return };
        let conversation = card.conversation.read(cx);
        let typed = conversation.typed(cx);
        if !typed.trim().is_empty() {
            self.typed.insert(id.to_owned(), typed);
        }
        if conversation.holds_focus(window, cx) {
            match card.before {
                Some(before) => window.focus(&before, cx),
                None => window.blur(cx),
            }
        }
        if read {
            super::read(id, cx);
        }
        if self.menu.as_ref().is_some_and(|menu| menu.id == id && menu.from_chat) {
            self.menu = None;
        }
        Self::put_away(id, cx);
    }

    /// The pointer came over a card or left it: while it's there its time stands still, and what it
    /// shows is read.
    pub(super) fn pointed(&mut self, id: &str, over: bool, cx: &mut Context<Self>) {
        let Some(card) = self.cards.get_mut(id) else { return };
        if card.pointed(over) {
            super::read(id, cx);
        }
    }

    /// Each card's time on screen: it goes by while the window is in front and the card is let be.
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let front = window.is_window_active() || crate::spike::in_front();
        let mut gone = Vec::new();
        for (id, card) in &mut self.cards {
            if card.passes(TICK, front, window, cx) {
                gone.push(id.clone());
            }
        }
        for id in gone {
            self.close_card(&id, false, window, cx);
        }
    }

    /// Keeps each card up to date with what its assistant has for you, and shows one for what it says
    /// now; what each one stands there saying is its card's.
    fn sync_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let standing: Vec<String> = self.standing.iter().map(|one| one.row.id.clone()).collect();
        let open: Vec<String> = self.chats.iter().map(|chat| chat.id.clone()).collect();
        let carried = self.press.as_ref().filter(|press| press.carried).map(|press| press.id.clone());
        self.cards.retain(|id, _| standing.contains(id) && !open.contains(id));
        for id in standing {
            if open.contains(&id) || carried.as_ref() == Some(&id) {
                continue;
            }
            let (kept, said) = (super::on_screen::of(&id, cx), super::has_said(&id, cx));
            if let Some(card) = self.cards.get_mut(&id) {
                if !card.sync(&kept, &said, cx) {
                    self.close_card(&id, false, window, cx);
                    continue;
                }
            } else if said.bubble(kept.put_away).is_some() {
                self.open_card(&id, Stack::new(said.card(kept.put_away), false), window, cx);
            }
            let words = self.cards.get(&id).and_then(|card| card.words(cx));
            if let Some(one) = self.standing.iter_mut().find(|one| one.row.id == id) {
                one.words = words;
            }
        }
    }

    pub(super) fn toggle_menu(&mut self, id: &str, at: Point<Pixels>, from_chat: bool, cx: &mut Context<Self>) {
        let just_closed = self.menu_closed.take().is_some_and(|closed| closed.elapsed() < SAME_CLICK);
        if self.menu.take().is_none() && !(from_chat && just_closed) {
            self.menu = Some(OpenMenu { id: id.to_owned(), at, from_chat });
            if let Some(card) = self.cards.get_mut(id) {
                card.time = Time::Stays;
            }
        }
        cx.notify();
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if self.menu.take().is_some_and(|menu| menu.from_chat) {
            self.menu_closed = Some(Instant::now());
        }
        cx.notify();
    }

    /// An assistant's own square: carried by a press, its chat by a click, its menu by a right one. Its
    /// picture is drawn over it ([`Pictures`]).
    fn render_standing(&self, index: usize, one: &Standing, cx: &mut Context<Self>) -> AnyElement {
        let (presses, menus, persona) = (one.row.id.clone(), one.row.id.clone(), one.row.persona.clone());
        let pointed = one.row.id.clone();
        let quiet = self.press.is_none() && self.menu.is_none() && one.words.is_none();
        let open = self.chats.iter().any(|chat| chat.id == one.row.id) || self.cards.contains_key(&one.row.id);
        let quiet = quiet && !open;
        // While something it said is unread, a dot says so, orange when it needs you.
        let said = super::has_said(&one.row.id, cx);
        let unread = said.unread();
        let dot = (unread > 0 && !open).then(|| {
            let state = if said.needs_you() { AgentState::NeedsYou } else { AgentState::YourTurn };
            chrome::pill(div())
                .id(("assistant-unread", index))
                .absolute()
                // By the head of its picture, which stands on its square's lower part.
                .top(px(STANDS * 0.18))
                .right(len(space::SPACE_3))
                .size(px(size::DOT_LARGE))
                .bg(chrome::state_color(state))
                .tooltip(chrome::tip_saying(format!("{unread} unread")))
        });
        let quiet = quiet && dot.is_none();
        div()
            .id(("assistant-standing", index))
            .absolute()
            .left(px(one.at[0]))
            .top(px(one.at[1]))
            .size(px(STANDS))
            .occlude()
            .children(dot)
            .cursor(gpui_kit::CursorStyle::OpenHand)
            .when(quiet, |standing| standing.tooltip(chrome::tip_saying(one.row.name.clone())))
            // The carrying pictures are read as the pointer comes, so a press shows them at once.
            .on_hover(cx.listener(move |this, over: &bool, window, cx| {
                if *over {
                    for picture in [Picture::Pickup, Picture::Drag, Picture::Land] {
                        sprites::prepare(&persona, picture, STANDS, window.scale_factor(), cx);
                    }
                }
                // Pointed at, one that napped wakes; it counts again from when the pointer leaves.
                this.pointed = over.then(|| pointed.clone());
                super::stir(&pointed, cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| this.pressed(&presses, event, window, cx)),
            )
            // A click quicker than a frame ends here, before the carrying layer is drawn.
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.released(window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.menu = None;
                    this.toggle_menu(&menus, event.position, false, cx);
                }),
            )
            .into_any_element()
    }

    /// While a card's edge is dragged the whole window follows the pointer: the cards grow to the
    /// left, as far as there's room, and keep the width once let go.
    fn render_resizing(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.resizing?;
        let layer = div()
            .id("assistant-resizing")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .cursor(gpui_kit::CursorStyle::ResizeLeftRight)
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if let Some(resizing) = &mut this.resizing {
                    resizing.width = (resizing.right - f32::from(event.position.x)).max(CHAT_NARROWEST);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let width = this.chat_width(cx);
                    this.resizing = None;
                    super::on_screen::set_chat_width(width, cx);
                    cx.notify();
                }),
            );
        Some(gpui_kit::deferred(layer).with_priority(1 + self.chats.len()).into_any_element())
    }

    /// While the button is down the whole window follows the pointer, so a quick move that leaves the
    /// assistant behind still carries it.
    fn render_carrying(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.press.as_ref()?;
        let layer = div()
            .id("assistant-carrying")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .cursor(gpui_kit::CursorStyle::ClosedHand)
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.released(window, cx)));
        // Over the open chats too.
        Some(gpui_kit::deferred(layer).with_priority(1 + self.chats.len()).into_any_element())
    }

    fn place_bubbles(&self, speaks: &[Speaks<rules::Kind>], taken: &[Rect]) -> Vec<Option<Rect>> {
        let inside = self.inside();
        let room = Room {
            inside,
            panes: self.area.unwrap_or(inside),
            feet: &self.feet,
            typing: self.typing,
            lines: self.lines,
            gap: space::SPACE_1,
        };
        places::bubbles(speaks, &room, taken)
    }

    /// The bubbles, each clear of the others, of the assistants, the chats, the message boxes and the
    /// pane you type in.
    fn render_bubbles(&mut self, chats: &[(String, Rect)], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut taken: Vec<Rect> = self.standing.iter().map(|one| Rect::at(one.at, [STANDS, STANDS])).collect();
        taken.extend(chats.iter().map(|(_, at)| *at));
        let (most, wide) = (self.room[1] / 2., self.chat_width(cx));
        let speaking: Vec<(&Standing, &Words, [f32; 2])> = self
            .standing
            .iter()
            .filter_map(|one| {
                let words = one.words.as_ref()?;
                let more = self.cards.get(&one.row.id).is_some_and(ReplyCard::steps);
                Some((one, words, chat::measure(words, more, [wide, most], cx)))
            })
            .collect();
        let all: Vec<_> = speaking
            .iter()
            .map(|(one, words, size)| Speaks {
                one: Rect::at(one.at, [STANDS, STANDS]),
                size: *size,
                matters: words.kind,
                always: words.kind.cannot_wait(),
            })
            .collect();
        let placed = self.place_bubbles(&all, &taken);
        let mut bubbles = Vec::new();
        for ((one, words, _), at) in speaking.into_iter().zip(&placed) {
            // One with no place shows once another is put away.
            let (Some(at), Some(card)) = (*at, self.cards.get(&one.row.id)) else { continue };
            bubbles.push(self.render_bubble(&one.row, words, card, at, cx));
        }
        self.placed = Placed { speaks: all, taken, at: placed };
        bubbles
    }

    fn show_pictures(&self, cx: &mut Context<Self>) {
        let shows = self
            .standing
            .iter()
            .map(|one| {
                let carrying = self.carrying.as_ref().filter(|carrying| carrying.id == one.row.id);
                let id = one.row.id.as_str();
                let held = self.pointed.as_deref() == Some(id)
                    || self.chats.iter().any(|chat| chat.id == id)
                    || self.cards.contains_key(id)
                    || self.menu.as_ref().is_some_and(|menu| menu.id == id);
                let mood = persona::awake(one.row.mood, one.row.napping, held);
                let mood = super::has_said(id, cx).picture(mood);
                let (picture, since) =
                    carrying.map_or((Picture::Mood(mood), None), |carrying| (carrying.picture, Some(carrying.since)));
                Shows { persona: one.row.persona.clone(), picture, at: one.at, since }
            })
            .collect();
        self.pictures.update(cx, |pictures, cx| pictures.show(shows, cx));
    }
}

impl Render for Corner {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
        if Rect::at([0., 0.], self.room) != Rect::at([0., 0.], [width, height]) {
            self.room = [width, height];
            // In a window of another size a chat finds its place and its height again.
            self.chats.iter_mut().for_each(|chat| chat.from = None);
        }
        self.stand(cx);
        self.sync_cards(window, cx);
        let chats = self.place_chats(self.chat_width(cx));
        self.show_pictures(cx);
        let mut root = div().absolute().top_0().left_0().size_full();
        for (index, one) in self.standing.iter().enumerate() {
            root = root.child(self.render_standing(index, one, cx));
        }
        root = root.children(self.render_bubbles(&chats, cx));
        let mut order: Vec<&OpenChat> = self.chats.iter().collect();
        order.sort_by_key(|chat| chat.front);
        for (layer, chat) in order.into_iter().enumerate() {
            let one = self.standing.iter().find(|one| one.row.id == chat.id);
            let at = chats.iter().find(|(id, _)| *id == chat.id).map(|(_, at)| *at);
            if let (Some(one), Some(at)) = (one, at) {
                root = root.child(self.render_chat(&one.row, chat, at, layer, cx));
            }
        }
        let menu = self.menu.as_ref().and_then(|menu| {
            let one = self.standing.iter().find(|one| one.row.id == menu.id)?;
            Some(Self::render_menu(&one.row, menu, cx))
        });
        root.children(menu).children(self.render_carrying(cx)).children(self.render_resizing(cx))
    }
}

thread_local! {
    /// The panes of the window being drawn, noted as each is laid out.
    static PANES: RefCell<Vec<Pane>> = const { RefCell::new(Vec::new()) };
}

/// A pane as it's laid out: where, whether it has the keyboard, and the lines round the cursor then.
struct Pane {
    at: Rect,
    typing: bool,
    lines: Option<Rect>,
}

fn rect(bounds: Bounds<Pixels>) -> Rect {
    Rect::at(
        [f32::from(bounds.origin.x), f32::from(bounds.origin.y)],
        [f32::from(bounds.size.width), f32::from(bounds.size.height)],
    )
}

/// Laid in a pane, over its terminal: notes where it is, whether you type in it and where in the
/// `terminal`, for [`watch_area`], which is laid after them all.
pub fn watch_pane(typing: bool, terminal: Option<Entity<TerminalView>>) -> impl IntoElement {
    let note = move |bounds, cx: &App| {
        let lines = terminal.and_then(|terminal| terminal.read(cx).cursor_lines(ROUND_CURSOR)).map(rect);
        PANES.with_borrow_mut(|panes| panes.push(Pane { at: rect(bounds), typing, lines }));
    };
    gpui_kit::canvas(move |bounds, _, cx| note(bounds, cx), |_, (), _, _| {}).absolute().top_0().left_0().size_full()
}

/// Follows where the panes are, for the assistants' places: laid over them, it tells the corner when
/// they've moved or changed size, the keyboard is in another, or the cursor came to a bubble or left it.
pub fn watch_area(corner: Entity<Corner>) -> impl IntoElement {
    gpui_kit::canvas(
        move |bounds, window, cx| {
            let area = rect(bounds);
            let panes = PANES.with_borrow_mut(std::mem::take);
            let typed_in = panes.iter().find(|pane| pane.typing);
            let (typing, lines) = (typed_in.map(|pane| pane.at), typed_in.and_then(|pane| pane.lines));
            let foot = |pane: &Pane| Rect { top: pane.at.bottom() - FOOT, height: FOOT, ..pane.at };
            let feet: Vec<Rect> = panes.iter().map(foot).collect();
            corner.update(cx, |corner, cx| {
                let cursor_moved = std::mem::replace(&mut corner.lines, lines) != lines;
                let moved = corner.area != Some(area) || corner.feet != feet || corner.typing != typing;
                // The cursor goes to another line all the time: only a bubble that moves for it is drawn again.
                let Placed { speaks, taken, at } = &corner.placed;
                if moved || (cursor_moved && corner.place_bubbles(speaks, taken) != *at) {
                    corner.area = Some(area);
                    corner.feet = feet;
                    corner.typing = typing;
                    // This frame is being drawn: the next one has them in their places.
                    cx.on_next_frame(window, |_, _, cx| cx.notify());
                }
            });
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
