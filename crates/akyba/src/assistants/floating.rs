//! The assistants you put on your Mac (Where: On my Mac): each stands in a window of its own over
//! every app, on every Space, also while Akyba has no window open, and does there what it does in
//! Akyba's corner: what it has for you shows in its reply card, a click opens its chat, a right click
//! its menu. The window keeps room for the biggest of those beside the assistant, has no frame, is
//! transparent around them, and lets the pointer through everywhere else. It never brings Akyba forward or takes the
//! keyboard: only a click into its message box does. The assistant is dragged anywhere on any
//! display, the window with it, and stays where it was put down on each display, across launches.
//! Where it goes and what it catches is decided in `akyba_core::assistants::desk`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use akyba_core::agents::state::AgentState;
use akyba_core::assistants::desk::{self, Layout};
use akyba_core::assistants::on_screen::{self as rules, Stack, Stage};
use akyba_core::assistants::places::Rect;
use akyba_core::assistants::service::Row;
use akyba_design::{size, space};
use gpui_kit::{
    Anchor, AnyElement, AnyWindowHandle, App, AppContext as _, Bounds, ClickEvent, Context, Entity, Global,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement as _, Pixels,
    PlatformDisplay, Point, Render, StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity,
    Window, WindowBackgroundAppearance, WindowBounds, WindowId, WindowKind, WindowOptions, anchored, deferred, div,
    point, prelude::FluentBuilder as _, px,
};

use super::chat::{self, CHAT, ChatActions, MENU_WIDTH};
use super::conversation::Conversation;
use super::corner::{ReplyCard, STANDS};
use super::pictures::{Pictures, Shows};
use super::sprites::{self, Picture};
use crate::chrome;
use crate::theme::len;

/// How often the pointer's place is asked, to let it through or catch it, and the window's, to hear
/// that it was dragged.
const POLL: Duration = Duration::from_millis(40);
/// How many polls a card's time is counted in.
const TICK_POLLS: u32 = 6;
/// How far the pointer moves with the button down before a press drags the assistant, in points.
const CARRY_AFTER: f32 = 4.;
/// How often the window follows the pointer while it's dragged: a frame.
const DRAG_POLL: Duration = Duration::from_millis(16);
/// How long after it's let go the window's place is read, once its last move is done.
const SET_DOWN: Duration = Duration::from_millis(120);
/// How long being picked up and set down take when their pictures aren't read yet.
const PICKUP: Duration = Duration::from_millis(420);
const LAND: Duration = Duration::from_millis(600);
/// How far from the display's edges one first stands.
const MARGIN: f32 = space::SPACE_5;
/// The room a menu opened on the assistant gets: its width, and about its height.
const MENU: [f32; 2] = [MENU_WIDTH, 360.]; // off-scale: a menu of about ten lines

/// The windows open, by their assistants' ids, and what's asked of those not open yet.
#[derive(Default)]
struct Floats {
    windows: HashMap<String, (AnyWindowHandle, WeakEntity<Floating>)>,
    opening: HashSet<String>,
    /// Whose chat a notification's click asked for before its window was open.
    chat_for: HashSet<String>,
}

impl Global for Floats {}

/// Opens and closes the windows as the assistants and your choices change. A run that shows
/// nothing opens none.
pub fn start(cx: &mut App) {
    if crate::spike::is_hidden() {
        return;
    }
    cx.set_global(Floats::default());
    cx.observe_global::<super::Shown>(sync).detach();
    cx.observe_global::<super::on_screen::Choices>(sync).detach();
}

/// Whether `window` is one of the assistants' on the Mac, not one of Akyba's own.
pub fn is_floating(window: WindowId, cx: &App) -> bool {
    cx.try_global::<Floats>()
        .is_some_and(|floats| floats.windows.values().any(|(handle, _)| handle.window_id() == window))
}

/// Opens the chat of an assistant that's on the Mac, for a click on its notification; false for one
/// that stands in Akyba.
pub fn open_chat(id: &str, cx: &mut App) -> bool {
    if super::on_screen::of(id, cx).stage != Stage::OnMyMac || cx.try_global::<Floats>().is_none() {
        return false;
    }
    let open = cx.global::<Floats>().windows.get(id).cloned();
    if let Some((window, view)) = open {
        let _ = window.update(cx, |_, window, cx| {
            let _ = view.update(cx, |view, cx| view.open_chat(window, cx));
        });
    } else {
        cx.global_mut::<Floats>().chat_for.insert(id.to_owned());
        sync(cx);
    }
    true
}

/// Runs `act` in Akyba's window in front, brought forward, as what an assistant's menu opens in
/// Assistants does; with none open, in the window that opens for it.
pub fn in_akyba(cx: &mut App, act: impl FnOnce(&mut Window, &mut App) + 'static) {
    soon_in(cx, crate::workspace::front_window, act);
}

/// Runs `act` in the window `find` finds once the update that asked is over, brought forward; with
/// none, in a new window of Akyba's.
fn soon_in(cx: &mut App, find: fn(&App) -> Option<AnyWindowHandle>, act: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        if let Some(window) = find(cx) {
            cx.activate(true);
            run_in(window, cx, act);
        } else {
            in_new_window(cx, act);
        }
    });
}

/// Runs `act` in `window`, brought forward. Called from an update of that same window (a click in
/// its menu) it would do nothing, since a window can't be updated from inside itself: [`in_akyba`]
/// runs it once that update is over.
fn run_in(window: AnyWindowHandle, cx: &mut App, act: impl FnOnce(&mut Window, &mut App) + 'static) -> bool {
    window
        .update(cx, |_, window, cx| {
            window.activate_window();
            act(window, cx);
        })
        .is_ok()
}

/// With no window of Akyba's open, opens one and runs `act` in it once it's there.
fn in_new_window(cx: &mut App, act: impl FnOnce(&mut Window, &mut App) + 'static) {
    crate::open_main_window(crate::settings::startup_project(), cx);
    cx.activate(true);
    cx.spawn(async move |cx| {
        // The window opens once its task resolves: a few frames.
        for _ in 0..50 {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            if let Some(window) = cx.update(|cx| crate::workspace::front_window(cx)) {
                let _ = cx.update_window(window, |_, window, cx| act(window, cx));
                return;
            }
        }
    })
    .detach();
}

/// Opens the window of each assistant on the Mac that stands now, and closes the others'.
fn sync(cx: &mut App) {
    let Some(floats) = cx.try_global::<Floats>() else { return };
    let mut wanted = Vec::new();
    for row in super::shown(cx).0 {
        let kept = super::on_screen::of(&row.id, cx);
        if kept.stage != Stage::OnMyMac {
            continue;
        }
        let said = super::has_said(&row.id, cx);
        let view = floats.windows.get(&row.id).and_then(|(_, view)| view.upgrade());
        let open = floats.chat_for.contains(&row.id) || view.is_some_and(|view| view.read(cx).holds_open());
        if rules::stands(&kept, &said, row.working, open) {
            wanted.push(row.clone());
        }
    }
    let floats = cx.global_mut::<Floats>();
    let gone: Vec<AnyWindowHandle> = floats
        .windows
        .iter()
        .filter(|(id, _)| !wanted.iter().any(|row| row.id == **id))
        .map(|(_, (window, _))| *window)
        .collect();
    floats.windows.retain(|id, _| wanted.iter().any(|row| row.id == *id));
    let new: Vec<Row> = wanted
        .into_iter()
        .filter(|row| !floats.windows.contains_key(&row.id) && !floats.opening.contains(&row.id))
        .collect();
    for window in gone {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    }
    for row in new {
        open(row, cx);
    }
}

fn rect(bounds: Bounds<Pixels>) -> Rect {
    Rect::at(
        [f32::from(bounds.origin.x), f32::from(bounds.origin.y)],
        [f32::from(bounds.size.width), f32::from(bounds.size.height)],
    )
}

fn bounds(rect: Rect) -> Bounds<Pixels> {
    Bounds { origin: point(px(rect.left), px(rect.top)), size: gpui_kit::size(px(rect.width), px(rect.height)) }
}

fn display_id(display: &Rc<dyn PlatformDisplay>) -> Option<String> {
    display.uuid().ok().map(|uuid| uuid.to_string())
}

/// Opens an assistant's window on the display it was last on, where it was put down there.
fn open(row: Row, cx: &mut App) {
    let on_mac = super::on_screen::of(&row.id, cx).on_mac;
    let displays = cx.displays();
    let last = on_mac
        .display
        .as_ref()
        .and_then(|last| displays.iter().find(|display| display_id(display).as_ref() == Some(last)).cloned());
    let Some(display) = last.or_else(|| cx.primary_display()) else { return };
    let key = display_id(&display);
    let visible = rect(display.visible_bounds());
    let at = desk::spot(key.as_ref().and_then(|key| on_mac.spots.get(key).copied()), visible, STANDS, MARGIN);
    let layout = desk::lay_out(at, STANDS, Some(room(cx)), visible, space::SPACE_1).holding(None);
    let options = WindowOptions {
        titlebar: None,
        kind: WindowKind::Overlay,
        focus: false,
        show: true,
        is_movable: true,
        is_resizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        display_id: Some(display.id()),
        window_bounds: Some(WindowBounds::Windowed(bounds(layout.window))),
        ..WindowOptions::default()
    };
    let id = row.id.clone();
    let floats = cx.global_mut::<Floats>();
    floats.opening.insert(id.clone());
    let chat = floats.chat_for.remove(&id);
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| Floating::new(row.id, at, key, layout, chat, window, cx))
    });
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| {
            let floats = cx.global_mut::<Floats>();
            floats.opening.remove(&id);
            match opened {
                Ok((window, view)) => {
                    floats.windows.insert(id, (window, view.downgrade()));
                }
                Err(error) => eprintln!("Assistants: a window on the Mac couldn't open: {error}"),
            }
            // What was chosen while it opened.
            sync(cx);
        });
    })
    .detach();
}

/// A press on the assistant: where the pointer went down, and since when it's being dragged.
struct Press {
    from: Point<Pixels>,
    dragged: Option<Instant>,
}

/// A drag: where the pointer and the window were on the desktop when it started, and where the
/// window was last sent.
struct Drag {
    pointer: Point<Pixels>,
    origin: Point<Pixels>,
    sent: Point<Pixels>,
}

/// The room an assistant's window keeps for what it shows, whether it shows it or not: the biggest
/// of its chat, its menu and its card, so the window never changes as they open and close.
fn room(cx: &App) -> [f32; 2] {
    let width = super::on_screen::chat_width(cx).unwrap_or(CHAT[0]);
    [width, CHAT[1].max(MENU[1])]
}

pub struct Floating {
    id: String,
    /// Where it stands on the display it's on (its top left), and that display's id.
    at: [f32; 2],
    display: Option<String>,
    layout: Layout,
    card: Option<ReplyCard>,
    chat: Option<Entity<Conversation>>,
    /// Its menu, and whether it was opened from the chat.
    menu: Option<bool>,
    /// What was typed in its card or chat, since closed, not sent.
    typed: Option<String>,
    /// Whether the window lets the pointer through, as last set.
    through: Option<bool>,
    press: Option<Press>,
    drag: Option<Drag>,
    setting_down: bool,
    /// The carrying picture showing, and since when.
    carrying: Option<(Picture, Instant)>,
    carried_task: Option<Task<()>>,
    /// The message box was clicked and the window asked for the keyboard.
    keyboard: bool,
    polls: u32,
    pictures: Entity<Pictures>,
    _changed: [Subscription; 3],
    _poll: Task<()>,
}

impl Floating {
    fn new(
        id: String,
        at: [f32; 2],
        display: Option<String>,
        layout: Layout,
        chat: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let changed = [
            cx.observe_global_in::<super::Shown>(window, |_, _, cx| cx.notify()),
            cx.observe_global_in::<super::on_screen::Choices>(window, |_, _, cx| cx.notify()),
            // Clicked away, the keyboard goes back: the next click into the message box asks again.
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if !window.is_window_active() && std::mem::take(&mut this.keyboard) {
                    window.blur(cx);
                }
            }),
        ];
        let poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                let dragged = this.update(cx, |this, _| this.drag.is_some()).unwrap_or(false);
                cx.background_executor().timer(if dragged { DRAG_POLL } else { POLL }).await;
                if this.update_in(cx, Self::poll).is_err() {
                    break;
                }
            }
        });
        let mut floating = Self {
            id,
            at,
            display,
            layout,
            card: None,
            chat: None,
            menu: None,
            typed: None,
            through: None,
            press: None,
            drag: None,
            setting_down: false,
            carrying: None,
            carried_task: None,
            keyboard: false,
            polls: 0,
            pictures: cx.new(|cx| Pictures::over_apps(window, cx)),
            _changed: changed,
            _poll: poll,
        };
        let spiked = std::env::var("AKYBA_FLOAT_OPEN").ok().filter(|_| crate::spike::is_automated());
        if chat || spiked.as_deref() == Some("chat") {
            floating.open_chat(window, cx);
        }
        if spiked.as_deref() == Some("menu") {
            floating.menu = Some(false);
        }
        floating
    }

    /// Whether something of it is open, which keeps it standing whatever was chosen.
    fn holds_open(&self) -> bool {
        self.chat.is_some() || self.card.is_some() || self.menu.is_some() || self.press.is_some() || self.dragged()
    }

    /// Whether it's dragged, or let go and not set down yet: the window is where the pointer took
    /// it, and nothing lays it out again meanwhile.
    fn dragged(&self) -> bool {
        self.drag.is_some() || self.setting_down
    }

    /// Asks the system where the pointer is, to let it through or catch it, and where the window
    /// is, to hear that it was dragged; counts the card's time.
    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.polls += 1;
        let pointer = window.pointer_now();
        let through = self.press.is_none() && !self.layout.catches([f32::from(pointer.x), f32::from(pointer.y)]);
        if self.through != Some(through) {
            self.through = Some(through);
            window.set_mouse_passthrough(through);
        }
        self.follow_drag(window, cx);
        if self.polls.is_multiple_of(TICK_POLLS)
            && let Some(card) = &mut self.card
            && card.passes(POLL * TICK_POLLS, true, window, cx)
        {
            self.close_card(false, window, cx);
        }
        self.spike_shot(window, cx);
    }

    /// While it's dragged the window follows the pointer across the desktop, any display, until the
    /// button comes up, wherever the pointer is then.
    fn follow_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.drag else { return };
        let pointer = window.pointer_on_desktop();
        let to = point(drag.origin.x + (pointer.x - drag.pointer.x), drag.origin.y + (pointer.y - drag.pointer.y));
        if to != drag.sent {
            drag.sent = to;
            window.set_origin_on_desktop(to);
        }
        if !window.left_button_down() {
            self.let_go(window, cx);
        }
    }

    /// Let go: once its last move is done, it's set down where the window is.
    fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = None;
        self.press = None;
        self.setting_down = true;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SET_DOWN).await;
            let _ = this.update_in(cx, |this, window, cx| this.put_down(rect(window.bounds()), window, cx));
        })
        .detach();
    }

    /// Sets it down where the window was dragged, on the display that's on, and keeps that.
    fn put_down(&mut self, now: Rect, window: &mut Window, cx: &mut Context<Self>) {
        let display = window.display(cx);
        let visible = display.as_ref().map_or(now, |display| rect(display.visible_bounds()));
        let key = display.as_ref().and_then(display_id);
        let at = self.layout.stands_at([now.left, now.top]);
        // Whole on the display, if it was let go half off it.
        self.at = desk::spot(Some(desk::kept(at, visible)), visible, STANDS, 0.);
        self.display.clone_from(&key);
        self.setting_down = false;
        self.layout.window =
            Rect { left: self.at[0] - self.layout.one.left, top: self.at[1] - self.layout.one.top, ..now };
        if let Some(key) = key {
            let spot = desk::kept(self.at, visible);
            super::on_screen::change(&self.id, |kept| kept.on_mac.put_down(&key, spot), cx);
        }
        self.land(window, cx);
    }

    fn land(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.carry(Picture::Land, None, LAND, window, cx);
        cx.defer(sync);
    }

    /// Where it stands and what it shows, on the display the window is on. The window keeps room for
    /// the biggest of what it shows ([`room`]) whether it shows it or not, so a card opening or
    /// closing is drawn in the same window and nothing moves on screen.
    fn lay_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(display) = window.display(cx) else { return };
        let visible = rect(display.visible_bounds());
        let key = display_id(&display);
        if key != self.display {
            // Moved to another display by macOS, as when one is unplugged: where it was put down there.
            let kept = super::on_screen::of(&self.id, cx).on_mac;
            let spot = key.as_ref().and_then(|key| kept.spots.get(key).copied());
            self.at = desk::spot(spot, visible, STANDS, MARGIN);
            self.display = key;
        }
        self.at = desk::spot(Some(desk::kept(self.at, visible)), visible, STANDS, 0.);
        let room = desk::lay_out(self.at, STANDS, Some(room(cx)), visible, space::SPACE_1);
        let layout = room.holding(self.card_size(cx));
        let now = rect(window.bounds());
        let off = |a: f32, b: f32| (a - b).abs() >= 0.5;
        let differs = off(now.left, layout.window.left)
            || off(now.top, layout.window.top)
            || off(now.width, layout.window.width)
            || off(now.height, layout.window.height);
        self.layout = layout;
        if differs {
            // Outside this frame: moving the window draws it again.
            let to = bounds(layout.window);
            window.defer(cx, move |window, _| window.set_bounds(to));
        }
    }

    /// How big what it shows is: its menu, its chat or its card, inside its room.
    fn card_size(&self, cx: &App) -> Option<[f32; 2]> {
        let [width, height] = room(cx);
        if self.chat.is_some() {
            return Some([width, CHAT[1]]);
        }
        if self.menu.is_some() {
            return Some(MENU);
        }
        let card = self.card.as_ref()?;
        let words = card.words(cx)?;
        Some(chat::measure(&words, card.steps(), [width, height], cx))
    }

    /// Keeps the card up to date with what the assistant has for you, and shows one for what it
    /// says now.
    fn sync_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat.is_some() || self.dragged() {
            return;
        }
        let (kept, said) = (super::on_screen::of(&self.id, cx), super::has_said(&self.id, cx));
        if let Some(card) = &mut self.card {
            if !card.sync(&kept, &said, cx) {
                self.close_card(false, window, cx);
            }
        } else if said.bubble(kept.put_away).is_some() {
            self.open_card(Stack::new(said.card(kept.put_away), false), window, cx);
        }
    }

    fn open_card(&mut self, stack: Stack, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed.take();
        self.card = ReplyCard::new(&self.id, stack, typed, window, cx, |this: &mut Self, window, cx| {
            this.open_chat(window, cx);
        });
        cx.notify();
    }

    /// Puts the card away; `read` when you did (its ✕), not when its time ran out.
    fn close_card(&mut self, read: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.card.take() else { return };
        self.keep_typed(&card.conversation, window, cx);
        if read {
            super::read(&self.id, cx);
        }
        self.put_away(cx);
    }

    /// Opens its chat, its card becoming it where there's one. It doesn't take the keyboard: a click
    /// into its message box does.
    fn open_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat.is_none() {
            let conversation = if let Some(card) = self.card.take() {
                card.conversation.update(cx, Conversation::open_up);
                card.conversation
            } else {
                let Some(name) = super::shown(cx).0.iter().find(|row| row.id == self.id).map(|row| row.name.clone())
                else {
                    return;
                };
                let conversation = cx.new(|cx| Conversation::new(self.id.clone(), name, window, cx));
                if let Some(typed) = self.typed.take() {
                    conversation.update(cx, |conversation, cx| conversation.put_back(typed, window, cx));
                }
                conversation
            };
            self.chat = Some(conversation);
        }
        self.menu = None;
        cx.notify();
    }

    fn close_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.take() else { return };
        self.keep_typed(&chat, window, cx);
        if self.menu == Some(true) {
            self.menu = None;
        }
        self.put_away(cx);
    }

    /// Keeps what was typed in a card or chat that closes, and lets go of the keyboard it had.
    fn keep_typed(&mut self, conversation: &Entity<Conversation>, window: &mut Window, cx: &mut Context<Self>) {
        let conversation = conversation.read(cx);
        let typed = conversation.typed(cx);
        if !typed.trim().is_empty() {
            self.typed = Some(typed);
        }
        if conversation.holds_focus(window, cx) {
            window.blur(cx);
        }
    }

    /// Puts away what it shows by itself, up to its newest message.
    fn put_away(&mut self, cx: &mut Context<Self>) {
        let newest = super::has_said(&self.id, cx).newest;
        super::on_screen::change(&self.id, |kept| kept.put_away = kept.put_away.max(newest), cx);
        cx.defer(sync);
        cx.notify();
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        cx.stop_propagation();
        self.press = Some(Press { from: event.position, dragged: None });
        cx.notify();
    }

    /// The pointer moved with the button down past a click: the window follows it from now on
    /// ([`Self::follow_drag`]), on any display, until the button comes up.
    fn moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            self.follow_drag(window, cx);
            return;
        }
        let Some(press) = &mut self.press else { return };
        let (dx, dy) = (f32::from(event.position.x - press.from.x), f32::from(event.position.y - press.from.y));
        if press.dragged.is_some() || dx.hypot(dy) < CARRY_AFTER {
            return;
        }
        press.dragged = Some(Instant::now());
        // From where the press was, so the assistant stays under the pointer as it was picked up.
        let (pointer, origin) = (window.pointer_on_desktop(), window.origin_on_desktop());
        let from = point(pointer.x - (event.position.x - press.from.x), pointer.y + (event.position.y - press.from.y));
        self.drag = Some(Drag { pointer: from, origin, sent: origin });
        self.menu = None;
        self.carry(Picture::Pickup, Some(Picture::Drag), PICKUP, window, cx);
        self.follow_drag(window, cx);
    }

    /// The button came up: a click, unless the assistant is being dragged. A click shows what's
    /// unread, opens its chat, or closes it.
    fn released(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.drag.is_some() {
            self.let_go(window, cx);
            return;
        }
        if self.setting_down {
            return;
        }
        if self.press.take().is_none() {
            return;
        }
        let unread = super::has_said(&self.id, cx).unread_card();
        if self.chat.is_some() {
            self.close_chat(window, cx);
        } else if self.card.is_some() || unread.is_empty() {
            self.open_chat(window, cx);
        } else {
            self.open_card(Stack::new(unread, true), window, cx);
            super::read(&self.id, cx);
        }
    }

    /// Shows one of the carrying pictures from its start, then `then` once it has played
    /// (`fallback` when its length isn't known yet), or its mood again.
    fn carry(
        &mut self,
        picture: Picture,
        then: Option<Picture>,
        fallback: Duration,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let persona = super::shown(cx).0.iter().find(|row| row.id == self.id).map(|row| row.persona.clone());
        let length = persona.and_then(|persona| sprites::length(&persona, picture, STANDS, window.scale_factor(), cx));
        let since = Instant::now();
        self.carrying = Some((picture, since));
        self.carried_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(length.unwrap_or(fallback)).await;
            let _ = this.update(cx, |this, cx| {
                if this.carrying.is_some_and(|(_, shown)| shown == since) {
                    this.carrying = then.map(|then| (then, Instant::now()));
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    /// Asks for the keyboard once its message box was clicked, as a click into a text field anywhere
    /// does; nothing else in it ever does.
    fn ask_for_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let conversation = self.chat.as_ref().or(self.card.as_ref().map(|card| &card.conversation));
        let typing = conversation.is_some_and(|conversation| conversation.read(cx).holds_focus(window, cx));
        if typing && !self.keyboard {
            self.keyboard = true;
            window.defer(cx, |window, _| window.take_keyboard());
        }
    }

    /// For a spike (`AKYBA_FLOAT_SHOT=<prefix>`): the window as drawn, after
    /// `AKYBA_FLOAT_SHOT_AFTER` seconds (4 unless said), in `<prefix>-<assistant>.png`.
    fn spike_shot(&self, window: &Window, cx: &mut Context<Self>) {
        let Some(prefix) = std::env::var("AKYBA_FLOAT_SHOT").ok().filter(|_| crate::spike::is_automated()) else {
            return;
        };
        let after: u32 = std::env::var("AKYBA_FLOAT_SHOT_AFTER").ok().and_then(|after| after.parse().ok()).unwrap_or(4);
        if self.polls != after * 25 {
            return;
        }
        let (path, handle) = (format!("{prefix}-{}.png", self.id), window.window_handle());
        // Drawn outside this view's update, which drawing the window updates again.
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| crate::spike::step_shot(&path, window, cx));
        });
    }

    /// The assistant's own square: dragged by a press, its card or chat by a click, its menu by a
    /// right click. Its picture is drawn over it ([`Pictures`]).
    fn render_one(&self, row: &Row, one: Rect, cx: &mut Context<Self>) -> AnyElement {
        let persona = row.persona.clone();
        let open = self.chat.is_some() || self.card.is_some();
        let said = super::has_said(&row.id, cx);
        let unread = said.unread();
        let dot = (unread > 0 && !open).then(|| {
            let state = if said.needs_you() { AgentState::NeedsYou } else { AgentState::YourTurn };
            chrome::pill(div())
                .absolute()
                // By the head of its picture, as in Akyba's corner.
                .top(px(STANDS * 0.18))
                .right(len(space::SPACE_3))
                .size(px(size::DOT_LARGE))
                .bg(chrome::state_color(state))
        });
        div()
            .id("floating-assistant")
            .absolute()
            .left(px(one.left))
            .top(px(one.top))
            .size(px(STANDS))
            .occlude()
            .children(dot)
            .cursor(gpui_kit::CursorStyle::OpenHand)
            .on_hover(move |over, window, cx| {
                if *over {
                    for picture in [Picture::Pickup, Picture::Drag, Picture::Land] {
                        sprites::prepare(&persona, picture, STANDS, window.scale_factor(), cx);
                    }
                }
            })
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.released(window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.menu = if this.menu.is_some() { None } else { Some(false) };
                    cx.notify();
                }),
            )
            .into_any_element()
    }

    /// What it shows beside it, at `at`: its chat, its menu or its card.
    fn render_beside(&self, row: &Row, at: Rect, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut shown = Vec::new();
        if let Some(chat) = &self.chat {
            let view = cx.weak_entity();
            let actions = ChatActions {
                menu_open: self.menu == Some(true),
                menu: Box::new(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.menu = if this.menu.is_some() { None } else { Some(true) };
                    cx.notify();
                })),
                close: Box::new(cx.listener(|this, _: &ClickEvent, window, cx| this.close_chat(window, cx))),
                escape: Box::new(move |window, cx| {
                    let _ = view.update(cx, |this, cx| this.close_chat(window, cx));
                }),
                pressed: Box::new(|_, _, _| {}),
            };
            shown.push(chat::chat_card(row, chat.clone(), at, actions).into_any_element());
            if self.menu == Some(true) {
                shown.push(Self::hung_menu(row, at, cx));
            }
        } else if self.menu == Some(false) || (self.menu.is_some() && self.card.is_none()) {
            // Over the assistant, or under it, on its side of the room.
            let over = at.bottom() <= self.layout.one.top;
            let right = at.right() <= self.layout.one.right() + 0.5 && at.left < self.layout.one.left;
            let menu = chat::menu_card(row, false, &Self::closes_menu(cx), cx);
            shown.push(
                div()
                    .absolute()
                    .left(px(at.left))
                    .top(px(at.top))
                    .w(px(at.width))
                    .h(px(at.height))
                    .flex()
                    .flex_col()
                    .when(over, gpui_kit::Styled::justify_end)
                    .when(right, gpui_kit::Styled::items_end)
                    .child(menu)
                    .into_any_element(),
            );
        } else if let Some(card) = &self.card
            && let Some(words) = card.words(cx)
        {
            let actions = chat::BubbleActions {
                menu_open: self.menu == Some(true),
                menu: Box::new(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.menu = if this.menu.is_some() { None } else { Some(true) };
                    cx.notify();
                })),
                dismiss: Box::new(cx.listener(|this, _: &ClickEvent, window, cx| this.close_card(true, window, cx))),
                pointed: Box::new(cx.listener(|this, over: &bool, _, cx| {
                    if let Some(card) = &mut this.card
                        && card.pointed(*over)
                    {
                        super::read(&this.id, cx);
                    }
                })),
            };
            shown.push(chat::bubble(row, &words, card.conversation.clone(), at, actions).into_any_element());
            if self.menu == Some(true) {
                shown.push(Self::hung_menu(row, at, cx));
            }
        }
        shown
    }

    /// The menu its card's or chat's ⋯ opens, hung under the ⋯.
    fn hung_menu(row: &Row, at: Rect, cx: &mut Context<Self>) -> AnyElement {
        let hangs = point(px(at.right() - space::SPACE_1), px(at.top + size::BAR));
        let menu = chat::menu_card(row, false, &Self::closes_menu(cx), cx);
        let hung = anchored().position(hangs).anchor(Anchor::TopRight).snap_to_window_with_margin(len(space::SPACE_1));
        deferred(hung.child(menu)).into_any_element()
    }

    fn closes_menu(cx: &mut Context<Self>) -> crate::shell::menu::Close {
        let view = cx.weak_entity();
        Rc::new(move |_, cx| {
            let _ = view.update(cx, |this, cx| {
                this.menu = None;
                cx.notify();
            });
        })
    }

    fn show_picture(&self, row: &Row, cx: &mut Context<Self>) {
        let mood = super::has_said(&row.id, cx).picture(row.mood);
        let (picture, since) =
            self.carrying.map_or((Picture::Mood(mood), None), |(picture, since)| (picture, Some(since)));
        let at = [self.layout.one.left, self.layout.one.top];
        let shows = vec![Shows { persona: row.persona.clone(), picture, at, since }];
        self.pictures.update(cx, |pictures, cx| pictures.show(shows, cx));
    }
}

impl Render for Floating {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(row) = super::shown(cx).0.iter().find(|row| row.id == self.id).cloned() else {
            return div().into_any_element();
        };
        self.sync_card(window, cx);
        // While it's dragged the system moves the window: nothing in it moves.
        if !self.dragged() {
            self.lay_out(window, cx);
        }
        self.ask_for_keyboard(window, cx);
        self.show_picture(&row, cx);
        let one = self.render_one(&row, self.layout.one, cx);
        let beside = self.layout.card.map(|at| self.render_beside(&row, at, cx)).unwrap_or_default();
        div()
            .id("floating")
            .size_full()
            .on_mouse_move(cx.listener(Self::moved))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.released(window, cx)))
            .child(one)
            .children(beside)
            .child(self.pictures.clone())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use gpui_kit::{Empty, TestAppContext, px, size};

    use super::*;

    thread_local! {
        static OPEN: Cell<Option<AnyWindowHandle>> = const { Cell::new(None) };
    }

    fn the_window(_: &App) -> Option<AnyWindowHandle> {
        OPEN.get()
    }

    /// What an assistant's menu opens in Akyba's window gets there, whether the menu was clicked in
    /// that window (a card or chat in Akyba) or in another (one on the Mac).
    #[test]
    fn a_menus_line_reaches_akybas_window_from_inside_it_and_from_another() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let akyba = app.open_window(size(px(800.), px(600.)), |window, cx| {
            let view = cx.new(|_| Empty);
            gpui_kit::base::Root::new(view, window, cx)
        });
        let other = app.open_window(size(px(200.), px(200.)), |window, cx| {
            let view = cx.new(|_| Empty);
            gpui_kit::base::Root::new(view, window, cx)
        });
        OPEN.set(Some(akyba.into()));
        let reached = Rc::new(Cell::new(0));
        for clicked in [AnyWindowHandle::from(akyba), other.into()] {
            let count = reached.clone();
            app.update(|cx| {
                let _ = clicked.update(cx, |_, _, cx| {
                    soon_in(cx, the_window, move |_, _| count.set(count.get() + 1));
                });
            });
            app.run_until_parked();
        }
        assert_eq!(reached.get(), 2, "from inside Akyba's window and from another");
    }
}
