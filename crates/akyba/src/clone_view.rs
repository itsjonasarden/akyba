//! Cloning a repository from GitHub: a search over the person's own repositories, read with `gh`,
//! that also takes any owner/repository or link; signing `gh` in first, in a terminal here, when it
//! isn't. What it shows is worked out in `akyba_core::github_repos`. It's a view of its own, which
//! tells whoever holds it where the clone is, so more places than setup can have it.

use std::path::PathBuf;
use std::time::Duration;

use akyba_core::github_repos::{self, Gh, Listing, Repo, Shows};
use akyba_core::setup_job::{self, Doing, Look};
use akyba_design::{color, icon, size, space, text};
use akyba_terminal::view::{TerminalView, TerminalViewEvent};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, EventEmitter, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render, ScrollHandle, StatefulInteractiveElement as _,
    Styled as _, Subscription, Window, div, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// It's cloned, and here.
pub struct Cloned(pub PathBuf);

/// The repository being cloned and how far it is, or why it didn't.
enum Job {
    Running { full: String, percent: Option<u8> },
    Failed(String),
}

/// The list's place, for where it opens.
const LIST: &str = "clone-repositories";

pub struct CloneView {
    gh: Gh,
    listing: Listing,
    search: Entity<InputState>,
    /// The list is open under the field.
    listed: bool,
    /// The row ↑ and ↓ move and Return picks: the first while something is typed, else none until
    /// it's moved to.
    selected: Option<usize>,
    scroll: ScrollHandle,
    /// The repositories are wanted as soon as `gh` is known to be signed in.
    wanted: bool,
    job: Option<Job>,
    signing: Option<Signing>,
    _search: Subscription,
}

/// `gh`'s sign-in, in a terminal here, which ends as its command does.
struct Signing {
    view: Entity<TerminalView>,
    ended: bool,
    job: setup_job::Job,
    /// How many times it was asked where `gh` stands since.
    asked: u64,
    _end: Subscription,
}

impl EventEmitter<Cloned> for CloneView {}

/// How many of the repositories are drawn: more than anyone reads down, typing finds the rest.
const DRAWN: usize = 100;
/// How tall the sign-in's terminal is.
const TERMINAL_HEIGHT: f32 = 180.; // off-scale: as setup's other terminal, a dozen lines

impl CloneView {
    /// Asks where `gh` stands at once; the repositories only when they're first shown (`open`).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // A spike's typed words, or the name of what it's part way through cloning.
        let cloning = std::env::var("AKYBA_GH_CLONING").ok();
        let cloning = cloning.as_deref().and_then(|job| job.split_once('='));
        let typed = std::env::var("AKYBA_GH_QUERY").ok();
        let typed = typed.or_else(|| cloning.map(|(full, _)| full.to_owned())).unwrap_or_default();
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search yours, or type owner/repository").default_value(typed)
        });
        let heard = cx.subscribe(&search, |this, _, event, cx| match event {
            InputEvent::Change => this.typed(cx),
            InputEvent::Focus => this.list(true, cx),
            InputEvent::Blur => this.list(false, cx),
            // Return is the list's (`key`).
            InputEvent::PressEnter { .. } => {}
        });
        Self::look(cx);
        let job = cloning.map(|(full, percent)| Job::Running { full: full.to_owned(), percent: percent.parse().ok() });
        Self {
            gh: Gh::Unknown,
            listing: Listing::Unasked,
            search,
            listed: false,
            selected: None,
            scroll: ScrollHandle::new(),
            wanted: false,
            job,
            signing: None,
            _search: heard,
        }
    }

    pub fn gh(&self) -> Gh {
        self.gh
    }

    /// Whether the keyboard is in here: Return is this view's then.
    pub fn has_keys(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.search.focus_handle(cx).is_focused(window)
            || self.signing.as_ref().is_some_and(|signing| signing.view.focus_handle(cx).is_focused(window))
    }

    /// Its step shows: the repositories are read now, if `gh` is signed in, so they're usually there
    /// by the time they're asked for.
    pub fn prepare(&mut self, cx: &mut Context<Self>) {
        self.wanted = true;
        if self.gh == Gh::Ready && self.listing == Listing::Unasked {
            self.read(cx);
        }
    }

    /// It's unfolded: the field takes the keyboard, its list open.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prepare(cx);
        let search = self.search.focus_handle(cx);
        window.focus(&search, cx);
        self.selected = (!self.query(cx).is_empty()).then_some(0);
        self.list(true, cx);
    }

    /// What's typed, trimmed.
    fn query(&self, cx: &gpui_kit::App) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    /// Opens or closes the list; there's nothing to pick while one is cloned.
    fn list(&mut self, open: bool, cx: &mut Context<Self>) {
        self.listed = open && !matches!(self.job, Some(Job::Running { .. }));
        cx.notify();
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let query = self.query(cx);
        // What a pick wrote in the field isn't typed.
        if matches!(&self.job, Some(Job::Running { full, .. }) if *full == query) {
            return;
        }
        self.selected = (!query.is_empty()).then_some(0);
        self.scroll.scroll_to_item(0);
        self.list(true, cx);
    }

    /// The repositories to pick from, as they're listed: one named in full that isn't theirs first.
    fn choices(&self, cx: &gpui_kit::App) -> Vec<String> {
        match github_repos::shows(self.gh, &self.listing, &self.query(cx)) {
            Shows::Choose { repos, exact, .. } => {
                exact.into_iter().chain(repos.iter().take(DRAWN).map(|repo| repo.full())).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The list's keys, taken before the field has them: true when one was the list's.
    fn key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.listed {
            if key == "down" {
                self.list(true, cx);
            }
            return key == "down";
        }
        let choices = self.choices(cx);
        match key {
            "escape" => self.list(false, cx),
            "up" | "down" if !choices.is_empty() => {
                let last = choices.len() - 1;
                let now = match (self.selected, key) {
                    (Some(at), "down") => (at + 1).min(last),
                    (Some(at), _) => at.saturating_sub(1),
                    (None, _) => 0,
                };
                self.selected = Some(now);
                self.scroll.scroll_to_item(now);
                cx.notify();
            }
            "enter" => {
                if let Some(full) = self.selected.and_then(|at| choices.get(at)).cloned() {
                    self.pick(full, window, cx);
                }
            }
            _ => return false,
        }
        true
    }

    /// Picks one: its name in the field, the list closed, and it's cloned.
    fn pick(&mut self, full: String, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.job, Some(Job::Running { .. })) {
            return;
        }
        self.clone(full.clone(), window, cx);
        self.search.update(cx, |search, cx| search.set_value(full, window, cx));
        self.list(false, cx);
    }

    /// Back in front: `gh` may have been installed or signed in elsewhere.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        if self.gh != Gh::Ready && self.signing.is_none() {
            Self::look(cx);
        }
    }

    /// Asks where `gh` stands, off the main thread.
    fn look(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let gh = cx.background_spawn(async { crate::github::standing() }).await;
            let _ = this.update(cx, |this, cx| {
                this.gh = gh;
                if this.wanted {
                    this.prepare(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads the repositories a page at a time, each shown as it comes.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.listing = Listing::Read { repos: Vec::new(), more: true };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut all: Vec<Repo> = Vec::new();
            for page in 1..=github_repos::PAGES {
                let read = cx.background_spawn(async move { crate::github::repositories(page) }).await;
                let (listing, more) = match read {
                    Ok(repos) => {
                        let more = repos.len() >= github_repos::PAGE && page < github_repos::PAGES;
                        all.extend(repos);
                        (Listing::Read { repos: all.clone(), more }, more)
                    }
                    // What came before it is still worth choosing from.
                    Err(_) if !all.is_empty() => (Listing::Read { repos: all.clone(), more: false }, false),
                    Err(trouble) => (Listing::Failed(trouble), false),
                };
                let shown = this.update(cx, |this, cx| {
                    this.listing = listing;
                    cx.notify();
                });
                if shown.is_err() || !more {
                    break;
                }
            }
        })
        .detach();
    }

    /// Runs `gh`'s sign-in in a terminal here, its command typed in where it shows, and goes on to
    /// the repositories by itself once it's signed in.
    fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
        let script = crate::onboarding::setup_script(crate::github::SIGN_IN);
        let Ok((terminal, output)) = TerminalView::run(&home, &script) else { return };
        let view = cx.new(|cx| TerminalView::new(terminal, output, &home, cx));
        let end = cx.subscribe(&view, |this, _, event, _| {
            if *event == TerminalViewEvent::Exited
                && let Some(signing) = &mut this.signing
            {
                // What was asked before now doesn't say how it went.
                signing.ended = true;
                signing.job.look(Look { ended: true, started: signing.asked, answered: 0, there: false });
            }
        });
        window.focus(&view.focus_handle(cx), cx);
        let job = setup_job::Job::new(Doing::LogIn);
        self.signing = Some(Signing { view, ended: false, job, asked: 0, _end: end });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let _ = this.update(cx, |this, _| {
                    if let Some(signing) = &mut this.signing {
                        signing.asked += 1;
                    }
                });
                let gh = cx.background_spawn(async { crate::github::standing() }).await;
                let going = this.update_in(cx, |this, window, cx| this.signed(gh, window, cx));
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Looks at the sign-in: true while it goes on.
    fn signed(&mut self, gh: Gh, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A sign-in GitHub turned down is there still until a new one replaces it.
        let refused = matches!(self.listing, Listing::Failed(_));
        let Some(Signing { ended, job, asked, .. }) = &mut self.signing else { return false };
        let there = gh == Gh::Ready && (!refused || *ended);
        if job.look(Look { ended: *ended, started: *asked, answered: *asked, there }) {
            self.signing = None;
            self.gh = gh;
            self.listing = Listing::Unasked;
            self.open(window, cx);
            // The issues step names who it is.
            cx.background_spawn(async { crate::github::check_sign_in() }).detach();
            return false;
        }
        if job.failed() {
            self.signing = None;
            cx.notify();
            return false;
        }
        true
    }

    fn clone(&mut self, full: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
        let target = github_repos::folder_for(&home, &full);
        self.job = Some(Job::Running { full: full.clone(), percent: None });
        cx.notify();
        if crate::spike::is_automated() {
            return;
        }
        let (far, heard) = async_channel::unbounded();
        cx.spawn(async move |this, cx| {
            while let Ok(now) = heard.recv().await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(Job::Running { percent, .. }) = &mut this.job
                        && percent.is_none_or(|was| now > was)
                    {
                        *percent = Some(now);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let into = target.clone();
            let cloned = cx
                .background_spawn(async move {
                    crate::github::clone(&full, &into, |percent| {
                        let _ = far.try_send(percent);
                    })
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.job = cloned.as_ref().err().cloned().map(Job::Failed);
                if cloned.is_ok() {
                    // The next one starts from an empty field.
                    this.search.update(cx, |search, cx| search.set_value("", window, cx));
                    this.list(false, cx);
                    cx.emit(Cloned(target));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// One to pick: its name, whose it is, and that it's private.
    fn row(&self, index: usize, repo: &Repo, what: Option<&'static str>, cx: &Context<Self>) -> AnyElement {
        let (full, faint) = (repo.full(), theme::color(color::INK_FAINT));
        let selected = self.selected == Some(index);
        div()
            .id(("clone-repository", index))
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(px(size::ROW))
            .px(len(space::SPACE_1))
            .text_scale(text::LABEL)
            .cursor_pointer()
            .when(selected, |row| row.bg(theme::fill_pressed()))
            .when(!selected, |row| row.hover(|s| s.bg(theme::fill_hover())))
            .children(what.map(|what| div().flex_none().text_color(theme::color(color::INK_MUTED)).child(what)))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(chrome::row_name(selected))
                    .child(repo.name.clone()),
            )
            .child(div().flex_1().min_w_0().truncate().text_color(faint).child(repo.owner.clone()))
            .when(repo.private, |row| row.child(chrome::icon("lock", icon::SM, faint)))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.pick(full.clone(), window, cx);
            }))
            .into_any_element()
    }

    /// The list's rows: the repositories, or the one line that says why there are none.
    fn rows(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let Shows::Choose { repos, exact, words, again } = github_repos::shows(self.gh, &self.listing, &self.query(cx))
        else {
            return Vec::new();
        };
        let line = |words: String| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .h(px(size::ROW))
                .px(len(space::SPACE_1))
                .text_scale(text::LABEL)
                .text_color(theme::color(color::INK_MUTED))
                .child(div().flex_1().min_w_0().truncate().child(words))
        };
        let mut rows = Vec::new();
        if let Some((owner, name)) = exact.as_deref().and_then(|full| full.split_once('/')) {
            let repo = Repo { owner: owner.to_owned(), name: name.to_owned(), private: false };
            rows.push(self.row(0, &repo, Some("Clone"), cx));
        }
        for repo in repos.iter().take(DRAWN) {
            rows.push(self.row(rows.len(), repo, None, cx));
        }
        let more = repos.len().saturating_sub(DRAWN);
        if more > 0 {
            rows.push(line(format!("{more} more: type to find one.")).into_any_element());
        }
        if let Some(words) = words {
            let line = line(words).when(again, |line| {
                line.child(chrome::quiet_button("clone-again", "Try again").px(len(space::SPACE_0)).on_click(
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.read(cx);
                    }),
                ))
            });
            rows.push(line.into_any_element());
        }
        rows
    }

    /// The line under the field: where a clone goes, how far it is, or why it didn't.
    fn foot(&self) -> AnyElement {
        let line = div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_3))
            .min_h(px(text::META.line_height))
            .text_scale(text::META)
            .text_color(theme::color(color::INK_FAINT));
        match &self.job {
            Some(Job::Failed(why)) => line.child(chrome::problem(why.clone())),
            Some(Job::Running { percent, .. }) => line
                .text_color(theme::color(color::INK_MUTED))
                .child(match percent {
                    Some(percent) => format!("Cloning into ~/Developer, {percent}%"),
                    None => "Cloning into ~/Developer…".to_owned(),
                })
                .child(div().w(px(size::ROW * 5.)).child(crate::usage::meter(f64::from(percent.unwrap_or(0))))),
            None => line.child("Clones into ~/Developer, in a folder of its own name."),
        }
        .into_any_element()
    }

    fn render_sign_in(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .child(
                chrome::slab(false)
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_4))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(text::LABEL)
                            .text_color(theme::color(color::INK))
                            .child("GitHub's gh is on this Mac, but not signed in."),
                    )
                    .child(if self.signing.is_some() {
                        crate::onboarding::status(false, "Signing in…")
                    } else {
                        chrome::row_button("github-sign-in", "Sign in", false)
                            .on_click(cx.listener(|this, _, window, cx| this.sign_in(window, cx)))
                            .into_any_element()
                    }),
            )
            .children(self.signing.as_ref().map(|signing| {
                chrome::card().h(px(TERMINAL_HEIGHT)).p(len(space::SPACE_2)).child(signing.view.clone())
            }))
            .into_any_element()
    }
}

impl Render for CloneView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match github_repos::shows(self.gh, &self.listing, "") {
            Shows::Waiting => return div().into_any_element(),
            Shows::SignIn => return self.render_sign_in(cx),
            Shows::Choose { .. } => {}
        }
        let view = cx.weak_entity();
        let list = self.listed.then(|| {
            chrome::field_list(LIST, self.rows(cx), &self.scroll, move |_, cx| {
                let _ = view.update(cx, |this, cx| this.list(false, cx));
            })
        });
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.key(event.keystroke.key.as_str(), window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(
                chrome::search_field(&self.search)
                    .relative()
                    // A click in the field opens its list again.
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.list(true, cx)))
                    .children(list),
            )
            .child(self.foot())
            .into_any_element()
    }
}
