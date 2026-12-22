//! What an assistant shows beside itself: its reply card, what it has for you whole with the message
//! box under it, and its chat, a small card with its conversation (the same view as in the Assistants window, with
//! every card's buttons) and the message box. Neither dims nor blocks the window: panes stay usable
//! beside them. Where they go and when they show is [`super::corner`]'s.

use akyba_core::assistants::on_screen::Stage;
use akyba_core::assistants::on_screen::{Kind, When, Words};
use akyba_core::assistants::places::Rect;
use akyba_core::assistants::service::Row;
use akyba_design::{color, icon, radius, size, space, text};
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Context, Div, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, ParentElement as _, Stateful, StatefulInteractiveElement as _, Styled as _, Window,
    anchored, deferred, div, point, prelude::FluentBuilder as _, px,
};

use super::conversation::Conversation;
use super::corner::{Corner, OpenChat, OpenMenu, ReplyCard};
use crate::chrome;
use crate::shell::menu::Close;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// How big a chat opens, and the least height it shrinks to beside its assistant in a small window.
pub const CHAT: [f32; 2] = [520., 420.]; // off-scale: a few sentences to a line, and a few messages
/// The narrowest a chat is dragged to.
pub const CHAT_NARROWEST: f32 = 340.; // off-scale: a phone's width of words
pub const CHAT_LEAST: f32 = 280.; // off-scale: a held reply and the message box
/// How big a reply card is: as wide as a chat (`wide`), as tall as what it shows up to `most`, where it
/// scrolls. Measured before it's laid out, from its words wrapped at its width: what it shows in
/// Markdown is about as tall. `more`: it has "2 more" over the message.
pub(super) fn measure(words: &Words, more: bool, [wide, most]: [f32; 2], cx: &App) -> [f32; 2] {
    let width = px(wide - 2. * space::SPACE_3);
    let lines: usize =
        words.lines.iter().map(|words| chrome::wrapped_lines(words, text::BODY, theme::text_weight(), width, cx)).sum();
    #[expect(clippy::cast_precision_loss, reason = "a message has a few hundred lines at most")]
    let (lines, gaps) = (lines as f32, words.lines.len().saturating_sub(1) as f32);
    let said = lines * text::BODY.line_height + gaps * space::SPACE_1;
    // A question card's bar over it and its answers under it, a panel's padding round what couldn't wait.
    let card = match words.kind {
        Kind::Held => size::BAR + 2. * space::SPACE_2 + 2. * chrome::CONTROL_HEIGHT + space::SPACE_1,
        Kind::Urgent => 3. * space::SPACE_3,
        Kind::Answer | Kind::News => 0.,
    };
    let head = if words.headed { chrome::CONTROL_HEIGHT + space::SPACE_2 } else { 0. };
    let said = said + head;
    let step = if more { text::META.line_height + space::SPACE_1 } else { 0. };
    let message_box = chrome::CONTROL_HEIGHT + 2. * space::SPACE_1;
    let high = size::BAR + step + said + card + space::SPACE_3 + space::SPACE_1 + message_box + space::SPACE_3;
    [wide, high.min(most.max(CHAT_LEAST))]
}

/// An assistant's name and its state's square, "paused" after it when so.
pub(super) fn name(row: &Row) -> gpui_kit::Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(len(space::SPACE_2))
        .children(super::window::line_state(row).map(chrome::state_mark))
        .child(
            chrome::row_words(chrome::name_with_tag(row.name.clone(), (!row.on).then(|| "paused".into())))
                .text_scale(text::LABEL)
                .text_color(theme::color(color::INK)),
        )
}

/// What an assistant has for you, whole, in its reply card under its portrait: whose it is shows
/// also when others' cards keep it from standing right by it. It never takes the keyboard: only a
/// click into its message box does. The ✕ (`dismiss`) puts it away, except a yes, which stays until
/// answered; `pointed` hears the pointer come and go.
pub(super) fn bubble(
    row: &Row,
    words: &Words,
    conversation: Entity<Conversation>,
    at: Rect,
    actions: BubbleActions,
) -> Stateful<Div> {
    let BubbleActions { menu_open, menu, dismiss, pointed } = actions;
    // A yes waits until it's answered: it has no ✕.
    let dismiss = (words.kind != Kind::Held).then(|| {
        let dismiss: Heard<ClickEvent> = Box::new(move |event, window, cx| {
            cx.stop_propagation();
            dismiss(event, window, cx);
        });
        ("Dismiss", dismiss)
    });
    let header = header(row, menu_open, menu, dismiss);
    chrome::floating(div())
        .id(gpui_kit::ElementId::Name(format!("assistant-bubble-{}", row.id).into()))
        .absolute()
        .left(px(at.left))
        .top(px(at.top))
        .w(px(at.width))
        .h(px(at.height))
        .occlude()
        .flex()
        .flex_col()
        .rounded(theme::corner(radius::RADIUS_MD))
        .on_hover(pointed)
        // The pane under the keyboard keeps it, unless the message box was clicked, which takes it.
        .on_mouse_down(MouseButton::Left, |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
        })
        .child(header)
        .child(div().flex_1().min_h_0().px(len(space::SPACE_3)).pb(len(space::SPACE_3)).child(conversation))
}

/// What hears an event of the pointer's.
pub(super) type Heard<E> = Box<dyn Fn(&E, &mut Window, &mut App)>;

/// What does something, when a key asks.
pub(super) type Act = Box<dyn Fn(&mut Window, &mut App)>;

/// The actions a reply card has, for whoever shows it: its header's, and the pointer coming and going.
pub(super) struct BubbleActions {
    pub(super) menu_open: bool,
    pub(super) menu: Heard<ClickEvent>,
    pub(super) dismiss: Heard<ClickEvent>,
    pub(super) pointed: Heard<bool>,
}

/// The header a chat and a reply card share: the assistant's name and state, its ⋯, and its ✕
/// (`close`, with what it says) unless what it shows waits for a yes.
fn header(
    row: &Row,
    menu_open: bool,
    menu: Heard<ClickEvent>,
    close: Option<(&'static str, Heard<ClickEvent>)>,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(size::BAR))
        // The name on the messages' left edge.
        .pl(len(space::SPACE_3))
        .pr(len(space::SPACE_1))
        .child(name(row))
        .child(
            chrome::icon_button("assistant-chat-menu", "ellipsis", true)
                .when(menu_open, |button| button.bg(theme::fill_pressed()))
                .tooltip(chrome::tip("Assistants, and when it's on screen"))
                .on_click(menu),
        )
        .children(close.map(|(what, close)| {
            chrome::corner_button("assistant-chat-close", "x", false).tooltip(chrome::tip(what)).on_click(close)
        }))
}

/// The actions an open chat's header has, for whoever shows it.
pub(super) struct ChatActions {
    pub(super) menu_open: bool,
    pub(super) menu: Heard<ClickEvent>,
    pub(super) close: Heard<ClickEvent>,
    pub(super) escape: Act,
    pub(super) pressed: Heard<MouseDownEvent>,
}

/// An open chat: its assistant's name and state, its ⋯ and ✕, and the conversation.
pub(super) fn chat_card(
    row: &Row,
    conversation: Entity<Conversation>,
    at: Rect,
    actions: ChatActions,
) -> Stateful<Div> {
    let ChatActions { menu_open, menu, close, escape, pressed } = actions;
    let header = header(row, menu_open, menu, Some(("Close", close)));
    chrome::floating(div())
        .id(gpui_kit::ElementId::Name(format!("assistant-chat-{}", row.id).into()))
        .absolute()
        .left(px(at.left))
        .top(px(at.top))
        .w(px(at.width))
        .h(px(at.height))
        .flex()
        .flex_col()
        .rounded(theme::corner(radius::RADIUS_MD))
        .occlude()
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            pressed(event, window, cx);
        })
        .capture_key_down(move |event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                cx.stop_propagation();
                escape(window, cx);
            }
        })
        .child(header)
        // Never cached: this is drawn after the window (deferred), and what GPUI keeps of a view cached
        // there is out of date once the workspace itself was reused for a frame, which crashes.
        .child(div().flex_1().min_h_0().px(len(space::SPACE_3)).pb(len(space::SPACE_3)).child(conversation))
}

/// How big an assistant's menu ([`menu_card`]) is, for a window of its own: its lines, its two
/// separators, and its edges.
pub(super) fn menu_size(row: &Row, home: bool, cx: &App) -> [f32; 2] {
    let kept = super::on_screen::of(&row.id, cx);
    let back = usize::from(home && kept.spot.is_some() && kept.stage == Stage::InAkyba);
    let lines = 1 + back + 2 + When::ALL.len() + Stage::ALL.len();
    #[expect(clippy::cast_precision_loss, reason = "a dozen lines")]
    let height = lines as f32 * chrome::CONTROL_HEIGHT + 2. + 2. + 2.;
    [MENU_WIDTH, height]
}

/// An assistant's menu: its settings in Assistants (whose tabs reach its conversation), when and
/// where it stands on screen, and, `home`, its corner. Each line closes it first (`close`); its
/// settings open in Akyba's window and put its card away (`puts_away`).
pub(super) fn menu_card(row: &Row, home: bool, close: &Close, puts_away: &Close, cx: &App) -> Stateful<Div> {
    let line = |id: &'static str, icon_name: &'static str, words: &'static str| {
        chrome::menu_row(id, false)
            .text_color(theme::color(color::INK))
            .child(chrome::icon(icon_name, icon::MD, theme::color(color::INK_MUTED)))
            .child(chrome::row_words(div().flex_1()).child(words))
    };
    let closes = |close: &Close| {
        let close = close.clone();
        move |window: &mut Window, cx: &mut App| close(window, cx)
    };
    let kept = super::on_screen::of(&row.id, cx);
    let (set_up, home_id) = (row.id.clone(), row.id.clone());
    let (closes_set_up, closes_home, away) = (closes(close), closes(close), closes(puts_away));
    let mut list = chrome::menu_list().child(line("assistant-menu-settings", "settings-2", "Settings").on_click(
        move |_, window, cx| {
            closes_set_up(window, cx);
            // Its card has done its part: you went to its settings.
            away(window, cx);
            let set_up = set_up.clone();
            super::floating::in_akyba(cx, move |window, cx| {
                super::window::open_on(Some(set_up), super::window::Page::Settings, window, cx);
            });
        },
    ));
    if home && kept.spot.is_some() && kept.stage == Stage::InAkyba {
        list = list.child(line("assistant-menu-home", "rotate-ccw", "Back to the corner").on_click(
            move |_, window, cx| {
                closes_home(window, cx);
                super::on_screen::change(&home_id, |kept| kept.spot = None, cx);
            },
        ));
    }
    list = list.child(chrome::menu_separator()).child(chrome::menu_label("On screen"));
    for (index, when) in When::ALL.into_iter().enumerate() {
        let (id, closes) = (row.id.clone(), closes(close));
        list = list.child(
            chrome::menu_row(("assistant-menu-when", index), false)
                .text_color(theme::color(color::INK))
                .child(chrome::row_words(div().flex_1()).child(when.words()))
                .when(kept.when == when, |line| line.child(chrome::menu_check()))
                .on_click(move |_, window, cx| {
                    closes(window, cx);
                    super::on_screen::change(&id, |kept| kept.when = when, cx);
                }),
        );
    }
    list = list.child(chrome::menu_separator()).child(chrome::menu_label("Where"));
    for (index, stage) in Stage::ALL.into_iter().enumerate() {
        let (id, closes) = (row.id.clone(), closes(close));
        list = list.child(
            chrome::menu_row(("assistant-menu-stage", index), false)
                .text_color(theme::color(color::INK))
                .child(chrome::row_words(div().flex_1()).child(stage.words()))
                .when(kept.stage == stage, |line| line.child(chrome::menu_check()))
                .on_click(move |_, window, cx| {
                    closes(window, cx);
                    super::on_screen::change(&id, |kept| kept.stage = stage, cx);
                }),
        );
    }
    let outside = close.clone();
    chrome::floating(div())
        .id("assistant-screen-menu")
        .flex()
        .flex_col()
        .min_w(px(MENU_WIDTH))
        .rounded(theme::corner(radius::RADIUS_MD))
        .occlude()
        .on_mouse_down_out(move |_, window: &mut Window, cx| outside(window, cx))
        .child(crate::shell::menu::mark_open(close))
        .child(list)
}

/// A menu's least width, as every menu's.
pub(super) const MENU_WIDTH: f32 = 240.; // off-scale: as every menu's

impl Corner {
    /// What an assistant has for you, in its reply card ([`bubble`]), with the edge that makes it
    /// wider or narrower.
    pub(super) fn render_bubble(
        &self,
        row: &Row,
        words: &Words,
        card: &ReplyCard,
        at: Rect,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (away, points, opens) = (row.id.clone(), row.id.clone(), row.id.clone());
        let hangs = point(px(at.right() - space::SPACE_1), px(at.top + size::BAR));
        let actions = BubbleActions {
            menu_open: self.menu.as_ref().is_some_and(|menu| menu.id == row.id && menu.from_chat),
            menu: Box::new(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_menu(&opens, hangs, true, cx))),
            dismiss: Box::new(
                cx.listener(move |this, _: &ClickEvent, window, cx| this.close_card(&away, true, window, cx)),
            ),
            pointed: Box::new(cx.listener(move |this, over: &bool, _, cx| this.pointed(&points, *over, cx))),
        };
        bubble(row, words, card.conversation.clone(), at, actions)
            .child(Self::render_edge(("assistant-bubble-edge", words.message), at, cx))
            .into_any_element()
    }

    /// A card's left edge, which a drag makes it wider or narrower by, for every chat and card.
    fn render_edge(id: impl Into<gpui_kit::ElementId>, at: Rect, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id(id)
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(len(space::SPACE_1))
            .cursor(gpui_kit::CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    this.start_resizing(at, cx);
                }),
            )
            .into_any_element()
    }

    /// An open chat ([`chat_card`]), over the pictures and under every dialog and menu.
    pub(super) fn render_chat(
        &self,
        row: &Row,
        chat: &OpenChat,
        at: Rect,
        layer: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id.clone();
        let (front, closes, escapes, opens) = (id.clone(), id.clone(), id.clone(), id.clone());
        let menu_open = self.menu.as_ref().is_some_and(|menu| menu.id == id && menu.from_chat);
        let hangs = point(px(at.right() - space::SPACE_1), px(at.top + size::BAR));
        let view = cx.weak_entity();
        let actions = ChatActions {
            menu_open,
            menu: Box::new(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_menu(&opens, hangs, true, cx))),
            close: Box::new(cx.listener(move |this, _: &ClickEvent, window, cx| this.close_chat(&closes, window, cx))),
            escape: Box::new(move |window, cx| {
                let _ = view.update(cx, |this, cx| this.close_chat(&escapes, window, cx));
            }),
            // A click anywhere in it gives it the keyboard, unless what was clicked took it.
            pressed: Box::new(cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                this.bring_forward(&front, window, cx);
            })),
        };
        let card = chat_card(row, chat.conversation.clone(), at, actions).child(Self::render_edge(
            ("assistant-chat-edge", layer),
            at,
            cx,
        ));
        deferred(card).with_priority(1 + layer).into_any_element()
    }

    /// An assistant's menu ([`menu_card`]), where it was opened.
    pub(super) fn render_menu(row: &Row, menu: &OpenMenu, cx: &mut Context<Self>) -> AnyElement {
        let close: Close = {
            let view = cx.weak_entity();
            std::rc::Rc::new(move |_, cx| {
                let _ = view.update(cx, Self::close_menu);
            })
        };
        let puts_away: Close = {
            let (view, id) = (cx.weak_entity(), row.id.clone());
            std::rc::Rc::new(move |window, cx| {
                let _ = view.update(cx, |this, cx| this.close_card(&id, true, window, cx));
            })
        };
        let card = menu_card(row, true, &close, &puts_away, cx);
        let anchor = if menu.from_chat { Anchor::TopRight } else { Anchor::TopLeft };
        deferred(
            anchored().position(menu.at).anchor(anchor).snap_to_window_with_margin(len(space::SPACE_3)).child(card),
        )
        .with_priority(crate::shell::menu::MENU_LAYER)
        .into_any_element()
    }
}
