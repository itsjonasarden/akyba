//! Waiting for you (the title bar's counts, or ⌘⇧P): every agent that waits, and for what, in one
//! list: a permission with the command or file it's for, a question, a finished turn with the start
//! of its last words, a failure. An agent that offers answers can be answered from here, with its own
//! answers in its own words and order (as on the iPhone): Akyba types the answer's key in the pane,
//! so the pane stays the truth. An answer that says no also goes to the pane, to say why. Without
//! answers on its screen, a permission falls back to Deny and Allow.

use akyba_core::agent_state::AgentState;
use akyba_core::choices::Choice;
use akyba_core::layout::TabId;
use akyba_core::waiting::Waiting;
use akyba_design::{color, radius, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, WeakEntity, Window, div, px,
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
                div().id("waiting").flex().flex_col().gap(len(space::SPACE_1)).max_h(px(520.)).overflow_y_scroll();
            for row in rows {
                list = list.child(render_row(&workspace, row));
            }
            list.into_any_element()
        };
        chrome::dialog(dialog, "Waiting for you", akyba_design::size::DIALOG_MEDIUM, list)
    });
}

fn render_row(workspace: &WeakEntity<Workspace>, row: Row) -> impl IntoElement {
    let at = row.at.clone();
    let number = at.number();
    // The square says the state; words only for what it can't (which tool, a question), and the
    // detail says the rest (the command, the last words, why it failed).
    let (what, detail) = match &row.waiting {
        Some(Waiting::Permission { tool, detail }) => (Some(format!("Asks to use {tool}")), Some(detail.clone())),
        Some(Waiting::Question(question)) => (Some("Asks you".to_owned()), Some(question.clone())),
        Some(Waiting::Done(said)) => (None, said.clone()),
        Some(Waiting::Failed(why)) => (None, Some(why.clone())),
        None => (None, None),
    };
    let asks_permission = matches!(row.waiting, Some(Waiting::Permission { .. })) && row.state == AgentState::NeedsYou;
    // Deny and Allow only when the agent's own answers can't be read off its screen.
    let fallback = asks_permission && row.choices.is_empty();
    let answers = answers(workspace, &at, &row.choices);
    let button = |id: &'static str, label: &'static str, primary: bool, act: Act| {
        let (workspace, at) = (workspace.clone(), at.clone());
        chrome::button((id, number), label, None, primary).on_click(move |_, window, cx| {
            let _ = workspace.update(cx, |workspace, cx| match act {
                Act::Allow => workspace.answer_at(&at, true, cx),
                Act::Deny => workspace.answer_at(&at, false, cx),
                Act::Go => {
                    workspace.go_to(&at, window, cx);
                    window.close_dialog(cx);
                }
            });
        })
    };
    let line = div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .child(crate::chrome::state_mark(row.state))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(len(space::SPACE_0))
                .child(
                    div()
                        .flex()
                        .gap(len(space::SPACE_2))
                        .text_scale(text::BODY)
                        // Tight to the lines under it: the body's own line height left a gap that
                        // split the name from where it works.
                        .line_height(px(text::LABEL.line_height))
                        .child(
                            div().font_weight(FontWeight::MEDIUM).text_color(theme::color(color::INK)).child(row.name),
                        )
                        .children(what.map(|what| div().text_color(theme::color(color::INK_MUTED)).child(what))),
                )
                .children(detail.map(|detail| {
                    div()
                        .font_family(if asks_permission { akyba_design::font::MONO } else { akyba_design::look().sans })
                        .text_scale(text::META)
                        .line_height(px(text::MICRO.line_height))
                        .text_color(theme::color(color::INK))
                        .truncate()
                        .child(detail)
                }))
                .child(
                    div()
                        .text_scale(text::META)
                        .line_height(px(text::MICRO.line_height))
                        .text_color(theme::color(color::INK_FAINT))
                        .truncate()
                        .child(row.place),
                ),
        )
        .children(fallback.then(|| button("waiting-deny", "Deny", false, Act::Deny)))
        .children(fallback.then(|| button("waiting-allow", "Allow", true, Act::Allow)))
        .child(button("waiting-go", "Go to pane", false, Act::Go));
    div()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_2))
        .px(len(space::SPACE_3))
        .pt(len(space::SPACE_2))
        // off-scale: Rajdhani leaves more room above its capitals than its words use below, so the
        // row's foot gets 2px more to look even, as the iPhone's rows do.
        .pb(len(space::SPACE_2) + px(2.))
        .rounded(theme::corner(radius::RADIUS_SM))
        .bg(theme::fill_control())
        .child(line)
        .children(answers)
}

/// The agent's own answers, numbered as it numbers them, one under another. None looks chosen. An
/// answer that says no ("No, and tell Claude what to do differently") is typed and then goes to the
/// pane, where you say why.
fn answers(workspace: &WeakEntity<Workspace>, at: &At, choices: &[Choice]) -> Option<impl IntoElement> {
    if choices.is_empty() {
        return None;
    }
    let mut list = div().flex().flex_col().items_start().gap(len(space::SPACE_1)).pl(len(space::SPACE_5));
    for (index, choice) in choices.iter().enumerate() {
        let (workspace, key, at) = (workspace.clone(), choice.key.clone(), at.clone());
        let says_no = choice.label.to_lowercase().starts_with("no");
        let id = gpui_kit::SharedString::from(format!("waiting-answer-{}-{index}", at.number()));
        list = list.child(chrome::button(id, format!("{}. {}", index + 1, choice.label), None, false).on_click(
            move |_, window, cx| {
                let _ = workspace.update(cx, |workspace, cx| {
                    workspace.choose_at(&at, &key, cx);
                    if says_no {
                        workspace.go_to(&at, window, cx);
                        window.close_dialog(cx);
                    }
                });
            },
        ));
    }
    Some(list)
}

#[derive(Clone, Copy)]
enum Act {
    Allow,
    Deny,
    Go,
}
