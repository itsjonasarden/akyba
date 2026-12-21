//! The assistant in the window's corner: the one you picked (or the first), standing at the
//! window's bottom right in its persona's picture for what it's doing now. It can be carried
//! anywhere in the window: picked up as the pointer leaves with it, carried while it moves, set
//! down where it's let go, and it stays there from then on, across launches. A click without
//! carrying it opens its menu: its conversation, the other assistants to stand there instead, its
//! place in Assistants, and the way back to the corner.

use std::time::Duration;

use akyba_core::assistants::persona;
use akyba_core::assistants::service::Row;
use akyba_design::{color, icon, radius, space};
use gpui_kit::{
    Anchor, App, AppContext as _, Context, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, ParentElement as _, Pixels, Point, Render, StatefulInteractiveElement as _, Styled as _,
    Subscription, Task, Window, anchored, deferred, div, img, point, prelude::FluentBuilder as _, px,
};

use super::sprites::{self, Picture};
use crate::chrome;
use crate::theme::{self, len};

/// How big an assistant stands, in points.
pub const STANDS: f32 = 112.;
/// How far the pointer moves with the button down before a press carries it, in points.
const CARRY_AFTER: f32 = 4.;
/// How long being picked up and set down take when their pictures aren't read yet.
const PICKUP: Duration = Duration::from_millis(420);
const LAND: Duration = Duration::from_millis(600);
/// How much of a pane's foot its message box takes, in either mode: a few lines of words, and the
/// agent's own line under them in a terminal. The assistant stands clear of it by default.
const FOOT: f32 = 96.; // off-scale: a message box's height, not a gap

/// A press on the assistant: where the pointer went down, where the assistant stood, and whether
/// it's being carried.
struct Press {
    from: Point<Pixels>,
    stood: [f32; 2],
    carried: bool,
}

/// Which of the carrying pictures shows, if any.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Carrying {
    No,
    Pickup,
    Drag,
    Land,
}

pub struct Corner {
    /// The assistant standing here, by its id; `None` for the first.
    shown: Option<String>,
    /// Where it was put down (its top left), or `None` for the corner.
    spot: Option<[f32; 2]>,
    press: Option<Press>,
    carrying: Carrying,
    /// Counts the pictures shown, so each starts from its first frame.
    take: u64,
    menu: bool,
    /// The window's size when it was last drawn, to keep the assistant inside it.
    room: [f32; 2],
    /// Where the panes were when they were last drawn (left, top, width, height): its home is in
    /// their bottom right.
    area: Option<[f32; 4]>,
    /// What turns one carrying picture into the next.
    next: Option<Task<()>>,
    _shown: Subscription,
}

impl Corner {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let settings = crate::settings::load();
        Self {
            shown: settings.assistant_shown,
            spot: settings.assistant_spot,
            press: None,
            carrying: Carrying::No,
            take: 0,
            menu: false,
            room: [0., 0.],
            area: None,
            next: None,
            _shown: cx.observe_global::<super::Shown>(|_, cx| cx.notify()),
        }
    }

    /// The assistant standing here: the one picked, else the first.
    fn row(&self, cx: &App) -> Option<Row> {
        let (rows, _) = super::shown(cx);
        rows.iter().find(|row| Some(&row.id) == self.shown.as_ref()).or_else(|| rows.first()).cloned()
    }

    /// Where it stands now, in points from the window's top left.
    fn place(&self) -> [f32; 2] {
        // In the panes' bottom right, 8 in from their edges and over the message box at a pane's
        // foot, so it hides neither that nor the status bar under them.
        let area = self.area.unwrap_or([0., 0., self.room[0], self.room[1]]);
        let home = persona::home(area, STANDS, [space::SPACE_3, FOOT + space::SPACE_3]);
        persona::place(self.spot, self.room, STANDS, home)
    }

    /// Shows `carrying`'s picture from its start, then `then` once it has played (`fallback` when
    /// its length isn't known yet).
    fn show(
        &mut self,
        carrying: Carrying,
        then: Option<(Carrying, Duration)>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.carrying = carrying;
        self.take += 1;
        self.next = None;
        if let Some((after, fallback)) = then {
            let length = self.row(cx).and_then(|row| {
                let picture = if carrying == Carrying::Pickup { Picture::Pickup } else { Picture::Land };
                sprites::length(&row.persona, picture, STANDS, window.scale_factor(), cx)
            });
            let wait = length.unwrap_or(fallback);
            self.next = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    // Still carried, or still landing: a new press may have come meanwhile.
                    if this.carrying == carrying {
                        this.carrying = after;
                        this.take += 1;
                        cx.notify();
                    }
                });
            }));
        }
        cx.notify();
    }

    fn pressed(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.press = Some(Press { from: event.position, stood: self.place(), carried: false });
        cx.stop_propagation();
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
        let [x, y] = press.stood;
        self.spot = Some(persona::place(Some([x + dx, y + dy]), self.room, STANDS, [0., 0.]));
        if picked_up {
            self.menu = false;
            self.show(Carrying::Pickup, Some((Carrying::Drag, PICKUP)), window, cx);
        }
        cx.notify();
    }

    /// The button came up: set down where it is, or a click, which opens its menu.
    fn released(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        if !press.carried {
            self.menu = !self.menu;
            cx.notify();
            return;
        }
        self.show(Carrying::Land, Some((Carrying::No, LAND)), window, cx);
        self.keep(cx);
    }

    /// Keeps which assistant stands here and where, for the next launch.
    fn keep(&self, cx: &App) {
        let (shown, spot) = (self.shown.clone(), self.spot);
        cx.background_spawn(async move {
            let mut settings = crate::settings::load();
            settings.assistant_shown = shown;
            settings.assistant_spot = spot;
            crate::settings::save(&settings);
        })
        .detach();
    }

    /// Its menu, over it: the assistants to stand here, its place in Assistants, and the corner.
    fn render_menu(&self, row: &Row, [x, y]: [f32; 2], window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let close: crate::shell::menu::Close = {
            let view = cx.weak_entity();
            std::rc::Rc::new(move |_, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.menu = false;
                    cx.notify();
                });
            })
        };
        let rows = super::shown(cx).0.to_vec();
        let line = |id: &'static str, icon_name: &'static str, words: &'static str| {
            chrome::menu_row(id, false)
                .text_color(theme::color(color::INK))
                .child(chrome::icon(icon_name, icon::MD, theme::color(color::INK_MUTED)))
                .child(chrome::row_words(div().flex_1()).child(words))
        };
        // Its conversation first: what a click on it is most often for.
        let talk = row.id.clone();
        let mut list = chrome::menu_list()
            .child(line("assistant-corner-talk", "message-square", "Open the conversation").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.menu = false;
                    super::window::open(Some(talk.clone()), window, cx);
                },
            )))
            .child(chrome::menu_separator())
            .child(chrome::menu_label("Assistants"));
        for (index, other) in rows.iter().enumerate() {
            let (picked, id) = (other.id == row.id, other.id.clone());
            list = list.child(
                // As the list in Assistants draws it: its portrait, its name, and its state.
                chrome::menu_row(("assistant-corner-pick", index), picked)
                    .child(super::window::portrait(&other.persona, super::window::LINE_PORTRAIT, window, cx))
                    .child(
                        chrome::row_words(div().flex_1().min_w_0().truncate())
                            .text_color(chrome::row_name())
                            .child(other.name.clone()),
                    )
                    .children(super::window::line_state(other).map(chrome::state_mark))
                    .when(picked, |line| line.child(chrome::menu_check()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.shown = Some(id.clone());
                        this.menu = false;
                        this.take += 1;
                        this.keep(cx);
                        cx.notify();
                    })),
            );
        }
        let open = row.id.clone();
        list = list.child(chrome::menu_separator()).child(
            line("assistant-corner-open", "external-link", "Show in Assistants").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.menu = false;
                    super::window::open_on(Some(open.clone()), super::window::Page::Settings, window, cx);
                },
            )),
        );
        if self.spot.is_some() {
            list = list.child(line("assistant-corner-home", "rotate-ccw", "Back to the corner").on_click(cx.listener(
                |this, _, _, cx| {
                    this.spot = None;
                    this.menu = false;
                    this.keep(cx);
                    cx.notify();
                },
            )));
        }
        let outside = close.clone();
        let card = chrome::floating(div())
            .id("assistant-corner-menu")
            .flex()
            .flex_col()
            .min_w(px(240.)) // off-scale: a menu's least width, as every menu's
            .rounded(theme::corner(radius::RADIUS_MD))
            .occlude()
            .on_mouse_down_out(move |_, window, cx| outside(window, cx))
            .child(crate::shell::menu::mark_open(&close))
            .child(list);
        // Over the assistant, 4 clear of it, on the side of it the window has room on.
        let right_half = x + STANDS / 2. > self.room[0] / 2.;
        let (at, anchor) = if right_half {
            (point(px(x + STANDS), px(y - space::SPACE_1)), Anchor::BottomRight)
        } else {
            (point(px(x), px(y - space::SPACE_1)), Anchor::BottomLeft)
        };
        deferred(anchored().position(at).anchor(anchor).snap_to_window_with_margin(len(space::SPACE_3)).child(card))
            .with_priority(crate::shell::menu::MENU_LAYER)
    }
}

impl Render for Corner {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        self.room = [f32::from(size.width), f32::from(size.height)];
        let root = div().absolute().top_0().left_0().size_full();
        let Some(row) = self.row(cx) else { return root };
        let scale = window.scale_factor();
        // The carrying pictures are read before they're needed, so a press shows them at once.
        for picture in [Picture::Pickup, Picture::Drag, Picture::Land] {
            let _ = sprites::picture(&row.persona, picture, STANDS, scale, cx);
        }
        let picture = match self.carrying {
            Carrying::No => Picture::Mood(row.mood),
            Carrying::Pickup => Picture::Pickup,
            Carrying::Drag => Picture::Drag,
            Carrying::Land => Picture::Land,
        };
        let image = sprites::picture(&row.persona, picture, STANDS, scale, cx);
        let [x, y] = self.place();
        let carried = self.press.as_ref().is_some_and(|press| press.carried);
        let take = self.take;
        let assistant = div()
            .id("assistant-corner")
            .absolute()
            .left(px(x))
            .top(px(y))
            .size(px(STANDS))
            .cursor(if carried { gpui_kit::CursorStyle::ClosedHand } else { gpui_kit::CursorStyle::OpenHand })
            .when_some(image, |assistant, image| {
                assistant.child(img(image).id(("assistant-picture", take)).size_full())
            })
            .when(self.press.is_none() && !self.menu, |assistant| {
                assistant.tooltip(chrome::tip_saying(row.name.clone()))
            })
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event, _, cx| this.pressed(event, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.released(window, cx)));
        root.when(self.press.is_some(), |root| {
            // While the button is down the whole window follows the pointer, so a quick move that
            // leaves the assistant behind still carries it.
            root.child(
                div()
                    .id("assistant-carrying")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .occlude()
                    .cursor(if carried { gpui_kit::CursorStyle::ClosedHand } else { gpui_kit::CursorStyle::OpenHand })
                    .on_mouse_move(cx.listener(Self::moved))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, window, cx| this.released(window, cx))),
            )
        })
        .child(assistant)
        .when(self.menu, |root| root.child(self.render_menu(&row, [x, y], window, cx)))
    }
}

/// Follows where the panes are, for the assistant's home: drawn over them, it tells the corner when
/// they've moved or changed size.
pub fn watch_area(corner: gpui_kit::Entity<Corner>) -> impl IntoElement {
    gpui_kit::canvas(
        move |bounds, _, cx| {
            let area = [
                f32::from(bounds.origin.x),
                f32::from(bounds.origin.y),
                f32::from(bounds.size.width),
                f32::from(bounds.size.height),
            ];
            corner.update(cx, |corner, cx| {
                if corner.area != Some(area) {
                    corner.area = Some(area);
                    cx.notify();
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
