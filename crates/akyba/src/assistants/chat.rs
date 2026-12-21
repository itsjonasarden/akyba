//! What an assistant shows beside itself: its bubble, the first lines of what it has for you, and
//! its chat, a small card with its conversation (the same view as in the Assistants window, with
//! every card's buttons) and the message box. Neither dims nor blocks the window: panes stay usable
//! beside them. Where they go and when they show is [`super::corner`]'s.

use akyba_core::assistants::on_screen::{When, Words};
use akyba_core::assistants::places::Rect;
use akyba_core::assistants::service::Row;
use akyba_design::{color, icon, radius, size, space, text};
use gpui_kit::{
    Anchor, AnyElement, Context, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, StyleRefinement, Styled as _, Window, anchored, deferred, div, point,
    prelude::FluentBuilder as _, px,
};

use super::corner::{Corner, OpenChat, OpenMenu};
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// How big a chat opens, and the least height it shrinks to beside its assistant in a small window.
pub const CHAT: [f32; 2] = [340., 420.]; // off-scale: a phone's width of words, and a few messages
pub const CHAT_LEAST: f32 = 280.; // off-scale: a held reply and the message box
/// The room a bubble takes: its name's line, two lines of words, and its padding.
pub const BUBBLE: [f32; 2] = [
    236., // off-scale: a short sentence to a line, and 4 between the bubbles of every other seat
    2. * space::SPACE_3 + size::CONTROL_SMALL + space::SPACE_1 + 2. * text::LABEL.line_height,
];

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
    /// The first lines of what an assistant has for you. A click opens its chat, the ✕ puts it away;
    /// it never takes the keyboard.
    pub(super) fn render_bubble(row: &Row, words: &Words, at: Rect, over: bool, cx: &mut Context<Self>) -> AnyElement {
        let (opens, away) = (row.id.clone(), row.id.clone());
        let line = |words: &String| {
            div()
                .text_scale(text::LABEL)
                .line_height(px(text::LABEL.line_height))
                .font_weight(theme::text_weight())
                .child(words.clone())
        };
        let mut lines = div().text_color(theme::color(color::INK_BODY));
        lines = match words.lines.as_slice() {
            [only] => lines.child(line(only).line_clamp(2)),
            several => lines.children(several.iter().map(|words| line(words).truncate())),
        };
        let card = chrome::floating(div())
            .id(("assistant-bubble", words.message))
            .occlude()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_1))
            .p(len(space::SPACE_3))
            .rounded(theme::corner(radius::RADIUS_MD))
            .cursor_pointer()
            // The pane under the keyboard keeps it.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(move |this, _, window, cx| this.open_chat(&opens, window, cx)))
            .child(
                div().flex().items_center().h(px(size::CONTROL_SMALL)).child(name(row)).child(
                    chrome::close_square(("assistant-bubble-away", words.message))
                        .tooltip(chrome::tip("Dismiss"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            Self::put_away(&away, cx);
                        })),
                ),
            )
            .child(lines);
        // A bubble of one line stands as near its assistant as one of two.
        div()
            .absolute()
            .left(px(at.left))
            .top(px(at.top))
            .w(px(at.width))
            .h(px(at.height))
            .flex()
            .flex_col()
            .when(over, gpui_kit::Styled::justify_end)
            .child(card)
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
        let (front, closes, escapes, opens) = (id.clone(), id.clone(), id.clone(), id.clone());
        let menu_open = self.menu.as_ref().is_some_and(|menu| menu.id == id && menu.from_chat);
        let hangs = point(px(at.right() - space::SPACE_1), px(at.top + size::BAR));
        let header = div()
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
            .child(
                chrome::corner_button("assistant-chat-close", "x", false)
                    .tooltip(chrome::tip("Close"))
                    .on_click(cx.listener(move |this, _, window, cx| this.close_chat(&closes, window, cx))),
            );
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
            .child(div().flex_1().min_h_0().px(len(space::SPACE_3)).pb(len(space::SPACE_3)).child(
                // Cached: a moving picture beside it doesn't lay its messages out again.
                conversation.cached(StyleRefinement::default().size_full()),
            ));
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
