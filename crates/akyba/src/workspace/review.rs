//! The Review page in the window: opening it on a branch (a pane's, a pull request's, the one the
//! sidebar shows), putting it in the grid's place with its sidebar and side panel, going back to the
//! agents, and handing what it sends to the agent's pane.

use super::*;
use crate::review::{ReviewEvent, ReviewPage, SendTarget, source};

/// The review open in the window, and whether it's in front.
#[derive(Default)]
pub(super) struct Reviewing {
    pub page: Option<(Entity<ReviewPage>, [Subscription; 2])>,
    /// In front: the grid, the sidebar and the side panel show the review's.
    pub open: bool,
    /// How many lines each checkout's branch has left to read, for its panes' Review chip.
    pub lines: HashMap<PathBuf, usize>,
    pub reading_lines: bool,
    /// The editor beside the review (⌘E), apart from whether it shows over the agents.
    pub editor: bool,
}

impl Workspace {
    /// The review in front, when one is.
    pub(super) fn review_in_front(&self) -> Option<Entity<ReviewPage>> {
        self.reviewing.page.as_ref().filter(|_| self.reviewing.open).map(|(page, _)| page.clone())
    }

    /// Opens the review of `subject`, or brings back the one already open for its checkout where
    /// it was.
    pub fn open_review(&mut self, subject: akyba_core::review::Subject, window: &mut Window, cx: &mut Context<Self>) {
        let same = self.reviewing.page.as_ref().is_some_and(|(page, _)| page.read(cx).reviews(&subject.checkout));
        if !same {
            let page = cx.new(|cx| ReviewPage::new(subject, cx));
            let redraw = cx.observe(&page, |_, _, cx| cx.notify());
            let events = cx.subscribe_in(&page, window, |this, _, event: &ReviewEvent, window, cx| match event {
                ReviewEvent::Back => this.back_to_agents(window, cx),
                ReviewEvent::GoToPane(tab) => {
                    let tab = *tab;
                    this.back_to_agents(window, cx);
                    this.go_to_tab(tab, window, cx);
                }
                ReviewEvent::Send { tab, message } => this.send_review(*tab, message, window, cx),
            });
            self.reviewing.page = Some((page, [redraw, events]));
        } else if let Some((page, _)) = &self.reviewing.page {
            // Coming back to it: what the phone or another window changed meanwhile shows.
            page.update(cx, ReviewPage::reread);
        }
        self.reviewing.open = true;
        // To send is the side panel while the review is in front.
        self.panels.tickets = true;
        self.uncover();
        if let Some((page, _)) = &self.reviewing.page {
            let focus = page.read(cx).focus_handle(cx);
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
        if self.reviewing.page.as_ref().is_some_and(|(page, _)| page.read(cx).reviews(&checkout)) {
            self.open_review(
                self.reviewing
                    .page
                    .as_ref()
                    .map(|(page, _)| page.read(cx).subject.clone())
                    .expect("a review page is open"),
                window,
                cx,
            );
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
    pub(super) fn review_branch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Back to the agents: the review stays where it was, for when it's opened again.
    pub(super) fn back_to_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.reviewing.open {
            return;
        }
        self.reviewing.open = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Hands what the review sends to its target pane, or to the agent working in its checkout.
    fn send_review(&mut self, tab: Option<TabId>, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = tab.and_then(|tab| self.terminals.get(&tab).cloned()) {
            view.update(cx, |view, _| {
                view.paste(message);
                view.write(b"\r".to_vec());
            });
        } else if let Some(checkout) =
            self.reviewing.page.as_ref().map(|(page, _)| page.read(cx).subject.checkout.clone())
        {
            self.send_to_agent(&checkout, message, window, cx);
            self.reviewing.open = true;
        }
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
    pub(super) fn sync_review(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.review_in_front() else { return };
        let targets = self.review_targets(&page, cx);
        let changes = crate::review::source::changes_elsewhere();
        page.update(cx, |page, cx| {
            page.set_targets(targets);
            if std::mem::replace(&mut page.seen_changes, changes) != changes {
                page.reread(cx);
            }
        });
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
        if self.reviewing.editor {
            self.reviewing.editor = false;
            cx.notify();
            return true;
        }
        if let Some((path, line)) = page.read(cx).pointed_line(cx) {
            let position =
                lsp_types::Position { line: u32::try_from(line.saturating_sub(1)).unwrap_or(0), character: 0 };
            self.editor.update(cx, |editor, cx| editor.open_at(&path, position, window, cx));
        }
        self.reviewing.editor = true;
        cx.notify();
        true
    }

    /// Reads how many lines each pane's branch has left to read, off the main thread.
    pub(super) fn read_review_lines(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.reviewing.reading_lines, true) {
            return;
        }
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
                this.reviewing.reading_lines = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// A pane's Review chip: how many lines its branch has left to read, opening its review.
    pub(super) fn render_review_chip(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = cell.active;
        let root = match self.checkouts.get(&tab) {
            Some(checkout) => checkout.root.clone(),
            None if crate::spike::fake_review() && self.layout.tabs().next() == Some(tab) => self.project.clone(),
            None => return None,
        };
        // The made-up review is one pane's: the first.
        if crate::spike::fake_review() && self.layout.tabs().next() != Some(tab) {
            return None;
        }
        let lines = *self.reviewing.lines.get(&root)?;
        let pull_request = self.pull_request_of(tab).map(|pr| pr.number);
        Some(
            div()
                .id(("review-chip", cell.id.key()))
                .flex()
                .flex_none()
                .items_center()
                .h(len(chrome::CONTROL_HEIGHT))
                .px(len(space::SPACE_2))
                .cursor_pointer()
                .text_scale(text::LABEL)
                .hover(|style| style.bg(theme::fill_hover()))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(len(space::SPACE_2))
                        .child(div().text_color(theme::color(color::INK)).child("Review"))
                        .child(chrome::tag(if lines == 1 { "1 line".to_owned() } else { format!("{lines} lines") })),
                )
                .relative()
                .child(crate::shell::tour::on_control("review"))
                .tooltip(chrome::tip("Review this branch"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let root = root.clone();
                    if crate::spike::fake_review() {
                        this.open_fake_review(window, cx);
                    } else {
                        this.review_checkout(root, pull_request, window, cx);
                    }
                }))
                .into_any_element(),
        )
    }

    /// The made-up review a spike shows (`AKYBA_FAKE_REVIEW=1`): the made-up agents named as
    /// acme-web's panes, then the review opened over them as `AKYBA_REVIEW_*` say.
    pub fn open_fake_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        let fresh = self.reviewing.page.is_none();
        self.open_review(subject, window, cx);
        if fresh && let Some((page, _)) = &self.reviewing.page {
            page.update(cx, ReviewPage::spike);
        }
        self.read_review_lines(cx);
        if fresh && std::env::var_os("AKYBA_REVIEW_BACK").is_some() {
            self.back_to_agents(window, cx);
        }
    }
}
