//! First run: setup, in the welcome screen's place, on a Mac where Akyba has never saved its
//! settings (`akyba_core::onboarding`); Help → Getting started shows it again. Six steps:
//! welcome, the agents (installed and logged in here, live), how agents show (their terminal or
//! their conversation), a repository, your issue trackers and the macOS permissions. Done opens the repository and starts the tour of the window.
//! Akyba Test asks first whether to start from a copy of the released app's settings, which skips setup.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use akyba_core::agents::Agent;
use akyba_core::channel::copy::{self, Offer};
use akyba_design::{color, icon, space, text};
use gpui_kit::{
    AnimationExt as _, AnyElement, AppContext as _, Context, Entity, EventEmitter, FocusHandle, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement, PathPromptOptions, Render, StatefulInteractiveElement as _,
    Styled, Subscription, WeakEntity, Window, div, px,
};

use akyba_core::git::github_repos::Gh;
use akyba_core::onboarding::Plan;

use akyba_core::agents::conversation::PaneView;
use akyba_terminal::view::TerminalView;
use gpui_kit::prelude::FluentBuilder as _;

use crate::agents::agent_setup::AgentJobs;
use crate::agents::conversation_view::ConversationView;
use crate::chrome;
use crate::git::clone_view::{CloneView, Cloned};
use crate::git::github_sign_in::{GitHubSignIn, SignedIn};
use crate::shell::guide::{self, Beside, Pose};
use crate::shell::quiet_job::Line;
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

/// What shows as Akyba opens; a spike asks for setup on a step (`AKYBA_ONBOARDING=agents`), which is
/// always the full setup's: the step is counted in `STEPS`, which the short setup's list is shorter
/// than, so it would end setup before it showed.
pub fn first_run() -> Plan {
    if spike_step().is_some() {
        return Plan::Full;
    }
    FIRST_RUN.get().copied().unwrap_or(Plan::Nothing)
}

/// The steps, in order.
/// Someone who used Akyba before never gets "view": they keep their terminals.
const STEPS: [&str; 6] = ["welcome", "agents", "view", "repo", "issues", "permissions"];

/// The step a spike starts on.
pub fn spike_step() -> Option<usize> {
    let wanted = std::env::var("AKYBA_ONBOARDING").ok()?;
    STEPS.iter().position(|step| *step == wanted)
}

/// How tall the view step's cards are: room for a few lines of each picture and their words.
const VIEW_CARD_HEIGHT: f32 = 300.; // off-scale: a picture's height, not a control's

/// What the view step's terminal shows: a made-up agent at work, as a terminal draws it, its
/// conversation at the top and its input box, as wide as the card, with the status line under it at
/// the foot. Drawn again whenever the card's size changes, so the box stays at the bottom. It stays
/// open without echoing anything, and nothing reaches it: its card takes the clicks.
const SAMPLE_TERMINAL: &str = r#"stty -echo; printf '\033[?25l'; draw() { set -- $(stty size); r=$1; c=$2; bar=$(printf "%$((c-2))s" '' | sed 's/ /─/g'); printf '\033[2J\033[H'; printf '%b\n' '\033[2m>\033[0m Fix the failing login test' '' '\033[32m⏺\033[0m Read(src/login.test.ts)' '  \033[2m⎿  Read 42 lines\033[0m' '' '\033[32m⏺\033[0m Update(src/login.ts)' '  \033[2m⎿  4 additions, 2 removals\033[0m' '' '⏺ Fixed: login trims the email now.'; printf '\033[%d;1H\033[2m╭%s╮\033[0m' $((r-3)) "$bar"; printf '\033[%d;1H\033[2m│\033[0m > %*s\033[2m│\033[0m' $((r-2)) $((c-5)) ''; printf '\033[%d;1H\033[2m╰%s╯\033[0m' $((r-1)) "$bar"; printf '\033[%d;3H\033[2m⏵⏵ accept edits on · ? for shortcuts\033[0m' "$r"; }; trap draw WINCH; draw; while :; do sleep 0.2; done"#;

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

/// What a terminal here runs: `command`, shown first as `words`. A spike only shows it, unless it's asked to run
/// it (`AKYBA_SETUP_RUN`, with stand-ins for the agents on its `PATH`).
pub fn setup_script(words: &str, command: &str) -> String {
    if crate::spike::is_automated() && std::env::var_os("AKYBA_SETUP_RUN").is_none() {
        akyba_core::git::setup_job::only_shown(words)
    } else {
        akyba_core::git::setup_job::said_and_run(words, command)
    }
}

/// What Akyba Test can start from a copy of, until its onboarding was seen.
fn offered() -> Option<Offer> {
    let seen = crate::settings::load().onboarding_seen >= akyba_core::onboarding::VERSION;
    copy::offer(&crate::settings::released_dir()?).filter(|_| !seen)
}

/// Whether the welcome's words rise into place or are just there.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Entrance {
    Rising,
    Still,
}

pub struct Setup {
    /// Akyba Test's question before setup: start from the released app's settings, or fresh.
    offer: Option<Offer>,
    /// The copy is being made: a second press waits for it.
    copying: bool,
    /// Why the copy didn't work.
    copy_problem: Option<String>,
    /// Its steps: all of them, or for someone who used Akyba before only what's still missing,
    /// known once the agents and permissions have been read.
    steps: Option<Vec<&'static str>>,
    /// The short setup is ending on its own: nothing was missing.
    ending: bool,
    step: usize,
    /// Installing agents and logging them in.
    agents: Entity<AgentJobs>,
    /// The repository picked, opened behind setup.
    project: Option<PathBuf>,
    workspace: Option<WeakEntity<Workspace>>,
    /// Cloning one from GitHub, and whether it's unfolded under its button.
    clone: Entity<CloneView>,
    /// Signing in to GitHub, which cloning and the issues step share.
    github: Entity<GitHubSignIn>,
    cloning: bool,
    /// How agents will show, once picked on its step: neither is picked for you.
    view: Option<PaneView>,
    /// The view step's two live pictures: a real terminal and a real conversation, with made-up
    /// lines, made when the step first shows.
    samples: Option<(Option<Entity<TerminalView>>, Entity<ConversationView>)>,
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
        crate::shell::permissions::refresh(cx);
        // Permissions are changed in System Settings: they're read again on coming back.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                crate::shell::permissions::refresh(cx);
                // As may an agent or gh have been, in a terminal.
                crate::agents::agent_choice::rescan_anew(cx);
                this.github.update(cx, GitHubSignIn::look_again);
            }
        });
        let agents = cx.new(AgentJobs::new);
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        let github = cx.new(GitHubSignIn::new);
        cx.observe(&github, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&github, window, |this, _, _: &SignedIn, window, cx| this.signed_in(window, cx)).detach();
        let clone = cx.new(|cx| CloneView::new(github.clone(), window, cx));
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
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self::watch(cx);
        crate::agents::agent_choice::rescan(cx);
        Self {
            offer: offered(),
            copying: false,
            copy_problem: None,
            steps: (plan != Plan::Short).then(|| STEPS.to_vec()),
            ending: false,
            step: spike_step().unwrap_or(0),
            agents,
            project,
            workspace: None,
            clone,
            github,
            cloning: false,
            view: None,
            samples: None,
            entrance: if super::less_motion() { Entrance::Still } else { Entrance::Rising },
            focus,
            _activation: activation,
        }
    }

    /// Signed in, with nothing more to press: on the issues step GitHub Issues is connected, and on the
    /// repository's, its repositories are there to clone.
    fn signed_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current() == Some("repo") && !self.cloning {
            self.toggle_clone(window, cx);
        } else if self.current() == Some("issues")
            && let Some(workspace) = self.workspace.as_ref().and_then(WeakEntity::upgrade)
        {
            workspace.update(cx, |workspace, cx| workspace.check_tracker(crate::tracker::Kind::GitHub, cx));
        }
    }

    /// The step showing, once the steps are known.
    fn current(&self) -> Option<&'static str> {
        self.steps.as_ref().and_then(|steps| steps.get(self.step).copied())
    }

    /// The short setup's steps, once Akyba knows enough: what agents are ready, and what macOS
    /// allows. Until then, none.
    fn short_steps(&self, cx: &gpui_kit::App) -> Option<Vec<&'static str>> {
        use crate::shell::permissions::Given;
        let found = cx.try_global::<crate::agents::agent_choice::Agents>()?.found.as_ref()?;
        let permissions = cx.try_global::<crate::shell::permissions::Permissions>().filter(|given| given.read)?;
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

    /// While setup shows its agents, they're found again every two seconds: one may be installed or
    /// logged in elsewhere.
    fn watch(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let going = this.update(cx, |this, cx| {
                    // With a job running, its own looks do.
                    if this.current() == Some("agents") && !this.agents.read(cx).looks() {
                        crate::agents::agent_choice::rescan(cx);
                    }
                    this.prepare_clone(cx);
                    cx.notify();
                });
                if going.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Starts from a copy of the released app's settings: everything they decide is drawn and bound
    /// again, and setup is over, its answers being among them.
    fn copy_settings(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.copying, true) {
            return;
        }
        let (Some(released), Some(own)) = (crate::settings::released_dir(), crate::settings::data_dir()) else {
            return;
        };
        let copied = cx.background_spawn(async move { copy::copy(&released, &own) });
        cx.spawn(async move |this, cx| {
            let copied = copied.await;
            let _ = this.update(cx, |this, cx| {
                this.copying = false;
                if let Err(why) = copied {
                    this.copy_problem = Some(why);
                    cx.notify();
                    return;
                }
                let settings = crate::settings::load();
                theme::apply(&settings, cx);
                theme::set_text_size(settings.text_size, cx);
                crate::settings::keymap::bind_changed(&settings.keymap, cx);
                crate::set_menus(cx);
                crate::shell::menu_bar::set_shown(settings.menu_bar && !crate::spike::is_automated());
                crate::workspace::apply_app_settings(&settings, cx);
                // Setup's last step would have asked.
                if (settings.notify_needs_you || settings.notify_your_turn) && !crate::spike::is_automated() {
                    crate::shell::notify::request_permission();
                }
                // A window open behind setup has the settings it started with, and would save them back.
                if let Some(workspace) = this.workspace.as_ref().and_then(WeakEntity::upgrade) {
                    workspace.update(cx, |workspace, cx| workspace.change_settings(|now| *now = settings, cx));
                }
                cx.emit(SetupEvent::Skipped);
            });
        })
        .detach();
    }

    /// Akyba Test's question: what the copy brings, and what stays in the released app.
    fn render_offer(&self, offer: &Offer, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let repositories = match offer.repositories {
            0 => "Your look, shortcuts and commands".to_owned(),
            1 => "1 repository, your look, shortcuts and commands".to_owned(),
            several => format!("{several} repositories, your look, shortcuts and commands"),
        };
        let line = |title: &'static str, detail: String| {
            chrome::step_row().child(Line::new(title, detail).render(cx)).into_any_element()
        };
        let mut rows = chrome::step_rows().child(line("Settings and repositories", repositories));
        if !offer.accounts.is_empty() {
            rows = rows.child(line(
                "Accounts",
                format!("{}. Used from Akyba, which keeps them signed in.", offer.accounts.join(", ")),
            ));
        }
        rows = rows
            .child(line("Not copied", "Panes, automations, assistants, devices and trackers' sign-ins".to_owned()))
            .children(self.copy_problem.clone().map(|why| {
                chrome::step_row().child(Line::failed("The copy didn't work", why).render(cx)).into_any_element()
            }));
        let fresh = chrome::button("start-fresh", "Start fresh", false).on_click(cx.listener(|this, _, _, cx| {
            this.offer = None;
            cx.notify();
        }));
        let copy = chrome::button("copy-settings", "Use a copy", true)
            .on_click(cx.listener(|this, _, _, cx| this.copy_settings(cx)));
        let lead = "Akyba Test works on a copy. Akyba itself isn't changed.";
        let footer = chrome::step_footer(None, Some(chrome::row_action(fresh)), copy);
        let said = (lead, Pose::Explaining);
        self.page("Start from Akyba's settings?", None, said, rows.into_any_element(), footer, window, cx)
    }

    fn forward(&mut self, cx: &mut Context<Self>) {
        // Return, on the question before the steps.
        if self.offer.is_some() {
            self.copy_settings(cx);
            return;
        }
        let Some(steps) = &self.steps else { return };
        // How agents show is picked, not defaulted: Continue waits for it.
        if self.current() == Some("view") && self.view.is_none() {
            return;
        }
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
            prompt: Some("Add Repository".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(project) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| this.pick(project, cx));
        })
        .detach();
    }

    /// Picks how agents show: saved at once, so Skip setup keeps it too.
    fn pick_view(&mut self, view: PaneView, cx: &mut Context<Self>) {
        self.view = Some(view);
        let mut settings = crate::settings::load();
        settings.pane_view = view;
        crate::settings::save(&settings);
        if let Some(workspace) = self.workspace.as_ref().and_then(WeakEntity::upgrade) {
            workspace.update(cx, |workspace, cx| workspace.change_settings(|settings| settings.pane_view = view, cx));
        }
        cx.notify();
    }

    /// Two cards side by side, each a live picture of what a pane shows: a real terminal and a real
    /// conversation, with the same made-up task. A click on either picks it.
    fn render_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (terminal, conversation) = self
            .samples
            .get_or_insert_with(|| {
                let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from);
                let terminal = TerminalView::run(&home, SAMPLE_TERMINAL).map_or_else(
                    |_| None,
                    |(terminal, output)| Some(cx.new(|cx| TerminalView::new(terminal, output, &home, cx))),
                );
                let conversation =
                    cx.new(|cx| ConversationView::sample(crate::agents::conversation_view::sample_turns(), window, cx));
                (terminal, conversation)
            })
            .clone();
        let card = |view: PaneView, picture: AnyElement, cx: &mut Context<Self>| {
            let picked = self.view == Some(view);
            let ring = picked.then(chrome::keyboard_ring);
            // Its name above it; the card is all picture.
            div()
                .id(("view-choice", view as u64))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_2))
                .cursor_pointer()
                .child(
                    div()
                        .text_scale(text::LABEL)
                        .font_weight(theme::weight(text::LABEL))
                        .text_color(theme::color(color::INK))
                        .child(view.name()),
                )
                .child(
                    div().h(px(VIEW_CARD_HEIGHT)).child(
                        chrome::ringed_panel(ring).child(
                            div().relative().flex_1().min_h_0().overflow_hidden().child(picture).child(
                                // The picture shows, it doesn't take clicks or keys: a click on it picks the card.
                                div()
                                    .id(("view-picture", view as u64))
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full()
                                    .occlude()
                                    .on_click(cx.listener(move |this, _, _, cx| this.pick_view(view, cx))),
                            ),
                        ),
                    ),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.pick_view(view, cx)))
        };
        div()
            .flex()
            .gap(len(space::SPACE_2))
            .child(card(
                PaneView::Terminal,
                // The panel has no padding at its foot: the picture's is deeper there, so its box sits as far
                // from the bottom edge as from the sides.
                {
                    // Whole lines only, the last one on the foot: its status line ends as far from the
                    // card's foot as the message box does beside it, what's left over goes above.
                    let room = VIEW_CARD_HEIGHT - space::SPACE_1 - space::SPACE_2 - space::SPACE_3;
                    let line = terminal.as_ref().and_then(|terminal| terminal.read(cx).line_height());
                    let height = line.map(|line| {
                        let line = f32::from(line);
                        (room / line).floor() * line
                    });
                    div()
                        .size_full()
                        .p(len(space::SPACE_2))
                        .pb(len(space::SPACE_3))
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(
                            div()
                                .w_full()
                                .flex_none()
                                .map(|lines| match height {
                                    Some(height) => lines.h(px(height)),
                                    None => lines.h_full(),
                                })
                                .children(terminal),
                        )
                        .into_any_element()
                },
                cx,
            ))
            .child(card(
                PaneView::Conversation,
                div().size_full().p(len(space::SPACE_2)).pb(len(space::SPACE_3)).child(conversation).into_any_element(),
                cx,
            ))
            .into_any_element()
    }

    fn render_agents(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = chrome::step_rows();
        for agent in Agent::ALL {
            let mark = chrome::agent_mark(agent, icon::MD, theme::color(color::INK));
            let line = AgentJobs::line(&self.agents, agent, agent.name(), cx).lead(mark);
            rows = rows.child(chrome::step_row().child(line.render(cx)));
        }
        rows.into_any_element()
    }

    /// The repository picked, then the two ways to one: a folder on this Mac, or a clone from GitHub,
    /// unfolded under its button. Without `gh` there's no cloning, and a row installs it.
    fn render_repository(&self, cx: &mut Context<Self>) -> AnyElement {
        let gh = self.github.read(cx).standing();
        // An install goes on to signing in, in the same row, before there's anything to unfold.
        let row = gh == Gh::Missing || (!self.cloning && self.github.read(cx).occupied());
        let can_clone = !row && matches!(gh, Gh::SignedOut | Gh::Ready);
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
            .children(row.then(|| {
                chrome::step_rows().child(chrome::step_row().child(GitHubSignIn::row(
                    &self.github,
                    "Clone from GitHub",
                    cx,
                )))
            }))
            .children((can_clone && self.cloning).then(|| self.clone.clone()))
            .into_any_element()
    }

    fn render_issues(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(workspace) = self.workspace.as_ref().and_then(WeakEntity::upgrade) else {
            return div().into_any_element();
        };
        let trackers = workspace.read(cx).tracker();
        let mut rows = chrome::step_rows();
        for kind in crate::tracker::Kind::CHOICES.iter().copied().filter(|kind| *kind != crate::tracker::Kind::None) {
            let connection = trackers.get(kind).filter(|connection| connection.tracker.is_some());
            let control = if let Some(connection) = connection {
                let who = connection.account.as_ref();
                status(true, who.map_or_else(|| "Connected".to_owned(), |who| format!("Connected · {who}")))
            } else if matches!(kind.connect(), crate::tracker::Connect::Cli) {
                // GitHub signs in right here, as in Settings.
                let workspace = workspace.downgrade();
                let connect = move |cx: &mut gpui_kit::App| {
                    let _ = workspace.update(cx, |workspace, cx| workspace.check_tracker(kind, cx));
                };
                rows = rows.child(chrome::step_row().child(GitHubSignIn::issues_row(
                    &self.github,
                    kind.name(),
                    connect,
                    cx,
                )));
                continue;
            } else {
                // Connecting is Settings → Integrations' own, over setup.
                let workspace = workspace.downgrade();
                chrome::row_button(("connect-tracker", kind as u64), "Connect", false)
                    .on_click(move |_, window, cx| {
                        let _ = workspace.update(cx, |workspace, cx| {
                            workspace.open_settings_on(Some(crate::settings::view::Section::Integrations), window, cx);
                        });
                    })
                    .into_any_element()
            };
            // Connect opens Settings → Integrations, which says what each needs.
            rows = rows.child(row(kind.name(), "", control, cx));
        }
        rows.child(
            div()
                .pt(len(space::SPACE_2))
                .text_scale(text::META)
                .text_color(theme::color(color::INK_MUTED))
                .child(crate::shell::tour::words("Or later, in {Settings > Integrations}.")),
        )
        .into_any_element()
    }
}

/// The repository picked: its name, and where it is.
fn repository_row(project: &Path) -> gpui_kit::Div {
    let name =
        project.file_name().map_or_else(|| project.display().to_string(), |name| name.to_string_lossy().into_owned());
    // On one line: home as ~, and a path too long for the column cut in its middle.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let folder = akyba_core::files::shown_path::shown(project, home.as_deref(), FOLDER_CHARACTERS);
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
                        .font_weight(theme::weight(text::LABEL))
                        .text_color(theme::color(color::INK))
                        .child(name),
                )
                .child(
                    div().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).truncate().child(folder),
                ),
        )
}

impl Render for Setup {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(offer) = self.offer.clone() {
            return self.render_offer(&offer, window, cx);
        }
        // The short setup waits a moment to know what's missing; with nothing, straight to the tour.
        if self.steps.is_none() {
            self.steps = self.short_steps(cx);
        }
        self.agents.update(cx, |agents, cx| agents.answer(window, cx));
        self.github.update(cx, |github, cx| github.answer(window, cx));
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
        let (title, lead, body) = self.step_content(name, window, cx);
        let last = akyba_core::onboarding::step_from(&steps, step + 1, repository).is_none();
        // Going on is blue once the step has what it's for; with no agent ready or no repository
        // picked it still goes on, quieter.
        let done = match name {
            "agents" => !crate::agents::agent_choice::ready(cx).is_empty(),
            "repo" => self.project.is_some(),
            "view" => self.view.is_some(),
            _ => true,
        };
        let waits = name == "view" && self.view.is_none();
        let forward = if last { "Done" } else { "Continue" };
        // Nothing to go back to from the first step (the short setup has no welcome).
        let footer = chrome::step_footer(
            akyba_core::onboarding::step_before(&steps, step, repository)
                .map(|_| chrome::button("back", "Back", false).on_click(cx.listener(|this, _, _, cx| this.back(cx)))),
            (!last).then(|| {
                chrome::quiet_button("skip-all", "Skip setup")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(SetupEvent::Skipped)))
            }),
            chrome::button("forward", forward, done)
                .when(waits, |button| button.opacity(0.4).cursor_default()) // off-scale: not yet, until a view is picked
                .on_click(cx.listener(|this, _, _, cx| this.forward(cx))),
        );
        let pose = if last { Pose::Last } else { Pose::Explaining };
        self.page(title, Some((number, shown)), (lead, pose), body, footer, window, cx)
    }
}

impl Setup {
    /// A page of setup: its title, where it is among the steps, and the line under it, said by Yin
    /// (`said`: the line, and how she looks), then what it shows and its foot.
    #[expect(clippy::too_many_arguments, reason = "a page's parts, each its own")]
    fn page(
        &self,
        title: &'static str,
        count: Option<(usize, usize)>,
        (lead, pose): (&'static str, Pose),
        body: AnyElement,
        footer: gpui_kit::Div,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A step whose title says it all has no line under it.
        let lead = (!lead.is_empty())
            .then(|| div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(lead));
        let said = guide::says(
            div()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_2))
                .p(len(space::SPACE_5))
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
                                .font_weight(theme::name_weight())
                                .text_color(theme::color(color::INK))
                                .child(title),
                        )
                        .children(count.map(|(number, of)| chrome::step_count(number, of))),
                )
                .children(lead),
            px(COLUMN - guide::BESIDE),
            Beside::Right,
            pose,
            window,
            cx,
        );
        let content =
            div().w(px(COLUMN)).flex().flex_col().gap(len(space::SPACE_6)).child(said).child(body).child(footer);
        // In the middle of the window, and scrolling where it's taller than that (a job's details open
        // in the smallest one).
        let middle = div()
            .min_h_full()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .py(len(space::SPACE_6))
            .child(content);
        self.frame(cx).child(div().id("setup-step").size_full().overflow_y_scroll().child(middle)).into_any_element()
    }

    /// A step's title, the line under it, and what it shows.
    fn step_content(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (&'static str, &'static str, AnyElement) {
        match name {
            "agents" => ("Your agents", "One that's ready is enough to begin.", self.render_agents(cx)),
            "view" => ("How agents show", "Pick one. You can switch any time.", self.render_view(window, cx)),
            "repo" => {
                ("Pick a repository", "Your agents work in it. You can add more later.", self.render_repository(cx))
            }
            "issues" => ("Connect your issues", "Then an agent starts on one with a click.", self.render_issues(cx)),
            _ => ("Permissions", "Neither is needed to start.", permission_rows(cx)),
        }
    }

    /// What every step stands in: the whole window, with setup's keys.
    fn frame(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<gpui_kit::Div> {
        div()
            .id("setup")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(akyba_design::look().sans)
            .font_weight(theme::text_weight())
            .track_focus(&self.focus)
            .key_context("Setup")
            .on_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                // Return goes on, unless a terminal or a field has the keys.
                let taken = this.agents.read(cx).has_keys(window, cx)
                    || this.github.read(cx).has_keys(window, cx)
                    || this.clone.read(cx).has_keys(window, cx);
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
            .font_weight(theme::name_weight())
            .whitespace_nowrap()
            .text_color(theme::color(color::INK))
            .child(
                div()
                    .ml(-starts('R', FontWeight::LIGHT))
                    .child(gpui_kit::StyledText::new("Run many").with_highlights([(0.."Run ".len(), light)])),
            )
            .child(div().ml(-starts('c', theme::name_weight())).child("coding agents."));
        let rest = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(WELCOME_BUTTON_GAP))
            .child(guide::says(
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_2))
                    .p(len(space::SPACE_5))
                    .child(
                        div()
                            .text_scale(text::TITLE)
                            .line_height(px(text::TITLE.line_height))
                            .font_weight(theme::name_weight())
                            .text_color(theme::color(color::INK))
                            .child("Hi, I'm Yin"),
                    )
                    .child(
                        div()
                            .text_scale(text::BODY)
                            .text_color(theme::color(color::INK_MUTED))
                            .child("I'm one of your assistants. Let me show you around."),
                    ),
                px(akyba_design::size::DIALOG_SMALL),
                Beside::Right,
                Pose::Hello,
                window,
                cx,
            ))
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
    chrome::step_rows()
        .children(
            crate::shell::permissions::lines(cx)
                .into_iter()
                .filter(|line| line.first_day)
                .map(|line| row(line.title, line.detail, line.control, cx)),
        )
        .into_any_element()
}

/// A row of a step: what it's about, a line on it, and its control at the end.
fn row(
    title: impl Into<gpui_kit::SharedString>,
    detail: impl Into<gpui_kit::SharedString>,
    control: AnyElement,
    cx: &gpui_kit::App,
) -> AnyElement {
    chrome::step_row().child(Line::new(title, detail).control(control).render(cx)).into_any_element()
}

/// A status in words, with its mark: green and checked when it's done, muted when it isn't yet.
pub fn status(done: bool, words: impl Into<gpui_kit::SharedString>) -> AnyElement {
    let ink = theme::color(if done { color::STATUS_YOUR_TURN } else { color::INK_MUTED });
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .text_scale(text::LABEL)
        // The check is green; the words are ink, in dark too: green is a mark, never words.
        .text_color(theme::color(if done { color::INK } else { color::INK_MUTED }))
        .children(done.then(|| chrome::icon("check", icon::SM, ink)))
        .child(words.into())
        .into_any_element()
}
