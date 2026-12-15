//! First run: setup, in the welcome screen's place, on a Mac where Akyba has never saved its
//! settings (`akyba_core::onboarding`); Help → Getting started shows it again. Five steps:
//! welcome, the agents (installed and logged in here, live), a repository, your issue trackers and
//! the macOS permissions. Done opens the repository and starts the tour of the window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use akyba_core::agents::Agent;
use akyba_core::setup_job::{Doing, Job, Look};
use akyba_design::{color, icon, space, text};
use akyba_terminal::view::{TerminalView, TerminalViewEvent};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnimationExt as _, AnyElement, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable as _,
    FontWeight, InteractiveElement as _, IntoElement, ParentElement, PathPromptOptions, Render,
    StatefulInteractiveElement as _, Styled, Subscription, WeakEntity, Window, div, px,
};

use akyba_core::github_repos::Gh;
use akyba_core::onboarding::Plan;

use crate::chrome;
use crate::clone_view::{CloneView, Cloned};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::Workspace;

/// Whether this start is the first, noted once as Akyba starts (after the move from Saturn).
static FIRST_RUN: OnceLock<Plan> = OnceLock::new();

/// Notes what shows as Akyba opens: all of setup on a new Mac, the short one for someone who used
/// Akyba before this onboarding (once), else nothing.
pub fn note_first_run() {
    let seen = crate::settings::load().onboarding_seen;
    let plan = crate::settings::data_dir().map_or(Plan::Nothing, |dir| akyba_core::onboarding::plan(&dir, seen));
    let _ = FIRST_RUN.set(plan);
}

/// Setup and the tour were seen (Done or Skip all): they don't show on their own again.
pub fn mark_seen() {
    let mut settings = crate::settings::load();
    settings.setup_open = false;
    settings.onboarding_seen = akyba_core::onboarding::VERSION;
    crate::settings::save(&settings);
}

/// Setup started or finished: an unfinished one shows again on the next start.
pub fn mark_open(open: bool) {
    let mut settings = crate::settings::load();
    if settings.setup_open != open {
        settings.setup_open = open;
        crate::settings::save(&settings);
    }
}

/// What shows as Akyba opens; a spike asks for setup on a step (`AKYBA_ONBOARDING=agents`).
pub fn first_run() -> Plan {
    match FIRST_RUN.get().copied().unwrap_or(Plan::Nothing) {
        Plan::Nothing if spike_step().is_some() => Plan::Full,
        plan => plan,
    }
}

/// The steps, in order.
const STEPS: [&str; 5] = ["welcome", "agents", "repo", "issues", "permissions"];

/// The step a spike starts on.
pub fn spike_step() -> Option<usize> {
    let wanted = std::env::var("AKYBA_ONBOARDING").ok()?;
    STEPS.iter().position(|step| *step == wanted)
}

/// How wide every step is, centred in the window.
const COLUMN: f32 = 640.; // off-scale: a reading column, narrower than the window's grid of panes
/// The most of a folder's path a repository's line shows: about the column's width at META size.
const FOLDER_CHARACTERS: usize = 90;

/// What setup tells the window.
pub enum SetupEvent {
    /// A repository was picked: open it now, behind setup, so its trackers can be connected.
    Open(PathBuf),
    /// Done: show the window, and tour it.
    Done,
    /// Skip all: show the window, without the tour.
    Skipped,
}

/// The command that runs, typed in where you see it, and what it does in a line.
fn command(agent: Agent, doing: Doing) -> (&'static str, &'static str) {
    match (agent, doing) {
        (Agent::Claude, Doing::Install) => (
            "curl -fsSL https://claude.ai/install.sh | bash",
            "Installing Claude Code with Anthropic's installer, into your home folder.",
        ),
        (Agent::Codex, Doing::Install) => (
            "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
            "Installing Codex with OpenAI's installer, into your home folder.",
        ),
        (Agent::Antigravity, Doing::Install) => (
            "curl -fsSL https://antigravity.google/cli/install.sh | bash",
            "Installing Antigravity's command line with Google's installer, into your home folder.",
        ),
        (Agent::Claude, Doing::LogIn) => {
            ("claude auth login", "Logging in to Claude Code: your browser opens to sign in.")
        }
        (Agent::Codex, Doing::LogIn) => ("codex login", "Logging in to Codex: your browser opens to sign in."),
        (Agent::Antigravity, Doing::LogIn) => {
            ("agy login", "Logging in to Antigravity: your browser opens to sign in.")
        }
    }
}

/// The terminal a job runs in, which ends as its command does.
struct Running {
    agent: Agent,
    doing: Doing,
    view: Entity<TerminalView>,
    ended: bool,
    _end: Subscription,
}

/// What a terminal here runs: `command`, shown first. A spike only shows it, unless it's asked to run
/// it (`AKYBA_SETUP_RUN`, with stand-ins for the agents on its `PATH`).
pub fn setup_script(command: &str) -> String {
    if crate::spike::is_automated() && std::env::var_os("AKYBA_SETUP_RUN").is_none() {
        akyba_core::setup_job::only_shown(command)
    } else {
        akyba_core::setup_job::shown_and_run(command)
    }
}

/// Whether the welcome's words rise into place or are just there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Entrance {
    Rising,
    Still,
}

pub struct Setup {
    /// Its steps: all of them, or for someone who used Akyba before only what's still missing,
    /// known once the agents and permissions have been read.
    steps: Option<Vec<&'static str>>,
    /// The short setup is ending on its own: nothing was missing.
    ending: bool,
    step: usize,
    /// The installs and logins that run, or didn't work (`akyba_core::setup_job`).
    jobs: HashMap<Agent, Job>,
    running: Option<Running>,
    /// The repository picked, opened behind setup.
    project: Option<PathBuf>,
    workspace: Option<WeakEntity<Workspace>>,
    /// Cloning one from GitHub, and whether it's unfolded under its button.
    clone: Entity<CloneView>,
    cloning: bool,
    /// The command that installs `gh` was copied.
    copied: bool,
    /// How the welcome's words come in: they rise once, and never when macOS asks for less motion.
    entrance: Entrance,
    focus: FocusHandle,
    _activation: Subscription,
}

impl EventEmitter<SetupEvent> for Setup {}

impl Setup {
    /// Setup from its first step, or a spike's; `project` is one Akyba was started in.
    pub fn new(plan: Plan, project: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        mark_open(true);
        crate::permissions::refresh(cx);
        // Permissions are changed in System Settings: they're read again on coming back.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                crate::permissions::refresh(cx);
                // As may an agent or gh have been, in a terminal.
                crate::agent_choice::rescan_anew(cx);
                this.clone.update(cx, CloneView::look_again);
            }
        });
        let clone = cx.new(|cx| CloneView::new(window, cx));
        cx.subscribe(&clone, |this, _, Cloned(folder), cx| this.pick(folder.clone(), cx)).detach();
        // What its button does waits on where gh stands.
        cx.observe(&clone, |_, _, cx| cx.notify()).detach();
        // A spike unfolds it (`AKYBA_CLONE_OPEN=1`), once a made-up gh has answered.
        if std::env::var_os("AKYBA_CLONE_OPEN").is_some() {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let _ = this.update_in(cx, Self::toggle_clone);
            })
            .detach();
        }
        // A spike presses an agent's Install or Log in (`AKYBA_SETUP_RUN=claude`).
        if let Some(agent) = std::env::var("AKYBA_SETUP_RUN").ok().and_then(|name| Agent::of_program(&name)) {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let installed = Self::found(agent, cx).is_some_and(|found| found.installed);
                    this.run(agent, if installed { Doing::LogIn } else { Doing::Install }, window, cx);
                });
            })
            .detach();
        }
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self::watch(cx);
        Self::check_sign_in(cx);
        crate::agent_choice::rescan(cx);
        Self {
            steps: (plan != Plan::Short).then(|| STEPS.to_vec()),
            ending: false,
            step: spike_step().unwrap_or(0),
            jobs: HashMap::new(),
            running: None,
            project,
            workspace: None,
            clone,
            cloning: false,
            copied: false,
            entrance: if objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion() {
                Entrance::Still
            } else {
                Entrance::Rising
            },
            focus,
            _activation: activation,
        }
    }

    /// Asks who gh is signed in as, in the background, for the issues step's GitHub row.
    fn check_sign_in(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_spawn(async { crate::github::check_sign_in() }).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// The step showing, once the steps are known.
    fn current(&self) -> Option<&'static str> {
        self.steps.as_ref().and_then(|steps| steps.get(self.step).copied())
    }

    /// The short setup's steps, once Akyba knows enough: what agents are ready, and what macOS
    /// allows. Until then, none.
    fn short_steps(&self, cx: &gpui_kit::App) -> Option<Vec<&'static str>> {
        use crate::permissions::Given;
        let found = cx.try_global::<crate::agent_choice::Agents>()?.found.as_ref()?;
        let permissions = cx.try_global::<crate::permissions::Permissions>().filter(|given| given.read)?;
        let workspace = self.workspace.as_ref().and_then(WeakEntity::upgrade);
        let tracker = workspace.as_ref().is_some_and(|workspace| {
            let trackers = workspace.read(cx).tracker();
            crate::tracker::Kind::CHOICES
                .iter()
                .any(|kind| trackers.get(*kind).is_some_and(|connection| connection.tracker.is_some()))
        });
        let lacks = akyba_core::onboarding::Lacks {
            agent: !found.iter().any(akyba_core::agents::Found::ready),
            repository: workspace.is_none() && crate::settings::load().recent().is_empty(),
            tracker: !tracker,
            // Notifications can't be read in a build run from source: not counted then.
            permission: matches!(permissions.notifications, Given::No | Given::NotAsked)
                || permissions.full_disk != Given::Yes,
        };
        Some(akyba_core::onboarding::short_steps(lacks))
    }

    /// The window opened the repository picked: its trackers can be connected from here.
    pub fn opened(&mut self, workspace: WeakEntity<Workspace>) {
        self.workspace = Some(workspace);
    }

    /// While setup shows: the agents found again every two seconds, and a running job's end
    /// noticed, so a status turns green on its own.
    fn watch(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let Ok(()) = this.update(cx, Setup::tick) else { break };
            }
        })
        .detach();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self.judge(cx);
        if self.jobs.values().any(|job| job.settling() && job.doing() == Doing::Install) {
            crate::agent_choice::rescan_anew(cx);
        } else if self.current() == Some("agents") || !self.jobs.is_empty() {
            crate::agent_choice::rescan(cx);
        }
        self.prepare_clone(cx);
    }

    /// Has each job take in what the last look at this Mac found: one that worked is over, so its row
    /// shows how the agent is.
    fn judge(&mut self, cx: &mut Context<Self>) {
        let Some((started, answered)) =
            cx.try_global::<crate::agent_choice::Agents>().map(|agents| (agents.started, agents.answered))
        else {
            return;
        };
        let running = self.running.as_ref().map(|running| (running.agent, running.ended));
        self.jobs.retain(|agent, job| {
            let there = Self::found(*agent, cx).is_some_and(|found| match job.doing() {
                Doing::Install => found.installed,
                Doing::LogIn => found.ready(),
            });
            let ended = running.is_none_or(|(running, ended)| running != *agent || ended);
            !job.look(Look { ended, started, answered, there })
        });
        // Its terminal stays until it's known how it went.
        if running.is_some_and(|(agent, _)| self.jobs.get(&agent).is_none_or(Job::failed)) {
            self.running = None;
        }
        cx.notify();
    }

    fn found(agent: Agent, cx: &gpui_kit::App) -> Option<akyba_core::agents::Found> {
        let agents = cx.try_global::<crate::agent_choice::Agents>()?;
        agents.found.as_ref()?.iter().find(|found| found.agent == agent).copied()
    }

    /// Runs an install or a login in the terminal under the rows, its command shown there. One at a
    /// time.
    fn run(&mut self, agent: Agent, doing: Doing, window: &mut Window, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
        let Ok((terminal, output)) = TerminalView::run(&home, &setup_script(command(agent, doing).0)) else {
            self.jobs.insert(agent, Job::failed_to_start(doing));
            return;
        };
        let view = cx.new(|cx| TerminalView::new(terminal, output, &home, cx));
        let end = cx.subscribe(&view, |this, _, event, cx| {
            if *event == TerminalViewEvent::Exited
                && let Some(running) = &mut this.running
            {
                running.ended = true;
                this.judge(cx);
            }
        });
        window.focus(&view.focus_handle(cx), cx);
        self.jobs.insert(agent, Job::new(doing));
        self.running = Some(Running { agent, doing, view, ended: false, _end: end });
        cx.notify();
    }

    fn forward(&mut self, cx: &mut Context<Self>) {
        let Some(steps) = &self.steps else { return };
        let Some(next) = akyba_core::onboarding::step_from(steps, self.step + 1, self.workspace.is_some()) else {
            cx.emit(SetupEvent::Done);
            return;
        };
        self.step = next;
        self.entrance = Entrance::Still;
        self.prepare_clone(cx);
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        let Some(steps) = &self.steps else { return };
        if let Some(before) = akyba_core::onboarding::step_before(steps, self.step, self.workspace.is_some()) {
            self.step = before;
        }
        cx.notify();
    }

    /// A repository picked, opened or cloned: it's opened behind setup and shows on top of the step.
    fn pick(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        self.project = Some(project.clone());
        self.cloning = false;
        cx.emit(SetupEvent::Open(project));
        cx.notify();
    }

    /// On the repository step, has the repositories on GitHub read before they're asked for.
    fn prepare_clone(&mut self, cx: &mut Context<Self>) {
        if self.current() == Some("repo") {
            self.clone.update(cx, CloneView::prepare);
        }
    }

    fn toggle_clone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.cloning = !self.cloning;
        if self.cloning {
            self.clone.update(cx, |clone, cx| clone.open(window, cx));
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn pick_folder(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open Project".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(project) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| this.pick(project, cx));
        })
        .detach();
    }

    fn render_agents(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1));
        for agent in Agent::ALL {
            let found = Self::found(agent, cx);
            let detail = match found {
                None => "Looking for it…",
                Some(found) if found.ready() => "Installed and logged in.",
                Some(found) if found.installed => "Installed, not logged in.",
                Some(_) => "Not on this Mac yet.",
            };
            let control = match (self.jobs.get(&agent), found) {
                (Some(job), _) if !job.failed() => {
                    status(false, if job.doing() == Doing::Install { "Installing…" } else { "Logging in…" })
                }
                (Some(job), _) => {
                    let doing = job.doing();
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_4))
                        .child(
                            chrome::problem(if doing == Doing::Install { "Didn't install" } else { "Didn't log in" })
                                .items_center()
                                .text_scale(text::LABEL),
                        )
                        .child(chrome::button(("try-again", agent as u64), "Try again", false).on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.jobs.remove(&agent);
                                this.run(agent, doing, window, cx);
                            },
                        )))
                        .into_any_element()
                }
                (None, Some(found)) if found.ready() => status(true, "Ready"),
                (None, Some(found)) => {
                    let doing = if found.installed { Doing::LogIn } else { Doing::Install };
                    chrome::button(
                        ("agent-action", agent as u64),
                        if doing == Doing::Install { "Install" } else { "Log in" },
                        false,
                    )
                    .map(chrome::row_action)
                    .on_click(cx.listener(move |this, _, window, cx| this.run(agent, doing, window, cx)))
                    .into_any_element()
                }
                (None, None) => status(false, "…"),
            };
            let mark = chrome::agent_mark(agent, icon::MD, theme::color(color::INK)).into_any_element();
            rows = rows.child(row(agent.name(), detail, Some(mark), control));
        }
        if let Some(running) = &self.running {
            let what = command(running.agent, running.doing).1;
            rows = rows.child(
                div()
                    .mt(len(space::SPACE_2))
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_2))
                    .child(div().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child(what))
                    .child(chrome::card().h(px(TERMINAL_HEIGHT)).p(len(space::SPACE_2)).child(running.view.clone())),
            );
        }
        rows.into_any_element()
    }

    /// The repository picked, then the two ways to one: a folder on this Mac, or a clone from GitHub,
    /// unfolded under its button. Without `gh` there's no cloning, and a line says what would.
    fn render_repository(&self, cx: &mut Context<Self>) -> AnyElement {
        let gh = self.clone.read(cx).gh();
        let can_clone = matches!(gh, Gh::SignedOut | Gh::Ready);
        let open = chrome::button("open-folder", "Open folder…", false)
            .tooltip(chrome::tip_for("Open a folder", crate::workspace::OpenProject))
            .on_click(cx.listener(|_, _, window, cx| Self::pick_folder(window, cx)));
        let clone = can_clone.then(|| {
            chrome::button("clone", "Clone from GitHub", false)
                .on_click(cx.listener(|this, _, window, cx| this.toggle_clone(window, cx)))
        });
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_4))
            .children(self.project.as_deref().map(|project| {
                chrome::card()
                    .p(len(space::SPACE_4))
                    // The name's ascenders sit lower in their line than a capital would: measured, so
                    // the ink is as far from the top as from the sides and the foot.
                    .pt(px(space::SPACE_4 - 2.5)) // off-scale: measured at 2x
                    .child(repository_row(project))
            }))
            .child(div().flex().child(chrome::button_group(space::SPACE_2, std::iter::once(open).chain(clone))))
            .children((gh == Gh::Missing).then(|| self.render_no_gh(cx)))
            .children((can_clone && self.cloning).then(|| self.clone.clone()))
            .into_any_element()
    }

    /// What cloning from here takes, for someone without `gh`: its command to copy, never run for them.
    fn render_no_gh(&self, cx: &mut Context<Self>) -> AnyElement {
        const INSTALL: &str = "brew install gh";
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .text_scale(text::META)
            .text_color(theme::color(color::INK_FAINT))
            .child(chrome::words_with_code(format!("To clone from GitHub here, install GitHub's gh: `{INSTALL}`")))
            .child(
                chrome::quiet_button("copy-install", if self.copied { "Copied" } else { "Copy" })
                    .text_scale(text::META)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(INSTALL.to_owned()));
                        this.copied = true;
                        cx.notify();
                    })),
            )
            .into_any_element()
    }

    fn render_issues(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(workspace) = self.workspace.as_ref().and_then(WeakEntity::upgrade) else {
            return div().into_any_element();
        };
        let trackers = workspace.read(cx).tracker();
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1));
        for kind in crate::tracker::Kind::CHOICES.iter().copied().filter(|kind| *kind != crate::tracker::Kind::None) {
            let connection = trackers.get(kind).filter(|connection| connection.tracker.is_some());
            // GitHub says what it will do, as in Settings: use gh's account, or sign gh in first.
            let gh = matches!(kind.connect(), crate::tracker::Connect::Cli { .. }).then(crate::github::sign_in);
            let control = if let Some(connection) = connection {
                let who = connection.account.as_ref();
                status(true, who.map_or_else(|| "Connected".to_owned(), |who| format!("Connected · {who}")))
            } else if let Some(signed) = gh.clone().filter(|signed| *signed != crate::github::SignIn::Unknown) {
                let (workspace, view) = (workspace.downgrade(), cx.weak_entity());
                match signed {
                    crate::github::SignIn::As(_) => chrome::row_button(("use-tracker", kind as u64), "Use", false)
                        .on_click(move |_, _, cx| {
                            let _ = workspace.update(cx, |workspace, cx| workspace.check_tracker(kind, cx));
                        })
                        .into_any_element(),
                    _ => chrome::row_button(("check-tracker", kind as u64), "Check again", false)
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |_, cx| Self::check_sign_in(cx));
                        })
                        .into_any_element(),
                }
            } else {
                // Connecting is Settings → Integrations' own, over setup.
                let workspace = workspace.downgrade();
                chrome::row_button(("connect-tracker", kind as u64), "Connect", false)
                    .on_click(move |_, window, cx| {
                        let _ = workspace.update(cx, |workspace, cx| {
                            workspace.open_settings_on(Some(crate::settings_view::Section::Integrations), window, cx);
                        });
                    })
                    .into_any_element()
            };
            let detail = match kind.connect() {
                crate::tracker::Connect::Token { .. } => "With a personal token, kept only on this Mac.".to_owned(),
                crate::tracker::Connect::Site { .. } => "With your site, email and an API token.".to_owned(),
                crate::tracker::Connect::Cli { command } => {
                    let tool = command.split(' ').next().unwrap_or(command);
                    match &gh {
                        Some(crate::github::SignIn::As(login)) => format!("Signed in with {tool} as {login}."),
                        Some(crate::github::SignIn::SignedOut) => format!("Run `{command}` in Terminal."),
                        _ => format!("Checking {tool}'s sign-in…"),
                    }
                }
                crate::tracker::Connect::Nothing => "Made-up issues, to try Akyba with.".to_owned(),
            };
            rows = rows.child(row(kind.name(), detail, None, control));
        }
        rows.child(
            div()
                .pt(len(space::SPACE_2))
                .text_scale(text::META)
                .text_color(theme::color(color::INK_MUTED))
                .child(crate::tour::words("You can connect one later in {Settings > Integrations}.")),
        )
        .into_any_element()
    }
}

/// How tall the terminal under the agents is.
const TERMINAL_HEIGHT: f32 = 180.; // off-scale: a dozen lines of an installer's output

/// The repository picked: its name, and where it is.
fn repository_row(project: &Path) -> gpui_kit::Div {
    let name =
        project.file_name().map_or_else(|| project.display().to_string(), |name| name.to_string_lossy().into_owned());
    // On one line: home as ~, and a path too long for the column cut in its middle.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let folder = akyba_core::shown_path::shown(project, home.as_deref(), FOLDER_CHARACTERS);
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .child(chrome::icon("folder", icon::MD, theme::color(color::INK_MUTED)))
        .child(
            chrome::slab_words()
                .child(
                    div()
                        .text_scale(text::LABEL)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::color(color::INK))
                        .child(name),
                )
                .child(
                    div().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).truncate().child(folder),
                ),
        )
}

impl Render for Setup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The short setup waits a moment to know what's missing; with nothing, straight to the tour.
        if self.steps.is_none() {
            self.steps = self.short_steps(cx);
        }
        let Some(steps) = self.steps.clone() else { return div().id("setup").size_full().into_any_element() };
        let repository = self.workspace.is_some();
        // The short setup can begin on a step with nothing to show yet, or have none that has.
        let Some(step) = akyba_core::onboarding::step_from(&steps, self.step, repository) else {
            if !self.ending {
                self.ending = true;
                // After this frame: the window can't change what it shows while it draws.
                cx.spawn(async move |this, cx| {
                    let _ = this.update(cx, |_, cx| cx.emit(SetupEvent::Done));
                })
                .detach();
            }
            return div().id("setup").size_full().into_any_element();
        };
        self.step = step;
        let name = steps[step];
        if name == "welcome" {
            return self.render_welcome(window, cx);
        }
        let (number, shown) = akyba_core::onboarding::step_number(&steps, step, repository);
        let (title, lead, body): (&str, &str, AnyElement) = match name {
            "agents" => (
                "Your agents",
                "Akyba starts the agents on this Mac. One that's ready is enough to begin.",
                self.render_agents(cx),
            ),
            "repo" => ("A repository", "Pick the folder you want your agents to work in.", self.render_repository(cx)),
            "issues" => (
                "Your issues",
                "Connect where your tasks live, and start an agent on one in a click.",
                self.render_issues(cx),
            ),
            _ => ("Permissions", "Neither is needed to start. Each makes something work better.", permission_rows(cx)),
        };
        let last = akyba_core::onboarding::step_from(&steps, step + 1, repository).is_none();
        let lead = div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(lead);
        // Going on is blue once the step has what it's for; with no agent ready or no repository
        // picked it still goes on, quieter.
        let done = match name {
            "agents" => !crate::agent_choice::ready(cx).is_empty(),
            "repo" => self.project.is_some(),
            _ => true,
        };
        let forward = if last { "Done" } else { "Continue" };
        let content = div()
            .w(px(COLUMN))
            .flex()
            .flex_col()
            .gap(len(space::SPACE_6))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_2))
                    .child(
                        // The title, and on its line at the column's right edge where the
                        // steps are.
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .h(px(text::TITLE.line_height))
                            .child(
                                div()
                                    .text_scale(text::TITLE)
                                    .line_height(px(text::TITLE.line_height))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme::color(color::INK))
                                    .child(title),
                            )
                            .child(chrome::step_count(number, shown)),
                    )
                    .child(lead),
            )
            .child(body)
            // Nothing to go back to from the first step (the short setup has no welcome).
            .child(chrome::step_footer(
                akyba_core::onboarding::step_before(&steps, step, repository).map(|_| {
                    chrome::button("back", "Back", false).on_click(cx.listener(|this, _, _, cx| this.back(cx)))
                }),
                (!last).then(|| {
                    chrome::quiet_button("skip-all", "Skip setup")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SetupEvent::Skipped)))
                }),
                chrome::button("forward", forward, done).on_click(cx.listener(|this, _, _, cx| this.forward(cx))),
            ));
        self.frame(cx).flex().items_center().justify_center().child(content).into_any_element()
    }
}

impl Setup {
    /// What every step stands in: the whole window, with setup's keys.
    fn frame(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        div()
            .id("setup")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(akyba_design::look().sans)
            .track_focus(&self.focus)
            .key_context("Setup")
            .on_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                // Return goes on, unless a terminal or a field has the keys.
                let taken = this.running.is_some() || this.clone.read(cx).has_keys(window, cx);
                if event.keystroke.key == "enter" && !taken {
                    this.forward(cx);
                }
            }))
    }

    /// The first screen: what Akyba is for, as large as the window takes, a line about it and the way
    /// on, one column at the left. Measured from the headline's capitals to the button's foot it stands
    /// a little under the window's middle, where it looks centred: so heavy a headline pulls the eye up.
    /// Akyba's mark stands behind, faint.
    fn render_welcome(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let size = akyba_core::onboarding::headline_size(
            f32::from(window.viewport_size().width),
            text::HERO.size,
            WELCOME_WINDOW,
            text::HERO_SMALL.size,
            text::HERO_LARGE.size,
        );
        let line = px(size * text::HERO.line_height / text::HERO.size);
        let (baseline, capitals) = chrome::baseline_and_caps(akyba_design::TextStyle { size, ..text::HERO }, line, cx);
        // Each line starts where its first letter's ink does, on the sentence's and the button's edge.
        let starts = |letter, weight| chrome::letter_edges(letter, px(size), weight, cx).0;
        let light = gpui_kit::HighlightStyle { font_weight: Some(FontWeight::LIGHT), ..Default::default() };
        let headline = div()
            // Counted from its capitals' top, not its line's.
            .mt(capitals - baseline)
            .text_size(px(size))
            .line_height(line)
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .text_color(theme::color(color::INK))
            .child(
                div()
                    .ml(-starts('R', FontWeight::LIGHT))
                    .child(gpui_kit::StyledText::new("Run many").with_highlights([(0.."Run ".len(), light)])),
            )
            .child(div().ml(-starts('c', FontWeight::SEMIBOLD)).child("coding agents."));
        let lead = px(text::LEAD.line_height);
        let under = lead
            - chrome::baseline_and_caps(text::LEAD, lead, cx).0
            - chrome::letter_edges('y', px(text::LEAD.size), FontWeight::NORMAL, cx).1;
        let rest = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(WELCOME_BUTTON_GAP) - under)
            .child(
                div()
                    .max_w(px(akyba_design::size::DIALOG_SMALL))
                    .text_scale(text::LEAD)
                    .line_height(lead)
                    .text_color(theme::color(color::INK_BODY))
                    .child("Akyba shows them side by side, and tells you when one needs you."),
            )
            .child(
                chrome::large_button("forward", "Get started").on_click(cx.listener(|this, _, _, cx| this.forward(cx))),
            );
        self.frame(cx)
            .flex()
            .flex_col()
            .px(px(WELCOME_MARGIN))
            .child(chrome::mark_behind())
            .child(free_room(57.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(len(space::SPACE_6))
                    .child(rising("welcome-headline", headline, 0., self.entrance))
                    .child(rising("welcome-rest", rest, 50., self.entrance)),
            )
            .child(free_room(43.))
            .into_any_element()
    }
}

/// `share` of a column's free height, left empty.
fn free_room(share: f32) -> gpui_kit::Div {
    let mut room = div().flex_basis(px(0.));
    room.style().flex_grow = Some(share);
    room
}

/// The window the welcome's headline is `text::HERO` in, how far its words stand from the window's
/// left edge, and how far the button is under the last letters.
const WELCOME_WINDOW: f32 = 1200.;
const WELCOME_MARGIN: f32 = 56.; // off-scale: the headline's own margin, half its size
const WELCOME_BUTTON_GAP: f32 = 32.; // off-scale: between SPACE_6 and SPACE_7, for type this large

/// `element` fading in as it rises 10px, over 450ms, `after` that many milliseconds; just there when
/// it's `Still`.
fn rising(id: &'static str, element: gpui_kit::Div, after: f32, entrance: Entrance) -> AnyElement {
    const TAKES: f32 = 450.;
    if entrance == Entrance::Still {
        return element.into_any_element();
    }
    let total = after + TAKES;
    element
        .relative()
        .with_animation(id, gpui_kit::Animation::new(Duration::from_secs_f32(total / 1000.)), move |element, at| {
            let at: f32 = ((at * total - after) / TAKES).clamp(0., 1.);
            // Quick, then settling.
            let at = 1. - (1. - at).powi(4);
            element.opacity(at).top(px(10. * (1. - at)))
        })
        .into_any_element()
}

/// The permissions worth asking on the first day, as Settings → Permissions shows them; it has the
/// rest.
fn permission_rows(cx: &gpui_kit::App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_1))
        .children(
            crate::permissions::lines(cx)
                .into_iter()
                .filter(|line| line.first_day)
                .map(|line| row(line.title, line.detail, None, line.control)),
        )
        .into_any_element()
}

/// A row as Settings draws one: its title and a line under it on the left, a control on the right.
fn row(
    title: impl Into<gpui_kit::SharedString>,
    detail: impl Into<gpui_kit::SharedString>,
    lead: Option<AnyElement>,
    control: AnyElement,
) -> AnyElement {
    chrome::slab(false)
        .flex()
        .items_center()
        .gap(len(space::SPACE_4))
        .children(lead)
        .child(
            chrome::slab_words()
                .gap(len(space::SPACE_0))
                .child(
                    div()
                        .text_scale(text::LABEL)
                        .line_height(px(text::LABEL.line_height))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::color(color::INK))
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_scale(text::META)
                        .line_height(px(text::META.line_height))
                        .text_color(theme::color(color::INK_MUTED))
                        .child(chrome::words_with_code(detail.into())),
                ),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// A status in words, with its mark: green and checked when it's done, muted when it isn't yet.
pub fn status(done: bool, words: impl Into<gpui_kit::SharedString>) -> AnyElement {
    let ink = theme::color(if done { color::STATUS_YOUR_TURN } else { color::INK_MUTED });
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .text_scale(text::LABEL)
        // The check is green; the words are ink.
        .text_color(if done { theme::word(color::STATUS_YOUR_TURN) } else { theme::color(color::INK_MUTED) })
        .children(done.then(|| chrome::icon("check", icon::SM, ink)))
        .child(words.into())
        .into_any_element()
}
