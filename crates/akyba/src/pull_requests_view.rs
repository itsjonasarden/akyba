//! Pull requests, a tab of the sidebar beside Files and Changes when `gh` is signed in: the repo's
//! open ones from GitHub, each with its author, checks, when it last changed and whether it's a
//! draft, and Start: its branch checked out in a worktree of its own, where the default agent starts,
//! to review or fix it, in the group showing or a new one. ⌥-click starts the other agent. One that
//! a pane already works on opens that pane.

use std::path::PathBuf;

use akyba_core::agents::Agent;
use akyba_core::open_pull_requests::OpenPullRequest;
use akyba_core::pull_request::ChecksState;
use akyba_design::{color, icon, space, text};
use gpui_kit::{
    AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::Workspace;

/// What `gh` said so far.
enum Listed {
    Asking,
    /// `gh` couldn't say.
    Unknown,
    Open(Vec<OpenPullRequest>),
}

pub struct PullRequestsView {
    workspace: WeakEntity<Workspace>,
    /// The repo whose pull requests these are.
    pub repo: PathBuf,
    pull_requests: Listed,
    /// The row a right click opened its choices on, and where.
    menu: Option<(usize, gpui_kit::Point<gpui_kit::Pixels>)>,
}

impl PullRequestsView {
    pub fn new(workspace: WeakEntity<Workspace>, repo: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let asked = repo.clone();
        cx.spawn_in(window, async move |this, cx| {
            let found = cx.background_spawn(async move { crate::github::open_pull_requests(&asked) }).await;
            // A spike's start waits for its made-up agents, so the new pane stays its own.
            if std::env::var_os("AKYBA_START_PR").is_some() {
                cx.background_executor().timer(std::time::Duration::from_secs(4)).await;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.pull_requests = found.map_or(Listed::Unknown, Listed::Open);
                // A spike opens a row's right-click choices by its number (`AKYBA_PR_MENU=168`).
                let menu = std::env::var("AKYBA_PR_MENU").ok().and_then(|number| number.parse::<u64>().ok());
                if let (Some(number), Listed::Open(prs)) = (menu, &this.pull_requests)
                    && let Some(index) = prs.iter().position(|pr| pr.number == number)
                {
                    this.menu = Some((index, gpui_kit::point(px(220.), px(380.))));
                }
                // A spike starts one by its number (`AKYBA_START_PR=168`), as Start would.
                let wanted = std::env::var("AKYBA_START_PR").ok().and_then(|number| number.parse::<u64>().ok());
                if let (Some(number), Listed::Open(prs)) = (wanted, &this.pull_requests)
                    && let Some(pr) = prs.iter().find(|pr| pr.number == number).cloned()
                {
                    let agent = crate::agent_choice::current(cx);
                    let _ =
                        this.workspace.update(cx, |workspace, cx| workspace.start_pull_request(pr, agent, window, cx));
                }
                cx.notify();
            });
        })
        .detach();
        Self { workspace, repo, pull_requests: Listed::Asking, menu: None }
    }
}

/// A pull request's checks as an icon and a word.
fn checks(pr: &OpenPullRequest) -> Option<(&'static str, akyba_design::Token, &'static str)> {
    Some(match pr.checks.state()? {
        ChecksState::Failed => ("circle-x", color::RED, "failing"),
        ChecksState::Running => ("circle-dot", color::INK_FAINT, "running"),
        ChecksState::Passed => ("circle-check", color::TERM_GREEN, "passing"),
    })
}

/// How long ago, in words.
fn ago(seconds: i64) -> String {
    match seconds {
        ..3_600 => format!("{} min ago", (seconds / 60).max(1)),
        3_600..86_400 => format!("{} h ago", seconds / 3_600),
        _ => crate::worktrees_view::ago(seconds),
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|since| i64::try_from(since.as_secs()).ok())
        .unwrap_or(0)
}

impl PullRequestsView {
    /// How many are open, once `gh` has said.
    pub fn count(&self) -> Option<usize> {
        match &self.pull_requests {
            Listed::Open(prs) => Some(prs.len()),
            _ => None,
        }
    }

    /// A right click's choices: a new group for it, the other agent, or the pull request on GitHub.
    fn menu_facts(&self, pr: &OpenPullRequest, other: Option<Agent>, cx: &mut Context<Self>) -> Vec<crate::menu::Fact> {
        let mark = |name: &'static str| chrome::icon(name, icon::SM, theme::color(color::INK_MUTED));
        let close = cx.weak_entity();
        let mut facts = Vec::new();
        let (workspace, picked) = (self.workspace.clone(), pr.clone());
        facts.push(crate::menu::Fact::new(mark("plus"), "Start in new group…").act(move |window, cx| {
            let (pr, agent) = (picked.clone(), crate::agent_choice::current(cx));
            let _ = workspace.update(cx, |_, cx| {
                Workspace::ask_group_name(
                    format!("#{} {}", pr.number, pr.title),
                    move |this, group, window, cx| {
                        this.go_to_group(group, window, cx);
                        this.start_pull_request(pr.clone(), agent, window, cx);
                    },
                    window,
                    cx,
                );
            });
        }));
        if let Some(agent) = other {
            let (workspace, picked) = (self.workspace.clone(), pr.clone());
            facts.push(
                crate::menu::Fact::new(
                    chrome::agent_mark(agent, icon::SM, theme::color(color::INK_MUTED)),
                    format!("Start with {}", agent.name()),
                )
                .act(move |window, cx| {
                    let _ = workspace
                        .update(cx, |workspace, cx| workspace.start_pull_request(picked.clone(), agent, window, cx));
                }),
            );
        }
        let url = pr.url.clone();
        facts.push(crate::menu::Fact::new(mark("external-link"), "Open on GitHub").act(move |_, _| {
            let _ = std::process::Command::new("open").arg(&url).spawn();
        }));
        let _ = close;
        facts
    }

    /// A pull request: its title across the whole width, then one quiet line (its checks' icon,
    /// author, when, draft). Clicking opens its pane, or starts it in the group showing (⌥: the
    /// other agent); the mark at the right says which, an arrow when a pane works on it, else the
    /// agent's mark, under the pointer. A right click offers the rest.
    fn row(
        &self,
        index: usize,
        pr: &OpenPullRequest,
        pane: Option<akyba_core::layout::TabId>,
        (default, other): (Agent, Option<Agent>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let faint = theme::color(color::INK_FAINT);
        let hover = gpui_kit::SharedString::from(format!("pull-request-{index}"));
        let mut about = vec![div().child(pr.author.clone())];
        if let Some(updated) = pr.updated {
            about.push(div().child(ago(unix_now() - updated)));
        }
        if pr.draft {
            about.push(div().text_color(faint.opacity(0.7)).child("draft"));
        }
        let mark = match pane {
            Some(_) => chrome::icon("arrow-up-right", icon::SM, theme::color(color::INK_MUTED)).into_any_element(),
            None => div()
                .invisible()
                .group_hover(hover.clone(), gpui_kit::Styled::visible)
                .child(chrome::agent_mark(default, icon::SM, theme::color(color::INK_MUTED)))
                .into_any_element(),
        };
        let (workspace, picked) = (self.workspace.clone(), pr.clone());
        div()
            .id(("pull-request", index))
            .group(hover)
            .flex()
            .items_start()
            .gap(len(space::SPACE_2))
            .px(len(space::SPACE_2))
            .py(len(space::SPACE_2))
            .rounded(theme::corner(akyba_design::radius::RADIUS_SM))
            .cursor_pointer()
            .hover(|s| s.bg(theme::fill_hover()))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .flex_col()
                    .gap(len(space::SPACE_1))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(len(space::SPACE_2))
                            .text_scale(text::LABEL)
                            .child(div().flex_none().text_color(faint).child(format!("#{}", pr.number)))
                            .child(
                                div().flex_1().min_w_0().text_color(theme::color(color::INK)).child(pr.title.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(len(space::SPACE_2))
                            .text_scale(text::META)
                            .text_color(faint)
                            .children(
                                checks(pr).map(|(name, tone, _)| chrome::icon(name, icon::SM, theme::color(tone))),
                            )
                            .children(about),
                    ),
            )
            .child(div().flex().flex_none().items_center().h(px(text::LABEL.line_height)).child(mark))
            .on_click(move |event, window, cx| {
                let agent = if event.modifiers().alt { other.unwrap_or(default) } else { default };
                let pr = picked.clone();
                let _ = workspace.update(cx, |workspace, cx| match pane {
                    // A pane already works on it: that pane comes forward, in its group.
                    Some(tab) => workspace.go_to_tab(tab, window, cx),
                    None => workspace.start_pull_request(pr, agent, window, cx),
                });
            })
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    this.menu = Some((index, event.position));
                    cx.notify();
                }),
            )
    }
}

impl Render for PullRequestsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let quiet = |said: &str| {
            div()
                .py(len(space::SPACE_3))
                .px(len(space::SPACE_2))
                .text_scale(text::LABEL)
                .text_color(theme::color(color::INK_MUTED))
                .child(said.to_owned())
        };
        let Some(workspace) = self.workspace.upgrade() else { return div() };
        let default = crate::agent_choice::current(cx);
        let other = crate::agent_choice::ready(cx).into_iter().find(|agent| *agent != default);
        let mut list = div().id("pull-requests").flex().flex_col().size_full().overflow_y_scroll();
        let prs = match &self.pull_requests {
            Listed::Asking => {
                list = list.child(quiet("Asking GitHub…"));
                Vec::new()
            }
            Listed::Unknown => {
                list = list.child(quiet("GitHub's gh couldn't list them."));
                Vec::new()
            }
            Listed::Open(prs) if prs.is_empty() => {
                list = list.child(quiet("No open pull requests."));
                Vec::new()
            }
            Listed::Open(prs) => prs.clone(),
        };
        for (index, pr) in prs.iter().enumerate() {
            let pane = workspace.read(cx).pane_for_pull_request(pr);
            list = list.child(self.row(index, pr, pane, (default, other), cx));
        }
        let menu = self.menu.and_then(|(index, position)| {
            let pr = prs.get(index)?;
            let facts = self.menu_facts(pr, other, cx);
            let close = cx.weak_entity();
            Some(crate::menu::facts_at(
                "pull-request-menu",
                facts,
                position,
                move |_, cx| {
                    let _ = close.update(cx, |this, cx| {
                        this.menu = None;
                        cx.notify();
                    });
                },
                cx,
            ))
        });
        div().size_full().child(list).children(menu)
    }
}
