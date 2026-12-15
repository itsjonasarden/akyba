//! Signing in to GitHub, through its command line tool `gh`, wherever Akyba needs it: setup's clone
//! step, its issues step and Settings → Integrations show the same words, button, code and terminal.
//! Without `gh`, it's installed first, by Homebrew or by the person. When it has worked is
//! decided in `akyba_core::setup_job`, as for the agents' logins.

use std::path::PathBuf;
use std::time::Duration;

use akyba_core::github_repos::{self, Gh};
use akyba_core::setup_job::{Doing, Job, Look};
use akyba_design::{color, space, text};
use akyba_terminal::view::{TerminalView, TerminalViewEvent};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, Focusable as _, FontWeight,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};

use crate::chrome;
use crate::github;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// Somebody signed in here, and who is known (`github::sign_in`).
pub struct SignedIn;

pub struct GitHubSignIn {
    standing: Gh,
    homebrew: bool,
    /// GitHub turned the sign-in down that's kept, so it counts as none.
    refused: bool,
    running: Option<Running>,
    /// What didn't work last.
    failed: Option<Doing>,
    /// The sign-in landed; who it is, is being asked.
    landing: bool,
}

/// A sign-in or an install, in a terminal that ends as its command does.
struct Running {
    view: Entity<TerminalView>,
    ended: bool,
    job: Job,
    /// How many times it was asked where `gh` stands since.
    asked: u64,
    /// The one-time code, once `gh` has printed it, and whether it was copied.
    code: Option<String>,
    copied: bool,
    _end: Subscription,
}

impl EventEmitter<SignedIn> for GitHubSignIn {}

/// How often a running command is looked at, so its code shows as it's printed.
const GLANCE: Duration = Duration::from_millis(500);
/// How many glances apart `gh` is asked where it stands.
const ASK_EVERY: u32 = 4;
/// How tall the terminal is.
const TERMINAL_HEIGHT: f32 = 140.; // off-scale: the dozen lines either command prints

impl GitHubSignIn {
    /// Asks where `gh` stands at once.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::look(cx);
        // A spike presses its button (`AKYBA_SETUP_RUN=gh`).
        if std::env::var("AKYBA_SETUP_RUN").is_ok_and(|what| what == "gh") {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update_in(cx, Self::press);
            })
            .detach();
        }
        Self { standing: Gh::Unknown, homebrew: false, refused: false, running: None, failed: None, landing: false }
    }

    /// Where `gh` stands, as far as it's any use.
    pub fn standing(&self) -> Gh {
        if self.refused && self.standing == Gh::Ready { Gh::SignedOut } else { self.standing }
    }

    /// Whether something runs here now.
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.landing
    }

    /// Whether the keyboard is in its terminal: Return is that one's then.
    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.running.as_ref().is_some_and(|running| running.view.focus_handle(cx).is_focused(window))
    }

    /// GitHub turned the kept sign-in down: it takes a new one.
    pub fn refuse(&mut self, cx: &mut Context<Self>) {
        self.refused = true;
        cx.notify();
    }

    /// Back in front: `gh` may have been installed or signed in elsewhere.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        if self.standing() != Gh::Ready && !self.busy() {
            Self::look(cx);
        }
    }

    /// Asks where `gh` stands, off the main thread, once the login shell's `PATH` is known.
    fn look(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            for _ in 0..50 {
                if crate::known_login_path().is_some() {
                    break;
                }
                cx.background_executor().timer(Duration::from_millis(100)).await;
            }
            let (standing, homebrew) = cx
                .background_spawn(async {
                    let standing = github::standing();
                    if standing == Gh::Ready {
                        github::check_sign_in();
                    }
                    (standing, github::has_homebrew())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                (this.standing, this.homebrew) = (standing, homebrew);
                // One GitHub no longer takes is no sign-in.
                this.refused = standing == Gh::Ready && github::sign_in() == github::SignIn::SignedOut;
                if this.standing() == Gh::Ready {
                    this.failed = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What its button does: signs in, or installs what that takes.
    fn press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.standing() {
            Gh::Missing if self.homebrew => self.run(Doing::Install, window, cx),
            Gh::Missing => cx.open_url(github::INSTALL_PAGE),
            Gh::SignedOut => self.run(Doing::LogIn, window, cx),
            Gh::Unknown | Gh::Ready => {}
        }
    }

    fn run(&mut self, doing: Doing, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
        let command = if doing == Doing::Install { github::INSTALL } else { github::SIGN_IN };
        let Ok((terminal, output)) = TerminalView::run(&home, &crate::onboarding::setup_script(command)) else {
            self.failed = Some(doing);
            cx.notify();
            return;
        };
        let view = cx.new(|cx| TerminalView::new(terminal, output, &home, cx));
        let end = cx.subscribe(&view, |this, _, event, _| {
            if *event == TerminalViewEvent::Exited
                && let Some(running) = &mut this.running
            {
                // What was asked before now doesn't say how it went.
                running.ended = true;
                running.job.look(Look { ended: true, started: running.asked, answered: 0, there: false });
            }
        });
        // Homebrew may ask something; a sign-in has nothing to type here.
        if doing == Doing::Install {
            window.focus(&view.focus_handle(cx), cx);
        }
        self.failed = None;
        self.running =
            Some(Running { view, ended: false, job: Job::new(doing), asked: 0, code: None, copied: false, _end: end });
        cx.notify();
        Self::follow(doing, cx);
    }

    /// Follows what runs until it has worked or failed.
    fn follow(doing: Doing, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut glance = 0_u32;
            loop {
                cx.background_executor().timer(GLANCE).await;
                glance += 1;
                let asks = glance.is_multiple_of(ASK_EVERY);
                let going = this.update(cx, |this, cx| this.glance(asks, cx));
                if !matches!(going, Ok(true)) {
                    break;
                }
                if !asks {
                    continue;
                }
                let standing = cx
                    .background_spawn(async move {
                        if doing == Doing::Install {
                            crate::read_login_path();
                        }
                        github::standing()
                    })
                    .await;
                let going = this.update(cx, |this, cx| this.judge(standing, cx));
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reads the code off the terminal; false when nothing runs any more.
    fn glance(&mut self, asks: bool, cx: &mut Context<Self>) -> bool {
        let Some(running) = &mut self.running else { return false };
        if running.job.doing() == Doing::LogIn && running.code.is_none() {
            running.code = github_repos::one_time_code(&running.view.read(cx).terminal().screen_text().join("\n"));
            if running.code.is_some() {
                cx.notify();
            }
        }
        running.asked += u64::from(asks);
        true
    }

    /// Takes in where `gh` stands: true while it goes on.
    fn judge(&mut self, standing: Gh, cx: &mut Context<Self>) -> bool {
        let Some(Running { ended, job, asked, .. }) = &mut self.running else { return false };
        let doing = job.doing();
        let there = match doing {
            Doing::Install => standing != Gh::Missing,
            // One that was turned down is there still until a new one replaces it.
            Doing::LogIn => standing == Gh::Ready && (!self.refused || *ended),
        };
        let worked = job.look(Look { ended: *ended, started: *asked, answered: *asked, there });
        if !worked && !job.failed() {
            return true;
        }
        self.running = None;
        self.standing = standing;
        self.failed = (!worked).then_some(doing);
        if worked && doing == Doing::LogIn {
            self.refused = false;
            self.landing = true;
            cx.spawn(async move |this, cx| {
                cx.background_spawn(async { github::check_sign_in() }).await;
                let _ = this.update(cx, |this, cx| {
                    this.landing = false;
                    cx.emit(SignedIn);
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
        false
    }

    /// GitHub Issues' row, not connected yet: its line, its button and what goes under it. Signed in
    /// already, `connect` connects it; a sign-in here says so by itself (`SignedIn`).
    pub fn issues_row(
        this: &Entity<Self>,
        connect: impl Fn(&mut App) + 'static,
        cx: &App,
    ) -> (String, AnyElement, Option<AnyElement>) {
        let state = this.read(cx);
        if state.busy() || state.standing() != Gh::Ready {
            return (state.detail().to_owned(), Self::control(this, cx), Self::below(this, cx));
        }
        match github::sign_in() {
            github::SignIn::As(login) => (
                format!("Signed in with gh as {login}."),
                chrome::row_button("github-use", "Use", false).on_click(move |_, _, cx| connect(cx)).into_any_element(),
                None,
            ),
            github::SignIn::Unreachable => {
                let this = this.clone();
                let again = chrome::row_button("github-again", "Check again", false)
                    .on_click(move |_, _, cx| this.update(cx, |_, cx| Self::look(cx)));
                ("GitHub didn't answer.".to_owned(), again.into_any_element(), None)
            }
            github::SignIn::Unknown | github::SignIn::SignedOut => {
                (state.detail().to_owned(), div().into_any_element(), None)
            }
        }
    }

    /// The line under the row's name: what's needed, or what to do now.
    pub fn detail(&self) -> &'static str {
        match (&self.running, self.standing()) {
            (Some(running), _) if running.code.is_some() => "Enter this code on GitHub to let Akyba in.",
            (_, Gh::Missing) => "Needs GitHub's command line tool, gh.",
            (_, Gh::SignedOut) => "Sign in with your browser.",
            (_, Gh::Unknown | Gh::Ready) => "Checking gh's sign-in…",
        }
    }

    /// The row's button, or how far it is.
    pub fn control(this: &Entity<Self>, cx: &App) -> AnyElement {
        let state = this.read(cx);
        let press = |label: &'static str| {
            let this = this.clone();
            chrome::row_button("github-sign-in", label, false)
                .on_click(move |_, window, cx| this.update(cx, |this, cx| this.press(window, cx)))
        };
        if state.landing {
            return crate::onboarding::status(false, "Signing in…");
        }
        if let Some(running) = &state.running {
            let installs = running.job.doing() == Doing::Install;
            return crate::onboarding::status(false, if installs { "Installing…" } else { "Signing in…" });
        }
        if let Some(doing) = state.failed {
            let words = if doing == Doing::Install { "Didn't install" } else { "Didn't sign in" };
            return div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_4))
                .child(chrome::problem(words).items_center().text_scale(text::LABEL))
                .child(press("Try again"))
                .into_any_element();
        }
        match state.standing() {
            Gh::Missing if state.homebrew => press("Install").into_any_element(),
            Gh::Missing => press("Open cli.github.com").into_any_element(),
            Gh::SignedOut => press("Sign in").into_any_element(),
            Gh::Unknown | Gh::Ready => div().into_any_element(),
        }
    }

    /// What goes under the row while something runs: the code to enter, large, with the button that
    /// copies it and opens GitHub, and the terminal.
    pub fn below(this: &Entity<Self>, cx: &App) -> Option<AnyElement> {
        let running = this.read(cx).running.as_ref()?;
        let code = running.code.clone().map(|code| {
            let (this, copied) = (this.clone(), running.copied);
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(len(space::SPACE_4))
                .child(
                    div()
                        .font_family(akyba_design::font::MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_scale(text::TITLE)
                        .text_color(theme::color(color::INK))
                        .child(code.clone()),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_3))
                        .children(copied.then(|| crate::onboarding::status(true, "Copied")))
                        .child(chrome::button("github-code", "Copy and open GitHub", true).on_click(
                            move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                                cx.open_url(github::DEVICE_PAGE);
                                this.update(cx, |this, cx| {
                                    if let Some(running) = &mut this.running {
                                        running.copied = true;
                                    }
                                    cx.notify();
                                });
                            },
                        )),
                )
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_3))
                .children(code)
                .child(chrome::card().h(px(TERMINAL_HEIGHT)).p(len(space::SPACE_2)).child(running.view.clone()))
                .into_any_element(),
        )
    }
}
