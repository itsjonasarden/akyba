//! The menus of a pane and a repo: what they list and what picking an item does.

use super::*;

impl Workspace {
    /// The menu of a pane, as it stands: maximised or not, with a pull request or not.
    pub(super) fn menu_for_pane(&self, cell: CellId, cx: &gpui_kit::App) -> Vec<menu::Item> {
        let tab = self.layout.cell(cell).map(|cell| cell.active);
        let view = tab
            .filter(|tab| self.agent_in(*tab).is_some())
            .map(|tab| if self.shows_conversation(tab, cx) { PaneView::Conversation } else { PaneView::Terminal });
        pane_menu(self.layout.maximized == Some(cell), tab.and_then(|tab| self.pull_request_of(tab)).is_some(), view)
    }

    /// Opens the repo's actions at `position`, as a right click would, for spikes.
    pub fn open_repo_menu_at(&mut self, position: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut Context<Self>) {
        self.repo_menu_at = Some(position);
        cx.notify();
    }

    /// The repo's actions where a right click on its tab, or on Files, asked for them: its
    /// worktrees, attempts and history, and its database diagram and dbt lineage when it has them.
    pub(super) fn render_repo_menu_at(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let position = self.repo_menu_at?;
        let items = self.menu_items(OpenMenu::Repo, cx);
        let this = cx.weak_entity();
        Some(menu::render_at(
            "repo-menu-at",
            items,
            position,
            |action, window, cx| window.dispatch_action(action, cx),
            move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.repo_menu_at = None;
                    cx.notify();
                });
            },
            cx,
        ))
    }

    /// Opens a button's menu, or closes it when it's the one open.
    pub(super) fn toggle_menu(&mut self, which: OpenMenu, cx: &mut Context<Self>) {
        let just_closed = self
            .menu_dismissed
            .take()
            .is_some_and(|(closed, at)| closed == which && at.elapsed() < Duration::from_millis(400));
        self.open_menu = (self.open_menu != Some(which) && !just_closed).then_some(which);
        cx.notify();
    }

    /// Does what was picked from a menu: a pane's menu acts on that pane, as its actions do on the
    /// focused one.
    pub(super) fn pick_from_menu(
        &mut self,
        which: OpenMenu,
        action: Box<dyn Action>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_menu = None;
        if let OpenMenu::Pane(cell)
        | OpenMenu::PullRequest(cell)
        | OpenMenu::Comments(cell)
        | OpenMenu::Simulator(cell)
        | OpenMenu::Checks(cell) = which
        {
            self.update_layout(window, cx, |layout| layout.focus_cell(cell));
        }
        if let OpenMenu::Group(index) = which {
            self.menu_group = Some(index);
        }
        cx.notify();
        window.dispatch_action(action, cx);
    }

    /// For a spike: opens a menu by name (`new-agent`, `pane`, `repo`, or `pr` and `comments`
    /// on the first pane that has them) and picks its `pick`th line.
    pub fn spike_menu(&mut self, name: &str, pick: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let first = |has: &dyn Fn(TabId) -> bool| self.layout.cells().find(|cell| has(cell.active)).map(|cell| cell.id);
        let which = match name {
            "new-agent" => OpenMenu::NewAgent,
            "repo" => OpenMenu::Repo,
            // The first group's ⋯, under Ungrouped.
            "group" => OpenMenu::Group(1),
            "ungrouped" => OpenMenu::Group(0),
            "pr" => match first(&|tab| self.pull_request_of(tab).is_some()) {
                Some(cell) => OpenMenu::PullRequest(cell),
                None => return,
            },
            "comments" => match first(&|tab| self.review_notes.get(&tab).is_some_and(|notes| notes.count() > 0)) {
                Some(cell) => OpenMenu::Comments(cell),
                None => return,
            },
            "checks" => match first(&|tab| !self.shown_checks(tab).is_empty()) {
                Some(cell) => OpenMenu::Checks(cell),
                None => return,
            },
            "simulator" => match self.layout.focused {
                Some(cell) => {
                    self.read_simulators(cx);
                    OpenMenu::Simulator(cell)
                }
                None => return,
            },
            _ => match self.layout.focused {
                Some(cell) => OpenMenu::Pane(cell),
                None => return,
            },
        };
        self.open_menu = Some(which);
        cx.notify();
        let items = self.menu_items(which, cx);
        if let Some(action) = pick.and_then(|index| items.into_iter().flatten().nth(index)).map(|(_, _, action)| action)
        {
            self.pick_from_menu(which, action, window, cx);
        }
    }

    /// A menu's actions.
    pub(super) fn menu_items(&self, which: OpenMenu, cx: &gpui_kit::App) -> Vec<menu::Item> {
        let tab = |cell: CellId| self.layout.cell(cell).map(|cell| cell.active);
        match which {
            OpenMenu::NewAgent => new_agent_menu(crate::git::github::known_ready()),
            OpenMenu::Pane(cell) => self.menu_for_pane(cell, cx),
            OpenMenu::RemotePane(_) => self.menu_for_remote_pane(),
            // Another Mac's repo: what can be done there; its worktrees, history and diagrams are
            // that Mac's own to open.
            OpenMenu::Repo if self.remote.is_some() => vec![
                Some(("file-plus", "New file", Box::new(crate::editor::files_view::NewFile))),
                Some(("folder-plus", "New folder", Box::new(crate::editor::files_view::NewFolder))),
                None,
                Some(("square-terminal", "New terminal", Box::new(RemoteNewTerminal))),
                Some(("layers", "New group", Box::new(RemoteNewGroup))),
            ],
            OpenMenu::Repo => {
                let views = self.roots.get(&self.root);
                repo_menu(
                    views.is_some_and(|views| views.has_schema),
                    views.is_some_and(|views| views.dbt_project.is_some()),
                )
            }
            OpenMenu::PullRequest(cell) => {
                let failed = tab(cell)
                    .and_then(|tab| self.pull_request_of(tab))
                    .is_some_and(|pr| pr.checks.state() == Some(ChecksState::Failed));
                let mut items: Vec<menu::Item> = Vec::new();
                if failed {
                    items.push(Some(("wrench", "Send them to the agent", Box::new(SendFailedChecks))));
                }
                items.push(Some(("external-link", "Open on GitHub", Box::new(OpenPullRequest))));
                items
            }
            OpenMenu::Comments(_) => vec![
                Some(("wrench", "Send them to the agent", Box::new(SendReviewComments))),
                Some(("external-link", "Open on GitHub", Box::new(OpenPullRequest))),
            ],
            OpenMenu::Simulator(_) => vec![Some(("smartphone", "Show the simulator", Box::new(ShowSimulator)))],
            // Its lines are its facts: each check's log, and sending a failed one to the agent.
            OpenMenu::Checks(_) => Vec::new(),
            OpenMenu::Group(index) => self.group_menu(index),
        }
    }

    /// What a menu says before its actions: the pane's work in its ⋯, the pull request or the
    /// comments in theirs.
    pub(super) fn menu_facts(
        &self,
        which: OpenMenu,
        cx: &mut Context<Self>,
    ) -> (Option<&'static str>, Vec<menu::Fact>) {
        let tab = |cell: CellId| self.layout.cell(cell).map(|cell| cell.active);
        match which {
            OpenMenu::Pane(cell) => {
                let mut facts = self.limit_facts(cell, cx);
                facts.extend(self.work_facts(cell, cx));
                let label = (!facts.is_empty()).then_some("This work");
                facts.extend(self.group_facts(cell, cx));
                (label, facts)
            }
            OpenMenu::PullRequest(cell) => {
                let facts = tab(cell).and_then(|tab| self.pull_request_of(tab)).map(|pr| {
                    let (name, tint) = pull_request_icon(pr);
                    let mark = chrome::icon(name, icon::SM, theme::color(tint));
                    if pr.checks.state() == Some(ChecksState::Failed) {
                        let count = pr.checks.failed.len();
                        let s = if count == 1 { "" } else { "s" };
                        let names = pr.checks.failed.iter().map(|check| check.name.as_str()).collect::<Vec<_>>();
                        menu::Fact::new(mark, format!("#{} · {count} check{s} failed", pr.number))
                            .detail(names.join(", "))
                    } else {
                        let fact = menu::Fact::new(mark, format!("#{} · {}", pr.number, pr.state.label()));
                        match checks_in_words(pr) {
                            Some(checks) => fact.detail(format!("{}\n{checks}", pr.title)),
                            None => fact.detail(pr.title.clone()),
                        }
                    }
                });
                (None, facts.into_iter().collect())
            }
            OpenMenu::Comments(cell) => {
                let number = tab(cell).and_then(|tab| self.pull_request_of(tab)).map(|pr| pr.number);
                let facts = tab(cell).and_then(|tab| self.review_notes.get(&tab)).map(|notes| {
                    let count = notes.count();
                    let s = if count == 1 { "" } else { "s" };
                    let mut people: Vec<&str> = notes
                        .threads
                        .iter()
                        .filter_map(|thread| thread.comments.first().map(|(author, _)| author.as_str()))
                        .chain(notes.changes_requested.iter().map(|(author, _)| author.as_str()))
                        .collect();
                    people.sort_unstable();
                    people.dedup();
                    // As the iPhone words it: "2 review comments on #158".
                    let words = match number {
                        Some(number) => format!("{count} review comment{s} on #{number}"),
                        None => format!("{count} review comment{s}"),
                    };
                    let fact = menu::Fact::new(faint("message-square"), words);
                    if people.is_empty() { fact } else { fact.detail(format!("From {}", people.join(", "))) }
                });
                (None, facts.into_iter().collect())
            }
            OpenMenu::Simulator(cell) => (Some("Simulator for this pane's agent"), self.simulator_facts(cell, cx)),
            OpenMenu::Checks(cell) => match tab(cell) {
                Some(tab) => {
                    let runs = self.shown_checks(tab);
                    (Some("Checks"), Self::check_facts(tab, runs.into_iter().rev(), cx))
                }
                None => (None, Vec::new()),
            },
            OpenMenu::NewAgent | OpenMenu::Repo | OpenMenu::RemotePane(_) | OpenMenu::Group(_) => (None, Vec::new()),
        }
    }

    /// The pane in front's tab: what a pane's menu acts on once it focused the pane. None while a
    /// linked Mac's repo shows, which hides this Mac's panes.
    pub(super) fn focused_tab(&self) -> Option<TabId> {
        if self.remote.is_some() {
            return None;
        }
        self.layout.focused.and_then(|cell| self.layout.cell(cell)).map(|cell| cell.active)
    }

    /// A button with its menu hanging under it while it's open.
    pub(super) fn with_menu(
        &self,
        which: OpenMenu,
        button: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let menu = (self.open_menu == Some(which)).then(|| {
            let items = self.menu_items(which, cx);
            let (label, facts) = self.menu_facts(which, cx);
            let workspace = cx.weak_entity();
            let pick = move |action: Box<dyn Action>, window: &mut Window, cx: &mut gpui_kit::App| {
                let _ = workspace.update(cx, |this, cx| this.pick_from_menu(which, action, window, cx));
            };
            let workspace = cx.weak_entity();
            let dismiss = move |_: &mut Window, cx: &mut gpui_kit::App| {
                let _ = workspace.update(cx, |this, cx| {
                    this.open_menu = None;
                    this.menu_dismissed = Some((which, Instant::now()));
                    cx.notify();
                });
            };
            menu::render("menu", label, facts, items, pick, dismiss, cx)
        });
        div().relative().flex_none().child(button).children(menu)
    }
}
