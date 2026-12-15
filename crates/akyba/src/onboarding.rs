//! First run: setup, in the welcome screen's place, on a Mac where Akyba has never saved its
//! settings (`akyba_core::onboarding`); Help → Getting started shows it again. Five steps:
//! welcome, the agents (installed and logged in here, live), a repository, your issue trackers and
//! the macOS permissions. Done opens the repository and starts the tour of the window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use akyba_core::agents::Agent;
use akyba_design::{color, icon, space, text};
use akyba_terminal::view::TerminalView;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement, PathPromptOptions, Render, StatefulInteractiveElement as _,
    Styled, Subscription, WeakEntity, Window, div, px,
};

use akyba_core::onboarding::Plan;

use crate::chrome;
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

/// Installing or logging in to an agent, in the terminal under the rows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    Install,
    LogIn,
}

/// Where one agent's install or login is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Running(Doing),
    Failed(Doing),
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

/// The terminal a job runs in, and how far it's gone.
struct Running {
    agent: Agent,
    doing: Doing,
    view: Entity<TerminalView>,
    started: Instant,
    /// The command took over from the shell at least once.
    seen_working: bool,
}

pub struct Setup {
    /// Its steps: all of them, or for someone who used Akyba before only what's still missing,
    /// known once the agents and permissions have been read.
    steps: Option<Vec<&'static str>>,
    /// The short setup is ending on its own: nothing was missing.
    ending: bool,
    step: usize,
    jobs: HashMap<Agent, Job>,
    running: Option<Running>,
    /// The repository picked, opened behind setup.
    project: Option<PathBuf>,
    workspace: Option<WeakEntity<Workspace>>,
    /// The repository to clone (`owner/repo`), and what cloning said.
    clone: Entity<InputState>,
    cloning: Option<String>,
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
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                crate::permissions::refresh(cx);
            }
        });
        let clone = cx.new(|cx| InputState::new(window, cx).placeholder("owner/repository"));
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
            cloning: None,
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
        if self.current() == Some("agents") {
            crate::agent_choice::rescan(cx);
        }
        let Some(running) = &mut self.running else { return };
        let (shell, front) = {
            let view = running.view.read(cx);
            (view.shell_pid(), view.foreground_pid())
        };
        let busy = shell.is_some_and(|shell| front.is_some_and(|front| front != i32::try_from(shell).unwrap_or(-1)));
        running.seen_working |= busy;
        // Back at the prompt: done, or failed if the agent still isn't there.
        let finished = !busy && (running.seen_working || running.started.elapsed() > Duration::from_secs(4));
        let (agent, doing) = (running.agent, running.doing);
        let found = Self::found(agent, cx);
        let worked = match doing {
            Doing::Install => found.is_some_and(|found| found.installed),
            Doing::LogIn => found.is_some_and(|found| found.ready()),
        };
        if worked {
            self.jobs.remove(&agent);
            self.running = None;
        } else if finished {
            self.jobs.insert(agent, Job::Failed(doing));
            self.running = None;
        }
        cx.notify();
    }

    fn found(agent: Agent, cx: &gpui_kit::App) -> Option<akyba_core::agents::Found> {
        let agents = cx.try_global::<crate::agent_choice::Agents>()?;
        agents.found.as_ref()?.iter().find(|found| found.agent == agent).copied()
    }

    /// Runs an install or a login in the terminal under the rows, the command typed in where it
    /// shows. One at a time.
    fn run(&mut self, agent: Agent, doing: Doing, window: &mut Window, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
        let Ok((terminal, output)) = TerminalView::spawn(&home, &[]) else {
            self.jobs.insert(agent, Job::Failed(doing));
            return;
        };
        let view = cx.new(|cx| TerminalView::new(terminal, output, &home, cx));
        // A spike shows the command without running it.
        let enter = if crate::spike::is_automated() { "" } else { "\n" };
        view.update(cx, |view, _| view.write(format!("{}{enter}", command(agent, doing).0)));
        window.focus(&view.focus_handle(cx), cx);
        self.jobs.insert(agent, Job::Running(doing));
        self.running = Some(Running { agent, doing, view, started: Instant::now(), seen_working: false });
        cx.notify();
    }

    fn forward(&mut self, cx: &mut Context<Self>) {
        let Some(steps) = self.steps.clone() else { return };
        if self.step + 1 >= steps.len() {
            cx.emit(SetupEvent::Done);
            return;
        }
        self.step += 1;
        // Trackers are connected in a repository's window: with none picked, there's nothing yet.
        if steps[self.step] == "issues" && self.workspace.is_none() {
            if self.step + 1 >= steps.len() {
                cx.emit(SetupEvent::Done);
                return;
            }
            self.step += 1;
        }
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        let Some(steps) = self.steps.clone() else { return };
        self.step = self.step.saturating_sub(1);
        if steps[self.step] == "issues" && self.workspace.is_none() {
            self.step = self.step.saturating_sub(1);
        }
        cx.notify();
    }

    fn pick(&mut self, project: PathBuf, cx: &mut Context<Self>) {
        self.project = Some(project.clone());
        cx.emit(SetupEvent::Open(project));
        self.forward(cx);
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

    /// Clones `owner/repo` with `gh` into ~/Developer, then picks it.
    fn clone_repository(&mut self, cx: &mut Context<Self>) {
        let wanted = self.clone.read(cx).value().trim().to_owned();
        let Some(name) = wanted.rsplit('/').next().filter(|name| !name.is_empty()).map(str::to_owned) else { return };
        let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return };
        let into = home.join("Developer").join(&name);
        self.cloning = Some(format!("Cloning {wanted}…"));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let target = into.clone();
            let cloned = cx
                .background_spawn(async move {
                    if let Some(parent) = target.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    std::process::Command::new("gh")
                        .args(["repo", "clone", &wanted])
                        .arg(&target)
                        .output()
                        .map_err(|error| error.to_string())
                        .and_then(|output| {
                            if output.status.success() {
                                Ok(())
                            } else {
                                Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
                            }
                        })
                })
                .await;
            let _ = this.update(cx, |this, cx| match cloned {
                Ok(()) => {
                    this.cloning = None;
                    this.pick(into, cx);
                }
                Err(why) => {
                    this.cloning = Some(format!("It didn't clone: {why}"));
                    cx.notify();
                }
            });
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
                (Some(Job::Running(Doing::Install)), _) => status(false, "Installing…"),
                (Some(Job::Running(Doing::LogIn)), _) => status(false, "Logging in…"),
                (Some(Job::Failed(doing)), _) => {
                    let doing = *doing;
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_4))
                        .child(
                            chrome::problem(if doing == Doing::Install { "Didn't install" } else { "Didn't log in" })
                                .items_center()
                                .text_scale(text::LABEL),
                        )
                        .child(chrome::button(("try-again", agent as u64), "Try again", None, false).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.jobs.remove(&agent);
                                this.run(agent, doing, window, cx);
                            }),
                        ))
                        .into_any_element()
                }
                (None, Some(found)) if found.ready() => status(true, "Ready"),
                (None, Some(found)) => {
                    let doing = if found.installed { Doing::LogIn } else { Doing::Install };
                    chrome::button(
                        ("agent-action", agent as u64),
                        if doing == Doing::Install { "Install" } else { "Log in" },
                        None,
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

    fn render_repository(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut recent = crate::settings::load().recent();
        if let Some(project) = &self.project
            && !recent.contains(project)
        {
            recent.insert(0, project.clone());
        }
        recent.truncate(4);
        let list = (!recent.is_empty()).then(|| {
            chrome::card()
                .p(len(space::SPACE_4))
                // The first name's ascenders sit lower in their line than a capital would: measured, so
                // the ink is as far from the top as from the sides and the foot.
                .pt(px(space::SPACE_4 - 2.5)) // off-scale: measured at 2x
                .gap(len(space::SPACE_4))
                .children(recent.into_iter().enumerate().map(|(index, project)| {
                    let picked = project.clone();
                    repository_row(index, &project)
                        .on_click(cx.listener(move |this, _, _, cx| this.pick(picked.clone(), cx)))
                }))
        });
        let gh = crate::github::known_ready();
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_4))
            .children(list)
            // Two ways in, each its own row: a folder on this Mac, or a clone from GitHub, its field
            // and its button one height, from the column's left edge to its right.
            .child(
                div().flex().child(
                    chrome::button("open-folder", "Open folder…", Some("⌘O"), false)
                        .on_click(cx.listener(|_, _, window, cx| Self::pick_folder(window, cx))),
                ),
            )
            .when(gh, |ways| {
                ways.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(len(space::SPACE_2))
                        .child(
                            div()
                                .text_scale(text::META)
                                .text_color(theme::color(color::INK_MUTED))
                                .child("Or clone from GitHub"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(len(space::SPACE_2))
                                .child(div().flex_1().min_w_0().child(chrome::input(&self.clone)))
                                .child(
                                    chrome::button("clone", "Clone", None, false)
                                        .on_click(cx.listener(|this, _, _, cx| this.clone_repository(cx))),
                                ),
                        ),
                )
            })
            .children(
                self.cloning
                    .clone()
                    .map(|said| div().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child(said)),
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

fn repository_row(index: usize, project: &Path) -> gpui_kit::Stateful<gpui_kit::Div> {
    let name =
        project.file_name().map_or_else(|| project.display().to_string(), |name| name.to_string_lossy().into_owned());
    // On one line: home as ~, and a path too long for the column cut in its middle.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let folder = akyba_core::shown_path::shown(project, home.as_deref(), FOLDER_CHARACTERS);
    div()
        .id(("setup-repository", index))
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .cursor_pointer()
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
    #[expect(clippy::too_many_lines, reason = "the steps' one frame, top to bottom: title, count, body, buttons")]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The short setup waits a moment to know what's missing; with nothing, straight to the tour.
        if self.steps.is_none() {
            self.steps = self.short_steps(cx);
        }
        let Some(steps) = self.steps.clone() else { return div().id("setup").size_full().into_any_element() };
        if steps.is_empty() {
            if !self.ending {
                self.ending = true;
                // After this frame: the window can't change what it shows while it draws.
                cx.spawn(async move |this, cx| {
                    let _ = this.update(cx, |_, cx| cx.emit(SetupEvent::Done));
                })
                .detach();
            }
            return div().id("setup").size_full().into_any_element();
        }
        let step = self.step.min(steps.len() - 1);
        let name = steps[step];
        // Counted without the welcome, which the short setup hasn't.
        let counted: Vec<_> = steps.iter().filter(|step| **step != "welcome").collect();
        let shown = counted.len();
        let number = counted.iter().position(|counted| **counted == name).map_or(0, |at| at + 1);
        let (title, lead, body): (&str, &str, AnyElement) = match name {
            "welcome" => (
                "Welcome to Akyba",
                "Akyba runs your coding agents side by side, and tells you when one needs you.",
                div().into_any_element(),
            ),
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
            _ => (
                "Permissions",
                "None of these is needed to start. Each makes something work better.",
                permission_rows(cx),
            ),
        };
        let last = step + 1 == steps.len();
        let lead = div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(lead);
        let content = if name == "welcome" {
            // Welcome: the mark, the title, a line and Start, one centred stack.
            div()
                .w(px(COLUMN))
                .flex()
                .flex_col()
                .items_center()
                .gap(len(space::SPACE_2))
                .child(div().pb(len(space::SPACE_4)).child(chrome::mark(text::DISPLAY.size)))
                .child(
                    div()
                        .text_scale(text::TITLE)
                        .line_height(px(text::TITLE.line_height))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::color(color::INK))
                        .child(title),
                )
                .child(lead)
                .child(
                    div().pt(len(space::SPACE_6)).child(
                        chrome::button("forward", "Start", None, true)
                            .on_click(cx.listener(|this, _, _, cx| this.forward(cx))),
                    ),
                )
        } else {
            // With no agent ready, the way on is to skip it.
            let ready = !crate::agent_choice::ready(cx).is_empty();
            let forward = match name {
                _ if last => "Done",
                "agents" if !ready => "Skip",
                "repo" if self.project.is_none() => "Skip",
                _ => "Continue",
            };
            div()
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
                            // steps are, then Skip setup, its words on the edge with no box.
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
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(len(space::SPACE_5))
                                        .child(
                                            div()
                                                .text_scale(text::META)
                                                .text_color(theme::color(color::INK_FAINT))
                                                .child(format!("{number} of {shown}")),
                                        )
                                        .when(!last, |right| {
                                            right.child(
                                                chrome::text_button("skip-all", "Skip setup")
                                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SetupEvent::Skipped))),
                                            )
                                        }),
                                ),
                        )
                        .child(lead),
                )
                .child(body)
                // Back on the column's left edge, on at its right, one width. Nothing to go back
                // to from the first step (the short setup has no welcome).
                .child(
                    div()
                        .flex()
                        .items_center()
                        .when(step > 0, |row| {
                            row.child(
                                chrome::row_action(chrome::button("back", "Back", None, false))
                                    .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                            )
                        })
                        .child(div().flex_1())
                        .child(
                            chrome::row_action(chrome::button("forward", forward, None, forward != "Skip"))
                                .on_click(cx.listener(|this, _, _, cx| this.forward(cx))),
                        ),
                )
        };
        div()
            .id("setup")
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .font_family(akyba_design::look().sans)
            .track_focus(&self.focus)
            .key_context("Setup")
            .on_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, _, cx| {
                // Return goes on, unless a terminal or a field has the keys.
                if event.keystroke.key == "enter" && this.running.is_none() {
                    this.forward(cx);
                }
            }))
            .child(content)
            .into_any_element()
    }
}

/// The permissions, as Settings → Permissions shows them.
fn permission_rows(cx: &gpui_kit::App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_1))
        .children(
            crate::permissions::lines(cx).into_iter().map(|line| row(line.title, line.detail, None, line.control)),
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
