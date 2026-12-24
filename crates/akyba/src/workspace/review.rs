//! The Review page in the window: opening it on a branch (a pane's, a pull request's, the one the
//! sidebar shows), putting it in the grid's place with its sidebar and side panel, going back to the
//! agents, and handing what it sends to the agent's pane.

use super::*;
use akyba_core::review::front::Fronts;
use akyba_core::review::room;
use akyba_core::review::sending;

use crate::review::{ReviewEvent, ReviewPage, SendTarget, source};

/// A repo's review page, kept while its tab shows something else.
pub(super) struct OpenReview {
    pub page: Entity<ReviewPage>,
    _follows: [Subscription; 2],
    /// The editor beside the review (⌘E), apart from whether it shows over the agents.
    pub editor: bool,
}

/// The reviews open in the window: each repo tab's own, in front of its grid or put aside, so
/// switching tabs shows the tab's and switching back finds it where it was.
#[derive(Default)]
pub(super) struct Reviewing {
    /// In front: the grid, the sidebar and the side panel show the review's.
    pub fronts: Fronts<OpenReview>,
    /// How many lines each checkout's branch has left to read, for its panes' Review chip.
    pub lines: HashMap<PathBuf, usize>,
    /// Some while counting: true once asked to count again meanwhile, which it does when done.
    pub reading_lines: Option<bool>,
    /// The changes from elsewhere (`source::changes_elsewhere`) the counts are up to.
    pub lines_seen: u64,
    /// The widths the side panels were decided from this frame, for ⌘B and ⌘I.
    pub room: Option<room::Room>,
    /// Which side panels have room this frame, and which one is open over the middle.
    pub fit: room::Fit,
    /// The panel open over the middle, asked for with ⌘B, ⌘I or To send's chip.
    pub over: Option<room::Side>,
    /// The sidebar's and To send's widths as last shown, for while they're hidden.
    pub widths: Option<(f32, f32)>,
}

impl Workspace {
    /// The repo tab showing, whose review may be in front: none while a linked Mac's repo shows,
    /// which has its grid and never one of this Mac's reviews.
    fn shown_repo(&self) -> Option<&Path> {
        self.remote.is_none().then_some(self.project.as_path())
    }

    /// The review in front, when one is: the shown repo tab's own.
    pub(super) fn review_in_front(&self) -> Option<Entity<ReviewPage>> {
        self.reviewing.fronts.in_front(self.shown_repo()).map(|open| open.page.clone())
    }

    /// Whether the editor shows beside the review in front.
    pub(super) fn review_editor_shown(&self) -> bool {
        self.reviewing.fronts.in_front(self.shown_repo()).is_some_and(|open| open.editor)
    }

    /// The repo tab `subject`'s review belongs to; the one showing for a branch of no repo here.
    fn review_repo(&self, subject: &akyba_core::review::Subject) -> PathBuf {
        Fronts::<OpenReview>::owner(self.projects.iter().map(PathBuf::as_path), subject)
            .unwrap_or_else(|| self.project.clone())
    }

    /// Opens the review of `subject` in its repo's tab, or brings back the one already open for its
    /// checkout where it was. Another repo's tab, or a linked Mac's, gives way to that repo's.
    pub fn open_review(&mut self, subject: akyba_core::review::Subject, window: &mut Window, cx: &mut Context<Self>) {
        let repo = self.review_repo(&subject);
        let same = self.reviewing.fronts.get(&repo).is_some_and(|open| open.page.read(cx).reviews(&subject.checkout));
        if same {
            if let Some(open) = self.reviewing.fronts.get(&repo) {
                // Coming back to it: what the phone or another window changed meanwhile shows.
                open.page.update(cx, ReviewPage::reread);
            }
            self.reviewing.fronts.show(&repo);
        } else {
            let page = cx.new(|cx| ReviewPage::new(subject, cx));
            let redraw = cx.observe(&page, |_, _, cx| cx.notify());
            let of = repo.clone();
            let events =
                cx.subscribe_in(&page, window, move |this, page, event: &ReviewEvent, window, cx| match event {
                    ReviewEvent::Back => this.put_review_aside(&of, window, cx),
                    ReviewEvent::GoToPane(tab) => {
                        let tab = *tab;
                        this.put_review_aside(&of, window, cx);
                        this.go_to_tab(tab, window, cx);
                    }
                    ReviewEvent::StartAgent { message } => {
                        let checkout = page.read(cx).subject.checkout.clone();
                        this.start_review_agent(&of, &checkout, message, window, cx);
                    }
                    ReviewEvent::Ticked => this.read_review_lines(cx),
                    ReviewEvent::ToggleToSend => this.toggle_tickets(window, cx),
                });
            self.reviewing.fronts.put(repo.clone(), OpenReview { page, _follows: [redraw, events], editor: false });
            Self::escape_review_later(window, cx);
        }
        if self.shown_repo() != Some(repo.as_path()) {
            self.leave_remote(cx);
            self.switch_to(repo.clone(), window, cx);
            self.after_layout_change(window, cx);
        }
        // To send is the side panel while the review is in front.
        self.panels.tickets = true;
        self.uncover();
        if let Some(open) = self.reviewing.fronts.get(&repo) {
            let focus = open.page.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Opens the review of the branch checked out in `checkout`, read off the main thread.
    pub fn review_checkout(
        &mut self,
        checkout: PathBuf,
        pull_request: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let kept = self.reviewing.fronts.all().map(|(_, open)| open.page.read(cx)).find(|page| page.reviews(&checkout));
        if let Some(subject) = kept.map(|page| page.subject.clone()) {
            self.open_review(subject, window, cx);
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let found = cx.background_spawn(async move { source::subject(&checkout, pull_request) }).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Some(subject) => this.open_review(subject, window, cx),
                None => notify::post("review", "Nothing to review", "This folder has no branch checked out.", false),
            });
        })
        .detach();
    }

    /// Review this branch: the focused pane's checkout, else the folder the sidebar shows.
    pub(crate) fn review_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tab = self.layout.focused_tab();
        let checkout = tab
            .and_then(|tab| self.checkouts.get(&tab))
            .map_or_else(|| self.root.clone(), |checkout| checkout.root.clone());
        let pull_request = tab.and_then(|tab| self.pull_request_of(tab)).map(|pr| pr.number);
        self.review_checkout(checkout, pull_request, window, cx);
    }

    /// Opens a pull request's review: its branch checked out in a worktree of its own first, as
    /// starting an agent on it does.
    pub fn review_pull_request(
        &mut self,
        pr: akyba_core::git::open_pull_requests::OpenPullRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A pane already working on it has its checkout.
        if let Some(tab) = self.pane_for_pull_request(&pr)
            && let Some(checkout) = self.checkouts.get(&tab).map(|checkout| checkout.root.clone())
        {
            self.review_checkout(checkout, Some(pr.number), window, cx);
            return;
        }
        let repo = self.project.clone();
        let branch = akyba_core::git::open_pull_requests::branch(&pr);
        cx.spawn_in(window, async move |this, cx| {
            let number = pr.number;
            let checked_out = cx
                .background_spawn(async move { source::pull_request_checkout(&repo, number, &branch, &pr.title) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match checked_out {
                Ok(checkout) => this.review_checkout(checkout, Some(number), window, cx),
                Err(why) => notify::post(&format!("review-{number}"), &format!("#{number} didn't open"), &why, false),
            });
        })
        .detach();
    }

    /// Back to `repo`'s agents: its review stays where it was, for when it's opened again.
    pub(super) fn put_review_aside(&mut self, repo: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let showing = self.shown_repo() == Some(repo);
        if !self.reviewing.fronts.hide(repo) {
            return;
        }
        if showing {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Leaves the review for the agents (the menu bar's Back to Agents, ←): the page notes what you've
    /// looked at first.
    pub(super) fn leave_review(&mut self, cx: &mut Context<Self>) {
        match self.review_in_front() {
            Some(page) => page.update(cx, ReviewPage::back),
            None => cx.propagate(),
        }
    }

    /// Esc while the review is in front: closes its open menu or box, else goes back to the agents.
    /// Only when the keyboard is the review's or the window's own (after a click in the review's
    /// sidebar or To send); the editor beside it keeps its Esc.
    pub(super) fn escape_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.review_in_front() else { return cx.propagate() };
        if !self.focus.is_focused(window) && !page.read(cx).holds_focus(window, cx) {
            return cx.propagate();
        }
        if page.update(cx, ReviewPage::close_open) {
            return;
        }
        // A panel open over the middle closes before the page goes.
        if self.reviewing.over.take().is_some() {
            cx.notify();
            return;
        }
        page.update(cx, ReviewPage::back);
    }

    /// For a spike (`AKYBA_REVIEW_ESCAPE_AFTER`): Esc pressed after a while, with the keyboard the
    /// window's own, as a click in the review's sidebar or To send leaves it.
    fn escape_review_later(window: &mut Window, cx: &mut Context<Self>) {
        let Some(seconds) = std::env::var("AKYBA_REVIEW_ESCAPE_AFTER").ok().and_then(|after| after.parse().ok()) else {
            return;
        };
        if !crate::spike::is_automated() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(seconds)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                window.focus(&this.focus, cx);
                cx.notify();
            });
            // A frame drawn with the keyboard there, then Esc.
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            let _ = cx.update(|window, cx| {
                if let Ok(escape) = gpui_kit::Keystroke::parse("escape") {
                    window.dispatch_keystroke(escape, cx);
                }
            });
        })
        .detach();
    }

    /// The window's key context: Esc goes back from the review while it's in front.
    pub(super) fn key_context(&self) -> &'static str {
        if self.review_in_front().is_some() { "Workspace reviewing" } else { "Workspace" }
    }

    /// Starts an agent in the review's checkout with what To send sends: none works there.
    fn start_review_agent(
        &mut self,
        repo: &Path,
        checkout: &Path,
        message: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.send_to_agent(checkout, message, window, cx);
        self.reviewing.fronts.show(repo);
    }

    /// A pane's terminal, for the review's outbox to paste into.
    pub(crate) fn terminal_of(&self, tab: TabId) -> Option<Entity<TerminalView>> {
        self.terminals.get(&tab).cloned()
    }

    /// Whether pane `tab` works in `checkout`: its own checkout, or the worktree its agent went to.
    pub(crate) fn works_in(&self, tab: TabId, checkout: &Path, cx: &gpui_kit::App) -> bool {
        self.checkouts.get(&tab).is_some_and(|known| known.root == checkout)
            || self.workplace(tab, cx).is_some_and(|place| place.checkout == checkout)
    }

    /// The agents working in the review's checkout, for To send's dropdown and the author's chip.
    fn review_targets(&self, page: &Entity<ReviewPage>, cx: &gpui_kit::App) -> Vec<SendTarget> {
        let checkout = page.read(cx).subject.checkout.clone();
        let checkout = checkout.canonicalize().unwrap_or(checkout);
        self.all_tabs()
            .into_iter()
            .filter_map(|tab| {
                let agent = self.agent_in(tab)?;
                let there = crate::spike::fake_review()
                    || self.checkouts.get(&tab).is_some_and(|known| {
                        known.root.canonicalize().unwrap_or_else(|_| known.root.clone()) == checkout
                    })
                    || self.workplace(tab, cx).is_some_and(|place| place.checkout == checkout);
                there.then(|| SendTarget { tab, agent, name: self.tab_name(tab, cx), state: self.tab_state(tab, cx) })
            })
            .collect()
    }

    /// Tells the review which agents are in its checkout, as they are this frame, and has it read
    /// its review again once the phone changed it.
    pub(super) fn sync_review(&mut self, window: &Window, cx: &mut Context<Self>) {
        let changes = crate::review::source::changes_elsewhere();
        // A phone ticked a file, or comments went: the chips count again.
        if std::mem::replace(&mut self.reviewing.lines_seen, changes) != changes {
            self.read_review_lines(cx);
        }
        Self::resume_left_waiting(cx);
        let Some(page) = self.review_in_front() else { return };
        self.fit_review(&page, window, cx);
        let targets = self.review_targets(&page, cx);
        page.update(cx, |page, cx| {
            page.set_targets(targets);
            if std::mem::replace(&mut page.seen_changes, changes) != changes {
                page.reread(cx);
            }
        });
    }

    /// Decides for this frame which of the review's side panels have room beside its middle
    /// (`room::fit`): To send gives way first, then the sidebar, and each comes back once the window
    /// is wide enough, unless it was hidden by hand. The page hears it for its chip and back button.
    fn fit_review(&mut self, page: &Entity<ReviewPage>, window: &Window, cx: &mut Context<Self>) {
        let gap = chrome::pane_gap();
        // A hidden panel measures nothing: the width it had when it last showed stands in.
        let measured = |state: &Entity<ResizableState>, index: usize, cx: &Context<Self>| {
            state.read(cx).sizes().get(index).map(|width| f32::from(*width)).filter(|width| *width > 0.)
        };
        let (sidebar_was, side_was) = self.reviewing.widths.unwrap_or((PanelSizes::SIDEBAR, PanelSizes::SIDE));
        let widths = (
            measured(&self.panel_sizes.sidebar, 0, cx).unwrap_or(sidebar_was),
            measured(&self.panel_sizes.side, 1, cx).unwrap_or(side_was),
        );
        self.reviewing.widths = Some(widths);
        let (row, chip, back) = page.read(cx).least_row(cx);
        // The work area is the window less its side margins; each panel takes its width and the
        // gap between it and the middle.
        let room = room::Room {
            content: f32::from(window.viewport_size().width) - 2. * gap,
            sidebar: widths.0 + gap / 2.,
            panel: widths.1 + gap / 2.,
            row,
            chip,
            back,
            editor_beside: self.review_editor_shown(),
            gap,
        };
        let panels = self.panels.on_screen(self.covered());
        let wanted = room::Wanted { sidebar: panels.sidebar, panel: panels.tickets };
        let fit = room::fit(&room, wanted, self.reviewing.over);
        // A panel over the middle that now has its room is closed, so a narrower window later
        // doesn't open it again by itself.
        self.reviewing.over = fit.over;
        self.reviewing.room = Some(room);
        self.reviewing.fit = fit;
        page.update(cx, |page, cx| {
            if page.set_fit(fit) {
                cx.notify();
            }
        });
    }

    /// ⌘B or ⌘I while the review is in front (`room::toggle`): a panel hidden for room opens over
    /// the middle, and again closes; otherwise it hides or shows by hand. Whether it was the review's
    /// to take.
    pub(super) fn toggle_review_panel(&mut self, side: room::Side, cx: &mut Context<Self>) -> bool {
        let Some(room) = self.reviewing.room.filter(|_| self.review_in_front().is_some()) else { return false };
        self.uncover();
        let wanted = room::Wanted { sidebar: self.panels.sidebar, panel: self.panels.tickets };
        let (wanted, over) = room::toggle(&room, wanted, self.reviewing.over, side);
        self.panels.sidebar = wanted.sidebar;
        self.panels.tickets = wanted.panel;
        self.reviewing.over = over;
        self.remember_panels(cx);
        cx.notify();
        true
    }

    /// The panel open over the review's middle, drawn over the work area's edge it belongs to with
    /// the ground's gap beside it, as it stands when it has room; To send under the top row.
    pub(super) fn render_review_over(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let gap = chrome::pane_gap();
        let (sidebar, side) = self.reviewing.widths.unwrap_or((PanelSizes::SIDEBAR, PanelSizes::SIDE));
        let over = div().id("review-over").absolute().bottom_0().flex().bg(theme::color(color::GROUND)).occlude();
        match self.reviewing.fit.over? {
            // Under the top row, which keeps Approve, Merge and To send's chip in reach.
            room::Side::Panel => Some(
                over.top(px(akyba_design::size::BAR + 1. + gap))
                    .right_0()
                    .w(px(side + gap / 2.))
                    .pl(len(gap))
                    .child(div().relative().size_full().children(self.render_review_panel(cx)))
                    .into_any_element(),
            ),
            room::Side::Sidebar => Some(
                over.top_0()
                    .left_0()
                    .w(px(sidebar + gap / 2.))
                    .pr(len(gap))
                    .child(div().relative().size_full().children(self.render_review_sidebar(cx)))
                    .into_any_element(),
            ),
        }
    }

    /// Once per run, at the first window's first frame: comments any saved review still had waiting
    /// for an agent when Akyba quit go to it again, whether or not anyone opens that review. Panes
    /// are looked at once a second while their agents report in (`sending::Resume`); comments whose
    /// agent doesn't turn up go back to To send.
    fn resume_left_waiting(cx: &mut Context<Self>) {
        static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if crate::spike::fake_review() || STARTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let Some(data) = crate::settings::data_dir() else { return };
        cx.spawn(async move |_, cx| {
            let mut resume = cx.background_spawn(async move { sending::Resume::read(&data) }).await;
            while !resume.is_done() {
                let handed = cx.update(|cx| {
                    let panes = agent_panes(cx);
                    resume.step(|target| {
                        let checkout = target.checkout.canonicalize().unwrap_or_else(|_| target.checkout.clone());
                        sending::pane_now(&akyba_core::review::Target { checkout, ..target.clone() }, &panes)
                    })
                });
                if !handed.again.is_empty() || !handed.gone.is_empty() {
                    let again = cx
                        .background_spawn(async move {
                            for left in &handed.gone {
                                let _ = sending::put_back_at(left);
                            }
                            let again: Vec<_> = handed
                                .again
                                .into_iter()
                                .filter_map(|(left, now)| Some((sending::wait_again_at(&left, &now).ok()?, now)))
                                .collect();
                            // An open page reads its review again: what went back is in To send.
                            crate::review::source::changed_elsewhere();
                            again
                        })
                        .await;
                    cx.update(|cx| {
                        for (ids, now) in again {
                            crate::review::outbox::send(now, ids, None, cx);
                        }
                    });
                }
                if resume.is_done() {
                    break;
                }
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            }
        })
        .detach();
    }

    /// The review's sidebar, while it's in front.
    pub(super) fn render_review_sidebar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.review_in_front()?;
        Some(crate::review::nav::render(&page, cx))
    }

    /// The review's side panel, To send, while it's in front.
    pub(super) fn render_review_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let page = self.review_in_front()?;
        Some(crate::review::send::render(&page, cx))
    }

    /// ⌘E while the review is in front: the file under the pointer in the editor, at its line,
    /// beside the review; again, the editor hides. Whether it was the review's to take.
    pub(super) fn review_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(page) = self.review_in_front() else { return false };
        let repo = self.project.clone();
        if self.review_editor_shown() {
            if let Some(open) = self.reviewing.fronts.get_mut(&repo) {
                open.editor = false;
            }
            cx.notify();
            return true;
        }
        if let Some((path, line)) = page.read(cx).pointed_line(cx) {
            let position =
                lsp_types::Position { line: u32::try_from(line.saturating_sub(1)).unwrap_or(0), character: 0 };
            self.editor.update(cx, |editor, cx| editor.open_at(&path, position, window, cx));
        }
        if let Some(open) = self.reviewing.fronts.get_mut(&repo) {
            open.editor = true;
        }
        cx.notify();
        true
    }

    /// Reads how many lines each pane's branch has left to read, off the main thread.
    pub(super) fn read_review_lines(&mut self, cx: &mut Context<Self>) {
        if let Some(again) = &mut self.reviewing.reading_lines {
            *again = true;
            return;
        }
        self.reviewing.reading_lines = Some(false);
        let mut roots: Vec<PathBuf> = self.checkouts.values().map(|checkout| checkout.root.clone()).collect();
        if crate::spike::fake_review() {
            roots.push(self.project.clone());
        }
        roots.sort();
        roots.dedup();
        cx.spawn(async move |this, cx| {
            let lines = cx
                .background_spawn(async move {
                    roots
                        .into_iter()
                        .filter_map(|root| Some((root.clone(), source::unreviewed_lines(&root)?)))
                        .collect::<HashMap<_, _>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.reviewing.lines = lines;
                if this.reviewing.reading_lines.take() == Some(true) {
                    this.read_review_lines(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The checkout whose review a pane's Review chip opens: the pane's own; a made-up review's is the
    /// first pane's alone.
    fn review_chip_root(&self, tab: TabId) -> Option<PathBuf> {
        if crate::spike::fake_review() {
            return (self.layout.tabs().next() == Some(tab)).then(|| self.project.clone());
        }
        self.checkouts.get(&tab).map(|checkout| checkout.root.clone())
    }

    /// Opens the review a Review chip stands for.
    fn open_chip_review(
        &mut self,
        root: PathBuf,
        pull_request: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::spike::fake_review() {
            self.open_fake_review(window, cx);
        } else {
            self.review_checkout(root, pull_request, window, cx);
        }
    }

    /// A pane's Review chip: how many lines its branch has left to read, opening its review.
    pub(super) fn render_review_chip(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = cell.active;
        let root = self.review_chip_root(tab)?;
        let lines = *self.reviewing.lines.get(&root)?;
        let pull_request = self.pull_request_of(tab).map(|pr| pr.number);
        Some(
            // A quiet button, the lines left to read faint after its word.
            chrome::quiet_button(("review-chip", cell.id.key()), "Review")
                .child(chrome::tag(if lines == 1 { "1 line".to_owned() } else { format!("{lines} lines") }))
                .relative()
                .child(crate::shell::tour::on_control("review"))
                .tooltip(chrome::tip_for("Review this branch", crate::review::ReviewBranch))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_chip_review(root.clone(), pull_request, window, cx);
                }))
                .into_any_element(),
        )
    }

    /// For a spike: the panes' made-up agents named as acme-web's, so To send lists them.
    pub(crate) fn name_review_agents(&mut self) {
        let named = [
            (Agent::Claude, "fix-login-redirect"),
            (Agent::Codex, "add-session-test"),
            (Agent::Antigravity, "update-docs"),
        ];
        let tabs: Vec<TabId> = self.layout.tabs().collect();
        for (tab, (agent, name)) in tabs.iter().zip(named) {
            if self.agent_in(*tab).is_none() {
                self.sessions.insert(*tab, (agent, format!("fake-review-{}", tab.0)));
            }
            self.names.insert(*tab, name.to_owned());
        }
    }

    /// The made-up review a spike shows (`AKYBA_FAKE_REVIEW=1`): the made-up agents named as
    /// acme-web's panes, then the review opened over them as `AKYBA_REVIEW_*` say.
    pub fn open_fake_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.name_review_agents();
        let tabs: Vec<TabId> = self.layout.tabs().collect();
        if let Some(first) = tabs.first() {
            self.pull_requests.insert(
                *first,
                PullRequest {
                    number: 42,
                    title: "Sign-in goes back to the page you asked for".to_owned(),
                    url: String::new(),
                    state: PrState::Open,
                    checks: pull_request::Checks { passed: 3, ..Default::default() },
                    head: None,
                    preview: None,
                },
            );
        }
        let subject = akyba_core::review::Subject {
            repo: self.project.clone(),
            checkout: self.project.clone(),
            branch: "fix-login-redirect".to_owned(),
            base: "main".to_owned(),
            pull_request: Some(42),
        };
        let repo = self.review_repo(&subject);
        let fresh = self.reviewing.fronts.get(&repo).is_none();
        self.open_review(subject, window, cx);
        if fresh && let Some(page) = self.reviewing.fronts.get(&repo).map(|open| open.page.clone()) {
            page.update(cx, ReviewPage::spike);
        }
        self.read_review_lines(cx);
        // `AKYBA_REVIEW_OVER=to-send` or `sidebar`: that panel open over the middle, once it's hidden
        // for room, a moment after the first frames have measured the top row.
        let over = match std::env::var("AKYBA_REVIEW_OVER").as_deref() {
            Ok("to-send") => Some(room::Side::Panel),
            Ok("sidebar") => Some(room::Side::Sidebar),
            _ => None,
        };
        if fresh && over.is_some() {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                let _ = this.update(cx, |this, cx| {
                    this.reviewing.over = over;
                    cx.notify();
                });
            })
            .detach();
        }
        if fresh && std::env::var_os("AKYBA_REVIEW_BACK").is_some() {
            self.put_review_aside(&repo, window, cx);
        }
    }
}

/// Every window's panes whose agent is known, with the checkouts it works in (its own and the
/// worktree it went to), for comments left waiting at a quit to find their pane again.
fn agent_panes(cx: &gpui_kit::App) -> Vec<(u64, Agent, PathBuf)> {
    let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let mut panes = Vec::new();
    for (_, workspace) in super::all() {
        let workspace = workspace.read(cx);
        for tab in workspace.all_tabs() {
            let Some(agent) = workspace.agent_in(tab) else { continue };
            let own = workspace.checkouts.get(&tab).map(|checkout| checkout.root.clone());
            let went = workspace.workplace(tab, cx).map(|place| place.checkout.clone());
            for checkout in own.into_iter().chain(went) {
                panes.push((tab.0, agent, canonical(&checkout)));
            }
        }
    }
    panes
}
