//! Waiting for you (the title bar's counts, or ⇧⌘P): every agent that waits, and for what, in one
//! list: a permission with the command or file it's for, a question, a finished turn with the start
//! of its last words, a failure. An agent that offers answers can be answered from here, with its own
//! answers in its own words and order (as on the iPhone): Akyba types the answer's key in the pane,
//! so the pane stays the truth. An answer that says no also goes to the pane, to say why. Without
//! answers on its screen, a permission falls back to Yes and No.

use akyba_core::agents::choices::Choice;
use akyba_core::agents::state::AgentState;
use akyba_core::agents::waiting::Waiting;
use akyba_core::grid::layout::TabId;
use akyba_design::{color, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
    WeakEntity, Window, div, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::Workspace;
use akyba_design::text;

/// Where a waiting agent is: a pane here, or a linked Mac's, by its key and the pane's id there.
#[derive(Clone, PartialEq, Eq, Hash)]
pub enum At {
    Here(TabId),
    There(u64, String),
}

impl At {
    /// A number for the row's elements' ids.
    fn number(&self) -> u64 {
        match self {
            Self::Here(tab) => tab.0,
            Self::There(key, pane) => {
                use std::hash::{Hash as _, Hasher as _};
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                (key, pane).hash(&mut hasher);
                hasher.finish()
            }
        }
    }
}

/// One agent that waits.
pub struct Row {
    pub at: At,
    pub name: String,
    /// Where it works: the folder, and the branch.
    pub place: String,
    pub state: AgentState,
    pub waiting: Option<Waiting>,
    /// The answers its agent offers on its screen, in order; empty when it shows none.
    pub choices: Vec<Choice>,
}

pub fn open(workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let rows = workspace.upgrade().map(|workspace| workspace.read(cx).waiting_rows(cx)).unwrap_or_default();
        let list = if rows.is_empty() {
            div()
                .py(len(space::SPACE_4))
                .text_scale(text::BODY)
                .text_color(theme::color(color::INK_MUTED))
                .child("No agent is waiting for you.")
                .into_any_element()
        } else {
            let mut list =
                chrome::dialog_list(div().id("waiting").flex().flex_col().max_h(px(520.)).overflow_y_scroll());
            for row in rows {
                list = list.child(render_row(&workspace, row));
            }
            list.into_any_element()
        };
        chrome::dialog(dialog, "Waiting for you", akyba_design::size::DIALOG_MEDIUM, list)
    });
}

/// An agent that waits: a two-line row (its state's square, its name, what it said · where), which
/// goes to its pane; what it asks is the conversation's question card under the row, lined up with
/// the name.
fn render_row(workspace: &WeakEntity<Workspace>, row: Row) -> impl IntoElement {
    let at = row.at.clone();
    let number = at.number();
    // The square says the state; words only for what it can't (which tool, a question).
    let (what, detail) = match &row.waiting {
        Some(Waiting::Permission { tool, detail }) => (Some(format!("Asks to use {tool}")), Some(detail.clone())),
        Some(Waiting::Question(question)) => (Some("Asks you".to_owned()), Some(question.clone())),
        Some(Waiting::Done(said)) => (None, said.clone()),
        Some(Waiting::Failed(why)) => (None, Some(why.clone())),
        None => (None, None),
    };
    let asks_permission = matches!(row.waiting, Some(Waiting::Permission { .. })) && row.state == AgentState::NeedsYou;
    // Allow and Deny only when the agent's own answers can't be read off its screen.
    let fallback = asks_permission && row.choices.is_empty();
    let name = div()
        .flex()
        .gap(len(space::SPACE_2))
        .child(div().font_weight(theme::name_weight()).text_color(chrome::row_name()).child(row.name))
        .children(what.clone().map(|what| div().text_color(theme::color(color::INK_MUTED)).child(what)));
    let line =
        [detail.clone().unwrap_or_default(), row.place].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>();
    let detail_line = div().min_w_0().truncate().child(line.join(" · "));
    let go = {
        let (workspace, at) = (workspace.clone(), at.clone());
        move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = workspace.update(cx, |workspace, cx| workspace.go_to(&at, window, cx));
            window.close_dialog(cx);
        }
    };
    let head = chrome::two_line_row(
        ("waiting", number),
        Some(chrome::state_mark(row.state).into_any_element()),
        name,
        detail_line,
    )
    .cursor_pointer()
    .hover(|s| s.bg(theme::fill_hover()))
    .on_click(go);
    let mut answers: Vec<gpui_kit::AnyElement> = Vec::new();
    for (index, choice) in row.choices.iter().enumerate() {
        let (workspace, key, at) = (workspace.clone(), choice.key.clone(), at.clone());
        // An answer that says no ("No, and tell Claude what to do differently") is typed and then
        // goes to the pane, where you say why.
        let says_no = choice.label.to_lowercase().starts_with("no");
        let id = gpui_kit::SharedString::from(format!("waiting-answer-{number}-{index}"));
        answers.push(
            chrome::ask_answer(id, format!("{}. {}", index + 1, choice.label))
                .on_click(move |_, window, cx| {
                    let _ = workspace.update(cx, |workspace, cx| {
                        workspace.choose_at(&at, &key, cx);
                        if says_no {
                            workspace.go_to(&at, window, cx);
                            window.close_dialog(cx);
                        }
                    });
                })
                .into_any_element(),
        );
    }
    if fallback {
        for (label, allow) in [("Yes", true), ("No", false)] {
            let (workspace, at) = (workspace.clone(), at.clone());
            let id = gpui_kit::SharedString::from(format!("waiting-{label}-{number}"));
            answers.push(
                chrome::ask_answer(id, label)
                    .on_click(move |_, _, cx| {
                        let _ = workspace.update(cx, |workspace, cx| workspace.answer_at(&at, allow, cx));
                    })
                    .into_any_element(),
            );
        }
    }
    let card = (!answers.is_empty()).then(|| {
        let asked = what.unwrap_or_else(|| "It asks".to_owned());
        let asked = detail.filter(|_| !asks_permission).unwrap_or(asked);
        // Under the row, lined up with the name: past the square and its gap.
        div()
            .pl(len(space::SPACE_5) + px(akyba_design::size::DOT_LARGE) + len(space::SPACE_3))
            .pr(len(space::SPACE_5))
            .pb(len(space::SPACE_3))
            .child(chrome::ask_card(asked, answers))
    });
    div().flex().flex_col().child(head).children(card)
}
