//! Pull requests, a section of the sidebar when `gh` is signed in: the repo's open ones from GitHub,
//! each with its state (the icon every place shows a pull request by), its checks, number, author and
//! when it last changed, over its title. A click opens its review (the Review page, its branch
//! checked out in a worktree of its own), as the review icon under the pointer does; ↗ opens it on
//! GitHub. A right click starts an agent on it, in a new group or with either agent. One that a pane
//! works on shows that agent's state instead, which opens the pane. A search above them narrows them as it's
//! typed, by number, title and description (`akyba_core::git::open_pull_requests::matches`); Escape
//! empties it.

use std::path::PathBuf;

use akyba_core::agents::Agent;
use akyba_core::git::open_pull_requests::OpenPullRequest;
use akyba_core::git::pull_request::{ChecksState, PrState};
use akyba_design::{color, icon, space, text};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div, prelude::FluentBuilder as _,
    px,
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
    /// Another Mac's `gh` couldn't, and why.
    Said(String),
    Open(Vec<OpenPullRequest>),
}

/// The pane working on a pull request, here or on a linked Mac, with its agent's state and which
/// agent it is.
#[derive(Clone)]
enum Working {
    Here(akyba_core::grid::layout::TabId, akyba_core::agents::state::AgentState, Option<Agent>),
    There(String, akyba_core::agents::state::AgentState, Option<Agent>),
}

impl Working {
    fn state(&self) -> (akyba_core::agents::state::AgentState, Option<Agent>) {
        match self {
            Self::Here(_, state, agent) | Self::There(_, state, agent) => (*state, *agent),
        }
    }
}

pub struct PullRequestsView {
    workspace: WeakEntity<Workspace>,
    /// The repo whose pull requests these are.
    pub repo: PathBuf,
    pull_requests: Listed,
    /// The row a right click opened its choices on, and where.
    menu: Option<(usize, gpui_kit::Point<gpui_kit::Pixels>)>,
    /// A spike shows Review on this one as if the pointer were on it (`AKYBA_PR_HOVER=168`).
    shown: Option<u64>,
    /// Another Mac's repo's (Machines): that Mac's key, and the panes there working on each, by
    /// number. Its `gh` lists them, and they start there.
    linked: Option<(u64, std::collections::HashMap<u64, String>)>,
    /// A spike's start happened (`AKYBA_START_PR`), so it isn't started again.
    started_for_spike: bool,
    /// The search over the list, made at its first draw, which has the window a field needs; with
    /// what redraws the list as it's typed.
    search: Option<(Entity<InputState>, Subscription)>,
}

impl PullRequestsView {
    pub fn new(workspace: WeakEntity<Workspace>, repo: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let asked = repo.clone();
        cx.spawn_in(window, async move |this, cx| {
            // A repo with no remote on GitHub has no pull requests to ask for: its section hides.
            let found = cx
                .background_spawn(async move {
                    crate::git::github::has_github_remote(&asked)
                        .then(|| crate::git::github::open_pull_requests(&asked))
                        .flatten()
                })
                .await;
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
                    let agent = crate::agents::agent_choice::current(cx);
                    let _ =
                        this.workspace.update(cx, |workspace, cx| workspace.start_pull_request(pr, agent, window, cx));
                }
                // The sidebar shows the section or not by what was found: it draws again.
                let _ = this.workspace.update(cx, |_, cx| cx.notify());
                cx.notify();
            });
        })
        .detach();
        let shown = std::env::var("AKYBA_PR_HOVER").ok().and_then(|number| number.parse().ok());
        Self {
            workspace,
            repo,
            pull_requests: Listed::Asking,
            menu: None,
            shown,
            linked: None,
            started_for_spike: false,
            search: None,
        }
    }

    /// The pull requests of another Mac's repo, as that Mac's `gh` lists them (Machines).
    pub fn linked(workspace: WeakEntity<Workspace>, machine: u64, repo: &str, cx: &mut Context<Self>) -> Self {
        let ask = akyba_core::phone::protocol::FromPhone::PullRequests { repo: repo.to_owned() };
        crate::machines::tell(machine, &ask, cx);
        Self {
            workspace,
            repo: PathBuf::from(repo),
            pull_requests: Listed::Asking,
            menu: None,
            shown: std::env::var("AKYBA_PR_HOVER").ok().and_then(|number| number.parse().ok()),
            linked: Some((machine, std::collections::HashMap::new())),
            started_for_spike: false,
            search: None,
        }
    }

    /// What the linked Mac listed.
    pub fn heard(
        &mut self,
        items: &[akyba_core::phone::remote::PullRequest],
        error: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some((_, panes)) = &mut self.linked else { return };
        *panes = items.iter().filter_map(|pr| Some((pr.number, pr.pane.clone()?))).collect();
        self.pull_requests = match error {
            Some(said) => Listed::Said(said.to_owned()),
            None => Listed::Open(items.iter().map(akyba_core::phone::remote::PullRequest::open).collect()),
        };
        // A spike starts one there by its number (`AKYBA_START_PR=168`), once.
        let wanted = std::env::var("AKYBA_START_PR").ok().and_then(|number| number.parse::<u64>().ok());
        if let (Some(number), Listed::Open(prs)) = (wanted, &self.pull_requests)
            && let Some(pr) = prs.iter().find(|pr| pr.number == number).cloned()
            && !self.linked.as_ref().is_some_and(|(_, panes)| panes.contains_key(&number))
            && !std::mem::replace(&mut self.started_for_spike, true)
        {
            let agent = crate::agents::agent_choice::current(cx);
            let workspace = self.workspace.clone();
            cx.defer(move |cx| {
                if let Some(window) = crate::workspace::front_window(cx) {
                    let _ = window.update(cx, |_, window, cx| {
                        let _ = workspace.update(cx, |workspace, cx| {
                            // `AKYBA_START_PR_GROUP=Review` starts it in a new group by that name.
                            match std::env::var("AKYBA_START_PR_GROUP") {
                                Ok(name) => workspace.start_in_new_remote_group(pr, agent, name, cx),
                                Err(_) => workspace.start_pull_request_anywhere(pr, agent, window, cx),
                            }
                        });
                    });
                }
            });
        }
        cx.notify();
    }

    /// The pane already working on `pr`, here or on the linked Mac.
    fn working_on(&self, pr: &OpenPullRequest, cx: &gpui_kit::App) -> Option<Working> {
        if let Some((machine, panes)) = &self.linked {
            let id = panes.get(&pr.number)?;
            let pane = crate::machines::get(*machine, cx)?.panes.iter().find(|pane| pane.id == *id)?;
            let agent = pane.agent.as_deref().and_then(akyba_core::phone::protocol::agent_named);
            return Some(Working::There(id.clone(), pane.state(), agent));
        }
        let workspace = self.workspace.upgrade()?;
        let workspace = workspace.read(cx);
        let tab = workspace.pane_for_pull_request(pr)?;
        Some(Working::Here(tab, workspace.tab_state(tab, cx), workspace.agent_in(tab)))
    }
}

/// A pull request's checks as a mark: passing a green tick, failing a red cross, running a faint
/// ringed dot (round, so it isn't read as an agent's square); none without checks.
fn checks_mark(pr: &OpenPullRequest) -> Option<gpui_kit::AnyElement> {
    Some(match pr.checks.state()? {
        ChecksState::Failed => chrome::icon("x", icon::SM, theme::color(color::RED)).into_any_element(),
        ChecksState::Passed => chrome::icon("check", icon::SM, theme::color(color::TERM_GREEN)).into_any_element(),
        ChecksState::Running => chrome::icon("circle-dot", icon::SM, theme::color(color::INK_FAINT)).into_any_element(),
    })
}

/// Who works on a pull request and how it's doing, in words: "Claude Code needs you".
fn working_words(agent: Option<Agent>, state: akyba_core::agents::state::AgentState) -> String {
    use akyba_core::agents::state::AgentState;
    let who = agent.map_or("Its agent", Agent::name);
    match state {
        AgentState::NeedsYou => format!("{who} needs you"),
        AgentState::Working => format!("{who} is working"),
        AgentState::YourTurn => format!("{who} is done: your turn"),
        AgentState::Error => format!("{who} stopped on an error"),
        AgentState::Idle => format!("{who} is waiting"),
        AgentState::Shell => "A pane works on it".to_owned(),
    }
}

/// What a pull request's checks are, in words, for its mark's tooltip.
fn checks_words(pr: &OpenPullRequest) -> Option<&'static str> {
    Some(match pr.checks.state()? {
        ChecksState::Failed => "Checks failed",
        ChecksState::Passed => "Checks passed",
        ChecksState::Running => "Checks running",
    })
}

/// How long ago, in words.
fn ago(seconds: i64) -> String {
    match seconds {
        ..3_600 => format!("{} min ago", (seconds / 60).max(1)),
        3_600..86_400 => format!("{} h ago", seconds / 3_600),
        _ => crate::git::worktrees_view::ago(seconds),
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
    /// Whether the search shows: once there are pull requests to look through.
    pub fn searchable(&self) -> bool {
        matches!(&self.pull_requests, Listed::Open(prs) if !prs.is_empty())
    }

    /// The search field, made the first time it's needed. A spike types in it
    /// (`AKYBA_PR_SEARCH=filter`).
    fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some((search, _)) = &self.search {
            return search.clone();
        }
        let search = cx.new(|cx| {
            let field = InputState::new(window, cx).placeholder("Search pull requests");
            match std::env::var("AKYBA_PR_SEARCH") {
                Ok(typed) => field.default_value(typed),
                Err(_) => field,
            }
        });
        let events = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                // A right click's choices are for a row the new search may have moved.
                this.menu = None;
                cx.notify();
            }
        });
        self.search = Some((search.clone(), events));
        search
    }

    /// How many are open, once `gh` has said.
    pub fn count(&self) -> Option<usize> {
        match &self.pull_requests {
            Listed::Open(prs) => Some(prs.len()),
            _ => None,
        }
    }

    /// A right click's choices: a new group for it, the other agent, or the pull request on GitHub.
    fn menu_facts(
        &self,
        pr: &OpenPullRequest,
        (default, other): (Agent, Option<Agent>),
        cx: &mut Context<Self>,
    ) -> Vec<crate::shell::menu::Fact> {
        let mark = |name: &'static str| chrome::icon(name, icon::SM, theme::color(color::INK_MUTED));
        let close = cx.weak_entity();
        let mut facts = Vec::new();
        let (workspace, picked) = (self.workspace.clone(), pr.clone());
        // Another Mac's: the group is made there, and the work starts in it once that Mac lists it.
        if self.linked.is_some() {
            let (workspace, picked) = (self.workspace.clone(), pr.clone());
            facts.push(crate::shell::menu::Fact::new(mark("plus"), "Start in new group…").act(move |window, cx| {
                let agent = crate::agents::agent_choice::current(cx);
                let _ = workspace.update(cx, |_, cx| {
                    Workspace::start_pull_request_in_new_remote_group(picked.clone(), agent, window, cx);
                });
            }));
        }
        let here = self.linked.is_none();
        facts.extend(here.then(|| {
            crate::shell::menu::Fact::new(mark("plus"), "Start in new group…").act(move |window, cx| {
                let (pr, agent) = (picked.clone(), crate::agents::agent_choice::current(cx));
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
            })
        }));
        for agent in std::iter::once(default).chain(other) {
            let (workspace, picked) = (self.workspace.clone(), pr.clone());
            facts.push(
                crate::shell::menu::Fact::new(
                    chrome::agent_mark(agent, icon::SM, theme::color(color::INK_MUTED)),
                    format!("Start with {}", agent.name()),
                )
                .act(move |window, cx| {
                    let _ = workspace.update(cx, |workspace, cx| {
                        workspace.start_pull_request_anywhere(picked.clone(), agent, window, cx);
                    });
                }),
            );
        }
        let url = pr.url.clone();
        // Another Mac's list may not say where it is on GitHub.
        facts.extend((!url.is_empty()).then(|| {
            crate::shell::menu::Fact::new(mark("external-link"), "Open on GitHub").act(move |_, _| {
                let _ = std::process::Command::new("open").arg(&url).spawn();
            })
        }));
        let _ = close;
        facts
    }

    /// The right of a row, under the pointer (or for a spike, `shown`): ↗ opens it on GitHub, then
    /// the agent's mark starts Review with it (⌥: the other agent). One an agent works on shows that
    /// agent's state instead, always, which opens its pane.
    fn row_side(
        &self,
        index: usize,
        pr: &OpenPullRequest,
        pane: Option<Working>,
        _: (Agent, Option<Agent>),
        shown: bool,
        hover: &gpui_kit::SharedString,
    ) -> gpui_kit::AnyElement {
        let url = pr.url.clone();
        let has_url = !url.is_empty();
        let github = div()
            .when(!has_url, gpui_kit::Styled::hidden)
            .when(!shown, |side| side.invisible().group_hover(hover.clone(), gpui_kit::Styled::visible))
            .child(
                chrome::icon_button(("pull-request-github", index), "arrow-up-right", true)
                    .tooltip(chrome::tip("Open on GitHub"))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let _ = std::process::Command::new("open").arg(&url).spawn();
                    }),
            );
        let main = if let Some(working) = pane {
            let (agent_state, agent) = working.state();
            let workspace = self.workspace.clone();
            // The agent working on it, by its own mark in its state's colour, so the mark says both
            // who and how it's doing; a pane whose agent isn't known shows the state alone.
            let mark = match agent {
                Some(agent) => chrome::agent_mark(agent, icon::MD, chrome::state_color(agent_state)).into_any_element(),
                None => chrome::state_mark(agent_state).into_any_element(),
            };
            let tip = format!("{} · open its pane", working_words(agent, agent_state));
            chrome::mark_button(("pull-request-pane", index), mark)
                .tooltip(crate::chrome::tip_saying(tip))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let _ = workspace.update(cx, |workspace, cx| match &working {
                        Working::Here(tab, ..) => workspace.go_to_tab(*tab, window, cx),
                        Working::There(id, ..) => workspace.focus_remote_pane(id, window, cx),
                    });
                })
                .into_any_element()
        } else {
            // Its review: its branch checked out in a worktree of its own, read in the middle.
            let (workspace, picked) = (self.workspace.clone(), pr.clone());
            div()
                .relative()
                .when(!shown, |side| side.invisible().group_hover(hover.clone(), gpui_kit::Styled::visible))
                .child(
                    chrome::icon_button(("pull-request-review", index), "diff", true)
                        .tooltip(crate::chrome::tip_saying(format!("Review #{}", pr.number)))
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            let pr = picked.clone();
                            let _ = workspace.update(cx, |workspace, cx| workspace.review_pull_request(pr, window, cx));
                        }),
                )
                .child(crate::shell::tour::on_control("pull-request-review"))
                .into_any_element()
        };
        div().flex().items_center().child(github).child(main).into_any_element()
    }

    /// A pull request: one quiet line (its state's icon, its checks, number, author, when), then its
    /// title, up to two lines. A click opens it on GitHub. At the right, `row_side`. A right click
    /// offers the rest.
    fn row(
        &self,
        index: usize,
        pr: &OpenPullRequest,
        pane: Option<Working>,
        agents: (Agent, Option<Agent>),
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let faint = theme::color(color::INK_FAINT);
        let hover = gpui_kit::SharedString::from(format!("pull-request-{index}"));
        let state = if pr.draft { PrState::Draft } else { PrState::Open };
        let (name, tone) = crate::workspace::pull_request_look(state, pr.checks.state());
        let mut about = div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .text_scale(text::META)
            // Every word on the line in the same line box, the author's too, so they share a baseline.
            .line_height(px(text::META.line_height))
            .text_color(faint)
            .child(
                div()
                    .id(("pull-request-state", index))
                    .child(chrome::icon(name, icon::SM, theme::color(tone)))
                    .tooltip(chrome::tip(if pr.draft { "Draft" } else { "Open" })),
            );
        if let Some(mark) = checks_mark(pr) {
            about = about.child(
                div()
                    .id(("pull-request-checks", index))
                    .child(mark)
                    .tooltip(chrome::tip(checks_words(pr).unwrap_or_default())),
            );
        }
        about = about
            .child(div().text_color(theme::color(color::INK_MUTED)).child(format!("#{}", pr.number)))
            // The author whole or not at all: it wraps past the box's one clipped line when it doesn't
            // fit beside the empty first item, so a narrow sidebar never shows a lone "…". It's in the
            // row's tooltip and right-click either way.
            .child(
                div()
                    .min_w_0()
                    .h(px(text::META.line_height))
                    .overflow_hidden()
                    .flex()
                    .flex_wrap()
                    .child(div().w(px(0.)).h(px(text::META.line_height)))
                    .child(div().flex_none().whitespace_nowrap().child(pr.author.clone())),
            );
        if let Some(updated) = pr.updated {
            about = about.child(div().flex_none().child(ago(unix_now() - updated)));
        }
        let shown = self.shown == Some(pr.number);
        let side = self.row_side(index, pr, pane, agents, shown, &hover);
        let (workspace, picked) = (self.workspace.clone(), pr.clone());
        let linked = self.linked.is_some();
        let url = pr.url.clone();
        div()
            .id(("pull-request", index))
            .group(hover)
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .px(chrome::card_row_inset(space::SPACE_2))
            .py(len(space::SPACE_2))
            .rounded(theme::corner(akyba_design::radius::RADIUS_SM))
            .cursor_pointer()
            .hover(|s| s.bg(theme::fill_hover()))
            .when(shown, |row| row.bg(theme::fill_hover()))
            .child(
                div().flex().flex_1().min_w_0().flex_col().gap(len(space::SPACE_1)).child(about).child(
                    div()
                        .min_w_0()
                        .text_scale(text::LABEL)
                        .text_color(chrome::row_name())
                        // Two lines at most, the second ending in … when the title is longer, so a
                        // narrow sidebar never cuts a word off at its edge.
                        .line_clamp(2)
                        .text_ellipsis()
                        .child(pr.title.clone()),
                ),
            )
            .child(div().flex_none().child(side))
            // This Mac's opens its review; a linked Mac's, its page on GitHub.
            .on_click(move |_, window, cx| {
                if linked {
                    let _ = std::process::Command::new("open").arg(&url).spawn();
                    return;
                }
                let pr = picked.clone();
                let _ = workspace.update(cx, |workspace, cx| workspace.review_pull_request(pr, window, cx));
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
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let quiet = |said: &str| {
            div()
                .py(len(space::SPACE_3))
                .px(chrome::card_row_inset(space::SPACE_2))
                .text_scale(text::LABEL)
                .text_color(theme::color(color::INK_MUTED))
                .child(said.to_owned())
        };
        if self.workspace.upgrade().is_none() {
            return div();
        }
        let default = crate::agents::agent_choice::current(cx);
        let other = crate::agents::agent_choice::ready(cx).into_iter().find(|agent| *agent != default);
        let search = self.searchable().then(|| self.search(window, cx));
        let query = search.as_ref().map(|search| search.read(cx).value().to_string()).unwrap_or_default();
        // To the card's inner edges, so a row's fill is; its rows are padded by as much.
        let mut list =
            chrome::card_list(div().id("pull-requests").flex().flex_col().flex_1().min_h_0().overflow_y_scroll())
                // Down to the card's inner edge too, so a row at the bottom fills to it.
                .mb(px(0.) - chrome::card_bleed());
        let prs = match &self.pull_requests {
            Listed::Asking => {
                list = list.child(quiet("Asking GitHub…"));
                Vec::new()
            }
            Listed::Unknown => {
                list = list.child(quiet("GitHub's gh couldn't list them."));
                Vec::new()
            }
            Listed::Said(said) => {
                list = list.child(quiet(said));
                Vec::new()
            }
            Listed::Open(prs) if prs.is_empty() => {
                list = list.child(quiet("No open pull requests."));
                Vec::new()
            }
            Listed::Open(prs) => {
                let found: Vec<OpenPullRequest> = prs.iter().filter(|pr| pr.matches(&query)).cloned().collect();
                if found.is_empty() {
                    list = list.child(quiet("No pull request matches."));
                }
                found
            }
        };
        for (index, pr) in prs.iter().enumerate() {
            let pane = self.working_on(pr, cx);
            let row = self.row(index, pr, pane, (default, other), cx);
            // The first row, for the hint pull requests get the first time they show.
            list = list.child(
                div()
                    .relative()
                    .child(row)
                    .when(index == 0, |row| row.child(crate::shell::tour::target("pull-request"))),
            );
        }
        let menu = self.menu.and_then(|(index, position)| {
            let pr = prs.get(index)?;
            let facts = self.menu_facts(pr, (default, other), cx);
            let close = cx.weak_entity();
            Some(crate::shell::menu::facts_at(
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
        // The search on a line of its own over the list, as the issues panel has it; Escape empties
        // it before it does anything else.
        let field = search.map(|search| {
            let clears = search.clone();
            div()
                .flex_none()
                // Right under the section's heading, as the issues panel's field is under its
                // title: the column's gap is all there is between them.
                .capture_key_down(cx.listener(move |_, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" && !clears.read(cx).value().is_empty() {
                        clears.update(cx, |search, cx| search.set_value("", window, cx));
                        cx.stop_propagation();
                    }
                }))
                .child(chrome::panel_search_field(&search))
        });
        div().size_full().flex().flex_col().gap(len(space::SPACE_1)).children(field).child(list).children(menu)
    }
}
