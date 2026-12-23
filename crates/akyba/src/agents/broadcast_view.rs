//! Send to several agents (⇧⌘P): one message, typed into every pane you pick. A pane running an
//! agent gets it as if you'd typed it there; a pane that's only a shell starts the agent with it; a
//! pane busy with something else (a server, a build) can't be picked. Panes with an agent are
//! picked to begin with.

use std::collections::HashSet;

use akyba_core::git::Staged;
use akyba_design::{color, icon, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::TextareaState;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};

use crate::agents::queue_view::At;
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::Workspace;
use akyba_design::text;

/// One pane a message could go to: here, or on a linked Mac.
pub struct Pane {
    pub at: At,
    pub name: String,
    /// Where it works: the folder, and the branch.
    pub place: String,
    pub reach: Reach,
    /// The agent that runs there, when one does: its icon says which.
    pub agent: Option<akyba_core::agents::Agent>,
}

/// What a message does in a pane.
#[derive(Clone, PartialEq, Eq)]
pub enum Reach {
    /// An agent runs there and reads it as typed.
    Agent,
    /// Only a shell: the chosen agent starts with the message.
    Shell,
    /// Another program has the pane, named here.
    Busy(String),
}

pub struct BroadcastView {
    workspace: WeakEntity<Workspace>,
    panes: Vec<Pane>,
    picked: HashSet<At>,
    message: Entity<TextareaState>,
    said: Option<String>,
}

impl BroadcastView {
    fn new(workspace: WeakEntity<Workspace>, panes: Vec<Pane>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let picked = panes.iter().filter(|pane| pane.reach == Reach::Agent).map(|pane| pane.at.clone()).collect();
        // A spike can fill the message in.
        let typed = std::env::var("AKYBA_BROADCAST").unwrap_or_default();
        let message = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("What every picked agent should do").default_value(typed)
        });
        if std::env::var_os("AKYBA_BROADCAST_SEND").is_some() {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                let _ = this.update_in(cx, Self::send);
            })
            .detach();
        }
        Self { workspace, panes, picked, message, said: None }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let message = self.message.read(cx).value().trim().to_owned();
        if message.is_empty() {
            self.said = Some("Write the message first.".to_owned());
            cx.notify();
            return;
        }
        let tabs: Vec<At> =
            self.panes.iter().map(|pane| pane.at.clone()).filter(|at| self.picked.contains(at)).collect();
        if tabs.is_empty() {
            self.said = Some("Pick a pane to send it to.".to_owned());
            cx.notify();
            return;
        }
        let _ = self.workspace.update(cx, |workspace, cx| workspace.send_to_panes(&tabs, &message, cx));
        window.close_dialog(cx);
    }
}

impl Render for BroadcastView {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list =
            chrome::dialog_list(div().id("broadcast-panes").flex().flex_col().max_h(px(320.)).overflow_y_scroll());
        if self.panes.is_empty() {
            list = list.child(
                div()
                    .py(len(space::SPACE_2))
                    .px(len(space::SPACE_5))
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("No panes are open."),
            );
        }
        for (index, pane) in self.panes.iter().enumerate() {
            list = list.child(self.row(index, pane, cx));
        }
        let count = self.picked.len();
        let label = match count {
            1 => "Send to 1 pane".to_owned(),
            count => format!("Send to {count} panes"),
        };
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child(
                "Pick the panes, then write the message once. A pane with only a shell starts your agent with it.",
            ))
            .child(list)
            .child(chrome::text_area(&self.message, Some(140.)))
            .child(
                div()
                    .flex()
                    // 16 under what is above it, with the column's gap.
                    .pt(len(space::SPACE_3))
                    .items_center()
                    .gap(len(space::SPACE_2))
                    // What's wrong, as every problem is said: a red mark and words.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(text::LABEL)
                            .children(self.said.clone().map(chrome::problem)),
                    )
                    .child(
                        chrome::button("broadcast-send", label, true)
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
    }
}

impl BroadcastView {
    fn row(&self, index: usize, pane: &Pane, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tab = pane.at.clone();
        let picked = self.picked.contains(&tab);
        let busy = matches!(pane.reach, Reach::Busy(_));
        // What a message does there, at the row's end before its box: the agent's icon (its name
        // in the tooltip) where one reads it, else words.
        let what = match (&pane.reach, pane.agent) {
            (Reach::Agent, Some(agent)) => div()
                .id(("broadcast-agent", index))
                .flex()
                .child(crate::chrome::agent_mark(agent, icon::XS, theme::color(color::INK_MUTED)))
                .tooltip(crate::chrome::tip(agent.name()))
                .into_any_element(),
            (reach, _) => {
                let (words, tone) = match reach {
                    Reach::Agent => ("Agent".to_owned(), color::INK_MUTED),
                    Reach::Shell => {
                        (format!("Starts {}", crate::agents::agent_choice::current(cx).name()), color::INK_FAINT)
                    }
                    Reach::Busy(program) => (format!("Busy: {program}"), color::INK_FAINT),
                };
                div().text_scale(text::META).text_color(theme::color(tone)).child(words).into_any_element()
            }
        };
        // A 28 row across the dialog, the pane's name and where it works, its box at the end as in
        // Changes.
        let row = crate::chrome::dialog_row(("broadcast-pane", index))
            .child(
                div()
                    .flex_none()
                    .font_weight(theme::name_weight())
                    .text_color(if busy { theme::color(color::INK_FAINT) } else { crate::chrome::row_name() })
                    .child(pane.name.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_scale(text::META)
                    .text_color(theme::color(color::INK_FAINT))
                    .child(pane.place.clone()),
            )
            .child(div().flex_none().flex().items_center().gap(len(space::SPACE_4)).child(what).child(
                crate::chrome::checkbox(("broadcast-check", index), if picked { Staged::Yes } else { Staged::No }),
            ));
        if busy {
            return row;
        }
        row.cursor_pointer().hover(|s| s.bg(theme::fill_hover())).on_click(cx.listener(move |this, _, _, cx| {
            if !this.picked.remove(&tab) {
                this.picked.insert(tab.clone());
            }
            this.said = None;
            cx.notify();
        }))
    }
}

/// Opens Send to several agents over the workspace's `panes`.
pub fn open(workspace: WeakEntity<Workspace>, panes: Vec<Pane>, window: &mut Window, cx: &mut gpui_kit::App) {
    let view = cx.new(|cx| BroadcastView::new(workspace, panes, window, cx));
    let field = view.read(cx).message.clone();
    chrome::open_dialog_at(&field, window, cx, move |dialog, _, _| {
        chrome::dialog(dialog, "Send to several agents", akyba_design::size::DIALOG_MEDIUM, view.clone())
    });
}
