//! What an assistant shows beside itself: its reply card, what it has for you whole with the message
//! box under it, and its chat, a small card with its conversation (the same view as in the Assistants window, with
//! every card's buttons) and the message box. Neither dims nor blocks the window: panes stay usable
//! beside them. Where they go and when they show is [`super::corner`]'s.

use akyba_core::assistants::on_screen::{Kind, When, Words};
use akyba_core::assistants::places::Rect;
use akyba_core::assistants::service::Row;
use akyba_design::{color, icon, radius, size, space, text};
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Context, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, anchored, deferred, div, point,
    prelude::FluentBuilder as _, px,
};

use super::corner::{Corner, OpenChat, OpenMenu, ReplyCard};
use crate::chrome;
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
fn name(row: &Row) -> gpui_kit::Div {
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

impl Corner {
    /// What an assistant has for you, whole, in its reply card under its portrait: whose it is shows
    /// also when others' cards keep it from standing right by it. It never takes the keyboard: only a
    /// click into its message box does. The ✕ puts it away, except a yes, which stays until answered.
    pub(super) fn render_bubble(
        &self,
        row: &Row,
        words: &Words,
        card: &ReplyCard,
        at: Rect,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (away, points) = (row.id.clone(), row.id.clone());
        // A yes waits until it's answered: it has no ✕.
        let dismiss = (words.kind != Kind::Held).then(|| {
            let dismiss = cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.close_card(&away, true, window, cx);
            });
            ("Dismiss", dismiss)
        });
        let header = self.render_header(row, at, dismiss, cx);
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
            .on_hover(cx.listener(move |this, over: &bool, _, cx| this.pointed(&points, *over, cx)))
            // The pane under the keyboard keeps it, unless the message box was clicked, which takes it.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(len(space::SPACE_3))
                    .pb(len(space::SPACE_3))
                    .child(card.conversation.clone()),
            )
            .child(Self::render_edge(("assistant-bubble-edge", words.message), at, cx))
            .into_any_element()
    }

    /// The header a chat and a reply card share: the assistant's name and state, its ⋯, and its ✕
    /// (`close`, with what it does) unless what it shows waits for a yes.
    fn render_header(
        &self,
        row: &Row,
        at: Rect,
        close: Option<(&'static str, impl Fn(&ClickEvent, &mut Window, &mut App) + 'static)>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let opens = row.id.clone();
        let menu_open = self.menu.as_ref().is_some_and(|menu| menu.id == row.id && menu.from_chat);
        let hangs = point(px(at.right() - space::SPACE_1), px(at.top + size::BAR));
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
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(&opens, hangs, true, cx))),
            )
            .children(close.map(|(what, close)| {
                chrome::corner_button("assistant-chat-close", "x", false).tooltip(chrome::tip(what)).on_click(close)
            }))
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

    /// An open chat: its assistant's name and state, its ⋯ and ✕, and the conversation.
    pub(super) fn render_chat(
        &self,
        row: &Row,
        chat: &OpenChat,
        at: Rect,
        layer: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.id.clone();
        let (front, closes, escapes) = (id.clone(), id.clone(), id.clone());
        let close = cx.listener(move |this, _: &ClickEvent, window, cx| this.close_chat(&closes, window, cx));
        let header = self.render_header(row, at, Some(("Close", close)), cx);
        let conversation = chat.conversation.clone();
        let card = chrome::floating(div())
            .id(gpui_kit::ElementId::Name(format!("assistant-chat-{id}").into()))
            .absolute()
            .left(px(at.left))
            .top(px(at.top))
            .w(px(at.width))
            .h(px(at.height))
            .flex()
            .flex_col()
            .rounded(theme::corner(radius::RADIUS_MD))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    // A click anywhere in it gives it the keyboard, unless what was clicked took it.
                    cx.stop_propagation();
                    this.bring_forward(&front, window, cx);
                }),
            )
            .capture_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    this.close_chat(&escapes, window, cx);
                }
            }))
            .child(header)
            // Never cached: this is drawn after the window (deferred), and what GPUI keeps of a view cached
            // there is out of date once the workspace itself was reused for a frame, which crashes.
            .child(div().flex_1().min_h_0().px(len(space::SPACE_3)).pb(len(space::SPACE_3)).child(conversation))
            .child(Self::render_edge(("assistant-chat-edge", layer), at, cx));
        // Over the pictures, under every dialog and menu.
        deferred(card).with_priority(1 + layer).into_any_element()
    }

    /// An assistant's menu: its place in Assistants, when it stands on screen, and its corner.
    pub(super) fn render_menu(row: &Row, menu: &OpenMenu, cx: &mut Context<Self>) -> AnyElement {
        let close: crate::shell::menu::Close = {
            let view = cx.weak_entity();
            std::rc::Rc::new(move |_, cx| {
                let _ = view.update(cx, Self::close_menu);
            })
        };
        let line = |id: &'static str, icon_name: &'static str, words: &'static str| {
            chrome::menu_row(id, false)
                .text_color(theme::color(color::INK))
                .child(chrome::icon(icon_name, icon::MD, theme::color(color::INK_MUTED)))
                .child(chrome::row_words(div().flex_1()).child(words))
        };
        let kept = super::on_screen::of(&row.id, cx);
        let (talk, set_up, home) = (row.id.clone(), row.id.clone(), row.id.clone());
        let mut list = chrome::menu_list()
            .child(line("assistant-menu-talk", "message-square", "Open in Assistants").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_menu(cx);
                    super::window::open(Some(talk.clone()), window, cx);
                },
            )))
            .child(line("assistant-menu-settings", "settings-2", "Settings").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_menu(cx);
                    super::window::open_on(Some(set_up.clone()), super::window::Page::Settings, window, cx);
                },
            )));
        if kept.spot.is_some() {
            list = list.child(line("assistant-menu-home", "rotate-ccw", "Back to the corner").on_click(cx.listener(
                move |this, _, _, cx| {
                    this.close_menu(cx);
                    super::on_screen::change(&home, |kept| kept.spot = None, cx);
                },
            )));
        }
        list = list.child(chrome::menu_separator()).child(chrome::menu_label("On screen"));
        for (index, when) in When::ALL.into_iter().enumerate() {
            let id = row.id.clone();
            list = list.child(
                chrome::menu_row(("assistant-menu-when", index), false)
                    .text_color(theme::color(color::INK))
                    .child(chrome::row_words(div().flex_1()).child(when.words()))
                    .when(kept.when == when, |line| line.child(chrome::menu_check()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.close_menu(cx);
                        super::on_screen::change(&id, |kept| kept.when = when, cx);
                    })),
            );
        }
        let outside = close.clone();
        let card = chrome::floating(div())
            .id("assistant-screen-menu")
            .flex()
            .flex_col()
            .min_w(px(240.)) // off-scale: a menu's least width, as every menu's
            .rounded(theme::corner(radius::RADIUS_MD))
            .occlude()
            .on_mouse_down_out(move |_, window: &mut Window, cx| outside(window, cx))
            .child(crate::shell::menu::mark_open(&close))
            .child(list);
        let anchor = if menu.from_chat { Anchor::TopRight } else { Anchor::TopLeft };
        deferred(
            anchored().position(menu.at).anchor(anchor).snap_to_window_with_margin(len(space::SPACE_3)).child(card),
        )
        .with_priority(crate::shell::menu::MENU_LAYER)
        .into_any_element()
    }
}
