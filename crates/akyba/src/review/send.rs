//! The side panel while a review is in front: To send, what goes to the agent together. Your
//! comments, the findings you chose and the reviewers' comments from GitHub, a note on the whole
//! review, which agent in the checkout gets them, and the one button that sends them.

use akyba_core::agents::state::AgentState;
use akyba_core::review::{Anchor, Author, Comment, Delivery};
use akyba_design::{color, icon, space, text};
use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};

use super::page::ReviewPage;
use super::source;
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// The To send panel.
pub fn render(page: &Entity<ReviewPage>, cx: &mut App) -> AnyElement {
    let this = page.read(cx);
    let queued: Vec<Comment> =
        this.queued().into_iter().filter(|comment| comment.anchor != Anchor::Note).cloned().collect();
    let waiting: Vec<Comment> = this.waiting().into_iter().cloned().collect();
    let sent: Vec<Comment> = this.sent().into_iter().cloned().collect();
    let count = this.queued().len();
    // A control high, its words on the middle of it, as the sidebar's head and the middle's row.
    let head = div()
        .flex()
        .flex_none()
        .items_center()
        .px(len(space::SPACE_3))
        .h(len(chrome::CONTROL_HEIGHT))
        .text_scale(text::LABEL)
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(len(space::SPACE_3))
                .child(div().text_color(theme::color(color::INK)).child("To send"))
                .when(count > 0, |head| {
                    head.child(div().text_color(theme::color(color::INK_FAINT)).child(count.to_string()))
                }),
        );
    let mut list =
        chrome::card_list(div().id("review-to-send").flex().flex_col().flex_1().min_h_0().overflow_y_scroll());
    if queued.is_empty() {
        list = list.child(
            div()
                .px(len(space::SPACE_4))
                .py(len(space::SPACE_4))
                .text_scale(text::LABEL)
                .text_color(theme::color(color::INK_MUTED))
                .child("Comments and findings you choose gather here, to go to the agent together."),
        );
    }
    for comment in &queued {
        list = list.child(item(page, this, comment, true));
    }
    // Sent but not yet given to the agent, which is busy: apart from what it has, as it can still
    // go back to To send if its pane closes.
    if !waiting.is_empty() {
        list = list.child(chrome::heading("Waiting", Some(waiting.len())));
        for comment in &waiting {
            list = list.child(item(page, this, comment, false));
        }
    }
    if !sent.is_empty() {
        list = list.child(chrome::heading("Sent", Some(sent.len())));
        for comment in &sent {
            list = list.child(item(page, this, comment, false));
        }
    }
    let foot = foot(page, cx);
    chrome::panel()
        .gap(len(space::SPACE_1))
        .pb(len(space::SPACE_1))
        .child(head)
        .child(chrome::section_line())
        .child(list.mt(px(0.) - len(space::SPACE_1)))
        .child(foot)
        .into_any_element()
}

/// One thing to send: who and where, its words, and ✕ to take it off.
fn item(page: &Entity<ReviewPage>, this: &ReviewPage, comment: &Comment, queued: bool) -> AnyElement {
    let muted = theme::color(color::INK_MUTED);
    let (mark, who) = match &comment.author {
        Author::You => (chrome::icon("user", icon::SM, muted).into_any_element(), "You".to_owned()),
        Author::GitHub { login, .. } => {
            (chrome::icon("git-pull-request", icon::SM, muted).into_any_element(), format!("{login} on GitHub"))
        }
        Author::Finding { agent, .. } => (
            chrome::agent_mark(*agent, icon::SM, muted).into_any_element(),
            format!("{} review", source::short_name(*agent)),
        ),
    };
    let short = |path: &str| path.rsplit('/').next().unwrap_or(path).to_owned();
    let mut place = match &comment.anchor {
        Anchor::Lines { path, start, .. } => format!("{}:{start}", short(path)),
        Anchor::File { path } => short(path),
        Anchor::Commit { hash } => hash.chars().take(7).collect(),
        Anchor::Turn { number } => format!("Turn {number}"),
        Anchor::Note => String::new(),
    };
    let text = match &comment.author {
        Author::Finding { id, .. } => this.findings.iter().find(|finding| finding.id == *id).map_or_else(
            || comment.text.clone(),
            |finding| {
                let severity = match finding.severity {
                    akyba_core::review::Severity::High => "High",
                    akyba_core::review::Severity::Medium => "Medium",
                    akyba_core::review::Severity::Low => "Low",
                };
                place = format!("{severity} · {place}");
                comment.text.clone()
            },
        ),
        _ => comment.text.clone(),
    };
    let state = match &comment.delivery {
        Delivery::Sent { target, .. } => Some(format!("Sent to {}", source::short_name(target.agent))),
        Delivery::Waiting { target } => Some(format!("Waits until {} finishes", source::short_name(target.agent))),
        Delivery::Addressed { turn } => Some(format!("Addressed in turn {turn}")),
        Delivery::Queued => None,
    };
    let (id, take_off) = (comment.id.clone(), page.clone());
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(len(space::SPACE_2))
        .px(chrome::card_row_inset(space::SPACE_4))
        .py(len(space::SPACE_4))
        .border_b_1()
        .border_color(chrome::line::inside())
        .child(
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_2))
                .text_scale(text::META)
                .child(mark)
                .child(div().flex_none().text_color(theme::color(color::INK)).child(who))
                .child(div().flex_1().min_w_0().truncate().text_color(muted).child(place))
                .when(queued, |row| {
                    row.child(
                        chrome::icon_button(SharedString::from(format!("review-unsend-{id}")), "x", true)
                            .size(px(akyba_design::size::CONTROL_SMALL))
                            .tooltip(chrome::tip("Take it off"))
                            .on_click(move |_, _, cx| take_off.update(cx, |page, cx| page.take_off(&id, cx))),
                    )
                }),
        )
        .child(
            div()
                .text_scale(text::LABEL)
                .text_color(theme::color(if queued { color::INK } else { color::INK_MUTED }))
                .child(text),
        )
        .children(
            state.map(|state| div().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).child(state)),
        )
        .into_any_element()
}

/// The note, which agent gets it all, and Send.
#[expect(clippy::too_many_lines, reason = "the panel's foot read top to bottom, as it's drawn")]
fn foot(page: &Entity<ReviewPage>, cx: &mut App) -> AnyElement {
    let this = page.read(cx);
    let count = this.queued().len();
    let muted = theme::color(color::INK_MUTED);
    // Editing the note: its field and buttons, at the panel's inner padding.
    let note = if let Some((input, _)) = &this.noting {
        let (cancel, save) = (page.clone(), page.clone());
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_1))
            .child(chrome::input(input))
            .child(
                // The buttons' own padding spaces them; the last one's words end at the field's edge.
                div()
                    .flex()
                    .justify_end()
                    .mr(len(-space::SPACE_3))
                    .child(chrome::quiet_button("review-note-cancel", "Cancel").on_click(move |_, _, cx| {
                        cancel.update(cx, ReviewPage::cancel_note);
                    }))
                    .child(chrome::quiet_button("review-note-add", "Add note").on_click(move |_, _, cx| {
                        save.update(cx, ReviewPage::save_note);
                    })),
            )
            .into_any_element()
    } else if let Some(note) = this.note() {
        let (edit, clear) = (page.clone(), page.clone());
        note_row("review-note-text")
            .child(chrome::icon("message-square", icon::SM, muted))
            .child(div().flex_1().min_w_0().truncate().text_color(theme::color(color::INK)).child(note))
            .child(
                chrome::icon_button("review-note-clear", "x", true)
                    .size(px(akyba_design::size::CONTROL_SMALL))
                    .tooltip(chrome::tip("Remove the note"))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        clear.update(cx, ReviewPage::clear_note);
                    }),
            )
            .tooltip(chrome::tip("Change the note"))
            .on_click(move |_, window, cx| edit.update(cx, |page, cx| page.start_note(window, cx)))
            .into_any_element()
    } else {
        let start = page.clone();
        note_row("review-note")
            .child(chrome::icon("message-square", icon::SM, muted))
            .child(div().flex_1().min_w_0().truncate().text_color(chrome::row_name()).child("Add a note"))
            .tooltip(chrome::tip("A note on the whole review, sent with the rest"))
            .on_click(move |_, window, cx| start.update(cx, |page, cx| page.start_note(window, cx)))
            .into_any_element()
    };
    let targets = this.targets.clone();
    let current = targets.iter().position(|target| Some(target.tab) == this.target).unwrap_or(0);
    let width = this.send_width;
    // Who gets it and Send only once there's something to send; before that the list says why.
    let target = (count > 0 && !targets.is_empty()).then(|| {
        let values: Vec<chrome::Choice> = targets.iter().map(|target| chrome::Choice::new(target.words())).collect();
        let pick = page.clone();
        let tabs: Vec<_> = targets.iter().map(|target| target.tab).collect();
        chrome::choice("review-target", &values, current, Some(width), move |index, _, cx| {
            if let Some(tab) = tabs.get(index).copied() {
                pick.update(cx, |page, cx| page.set_target(tab, cx));
            }
        })
    });
    let busy = this.chosen_target().filter(|target| target.state == AgentState::Working && count > 0).map(|target| {
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(len(chrome::CONTROL_HEIGHT))
            .px(len(space::SPACE_4))
            .text_scale(text::META)
            .text_color(muted)
            .child(chrome::state_mark(AgentState::Working))
            .child(format!("Waits until {} finishes", source::short_name(target.agent)))
    });
    let send = page.clone();
    let button = (count > 0).then(|| {
        let words = if count == 1 { "Send 1 to agent".to_owned() } else { format!("Send {count} to agent") };
        chrome::button("review-send", words, true)
            .w_full()
            .justify_center()
            .on_click(move |_, _, cx| send.update(cx, ReviewPage::send))
    });
    let measure = page.clone();
    // Under the list's line: the note's row, then the agent and Send, 4 apart as cards are.
    div()
        .relative()
        .flex()
        .flex_none()
        .flex_col()
        .gap(len(space::SPACE_1))
        .child(chrome::section_line())
        .child(note)
        .children(target)
        .children(busy)
        .children(button)
        // How wide the target's dropdown is: the panel's room, measured as it's drawn.
        .child(
            div().absolute().top_0().left_0().right_0().h(px(1.)).child(
                gpui_kit::canvas(
                    move |bounds, _, cx| {
                        measure.update(cx, |page, _| page.send_width = bounds.size.width);
                    },
                    |_, (), _, _| {},
                )
                .size_full(),
            ),
        )
        .into_any_element()
}

/// A row of the foot (Add a note, or the note), as the list's rows are: a row high, its icon where
/// their words start, lit under the pointer to the card's inner edges.
fn note_row(id: &'static str) -> gpui_kit::Stateful<gpui_kit::Div> {
    chrome::card_list(chrome::picked_fill(
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(px(akyba_design::size::ROW))
            .px(chrome::card_row_inset(space::SPACE_4))
            .cursor_pointer()
            .text_scale(text::LABEL),
        false,
    ))
}
