//! Installing an agent and logging it in, wherever Akyba offers it: setup's first step and Settings →
//! Agents show the same row, which runs the agent's own installer or login unseen (`quiet_job`).

use std::collections::HashMap;
use std::time::Duration;

use akyba_core::agents::{Agent, Found};
use akyba_core::git::setup_job::{Doing, Job, Look};
use gpui_kit::{App, Context, Entity, SharedString, StatefulInteractiveElement as _, Window};

use crate::agents::agent_choice::{self, Agents};
use crate::chrome;
use crate::shell::onboarding::status;
use crate::shell::quiet_job::{Line, QuietJob};

/// The command that installs `agent` or logs it in, unseen.
fn command(agent: Agent, doing: Doing) -> &'static str {
    match (agent, doing) {
        (Agent::Claude, Doing::Install) => "curl -fsSL https://claude.ai/install.sh | bash",
        (Agent::Codex, Doing::Install) => {
            "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh"
        }
        (Agent::Antigravity, Doing::Install) => "curl -fsSL https://antigravity.google/cli/install.sh | bash",
        (Agent::Claude, Doing::LogIn) => "claude auth login",
        (Agent::Codex, Doing::LogIn) => "codex login",
        (Agent::Antigravity, Doing::LogIn) => "agy login",
    }
}

/// The job that runs, or the last one that didn't work, kept for its log.
struct Running {
    agent: Agent,
    quiet: QuietJob,
}

pub struct AgentJobs {
    /// The installs and logins that run, or didn't work (`akyba_core::git::setup_job`).
    jobs: HashMap<Agent, Job>,
    running: Option<Running>,
}

impl AgentJobs {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::watch(cx);
        // A spike presses an agent's Install or Log in (`AKYBA_SETUP_RUN=claude`).
        if let Some(agent) = std::env::var("AKYBA_SETUP_RUN").ok().and_then(|name| Agent::of_program(&name)) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update(cx, |this, cx| {
                    let installed = found(agent, cx).is_some_and(|found| found.installed);
                    this.run(agent, if installed { Doing::LogIn } else { Doing::Install }, cx);
                });
            })
            .detach();
        }
        Self { jobs: HashMap::new(), running: None }
    }

    /// What runs is read twice a second. While there's a job, the agents are found again every two
    /// seconds, or each second once its command has ended, so a row turns green on its own.
    fn watch(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut glances = 0_u32;
            loop {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                glances += 1;
                let going = this.update(cx, |this, cx| {
                    if let Some(running) = &mut this.running
                        && running.quiet.glance(cx)
                    {
                        cx.notify();
                    }
                    let settling = this.jobs.values().any(Job::settling);
                    if !this.jobs.is_empty() && glances.is_multiple_of(if settling { 2 } else { 4 }) {
                        this.look(cx);
                    }
                });
                if going.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Whether there's a job, one that failed included: the agents are then looked for from here.
    pub fn looks(&self) -> bool {
        !self.jobs.is_empty()
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.judge(cx);
        if self.jobs.values().any(|job| job.settling() && job.doing() == Doing::Install) {
            agent_choice::rescan_anew(cx);
        } else if self.looks() {
            agent_choice::rescan(cx);
        }
    }

    /// Has each job take in what the last look at this Mac found: one that worked is over, so its row
    /// shows how the agent is.
    fn judge(&mut self, cx: &mut Context<Self>) {
        let Some((started, answered)) = cx.try_global::<Agents>().map(|agents| (agents.started, agents.answered))
        else {
            return;
        };
        let running = self.running.as_ref().map(|running| (running.agent, running.quiet.ended(), running.quiet.late()));
        self.jobs.retain(|agent, job| {
            let there = found(*agent, cx).is_some_and(|found| match job.doing() {
                Doing::Install => found.installed,
                Doing::LogIn => found.ready(),
            });
            // One that couldn't start has no command to wait for.
            let (ended, late) = match running {
                Some((running, ended, late)) if running == *agent => (ended, late),
                _ => (true, true),
            };
            !job.look(Look { ended, started, answered, there, late })
        });
        // It stays while it isn't known how it went, and after it went wrong.
        if running.is_some_and(|(agent, ..)| !self.jobs.contains_key(&agent)) {
            self.running = None;
        }
        cx.notify();
    }

    /// Whether an install or a login runs.
    fn busy(&self) -> bool {
        self.jobs.values().any(|job| !job.failed())
    }

    /// Runs an install or a login, unseen. One at a time.
    fn run(&mut self, agent: Agent, doing: Doing, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let ended = |this: &mut Self, cx: &mut Context<Self>| {
            if let Some(running) = &mut this.running {
                running.quiet.end(cx);
            }
            this.look(cx);
        };
        let quiet = QuietJob::start(command(agent, doing), command(agent, doing), doing, ended, cx);
        self.jobs.insert(agent, if quiet.is_some() { Job::new(doing) } else { Job::failed_to_start(doing) });
        self.running = quiet.map(|quiet| Running { agent, quiet });
        cx.notify();
    }

    /// Stops what runs; nothing went wrong.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(running) = self.running.take() {
            self.jobs.remove(&running.agent);
        }
        cx.notify();
    }

    /// Whether the keyboard is in its terminal: Return is that one's then.
    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.running.as_ref().is_some_and(|running| running.quiet.has_keys(window, cx))
    }

    /// Gives its terminal the keyboard when the command asks for something.
    pub fn answer(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(running) = &mut self.running {
            running.quiet.answer(window, cx);
        }
    }

    /// `agent`'s row, named `title`: how it stands on this Mac and the button for what it lacks, or what
    /// runs.
    pub fn line(this: &Entity<Self>, agent: Agent, title: impl Into<SharedString>, cx: &App) -> Line {
        let state = this.read(cx);
        let title = title.into();
        let press = |id: &'static str, label: &'static str, doing: Doing| {
            let this = this.clone();
            chrome::row_button((id, agent as u64), label, false)
                .on_click(move |_, _, cx| this.update(cx, |this, cx| this.run(agent, doing, cx)))
        };
        let Some(job) = state.jobs.get(&agent) else {
            return match found(agent, cx) {
                None => Line::new(title, "Looking for it…"),
                Some(found) if found.ready() => {
                    Line::new(title, "Installed and logged in.").control(status(true, "Ready"))
                }
                Some(found) if found.installed => {
                    Line::new(title, "Installed, not logged in.").control(press("agent-action", "Log in", Doing::LogIn))
                }
                Some(_) => {
                    Line::new(title, "Not on this Mac yet.").control(press("agent-action", "Install", Doing::Install))
                }
            };
        };
        let doing = job.doing();
        let quiet = state.running.as_ref().filter(|running| running.agent == agent).map(|running| &running.quiet);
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
        if job.failed() {
            let result = if doing == Doing::Install { "Didn't install." } else { "Didn't log in." };
            let words = quiet.map_or_else(|| result.to_owned(), |quiet| quiet.outcome(result));
            let line = Line::failed(title, words).control(press("try-again", "Try again", doing));
            return match quiet {
                Some(quiet) => line.job(quiet, change, cx),
                None => line,
            };
        }
        let going = match doing {
            Doing::Install if quiet.is_some_and(QuietJob::slow) => "Still installing. It's taking long.",
            Doing::Install => "Installing…",
            Doing::LogIn => "Finish in your browser.",
        };
        let line = Line::new(title, quiet.and_then(QuietJob::asks).unwrap_or(going));
        let line = match quiet {
            Some(quiet) => line.job(quiet, change, cx),
            None => line,
        };
        let this = this.clone();
        let line = line.quiet(("cancel-job", agent as u64), "Cancel", move |_, cx| this.update(cx, Self::cancel));
        match quiet.filter(|_| doing == Doing::LogIn).and_then(QuietJob::page).map(str::to_owned) {
            Some(page) => line.control(
                chrome::row_button(("open-page", agent as u64), "Open page", true)
                    .on_click(move |_, _, cx| crate::spike::open_page(&page, cx)),
            ),
            None => line,
        }
    }
}

/// How `agent` stands on this Mac, once that's known.
fn found(agent: Agent, cx: &App) -> Option<Found> {
    cx.try_global::<Agents>()?.found.as_ref()?.iter().find(|found| found.agent == agent).copied()
}
