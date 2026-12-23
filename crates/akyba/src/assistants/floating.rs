//! The assistants you put on your Mac (Where: On my Mac): each stands over every app, on every
//! Space, also while Akyba has no window open, and does there what it does in Akyba's corner: what it
//! has for you shows in its reply card, a click opens its chat, a right click its menu.
//!
//! As desktop companions and overlays on the Mac are made: each window is exactly the size of what
//! it shows, so nothing needs to let the pointer through. The assistant stands in a small window of
//! its own; its card or chat, and its menu, are windows of their own shown only while open and
//! attached to it as child windows, so macOS moves them with it and keeps them in front of it
//! together. All are panels with no frame or shadow that never bring Akyba forward; only a click into
//! a message box gives its window the keyboard. A press on the assistant is followed by Akyba
//! itself until the button comes up: past three points its window follows the pointer, across displays;
//! less is a click. It stays where it was put
//! down on each display, across launches. Where it and its card go is decided in
//! `akyba_core::assistants::desk`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use akyba_core::agents::state::AgentState;
use akyba_core::assistants::desk::{self, Release};
use akyba_core::assistants::on_screen::{self as rules, Stack, Stage};
use akyba_core::assistants::persona;
use akyba_core::assistants::places::Rect;
use akyba_core::assistants::service::Row;
use akyba_core::assistants::sounds::Sound;
use akyba_design::{size, space};
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Bounds, ClickEvent, Context, Entity, Global,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels, PlatformDisplay,
    Render, StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowId, WindowKind, WindowOptions, div, point, px,
};

use super::chat::{self, CHAT, ChatActions};
use super::conversation::Conversation;
use super::corner::{ReplyCard, STANDS};
use super::pictures::{Pictures, Shows};
use super::sprites::{self, Picture};
use crate::chrome;
use crate::theme::len;

/// How often a card's time is counted.
const TICK: Duration = Duration::from_millis(250);
/// How long being picked up and set down take when their pictures aren't read yet.
const PICKUP: Duration = Duration::from_millis(420);
const LAND: Duration = Duration::from_millis(600);
/// How far from the display's edges one first stands.
const MARGIN: f32 = space::SPACE_5;

/// The windows open, by their assistants' ids, and what's asked of those not open yet.
#[derive(Default)]
struct Floats {
    windows: HashMap<String, (AnyWindowHandle, WeakEntity<Floating>)>,
    opening: HashSet<String>,
    /// Whose chat a notification's click asked for before its window was open.
    chat_for: HashSet<String>,
    /// The windows of what they show beside them, which are no windows of Akyba's either.
    beside: HashSet<WindowId>,
}

impl Global for Floats {}

/// Opens and closes the windows as the assistants and your choices change. A run that shows
/// nothing opens none.
pub fn start(cx: &mut App) {
    if crate::spike::is_hidden() {
        return;
    }
    cx.set_global(Floats::default());
    super::drag_debug::watch_mouse();
    cx.observe_global::<super::Shown>(sync).detach();
    cx.observe_global::<super::on_screen::Choices>(sync).detach();
}

/// Whether `window` is one of the assistants' on the Mac (one standing, or what one shows beside
/// it), not one of Akyba's own.
pub fn is_floating(window: WindowId, cx: &App) -> bool {
    cx.try_global::<Floats>().is_some_and(|floats| {
        floats.beside.contains(&window) || floats.windows.values().any(|(handle, _)| handle.window_id() == window)
    })
}

/// Opens the chat of an assistant that's on the Mac, for a click on its notification; false for one
/// that stands in Akyba.
pub fn open_chat(id: &str, cx: &mut App) -> bool {
    if super::on_screen::of(id, cx).stage != Stage::OnMyMac || cx.try_global::<Floats>().is_none() {
        return false;
    }
    let open = cx.global::<Floats>().windows.get(id).cloned();
    if let Some((_, view)) = open {
        let _ = view.update(cx, Floating::open_chat);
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
        // Its card's and menu's windows are its children, and close with it.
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

/// A panel over every app with no frame, the size of `at` on `display`.
fn panel(at: Rect, display: &Rc<dyn PlatformDisplay>) -> WindowOptions {
    WindowOptions {
        titlebar: None,
        kind: WindowKind::Overlay,
        focus: false,
        show: true,
        is_movable: true,
        is_resizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        display_id: Some(display.id()),
        window_bounds: Some(WindowBounds::Windowed(bounds(at))),
        ..WindowOptions::default()
    }
}

/// Opens an assistant's window, exactly its size, on the display it was last on, where it was put
/// down there.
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
    let options = panel(Rect::at(at, [STANDS, STANDS]), &display);
    let id = row.id.clone();
    let floats = cx.global_mut::<Floats>();
    floats.opening.insert(id.clone());
    let chat = floats.chat_for.remove(&id);
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| Floating::new(row.id, at, key, visible, chat, window, cx))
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

/// Makes `child` a child window of `parent` (AppKit's `addChildWindow:ordered:`, above it): macOS
/// moves it with its parent, also while it's carried, and orders them together.
#[expect(
    unsafe_code,
    reason = "GPUI has no child windows: AppKit's own call, on the main thread, with both windows open"
)]
fn attach(parent: AnyWindowHandle, child: AnyWindowHandle, cx: &mut App) {
    let (Some(parent), Some(child)) = (ns_window(parent, cx), ns_window(child, cx)) else { return };
    // SAFETY: both are windows GPUI keeps open, read just now on the main thread; NSWindowAbove is 1.
    unsafe {
        let _: () = objc2::msg_send![parent, addChildWindow: child, ordered: 1_isize];
    }
    debug("a window beside it is attached to it");
}

/// A GPUI window's `NSWindow`, through its view's AppKit handle.
#[expect(unsafe_code, reason = "a view's `window`, on the main thread, of a view GPUI keeps open")]
fn ns_window(handle: AnyWindowHandle, cx: &mut App) -> Option<*mut objc2::runtime::AnyObject> {
    use objc2::runtime::AnyObject;
    use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
    let view = handle
        .update(cx, |_, window, _| match window.window_handle().map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::AppKit(appkit)) => Some(appkit.ns_view.as_ptr().cast::<AnyObject>()),
            _ => None,
        })
        .ok()
        .flatten()?;
    // SAFETY: `view` is the NSView GPUI draws the window in, alive while the window is open.
    let window: *mut AnyObject = unsafe { objc2::msg_send![view, window] };
    (!window.is_null()).then_some(window)
}

/// Hears a click anywhere but in `menu` (an `NSWindow`), in other apps too, as a popover does
/// (AppKit's event monitors, global and local), while it's kept; `clicked` is told of each.
struct Outside {
    monitors: Vec<objc2::rc::Retained<objc2::runtime::AnyObject>>,
}

impl Outside {
    #[expect(unsafe_code, reason = "AppKit's event monitors, on the main thread; removed when this is dropped")]
    fn watch(menu: *mut objc2::runtime::AnyObject, clicked: async_channel::Sender<()>) -> Self {
        use block2::RcBlock;
        use objc2::runtime::AnyObject;
        use objc2_app_kit::{NSEvent, NSEventMask};
        let mask = NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;
        let mut monitors = Vec::new();
        let elsewhere = clicked.clone();
        let global = RcBlock::new(move |_: std::ptr::NonNull<NSEvent>| {
            let _ = elsewhere.try_send(());
        });
        // AppKit keeps the block while the monitor is there; the monitor is removed on drop.
        if let Some(monitor) = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &global) {
            monitors.push(monitor);
        }
        let menu = menu as usize;
        let local = RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit hands over a live event, for the length of this call.
            let window: *mut AnyObject = unsafe { objc2::msg_send![event.as_ptr(), window] };
            if window as usize != menu {
                let _ = clicked.try_send(());
            }
            event.as_ptr()
        });
        // SAFETY: as above; the event is passed on unchanged.
        if let Some(monitor) = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &local) } {
            monitors.push(monitor);
        }
        Self { monitors }
    }
}

impl Drop for Outside {
    #[expect(unsafe_code, reason = "removing the monitors `watch` added, on the main thread")]
    fn drop(&mut self) {
        for monitor in self.monitors.drain(..) {
            // SAFETY: each was returned by AppKit when it was added, and is removed once.
            unsafe { objc2_app_kit::NSEvent::removeMonitor(&monitor) };
        }
    }
}

/// A press on the assistant, followed by Akyba: AppKit's mouse events for it go to [`Follow`] until the
/// button comes up, and what they come to to the task that hears them.
struct Press {
    _follow: Follow,
    _heard: Task<()>,
}

/// What following a press hears.
#[derive(Debug, Clone, Copy)]
enum Heard {
    /// The pointer went past `desk::LIFT`: it's carried from now on.
    Lifted,
    /// The button came up.
    Up(Release),
}

/// Follows a press on the assistant the standard AppKit way: a local monitor takes the button's drags
/// and its release, wherever the pointer goes, before anything else sees them. Past `desk::LIFT` the
/// panel's own origin follows the pointer (its card's and menu's windows are its children, and follow by
/// themselves); nothing else of Akyba's runs while it does. Removed when dropped.
struct Follow {
    monitor: Option<objc2::rc::Retained<objc2::runtime::AnyObject>>,
}

impl Follow {
    #[expect(
        unsafe_code,
        reason = "an AppKit event monitor and the panel's frame, on the main thread, while GPUI keeps the panel open"
    )]
    fn start(panel: *mut objc2::runtime::AnyObject, told: async_channel::Sender<Heard>) -> Self {
        use block2::RcBlock;
        use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
        use objc2_foundation::{NSPoint, NSRect};
        // SAFETY: the panel is open, read on the main thread.
        let frame: NSRect = unsafe { objc2::msg_send![panel, frame] };
        let pointer = NSEvent::mouseLocation();
        #[expect(clippy::cast_possible_truncation, reason = "points on a desktop, well within an f32")]
        let carry = std::cell::RefCell::new(desk::Carry::new(
            [pointer.x as f32, pointer.y as f32],
            [frame.origin.x as f32, frame.origin.y as f32],
        ));
        let done = std::cell::Cell::new(false);
        let panel = panel as usize;
        let block = RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit hands over a live event for the length of this call.
            let event = unsafe { event.as_ref() };
            let pass = std::ptr::from_ref(event).cast_mut();
            if done.get() {
                return pass;
            }
            if event.r#type() == NSEventType::LeftMouseUp {
                done.set(true);
                let _ = told.try_send(Heard::Up(carry.borrow().release()));
                return pass;
            }
            let pointer = NSEvent::mouseLocation();
            let mut carry = carry.borrow_mut();
            let was = carry.lifted();
            #[expect(clippy::cast_possible_truncation, reason = "points on a desktop, well within an f32")]
            if let Some([x, y]) = carry.follow([pointer.x as f32, pointer.y as f32]) {
                let to = NSPoint::new(f64::from(x), f64::from(y));
                // SAFETY: the panel stays open while it's pressed: its view holds this monitor.
                unsafe {
                    let _: () = objc2::msg_send![panel as *mut objc2::runtime::AnyObject, setFrameOrigin: to];
                }
                if !was {
                    let _ = told.try_send(Heard::Lifted);
                }
            }
            // Taken here: nothing else follows the press.
            std::ptr::null_mut()
        });
        let mask = NSEventMask::LeftMouseDragged | NSEventMask::LeftMouseUp;
        // SAFETY: the block passes events on unchanged or takes them; the monitor is removed on drop.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) };
        Self { monitor }
    }
}

impl Drop for Follow {
    #[expect(unsafe_code, reason = "removing the monitor `start` added, on the main thread")]
    fn drop(&mut self) {
        if let Some(monitor) = self.monitor.take() {
            // SAFETY: returned by AppKit when it was added, and removed once.
            unsafe { objc2_app_kit::NSEvent::removeMonitor(&monitor) };
        }
    }
}

/// For the person to send when something's wrong: see [`super::drag_debug`].
fn debug(what: impl std::fmt::Display) {
    super::drag_debug::note(what);
}

/// What's asked to show beside it that needs its window to be made in: a card, or its chat.
enum Pending {
    Card(Stack),
    Chat,
}

/// What shows in a window beside the assistant: its card or chat, or its menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Part {
    Card,
    Menu,
}

/// A window beside the assistant, and where it is on the display.
#[derive(Clone, Copy)]
struct Beside {
    window: Option<AnyWindowHandle>,
    at: Rect,
}

pub struct Floating {
    id: String,
    /// Where it stands on the display it's on (its top left), that display's id, and the part of it
    /// windows may use.
    at: [f32; 2],
    display: Option<String>,
    visible: Rect,
    card: Option<ReplyCard>,
    chat: Option<Entity<Conversation>>,
    pending: Option<Pending>,
    /// Its menu, and whether it was opened from its card or chat (hung from their ⋯) or by a right
    /// click on it.
    menu: Option<bool>,
    /// What was typed in its card or chat, since closed, not sent.
    typed: Option<String>,
    /// The windows beside it, by what they show; one being opened has no window yet.
    beside: HashMap<Part, Beside>,
    press: Option<Press>,
    /// While its menu's window is open: clicks anywhere else close it.
    outside: Option<(Outside, Task<()>)>,
    /// The carrying picture showing, and since when.
    carrying: Option<(Picture, Instant)>,
    carried_task: Option<Task<()>>,
    /// The message box was clicked and its window asked for the keyboard.
    keyboard: bool,
    /// The pointer is over it: if it napped, it's awake while it is.
    pointed: bool,
    pictures: Entity<Pictures>,
    _changed: [Subscription; 2],
    tasks: Vec<Task<()>>,
}

impl Floating {
    fn new(
        id: String,
        at: [f32; 2],
        display: Option<String>,
        visible: Rect,
        chat: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let changed = [
            cx.observe_global_in::<super::Shown>(window, |_, _, cx| cx.notify()),
            cx.observe_global_in::<super::on_screen::Choices>(window, |_, _, cx| cx.notify()),
        ];
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, Self::tick).is_err() {
                    break;
                }
            }
        });
        let mut floating = Self {
            id,
            at,
            display,
            visible,
            card: None,
            chat: None,
            pending: None,
            menu: None,
            typed: None,
            beside: HashMap::new(),
            press: None,
            outside: None,
            carrying: None,
            carried_task: None,
            keyboard: false,
            pointed: false,
            pictures: cx.new(|cx| Pictures::over_apps(window, cx)),
            _changed: changed,
            tasks: vec![tick],
        };
        let spiked = std::env::var("AKYBA_FLOAT_OPEN").ok().filter(|_| crate::spike::is_automated());
        if chat || spiked.as_deref() == Some("chat") {
            floating.open_chat(cx);
        }
        if spiked.as_deref() == Some("menu") {
            floating.menu = Some(false);
        }
        if let Some(shot) = spike_shot(&floating.id, window, cx) {
            floating.tasks.push(shot);
        }
        floating
    }

    /// Whether something of it is open, which keeps it standing whatever was chosen.
    fn holds_open(&self) -> bool {
        self.chat.is_some()
            || self.card.is_some()
            || self.pending.is_some()
            || self.menu.is_some()
            || self.press.is_some()
    }

    /// Counts its card's time, which goes by while it's let be.
    fn tick(&mut self, cx: &mut Context<Self>) {
        let Some(card) = &mut self.card else { return };
        let window = self.beside.get(&Part::Card).and_then(|beside| beside.window);
        let passed =
            window.and_then(|window| window.update(cx, |_, window, cx| card.passes(TICK, true, window, cx)).ok());
        if passed == Some(true) {
            self.close_card(false, cx);
        }
    }

    /// Where it stands, on the display its window is on, its window exactly there.
    fn place(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(display) = window.display(cx) else { return };
        let visible = rect(display.visible_bounds());
        let key = display_id(&display);
        if key != self.display {
            // Moved to another display by macOS, as when one is unplugged: where it was put down there.
            debug(format_args!("now on display {}", key.as_deref().unwrap_or("unknown")));
            let kept = super::on_screen::of(&self.id, cx).on_mac;
            let spot = key.as_ref().and_then(|key| kept.spots.get(key).copied());
            self.at = desk::spot(spot, visible, STANDS, MARGIN);
            self.display = key;
        }
        self.visible = visible;
        self.at = desk::spot(Some(desk::kept(self.at, visible)), visible, STANDS, 0.);
        let want = Rect::at(self.at, [STANDS, STANDS]);
        if differs(rect(window.bounds()), want) {
            window.defer(cx, move |window, _| window.set_bounds(bounds(want)));
        }
    }

    /// A press on the assistant: followed by Akyba until the button comes up, wherever the pointer goes.
    /// Past three points it's carried, its window with the pointer; less is a click.
    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        cx.stop_propagation();
        if self.press.take().is_some() {
            // The last press's release was never heard: a new one means it was let go.
            debug("a press that never ended is dropped");
        }
        debug(format_args!(
            "pressed at {:.0},{:.0} (first mouse {}, clicks {}); {}",
            f32::from(event.position.x),
            f32::from(event.position.y),
            event.first_mouse,
            event.click_count,
            super::drag_debug::panel(window),
        ));
        let Some(panel) = super::drag_debug::ns_window(window) else { return };
        let (told, heard) = async_channel::unbounded();
        let follow = Follow::start(panel, told);
        let heard = cx.spawn_in(window, async move |this, cx| {
            while let Ok(heard) = heard.recv().await {
                let up = matches!(heard, Heard::Up(_));
                let _ = this.update_in(cx, |this, window, cx| this.heard(heard, window, cx));
                if up {
                    break;
                }
            }
        });
        self.press = Some(Press { _follow: follow, _heard: heard });
        cx.notify();
    }

    /// What following a press heard: carried from now on, or the button up.
    fn heard(&mut self, heard: Heard, window: &mut Window, cx: &mut Context<Self>) {
        match heard {
            Heard::Lifted => {
                debug(format_args!("carried; {}", super::drag_debug::panel(window)));
                self.menu = None;
                self.carry(Picture::Pickup, Some(Picture::Drag), PICKUP, window, cx);
                super::sounds::play(&self.id, Sound::Pickup, cx);
            }
            Heard::Up(release) => {
                debug(format_args!("let go: {release:?}; {}", super::drag_debug::panel(window)));
                // Ends following it.
                self.press = None;
                match release {
                    Release::SetDown => self.put_down(rect(window.bounds()), window, cx),
                    Release::Click => self.clicked(cx),
                }
            }
        }
        cx.notify();
    }

    /// Sets it down where its window was dragged, on the display that's on, and keeps that.
    fn put_down(&mut self, now: Rect, window: &mut Window, cx: &mut Context<Self>) {
        let display = window.display(cx);
        let visible = display.as_ref().map_or(now, |display| rect(display.visible_bounds()));
        let key = display.as_ref().and_then(display_id);
        // Whole on the display, if it was let go half off it.
        self.at = desk::spot(Some(desk::kept([now.left, now.top], visible)), visible, STANDS, 0.);
        self.display.clone_from(&key);
        self.visible = visible;
        if let Some(key) = key {
            let spot = desk::kept(self.at, visible);
            super::on_screen::change(&self.id, |kept| kept.on_mac.put_down(&key, spot), cx);
        }
        if !matches!(self.carrying, Some((Picture::Land, _))) {
            self.carry(Picture::Land, None, LAND, window, cx);
            super::sounds::play(&self.id, Sound::Land, cx);
        }
        cx.defer(sync);
    }

    /// A click shows what's unread, opens its chat, or closes it.
    fn clicked(&mut self, cx: &mut Context<Self>) {
        let unread = super::has_said(&self.id, cx).unread_card();
        self.menu = None;
        if self.chat.is_some() {
            self.close_chat(cx);
        } else if self.card.is_some() || unread.is_empty() {
            self.open_chat(cx);
        } else {
            self.open_card(Stack::new(unread, true), cx);
            super::read(&self.id, cx);
        }
    }

    /// Keeps the card up to date with what the assistant has for you, and shows one for what it
    /// says now.
    fn sync_card(&mut self, cx: &mut Context<Self>) {
        if self.chat.is_some() || self.press.is_some() || self.pending.is_some() {
            return;
        }
        let (kept, said) = (super::on_screen::of(&self.id, cx), super::has_said(&self.id, cx));
        if let Some(card) = &mut self.card {
            if !card.sync(&kept, &said, cx) {
                self.close_card(false, cx);
            }
        } else if said.bubble(kept.put_away).is_some() {
            self.open_card(Stack::new(said.card(kept.put_away), false), cx);
        }
    }

    /// Asks for a card: it's made in its own window, once that's open.
    fn open_card(&mut self, stack: Stack, cx: &mut Context<Self>) {
        self.pending = Some(Pending::Card(stack));
        cx.notify();
    }

    /// Opens its chat, its card becoming it where there's one. It doesn't take the keyboard: a click
    /// into its message box does.
    pub(super) fn open_chat(&mut self, cx: &mut Context<Self>) {
        super::stir(&self.id, cx);
        if self.chat.is_none() {
            if let Some(card) = self.card.take() {
                card.conversation.update(cx, Conversation::open_up);
                self.chat = Some(card.conversation);
            } else {
                self.pending = Some(Pending::Chat);
            }
        }
        self.menu = None;
        cx.notify();
    }

    /// Makes what's asked for in its own window, `window`, where its message box takes the keyboard.
    fn realize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.pending.take() {
            Some(Pending::Card(stack)) => {
                let typed = self.typed.take();
                self.card = ReplyCard::new(&self.id, stack, typed, window, cx, |this: &mut Self, _, cx| {
                    this.open_chat(cx);
                });
            }
            Some(Pending::Chat) => {
                let Some(name) = super::shown(cx).0.iter().find(|row| row.id == self.id).map(|row| row.name.clone())
                else {
                    return;
                };
                let conversation = cx.new(|cx| Conversation::new(self.id.clone(), name, window, cx));
                if let Some(typed) = self.typed.take() {
                    conversation.update(cx, |conversation, cx| conversation.put_back(typed, window, cx));
                }
                self.chat = Some(conversation);
            }
            None => {}
        }
    }

    /// Puts the card away; `read` when you did (its ✕), not when its time ran out.
    fn close_card(&mut self, read: bool, cx: &mut Context<Self>) {
        let Some(card) = self.card.take() else { return };
        debug("its card closed");
        self.keep_typed(&card.conversation, cx);
        if self.menu == Some(true) {
            self.menu = None;
        }
        if read {
            super::read(&self.id, cx);
        }
        self.put_away(cx);
    }

    fn close_chat(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.chat.take() else { return };
        self.keep_typed(&chat, cx);
        if self.menu == Some(true) {
            self.menu = None;
        }
        self.put_away(cx);
    }

    /// Keeps what was typed in a card or chat that closes.
    fn keep_typed(&mut self, conversation: &Entity<Conversation>, cx: &mut Context<Self>) {
        let typed = conversation.read(cx).typed(cx);
        if !typed.trim().is_empty() {
            self.typed = Some(typed);
        }
        self.keyboard = false;
    }

    /// Puts away what it shows by itself, up to its newest message.
    fn put_away(&mut self, cx: &mut Context<Self>) {
        // It counts again from here before it naps.
        super::stir(&self.id, cx);
        let newest = super::has_said(&self.id, cx).newest;
        super::on_screen::change(&self.id, |kept| kept.put_away = kept.put_away.max(newest), cx);
        cx.defer(sync);
        cx.notify();
    }

    /// Asks for the keyboard once its message box, in `window`, was clicked, as a click into a text
    /// field anywhere does; nothing else ever does.
    fn ask_for_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let conversation = self.chat.as_ref().or(self.card.as_ref().map(|card| &card.conversation));
        let typing = conversation.is_some_and(|conversation| conversation.read(cx).holds_focus(window, cx));
        if typing && !self.keyboard {
            self.keyboard = true;
            debug("its message box takes the keyboard");
            window.defer(cx, |window, _| window.take_keyboard());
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

    /// What shows beside it now, and how big each is: its card or chat, and its menu.
    fn wanted(&self, row: &Row, cx: &App) -> Vec<(Part, [f32; 2])> {
        let width = super::on_screen::chat_width(cx).unwrap_or(CHAT[0]);
        let mut wanted = Vec::new();
        if self.chat.is_some() || matches!(self.pending, Some(Pending::Chat)) {
            wanted.push((Part::Card, [width, CHAT[1]]));
        } else if let Some(size) = self.card_size(width, cx) {
            wanted.push((Part::Card, size));
        }
        if self.menu.is_some() {
            wanted.push((Part::Menu, chat::menu_size(row, false, cx)));
        }
        wanted
    }

    /// How big its card is, or the one asked for: as tall as what it shows, up to a chat's height.
    fn card_size(&self, width: f32, cx: &App) -> Option<[f32; 2]> {
        let (words, steps) = match (&self.card, &self.pending) {
            (Some(card), _) => (card.words(cx)?, card.steps()),
            (None, Some(Pending::Card(stack))) => {
                let shown = if stack.oldest_first { stack.messages.first() } else { stack.messages.last() }?;
                let words = super::has_said(&self.id, cx).words.into_iter().find(|words| words.message == *shown)?;
                (words, stack.messages.len() > 1)
            }
            _ => return None,
        };
        Some(chat::measure(&words, steps, [width, CHAT[1]], cx))
    }

    /// Where each window beside it goes on the display: its card over it, or under it when there's no
    /// room above, along the display's nearer side; a menu hung from the card's ⋯, or where a card
    /// would go when it was opened on the assistant.
    fn places(&self, wanted: &[(Part, [f32; 2])]) -> Vec<(Part, Rect)> {
        let on_display = |size: [f32; 2]| {
            let layout = desk::lay_out(self.at, STANDS, Some(size), self.visible, space::SPACE_1);
            let card = layout.card.unwrap_or(layout.one);
            Rect { left: layout.window.left + card.left, top: layout.window.top + card.top, ..card }
        };
        let card = wanted.iter().find(|(part, _)| *part == Part::Card).map(|(_, size)| on_display(*size));
        wanted
            .iter()
            .map(|&(part, size)| match (part, card) {
                (Part::Card, _) | (Part::Menu, None) => (part, on_display(size)),
                (Part::Menu, Some(card)) => {
                    // Under the card's ⋯, kept on the display.
                    let left = (card.right() - space::SPACE_1 - size[0])
                        .clamp(self.visible.left, self.visible.right() - size[0]);
                    let top = (card.top + size::BAR).clamp(self.visible.top, self.visible.bottom() - size[1]);
                    (part, Rect { left, top, width: size[0], height: size[1] })
                }
            })
            .collect()
    }

    /// Opens, moves and closes the windows beside it to match what it shows. Outside this update,
    /// since each of them draws through it.
    fn sync_beside(&mut self, row: &Row, window: &Window, cx: &mut Context<Self>) {
        if self.press.is_some() {
            return;
        }
        let places = self.places(&self.wanted(row, cx));
        let parent = window.window_handle();
        let view = cx.weak_entity();
        for part in [Part::Card, Part::Menu] {
            let place = places.iter().find(|(shown, _)| *shown == part).map(|(_, at)| *at);
            match (self.beside.get(&part).copied(), place) {
                (Some(Beside { window: Some(open), .. }), None) => {
                    self.beside.remove(&part);
                    if part == Part::Menu {
                        self.outside = None;
                    }
                    debug(format_args!("its {part:?} window closes"));
                    cx.defer(move |cx| {
                        let _ = open.update(cx, |_, window, _| window.remove_window());
                    });
                }
                (Some(Beside { window: Some(open), at }), Some(place)) if differs(at, place) => {
                    self.beside.insert(part, Beside { window: Some(open), at: place });
                    cx.defer(move |cx| {
                        let _ = open.update(cx, |_, window, _| window.set_bounds(bounds(place)));
                    });
                }
                (None, Some(place)) => {
                    self.beside.insert(part, Beside { window: None, at: place });
                    debug(format_args!("its {part:?} window opens"));
                    let view = view.clone();
                    cx.defer(move |cx| open_beside(part, place, parent, view, cx));
                }
                _ => {}
            }
        }
    }

    /// The assistant's own square, its window's whole: dragged by a press, its card or chat by a
    /// click, its menu by a right click. Its picture is drawn over it ([`Pictures`]).
    fn render_one(&self, row: &Row, cx: &mut Context<Self>) -> AnyElement {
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
            .left_0()
            .top_0()
            .size(px(STANDS))
            .occlude()
            .children(dot)
            .cursor(gpui_kit::CursorStyle::OpenHand)
            .on_hover(cx.listener(move |this, over: &bool, window, cx| {
                if *over {
                    for picture in [Picture::Pickup, Picture::Drag, Picture::Land] {
                        sprites::prepare(&persona, picture, STANDS, window.scale_factor(), cx);
                    }
                }
                // Pointed at, it wakes if it napped; it counts again from when the pointer leaves.
                this.pointed = *over;
                super::stir(&this.id, cx);
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _: &MouseDownEvent, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.toggle_menu(false, cx);
                }),
            )
            .into_any_element()
    }

    /// Closes its menu at the next click anywhere outside its window `menu`.
    fn watch_outside(&mut self, menu: AnyWindowHandle, cx: &mut Context<Self>) {
        let Some(window) = ns_window(menu, cx) else { return };
        let (clicked, heard) = async_channel::unbounded();
        let outside = Outside::watch(window, clicked);
        let task = cx.spawn(async move |this, cx| {
            if heard.recv().await.is_ok() {
                let _ = this.update(cx, |this, cx| {
                    debug("a click outside its menu closes it");
                    this.menu = None;
                    this.outside = None;
                    cx.notify();
                });
            }
        });
        self.outside = Some((outside, task));
    }

    fn toggle_menu(&mut self, from_card: bool, cx: &mut Context<Self>) {
        self.menu = if self.menu.is_some() { None } else { Some(from_card) };
        if let Some(card) = &mut self.card {
            card.time = super::corner::Time::Stays;
        }
        cx.notify();
    }

    /// What a window beside it draws, the whole of `window`: its card or chat, or its menu.
    fn render_part(&mut self, part: Part, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(row) = super::shown(cx).0.iter().find(|row| row.id == self.id).cloned() else {
            return div().into_any_element();
        };
        let size = window.bounds().size;
        let at = Rect::at([0., 0.], [f32::from(size.width), f32::from(size.height)]);
        if part == Part::Menu {
            let puts_away: crate::shell::menu::Close = {
                let view = cx.weak_entity();
                Rc::new(move |_, cx| {
                    let _ = view.update(cx, |this, cx| this.close_card(true, cx));
                })
            };
            return chat::menu_card(&row, false, &Self::closes_menu(cx), &puts_away, cx).into_any_element();
        }
        self.realize(window, cx);
        self.ask_for_keyboard(window, cx);
        if let Some(chat) = &self.chat {
            let view = cx.weak_entity();
            let actions = ChatActions {
                menu_open: self.menu == Some(true),
                menu: Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_menu(true, cx))),
                close: Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.close_chat(cx))),
                escape: Box::new(move |_, cx| {
                    let _ = view.update(cx, Floating::close_chat);
                }),
                pressed: Box::new(|_, _, _| {}),
            };
            return chat::chat_card(&row, chat.clone(), at, actions).into_any_element();
        }
        let Some(card) = &self.card else { return div().into_any_element() };
        let Some(words) = card.words(cx) else { return div().into_any_element() };
        let actions = chat::BubbleActions {
            menu_open: self.menu == Some(true),
            menu: Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_menu(true, cx))),
            dismiss: Box::new(cx.listener(|this, _: &ClickEvent, _, cx| this.close_card(true, cx))),
            pointed: Box::new(cx.listener(|this, over: &bool, _, cx| {
                if let Some(card) = &mut this.card
                    && card.pointed(*over)
                {
                    super::read(&this.id, cx);
                }
            })),
        };
        chat::bubble(&row, &words, card.conversation.clone(), at, actions).into_any_element()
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
        let held = self.pointed || self.chat.is_some() || self.card.is_some() || self.menu.is_some();
        let mood = super::has_said(&row.id, cx).picture(persona::awake(row.mood, row.napping, held));
        let (picture, since) =
            self.carrying.map_or((Picture::Mood(mood), None), |(picture, since)| (picture, Some(since)));
        let shows = vec![Shows { persona: row.persona.clone(), picture, at: [0., 0.], since }];
        self.pictures.update(cx, |pictures, cx| pictures.show(shows, cx));
    }
}

/// Whether two places differ by half a point or more.
fn differs(a: Rect, b: Rect) -> bool {
    let off = |a: f32, b: f32| (a - b).abs() >= 0.5;
    off(a.left, b.left) || off(a.top, b.top) || off(a.width, b.width) || off(a.height, b.height)
}

/// Opens a window beside an assistant, `part` of what it shows at `place`, as a child of its window.
fn open_beside(part: Part, place: Rect, parent: AnyWindowHandle, floating: WeakEntity<Floating>, cx: &mut App) {
    let display = parent.update(cx, |_, window, cx| window.display(cx)).ok().flatten();
    let Some(display) = display.or_else(|| cx.primary_display()) else { return };
    let shown = floating.clone();
    let opened = gpui_kit::open_window(panel(place, &display), cx, move |window, cx| {
        cx.new(|cx| Part::view(part, shown, window, cx))
    });
    cx.spawn(async move |cx| {
        let opened = opened.await;
        cx.update(|cx| match opened {
            Ok((window, _)) => {
                if cx.has_global::<Floats>() {
                    cx.global_mut::<Floats>().beside.insert(window.window_id());
                }
                attach(parent, window, cx);
                let kept = floating.update(cx, |floating, cx| {
                    let Some(beside) = floating.beside.get_mut(&part).filter(|beside| beside.window.is_none()) else {
                        return false;
                    };
                    beside.window = Some(window);
                    if part == Part::Menu {
                        floating.watch_outside(window, cx);
                    }
                    cx.notify();
                    true
                });
                // Closed again while it opened.
                if !matches!(kept, Ok(true)) {
                    let _ = window.update(cx, |_, window, _| window.remove_window());
                }
            }
            Err(error) => eprintln!("Assistants: a window beside one on the Mac couldn't open: {error}"),
        });
    })
    .detach();
}

/// The view of a window beside an assistant: what its assistant shows there, drawn by it.
struct PartView {
    part: Part,
    floating: WeakEntity<Floating>,
    _changed: Option<Subscription>,
    _shot: Option<Task<()>>,
}

impl Part {
    fn view(part: Part, floating: WeakEntity<Floating>, window: &mut Window, cx: &mut Context<PartView>) -> PartView {
        let changed = floating.upgrade().map(|floating| cx.observe(&floating, |_, _, cx| cx.notify()));
        let name = format!(
            "{}-{}",
            floating.upgrade().map(|floating| floating.read(cx).id.clone()).unwrap_or_default(),
            if part == Part::Menu { "menu" } else { "card" }
        );
        PartView { part, floating, _changed: changed, _shot: spike_shot(&name, window, cx) }
    }
}

impl Render for PartView {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let part = self.part;
        let shown = self.floating.update(cx, |floating, cx| floating.render_part(part, window, cx));
        div().size_full().children(shown.ok())
    }
}

impl Render for Floating {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(row) = super::shown(cx).0.iter().find(|row| row.id == self.id).cloned() else {
            return div().into_any_element();
        };
        self.sync_card(cx);
        // While it's pressed the pointer may be carrying the window: nothing else moves it.
        if self.press.is_none() {
            self.place(window, cx);
        }
        self.sync_beside(&row, window, cx);
        self.show_picture(&row, cx);
        div().size_full().child(self.render_one(&row, cx)).child(self.pictures.clone()).into_any_element()
    }
}

/// For a spike (`AKYBA_FLOAT_SHOT=<prefix>`): a window as drawn, `AKYBA_FLOAT_SHOT_AFTER` seconds
/// after it opened (4 unless said), in `<prefix>-<name>.png`.
fn spike_shot<T: 'static>(name: &str, window: &Window, cx: &mut Context<T>) -> Option<Task<()>> {
    let prefix = std::env::var("AKYBA_FLOAT_SHOT").ok().filter(|_| crate::spike::is_automated())?;
    let after: u64 = std::env::var("AKYBA_FLOAT_SHOT_AFTER").ok().and_then(|after| after.parse().ok()).unwrap_or(4);
    let (path, handle) = (format!("{prefix}-{name}.png"), window.window_handle());
    Some(cx.spawn(async move |_, cx| {
        cx.background_executor().timer(Duration::from_secs(after)).await;
        let _ = cx.update(|cx| handle.update(cx, |_, window, cx| crate::spike::step_shot(&path, window, cx)));
    }))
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
