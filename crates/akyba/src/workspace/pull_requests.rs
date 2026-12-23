//! Pull requests and their checks: starting work on one, the checks chip, fixing CI and review notes.

use super::*;

impl Workspace {
    /// The repo's open pull requests under the files, foldable: a header (a chevron, "Pull requests"
    /// and the count) that folds it, and the list, as tall as its pull requests up to the sidebar's
    /// share for it (`most`).
    pub(super) fn render_pull_requests_section(
        &self,
        most: Option<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let view = self.shown_pull_requests(cx)?;
        Some(self.pull_requests_section(view, most, cx))
    }

    /// This Mac's repo's pull requests, when the sidebar shows them: hidden while `gh` isn't
    /// signed in, and for a repo with no remote on GitHub.
    pub(super) fn shown_pull_requests(
        &self,
        cx: &gpui_kit::App,
    ) -> Option<Entity<crate::git::pull_requests_view::PullRequestsView>> {
        self.pull_requests_view.clone().filter(|view| {
            crate::git::github::known_ready() && crate::git::github::on_github(&view.read(cx).repo) != Some(false)
        })
    }

    /// How tall a pull requests list would be whole: a pull request is its title and a line under
    /// it, and the search over the list takes a control's height and the gaps over and under it.
    /// It follows every open pull request, not what the search found, so the sidebar doesn't move
    /// as it's typed. Before the sidebar has measured its room, eight at most.
    pub(super) fn pull_requests_want(
        view: &Entity<crate::git::pull_requests_view::PullRequestsView>,
        most: Option<usize>,
        cx: &gpui_kit::App,
    ) -> f32 {
        let count = view.read(cx).count().unwrap_or(1).max(1).min(most.unwrap_or(usize::MAX));
        let rows = f32::from(u16::try_from(count).unwrap_or(u16::MAX));
        let search =
            if view.read(cx).searchable() { chrome::CONTROL_HEIGHT + 2. * akyba_design::space::SPACE_1 } else { 0. };
        akyba_design::size::ROW * 2. * rows + search
    }

    /// The Pull requests section around a list: this Mac's repo's, or a linked Mac's.
    pub(super) fn pull_requests_section(
        &self,
        view: Entity<crate::git::pull_requests_view::PullRequestsView>,
        most: Option<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let count = view.read(cx).count();
        let open = self.section_open("pull-requests");
        let height = match most {
            Some(most) => px(Self::pull_requests_want(&view, None, cx).min(f32::from(most))),
            None => px(Self::pull_requests_want(&view, Some(8), cx)),
        };
        let header = chrome::section_header("pull-requests-section", open, "Pull requests", chrome::row_name(), count)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_section("pull-requests", cx)));
        if !open {
            self.sidebar_room.forget(sidebar_room::Section::PullRequests);
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .child(header)
            .when(open, |section| {
                section.child(
                    div()
                        .relative()
                        .flex_none()
                        .h(height)
                        .child(view)
                        .child(self.sidebar_room.probe(sidebar_room::Section::PullRequests)),
                )
            })
            .into_any_element()
    }

    /// Starts an agent on a pull request in the repo showing: on the linked Mac when it's that
    /// Mac's, in the group showing there; else here, as Start does.
    pub fn start_pull_request_anywhere(
        &mut self,
        pr: akyba_core::git::open_pull_requests::OpenPullRequest,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remote.is_none() {
            self.start_pull_request(pr, agent, window, cx);
            return;
        }
        self.start_pull_request_anywhere_now(&pr, agent, cx);
    }

    /// Starts an agent on a pull request on the linked Mac showing, in the group showing there.
    pub(super) fn start_pull_request_anywhere_now(
        &mut self,
        pr: &akyba_core::git::open_pull_requests::OpenPullRequest,
        agent: Agent,
        cx: &mut Context<Self>,
    ) {
        let Some((key, repo)) = self.remote.clone() else { return };
        let start = akyba_core::phone::protocol::FromPhone::StartPullRequest {
            repo: repo.clone(),
            number: pr.number,
            agent: Some(akyba_core::phone::protocol::agent_name(agent).to_owned()),
            group: self.remote_group.clone(),
            account: self.remote_account(agent),
        };
        crate::machines::tell(key, &start, cx);
        // Which pane works on it shows once it's started.
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            cx.update(|cx| {
                crate::machines::tell(key, &akyba_core::phone::protocol::FromPhone::PullRequests { repo }, cx);
            });
        })
        .detach();
    }

    /// ⌘R: folds the sidebar's Pull requests when it shows, else shows the sidebar with it open.
    pub(super) fn toggle_pull_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.panels.sidebar && self.section_open("pull-requests") {
            self.toggle_section("pull-requests", cx);
        } else {
            self.show_pull_requests(window, cx);
        }
    }

    /// Opens the sidebar's Pull requests, for spikes.
    pub fn open_pull_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show_pull_requests(window, cx);
    }

    /// The Pull requests section of the sidebar open, for the selected repo, the sidebar showing.
    pub(super) fn show_pull_requests(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panels.sidebar = true;
        if !self.section_open("pull-requests") {
            self.toggle_section("pull-requests", cx);
        }
        self.refresh_pull_requests_view(window, cx);
        cx.notify();
    }

    /// Makes the Pull requests tab again when it shows another repo's (or none yet).
    #[profiling::function]
    pub(super) fn refresh_pull_requests_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Made as soon as gh is known to be signed in, so the tab's count shows before it's opened.
        if !crate::git::github::known_ready()
            || self.pull_requests_view.as_ref().is_some_and(|view| view.read(cx).repo == self.project)
        {
            return;
        }
        let (workspace, repo) = (cx.weak_entity(), self.project.clone());
        self.pull_requests_view =
            Some(cx.new(|cx| crate::git::pull_requests_view::PullRequestsView::new(workspace, repo, window, cx)));
    }

    /// The pane already working on `pr`: one named after it, or on its branch.
    pub fn pane_for_pull_request(&self, pr: &akyba_core::git::open_pull_requests::OpenPullRequest) -> Option<TabId> {
        let named = format!("#{} ", pr.number);
        let branch = akyba_core::git::open_pull_requests::branch(pr);
        self.all_tabs().into_iter().find(|tab| {
            self.names.get(tab).is_some_and(|name| name.starts_with(&named))
                || self
                    .checkouts
                    .get(tab)
                    .is_some_and(|checkout| checkout.branch == pr.branch || checkout.branch == branch)
        })
    }

    /// Starts `agent` on an open pull request: its branch, fetched off the main thread, checked out
    /// in a worktree of its own, in a pane named after it, in the group showing or a new one named
    /// after it, as chosen.
    pub fn start_pull_request(
        &mut self,
        pr: akyba_core::git::open_pull_requests::OpenPullRequest,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let repo = self.project.clone();
        Self::start_pull_request_in(repo, pr, agent, None, Box::new(|_, _| {}), window, cx);
    }

    /// Starts `agent` on `pr` in `repo`, in `group` when one is given, then tells `started` the
    /// pane, or none when it didn't start (a phone waits for it).
    pub fn start_pull_request_in(
        repo: PathBuf,
        pr: akyba_core::git::open_pull_requests::OpenPullRequest,
        agent: Agent,
        group: Option<PathBuf>,
        started: Started,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let branch = akyba_core::git::open_pull_requests::branch(&pr);
        cx.spawn_in(window, async move |this, cx| {
            let fetched = {
                let (repo, branch) = (repo.clone(), branch.clone());
                cx.background_spawn(async move { crate::git::github::fetch_pull_request(&repo, pr.number, &branch) })
                    .await
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(why) = fetched {
                    notify::post(
                        &format!("pull-request-{}", pr.number),
                        &format!("#{} didn't start", pr.number),
                        &why,
                        false,
                    );
                    started(None, cx);
                    return;
                }
                let name = format!("#{} {}", pr.number, pr.title);
                let Some(tab) = this.start_work(&repo, (&branch, &pr.title), None, true, window, cx) else {
                    started(None, cx);
                    return;
                };
                if let Some(group) = group.filter(|group| this.has_group(group)) {
                    this.move_to_group(tab, group, window, cx);
                }
                started(Some(tab), cx);
                this.names.insert(tab, name);
                // Its first message, as the repo has it, the same for every agent.
                let template = this.settings.project(&repo).pull_request_message;
                let message = akyba_core::git::open_pull_requests::first_message(&template, &pr);
                this.type_into(tab, &agent.start(message.as_deref(), settings::shell_quote), cx);
            });
        })
        .detach();
    }

    /// The pull request a tab works on.
    pub(super) fn pull_request_of(&self, tab: TabId) -> Option<&PullRequest> {
        self.pull_requests.get(&tab)
    }

    /// Checks run, a line each: how it went, opening its log, and for a failed one a line that
    /// sends what it failed on to the agent in `tab`.
    pub(super) fn check_facts<'a>(
        tab: TabId,
        runs: impl Iterator<Item = &'a CheckRun>,
        cx: &mut Context<Self>,
    ) -> Vec<menu::Fact> {
        let mut facts = Vec::new();
        for run in runs {
            let (name, tint, words) = match &run.outcome {
                None => ("circle-dot", color::BLUE, "running".to_owned()),
                Some(outcome) if outcome.passed() => {
                    ("circle-check", color::TERM_GREEN, format!("passed in {} s", outcome.seconds))
                }
                Some(outcome) if outcome.no_tests => ("circle-x", color::RED, "ran no tests".to_owned()),
                Some(outcome) => ("circle-x", color::RED, format!("failed after {} s", outcome.seconds)),
            };
            let (workspace, log) = (cx.weak_entity(), run.log.clone());
            facts.push(
                menu::Fact::new(chrome::icon(name, icon::SM, theme::color(tint)), format!("{} {words}", run.name))
                    .detail(run.command.clone())
                    .open(move |window, cx| {
                        let _ = workspace.update(cx, |this, cx| {
                            if log.is_file() {
                                this.open_file(&log, window, cx);
                            }
                        });
                    }),
            );
            if run.outcome.as_ref().is_some_and(|outcome| !outcome.passed()) {
                let (workspace, name) = (cx.weak_entity(), run.name.clone());
                facts.push(
                    menu::Fact::new(faint("wrench"), format!("Send what {} failed on to the agent", run.name)).open(
                        move |window, cx| {
                            let _ = workspace.update(cx, |this, cx| this.send_check_failure(tab, &name, window, cx));
                        },
                    ),
                );
            }
        }
        facts
    }

    /// Runs a check in `checkout` in the background, its log kept beside Akyba's settings.
    pub fn run_check(&mut self, checkout: &Path, name: String, command: String, cx: &mut Context<Self>) {
        let folder: String =
            checkout.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let Some(log) = settings::data_dir().map(|dir| dir.join("checks").join(folder).join(format!("{name}.log")))
        else {
            return;
        };
        let runs = self.check_runs.entry(checkout.to_owned()).or_default();
        // The next check, once those shown have ended: theirs is old news. Started together, they
        // show together.
        if runs.iter().filter(|run| run.shown).all(|run| run.outcome.is_some()) {
            for run in runs.iter_mut() {
                run.shown = false;
            }
        }
        runs.retain(|run| run.name != name);
        runs.push(CheckRun {
            name: name.clone(),
            command: command.clone(),
            log: log.clone(),
            outcome: None,
            shown: true,
        });
        cx.notify();
        let checkout = checkout.to_owned();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_spawn({
                    let (checkout, log) = (checkout.clone(), log.clone());
                    async move { checks::run(&checkout, &command, &log) }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(run) =
                    this.check_runs.get_mut(&checkout).and_then(|runs| runs.iter_mut().find(|run| run.name == name))
                {
                    run.outcome = Some(outcome);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens the focused pane's pull request's description, to edit against the template.
    pub fn edit_pr_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.layout.focused_tab() else { return };
        let Some(number) = self.pull_request_of(tab).map(|pr| pr.number) else {
            let checkout = self.focused_checkout(cx);
            if let Some(tab) = self.recipe_tab(&checkout, "Description", window, cx) {
                self.note(
                    tab,
                    "This pane has no pull request yet: open one, and its description can be edited here.",
                    cx,
                );
            }
            return;
        };
        let checkout = self.focused_checkout(cx);
        crate::git::pr_body_view::open(cx.weak_entity(), checkout, number, window, cx);
    }

    /// Runs every check of the focused pane's checkout (for spikes).
    pub fn run_all_checks(&mut self, cx: &mut Context<Self>) {
        let checkout = self.focused_checkout(cx);
        let Ok((recipe, _)) = recipe::for_checkout(&checkout) else { return };
        for (name, command) in recipe.checks {
            self.run_check(&checkout, name, command, cx);
        }
    }

    /// Hands a failed check, summed up, to the agent in a pane.
    pub(super) fn send_check_failure(&mut self, tab: TabId, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(checkout) = self.checkouts.get(&tab).map(|checkout| checkout.root.clone()) else { return };
        let Some(run) = self.check_runs.get(&checkout).and_then(|runs| runs.iter().find(|run| run.name == name)) else {
            return;
        };
        let Some(outcome) = &run.outcome else { return };
        let message = checks::failure_message(&run.name, &run.command, outcome, &run.log);
        self.send_to_agent(&checkout, &message, window, cx);
    }

    /// The checks a pane's header shows: those run in its checkout that are still news, oldest first.
    pub(super) fn shown_checks(&self, tab: TabId) -> Vec<&CheckRun> {
        let runs = self.checkouts.get(&tab).and_then(|checkout| self.check_runs.get(&checkout.root));
        runs.into_iter().flatten().filter(|run| run.shown).collect()
    }

    /// The checks run in the pane's checkout, while they're news: one mark for all of them, a red
    /// cross when one failed, else the blue working mark while one runs, else a green tick. Its
    /// tooltip names each; a click opens them, with their logs and, for a failed one, sending it to
    /// the agent.
    pub(super) fn render_check_chip(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let runs = self.shown_checks(cell.active);
        if runs.is_empty() {
            return None;
        }
        let failed = |run: &&CheckRun| run.outcome.as_ref().is_some_and(|outcome| !outcome.passed());
        let mark = if runs.iter().any(failed) {
            chrome::icon("circle-x", icon::SM, theme::color(color::RED)).into_any_element()
        } else if runs.iter().any(|run| run.outcome.is_none()) {
            chrome::state_mark(AgentState::Working).into_any_element()
        } else {
            chrome::icon("circle-check", icon::SM, theme::color(color::STATUS_YOUR_TURN)).into_any_element()
        };
        let tip = runs
            .iter()
            .map(|run| {
                let how = match &run.outcome {
                    None => "running",
                    Some(outcome) if outcome.passed() => "passed",
                    Some(_) => "failed",
                };
                format!("{} {how}", run.name)
            })
            .collect::<Vec<_>>()
            .join("\n");
        let which = OpenMenu::Checks(cell.id);
        let chip = div()
            .id(("check-chip", cell.id.key()))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(len(TAB_HEIGHT))
            .px(len(space::SPACE_2))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .hover(|s| s.bg(theme::fill_hover()))
            .when(self.open_menu == Some(which), |chip| chip.bg(theme::fill_pressed()))
            .child(mark)
            .tooltip(crate::chrome::tip_saying(tip))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(which, cx)));
        Some(self.with_menu(which, chip, cx).into_any_element())
    }

    /// When reviewers left things open on the pane's pull request: how many. A click opens its menu:
    /// who left them, then sending them to the agent or opening the pull request.
    pub(super) fn render_review_notes(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = cell.active;
        let count = self.review_notes.get(&tab)?.count();
        let s = if count == 1 { "" } else { "s" };
        let tip = format!("{count} open review comment{s} on the pull request");
        let which = OpenMenu::Comments(cell.id);
        let chip = div()
            .id(("review-notes", cell.id.key()))
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .h(len(TAB_HEIGHT))
            .px(len(space::SPACE_2))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .text_scale(text::META)
            .font_weight(crate::theme::name_weight())
            .text_color(theme::color(color::INK_MUTED))
            .hover(|s| s.bg(theme::fill_hover()))
            .when(self.open_menu == Some(which), |chip| chip.bg(theme::fill_pressed()))
            .child(chrome::icon("message-square", icon::SM, theme::color(color::INK_MUTED)))
            .child(count.to_string())
            .tooltip(crate::chrome::tip_saying(tip))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(which, cx)));
        Some(self.with_menu(which, chip, cx).into_any_element())
    }

    /// Hands what reviewers left open to the agent working in the pane.
    pub(super) fn send_review_notes(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(pr), Some(notes)) = (self.pull_request_of(tab), self.review_notes.get(&tab)) else { return };
        let message = pull_request::review_notes_message(pr, notes);
        let checkout = self
            .checkouts
            .get(&tab)
            .map(|checkout| checkout.root.clone())
            .or_else(|| self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone()));
        if let Some(checkout) = checkout {
            self.send_to_agent(&checkout, &message, window, cx);
        }
    }

    /// Hands a pane's failed checks to the agent working there.
    pub(super) fn fix_ci(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pr) = self.pull_request_of(tab) else { return };
        let message = pull_request::failed_checks_message(pr);
        let checkout = self
            .checkouts
            .get(&tab)
            .map(|checkout| checkout.root.clone())
            .or_else(|| self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone()));
        if let Some(checkout) = checkout {
            self.send_to_agent(&checkout, &message, window, cx);
        }
    }
}
