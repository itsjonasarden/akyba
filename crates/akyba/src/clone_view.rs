//! Cloning a repository from GitHub: a search over the person's own repositories, read with `gh`,
//! that also takes any owner/repository or link; signing `gh` in first, in a terminal here, when it
//! isn't. What it shows is worked out in `akyba_core::github_repos`. It's a view of its own, which
//! tells whoever holds it where the clone is, so more places than setup can have it.

use std::path::PathBuf;
use std::time::Duration;

use akyba_core::github_repos::{self, Gh, Listing, Repo, Shows};
use akyba_design::{color, icon, size, space, text};
use akyba_terminal::view::TerminalView;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, EventEmitter, Focusable as _, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window, div, px,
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

pub struct CloneView {
    gh: Gh,
    listing: Listing,
    search: Entity<InputState>,
    job: Option<Job>,
    /// The terminal `gh` signs in in, and whether its command has run in it yet.
    signing: Option<(Entity<TerminalView>, bool)>,
    _search: Subscription,
}

impl EventEmitter<Cloned> for CloneView {}

/// How many of the repositories are drawn: more than anyone reads down, typing finds the rest.
const DRAWN: usize = 100;
/// How tall the list is, whatever's in it, so typing never moves what's under it.
const LIST_HEIGHT: f32 = size::ROW * 6.;
/// How far in from the list's edge its words are: under the search's words.
const ROW_INSET: f32 = space::SPACE_2;
/// How tall the sign-in's terminal is.
const TERMINAL_HEIGHT: f32 = 180.; // off-scale: as setup's other terminal, a dozen lines

impl CloneView {
    /// Asks where `gh` stands at once; the repositories only when they're first shown (`open`).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = std::env::var("AKYBA_GH_QUERY").unwrap_or_default();
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search yours, or type owner/repository").default_value(typed)
        });
        let heard = cx.subscribe(&search, |this, _, event, cx| match event {
            InputEvent::PressEnter { .. } => this.clone_only(cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        });
        Self::look(cx);
        let job = std::env::var("AKYBA_GH_CLONING").ok().and_then(|job| {
            // A spike's clone, part way (`AKYBA_GH_CLONING=acme/acme-web=45`).
            let (full, percent) = job.split_once('=')?;
            Some(Job::Running { full: full.to_owned(), percent: percent.parse().ok() })
        });
        Self { gh: Gh::Unknown, listing: Listing::Unasked, search, job, signing: None, _search: heard }
    }

    pub fn gh(&self) -> Gh {
        self.gh
    }

    /// Whether the keyboard is in here: Return is this view's then.
    pub fn has_keys(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.search.focus_handle(cx).is_focused(window)
            || self.signing.as_ref().is_some_and(|(view, _)| view.focus_handle(cx).is_focused(window))
    }

    /// It shows: reads the repositories the first time, and takes the keyboard.
    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = self.search.focus_handle(cx);
        window.focus(&search, cx);
        if self.gh == Gh::Ready && self.listing == Listing::Unasked {
            self.read(cx);
        }
    }

    /// Asks where `gh` stands, off the main thread.
    fn look(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let gh = cx.background_spawn(async { crate::github::standing() }).await;
            let _ = this.update(cx, |this, cx| {
                this.gh = gh;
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
        let Ok((terminal, output)) = TerminalView::spawn(&home, &[]) else { return };
        let view = cx.new(|cx| TerminalView::new(terminal, output, &home, cx));
        // A spike shows the command without running it.
        let enter = if crate::spike::is_automated() { "" } else { "\n" };
        view.update(cx, |view, _| view.write(format!("{}{enter}", crate::github::SIGN_IN)));
        window.focus(&view.focus_handle(cx), cx);
        self.signing = Some((view, false));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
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
        let Some((view, ran)) = &mut self.signing else { return false };
        let (shell, front) = (view.read(cx).shell_pid(), view.read(cx).foreground_pid());
        let busy = shell.is_some_and(|shell| front.is_some_and(|front| front != i32::try_from(shell).unwrap_or(-1)));
        *ran |= busy;
        let ended = *ran && !busy;
        if gh == Gh::Ready && (!refused || ended) {
            self.signing = None;
            self.gh = gh;
            self.listing = Listing::Unasked;
            self.open(window, cx);
            // The issues step names who it is.
            cx.background_spawn(async { crate::github::check_sign_in() }).detach();
            return false;
        }
        if ended && !crate::spike::is_automated() {
            self.signing = None;
            cx.notify();
            return false;
        }
        true
    }

    /// Return in the search: clones the one repository it has come down to.
    fn clone_only(&mut self, cx: &mut Context<Self>) {
        let typed = self.search.read(cx).value().to_string();
        let only = match github_repos::shows(self.gh, &self.listing, &typed) {
            Shows::Choose { repos, exact: Some(exact), .. } if repos.is_empty() => Some(exact),
            Shows::Choose { repos, exact: None, .. } if repos.len() == 1 => Some(repos[0].full()),
            _ => None,
        };
        if let Some(full) = only.filter(|_| !typed.trim().is_empty()) {
            self.clone(full, cx);
        }
    }

    fn clone(&mut self, full: String, cx: &mut Context<Self>) {
        if matches!(self.job, Some(Job::Running { .. })) {
            return;
        }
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
        cx.spawn(async move |this, cx| {
            let into = target.clone();
            let cloned = cx
                .background_spawn(async move {
                    crate::github::clone(&full, &into, |percent| {
                        let _ = far.try_send(percent);
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.job = cloned.as_ref().err().cloned().map(Job::Failed);
                if cloned.is_ok() {
                    cx.emit(Cloned(target));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// One to pick: its name, whose it is, and that it's private; while it's cloned, how far that is.
    fn repository(&self, index: usize, repo: &Repo, what: Option<&'static str>, cx: &Context<Self>) -> AnyElement {
        let full = repo.full();
        let running = match &self.job {
            Some(Job::Running { full: going, percent }) => Some((*going == full, *percent)),
            _ => None,
        };
        let group = SharedString::from(format!("clone-{index}"));
        let faint = theme::color(color::INK_FAINT);
        div()
            .id(("clone-repository", index))
            .group(group.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_3))
            .h(px(size::ROW))
            .px(len(ROW_INSET))
            .text_scale(text::LABEL)
            .when(running.is_none(), |row| {
                let picked = full.clone();
                row.cursor_pointer()
                    .hover(|s| s.bg(theme::fill_hover()))
                    .on_click(cx.listener(move |this, _, _, cx| this.clone(picked.clone(), cx)))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(len(space::SPACE_2))
                    .children(what.map(|what| div().flex_none().text_color(theme::color(color::INK_MUTED)).child(what)))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::color(color::INK))
                            .child(repo.name.clone()),
                    )
                    .child(div().min_w_0().truncate().text_color(faint).child(repo.owner.clone())),
            )
            .map(|row| match running {
                Some((true, percent)) => row
                    .child(div().w(px(size::ROW * 3.)).child(crate::usage::meter(f64::from(percent.unwrap_or(0)))))
                    .child(div().flex_none().text_color(theme::color(color::INK_MUTED)).child(match percent {
                        Some(percent) => format!("Cloning {percent}%"),
                        None => "Cloning…".to_owned(),
                    })),
                _ => row
                    .when(running.is_none(), |row| {
                        row.child(
                            div()
                                .flex_none()
                                .text_color(theme::color(color::INK_MUTED))
                                .invisible()
                                .group_hover(group, gpui_kit::Styled::visible)
                                .child("Clone"),
                        )
                    })
                    .when(repo.private, |row| row.child(chrome::icon("lock", icon::SM, faint))),
            })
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
            .children(
                self.signing
                    .as_ref()
                    .map(|(view, _)| chrome::card().h(px(TERMINAL_HEIGHT)).p(len(space::SPACE_2)).child(view.clone())),
            )
            .into_any_element()
    }
}

impl Render for CloneView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let typed = self.search.read(cx).value().to_string();
        let shows = github_repos::shows(self.gh, &self.listing, &typed);
        let (repos, exact, words, again) = match shows {
            Shows::Waiting => return div().into_any_element(),
            Shows::SignIn => return self.render_sign_in(cx),
            Shows::Choose { repos, exact, words, again } => (repos, exact, words, again),
        };
        let quiet = |words: String| {
            div().flex_none().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child(words)
        };
        let more = repos.len().saturating_sub(DRAWN);
        let named = exact.as_deref().and_then(|full| full.split_once('/')).map(|(owner, name)| {
            let repo = Repo { owner: owner.to_owned(), name: name.to_owned(), private: false };
            self.repository(DRAWN, &repo, Some("Clone"), cx)
        });
        let rows: Vec<AnyElement> =
            repos.iter().take(DRAWN).enumerate().map(|(index, repo)| self.repository(index, repo, None, cx)).collect();
        let list = chrome::card().h(px(LIST_HEIGHT)).child(
            div()
                .id("clone-repositories")
                .size_full()
                .flex()
                .flex_col()
                .py(len(space::SPACE_1))
                .overflow_y_scroll()
                .children(named)
                .children(rows)
                .children((more > 0).then(|| {
                    quiet(format!("{more} more: type to find one.")).px(len(ROW_INSET)).py(len(space::SPACE_2))
                }))
                .children(words.map(|words| {
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_3))
                        .px(len(ROW_INSET))
                        .py(len(space::SPACE_2))
                        .child(quiet(words).flex_1())
                        .when(again, |line| {
                            line.child(
                                chrome::row_button("clone-again", "Try again", false)
                                    .on_click(cx.listener(|this, _, _, cx| this.read(cx))),
                            )
                        })
                })),
        );
        let foot = match &self.job {
            Some(Job::Failed(why)) => chrome::problem(why.clone()).text_scale(text::META).into_any_element(),
            _ => div()
                .text_scale(text::META)
                .text_color(theme::color(color::INK_FAINT))
                .child("Clones into ~/Developer, in a folder of its own name.")
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .child(chrome::search_field(&self.search))
            .child(list)
            .child(foot)
            .into_any_element()
    }
}
