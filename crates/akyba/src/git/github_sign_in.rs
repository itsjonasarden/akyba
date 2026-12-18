//! Signing in to GitHub, through its command line tool `gh`, wherever Akyba needs it: setup's clone
//! step, its issues step and Settings → Integrations show the same row, with the code to enter.
//! Without `gh`, it's installed first, by Homebrew or by the person. When it has worked is
//! decided in `akyba_core::git::setup_job`, as for the agents' logins.

use std::time::Duration;

use akyba_core::git::github_repos::{self, Gh};
use akyba_core::git::setup_job::{Doing, Job, Look};
use akyba_design::{space, text};
use gpui_kit::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter, StatefulInteractiveElement as _,
    Styled as _, Window, px,
};

use crate::chrome;
use crate::git::github;
use crate::shell::quiet_job::{Line, QuietJob};

/// Somebody signed in here, and who is known (`github::sign_in`).
pub struct SignedIn;

pub struct GitHubSignIn {
    standing: Gh,
    /// What installs `gh` here, shown and run (`github::install_command`).
    install: Option<(&'static str, String)>,
    /// GitHub turned the sign-in down that's kept, so it counts as none.
    refused: bool,
    running: Option<Running>,
    /// One that couldn't even start.
    failed: Option<Doing>,
    /// The sign-in landed; who it is, is being asked.
    landing: bool,
    /// Which run is followed: an older one's follower stops.
    run: u64,
}

/// A sign-in or an install that runs, or the last one that didn't work, kept for its details.
struct Running {
    job: Job,
    quiet: QuietJob,
    /// How many times it was asked where `gh` stands since.
    asked: u64,
    /// The one-time code, once `gh` has printed it and while it works, and whether it was copied.
    code: Option<String>,
    copied: bool,
}

impl EventEmitter<SignedIn> for GitHubSignIn {}

/// How often a running command is looked at, so its code shows as it's printed.
const GLANCE: Duration = Duration::from_millis(500);
/// How many glances apart `gh` is asked where it stands.
const ASK_EVERY: u32 = 4;
impl GitHubSignIn {
    /// Asks where `gh` stands at once.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::look(cx);
        // A spike presses its button (`AKYBA_SETUP_RUN=gh`).
        if std::env::var("AKYBA_SETUP_RUN").is_ok_and(|what| what == "gh") {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update(cx, Self::press);
            })
            .detach();
        }
        Self {
            standing: Gh::Unknown,
            install: None,
            refused: false,
            running: None,
            failed: None,
            landing: false,
            run: 0,
        }
    }

    /// Where `gh` stands, as far as it's any use.
    pub fn standing(&self) -> Gh {
        if self.refused && self.standing == Gh::Ready { Gh::SignedOut } else { self.standing }
    }

    /// Whether something runs here now.
    pub fn busy(&self) -> bool {
        self.landing || self.running.as_ref().is_some_and(|running| !running.job.failed())
    }

    /// Gives its terminal the keyboard when the command asks for something.
    pub fn answer(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(running) = &mut self.running {
            running.quiet.answer(window, cx);
        }
    }

    /// Whether its row has a job on it, one that failed included.
    pub fn occupied(&self) -> bool {
        self.landing || self.running.is_some()
    }

    /// Whether the keyboard is in its terminal: Return is that one's then.
    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.running.as_ref().is_some_and(|running| running.quiet.has_keys(window, cx))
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
            let (standing, install) = cx
                .background_spawn(async {
                    let standing = github::standing();
                    if standing == Gh::Ready {
                        github::check_sign_in();
                    }
                    (standing, (standing == Gh::Missing).then(github::install_command))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                (this.standing, this.install) = (standing, install);
                // One GitHub no longer takes is no sign-in.
                this.refused = standing == Gh::Ready && github::sign_in() == github::SignIn::SignedOut;
                if this.standing() == Gh::Ready {
                    (this.failed, this.running) = (None, None);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What its button does: signs in, or installs what that takes.
    fn press(&mut self, cx: &mut Context<Self>) {
        match self.standing() {
            Gh::Missing => self.run(Doing::Install, cx),
            Gh::SignedOut => self.run(Doing::LogIn, cx),
            Gh::Unknown | Gh::Ready => {}
        }
    }

    fn run(&mut self, doing: Doing, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let (words, command) = match (doing, &self.install) {
            (Doing::LogIn, _) => ("gh auth login --web", akyba_core::git::gh_release::SIGN_IN.to_owned()),
            (Doing::Install, Some((words, command))) => (*words, command.clone()),
            (Doing::Install, None) => return,
        };
        let ended = |this: &mut Self, cx: &mut Context<Self>| {
            if let Some(running) = &mut this.running {
                // What was asked before now doesn't say how it went. The code is no use any more.
                running.quiet.end(cx);
                let look = Look { ended: true, started: running.asked, answered: 0, there: false, late: false };
                running.job.look(look);
                running.code = None;
            }
            cx.notify();
        };
        let quiet = QuietJob::start(words, &command, doing, ended, cx);
        self.failed = quiet.is_none().then_some(doing);
        self.running = quiet.map(|quiet| Running { job: Job::new(doing), quiet, asked: 0, code: None, copied: false });
        self.run += 1;
        cx.notify();
        Self::follow(doing, self.run, cx);
    }

    /// Stops what runs; nothing went wrong.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.running = None;
        cx.notify();
    }

    /// Follows what runs until it has worked or is cancelled. One that failed is still looked after,
    /// now and then: it may land late, or be done elsewhere.
    fn follow(doing: Doing, run: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut glances = 0_u32;
            loop {
                cx.background_executor().timer(GLANCE).await;
                glances += 1;
                let Ok(Some(asks)) = this.update(cx, |this, cx| this.glance(run, glances, cx)) else { break };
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

    /// Reads what runs; whether to ask where `gh` stands now, or none when nothing runs any more.
    fn glance(&mut self, run: u64, glances: u32, cx: &mut Context<Self>) -> Option<bool> {
        let running = self.running.as_mut().filter(|_| self.run == run)?;
        let mut changed = running.quiet.glance(cx);
        if !running.quiet.ended() && running.job.doing() == Doing::LogIn {
            let code = github_repos::one_time_code(&running.quiet.screen().join("\n"));
            changed |= code != running.code;
            running.code = code;
        }
        if changed {
            cx.notify();
        }
        // Once it has ended, how it went is asked at once, and again right after.
        let settling = running.job.settling();
        let asks = glances.is_multiple_of(if settling { 1 } else { ASK_EVERY });
        running.asked += u64::from(asks);
        Some(asks)
    }

    /// Takes in where `gh` stands: true while it goes on.
    fn judge(&mut self, standing: Gh, cx: &mut Context<Self>) -> bool {
        let Some(Running { job, quiet, asked, .. }) = &mut self.running else { return false };
        let doing = job.doing();
        let there = match doing {
            Doing::Install => standing != Gh::Missing,
            // One that was turned down is there still until a new one replaces it.
            Doing::LogIn => standing == Gh::Ready && (!self.refused || quiet.ended()),
        };
        let late = quiet.late();
        let worked = job.look(Look { ended: quiet.ended(), started: *asked, answered: *asked, there, late });
        if !worked {
            if job.failed() && self.standing != standing {
                self.standing = standing;
            }
            cx.notify();
            return true;
        }
        self.standing = standing;
        cx.notify();
        self.running = None;
        if standing == Gh::SignedOut {
            // Installed: the press was to sign in, so that's next.
            self.run(Doing::LogIn, cx);
        } else {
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
        false
    }

    /// GitHub Issues' row, not connected yet. Signed in already, `connect` connects it; a sign-in
    /// here says so by itself (`SignedIn`).
    pub fn issues_row(
        this: &Entity<Self>,
        title: &'static str,
        connect: impl Fn(&mut App) + 'static,
        cx: &App,
    ) -> AnyElement {
        let state = this.read(cx);
        if state.busy() || state.standing() != Gh::Ready {
            return Self::row(this, title, cx);
        }
        match github::sign_in() {
            github::SignIn::As(login) => Line::new(title, format!("Signed in with gh as {login}."))
                .control(chrome::row_button("github-use", "Use", false).on_click(move |_, _, cx| connect(cx)))
                .render(cx),
            github::SignIn::Unreachable => {
                let this = this.clone();
                Line::new(title, "GitHub didn't answer.")
                    .control(
                        chrome::row_button("github-again", "Check again", false)
                            .on_click(move |_, _, cx| this.update(cx, |_, cx| Self::look(cx))),
                    )
                    .render(cx)
            }
            github::SignIn::Unknown | github::SignIn::SignedOut => Self::row(this, title, cx),
        }
    }

    /// The row: what's needed and the button for it, or what runs.
    pub fn row(this: &Entity<Self>, title: &'static str, cx: &App) -> AnyElement {
        let state = this.read(cx);
        let press = |label: &'static str| {
            let this = this.clone();
            chrome::row_button("github-sign-in", label, false).on_click(move |_, _, cx| this.update(cx, Self::press))
        };
        let line = if state.landing {
            Line::new(title, "Signing in…")
        } else if let Some(running) = &state.running {
            Self::running_line(this, title, running, press("Try again"), cx)
        } else if let Some(doing) = state.failed {
            Line::failed(title, failed_words(doing)).control(press("Try again"))
        } else {
            match state.standing() {
                Gh::Missing => Line::new(title, "Needs GitHub's command line tool.").control(press("Install")),
                Gh::SignedOut => Line::new(title, "Sign in with your browser.").control(press("Sign in")),
                Gh::Unknown | Gh::Ready => Line::new(title, "Checking gh's sign-in…"),
            }
        };
        line.render(cx)
    }

    /// The row while something runs, with the code to enter on GitHub, or after it didn't work.
    fn running_line(
        this: &Entity<Self>,
        title: &'static str,
        running: &Running,
        again: impl gpui_kit::IntoElement,
        cx: &App,
    ) -> Line {
        let change = {
            let this = this.clone();
            move |cx: &mut App, change: &mut dyn FnMut(&mut QuietJob, &mut App)| {
                this.update(cx, |this, cx| {
                    if let Some(running) = &mut this.running {
                        change(&mut running.quiet, cx);
                    }
                    cx.notify();
                });
            }
        };
        let doing = running.job.doing();
        if running.job.failed() {
            let words = running.quiet.outcome(failed_words(doing));
            return Line::failed(title, words).control(again).job(&running.quiet, change, cx);
        }
        let sentence = match (running.quiet.asks(), &running.code) {
            (Some(asks), _) => asks,
            (None, Some(_)) => "Enter this code on GitHub. It continues by itself.",
            (None, None) if running.quiet.slow() => "Still installing. It's taking long.",
            (None, None) if doing == Doing::Install => "Installing…",
            (None, None) => "Signing in…",
        };
        let line = Line::new(title, sentence).job(&running.quiet, change, cx);
        let cancel = this.clone();
        let line = line.quiet("github-cancel", "Cancel", move |_, cx| cancel.update(cx, Self::cancel));
        let Some(code) = running.code.clone() else { return line };
        let this = this.clone();
        let copied = code.clone();
        let copy = code_button(running.copied, cx).on_click(move |_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
            crate::spike::open_page(github::DEVICE_PAGE, cx);
            this.update(cx, |this, cx| {
                if let Some(running) = &mut this.running {
                    running.copied = true;
                }
                cx.notify();
            });
        });
        line.code(code, copy)
    }
}

/// The button beside the code: as wide once it's copied as before.
pub fn code_button(copied: bool, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    const WORDS: &str = "Copy and open GitHub";
    let width =
        chrome::text_width(WORDS, text::LABEL, crate::theme::weight(text::LABEL), cx) + px(2. * space::SPACE_4 + 1.);
    chrome::button("github-code", if copied { "Copied" } else { WORDS }, true).min_w(width).justify_center()
}

/// What didn't work, when why isn't clear.
fn failed_words(doing: Doing) -> &'static str {
    if doing == Doing::Install { "Didn't install." } else { "Didn't sign in." }
}
