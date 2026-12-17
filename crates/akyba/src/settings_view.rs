//! The Settings dialog (⌘,): sections on the left, under a search that looks through all of them;
//! the section's settings on the right, each a title, a sentence and its control.

use crate::workspace::Connection;
use akyba_design::{color, radius, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity,
    Window, div, prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

use crate::agent_setup::AgentJobs;
use crate::chrome;
use crate::github_sign_in::{GitHubSignIn, SignedIn};
use crate::keymap::{self, SHORTCUTS, Shortcut};
use crate::settings::{AgentCommands, AppearanceSetting, Settings, TEXT_SIZES};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::tracker;
use akyba_core::agents::Agent;
use akyba_core::tracker::Scope;
use akyba_design::icon;
use akyba_design::text;

use crate::workspace::Workspace;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Permissions,
    Appearance,
    Editor,
    Terminal,
    Agents,
    Keymap,
    Phone,
    Machines,
    Repos,
    Integrations,
}

impl Section {
    /// In the order the sidebar lists them: how Akyba looks, then the work (agents,
    /// repositories, terminals, the editor), then what connects to it, then the keys.
    const ALL: [Self; 11] = [
        Self::General,
        Self::Permissions,
        Self::Appearance,
        Self::Agents,
        Self::Repos,
        Self::Terminal,
        Self::Editor,
        Self::Integrations,
        Self::Phone,
        Self::Machines,
        Self::Keymap,
    ];

    /// Whether a small gap sets it apart from the one above: the first of each group.
    fn starts_group(self) -> bool {
        matches!(self, Self::Agents | Self::Integrations | Self::Keymap)
    }

    fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Permissions => "Permissions",
            Self::Appearance => "Appearance",
            Self::Editor => "Editor",
            Self::Terminal => "Terminal",
            Self::Agents => "Agents",
            Self::Keymap => "Keyboard shortcuts",
            Self::Phone => "Phone",
            Self::Machines => "Other Macs",
            Self::Repos => "Repositories",
            Self::Integrations => "Integrations",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::General => "settings",
            Self::Permissions => "shield",
            Self::Appearance => "sun-moon",
            Self::Editor => "file-code",
            Self::Terminal => "square-terminal",
            Self::Agents => "bot",
            Self::Keymap => "keyboard",
            Self::Phone => "smartphone",
            Self::Machines => "monitor",
            Self::Repos => "folder-git",
            Self::Integrations => "link-2",
        }
    }
}

/// The sounds an agent needing you can make: macOS's own, by name, and none.
const SOUNDS: [(&str, Option<&str>); 6] = [
    ("None", None),
    ("Tink", Some("Tink")),
    ("Glass", Some("Glass")),
    ("Pop", Some("Pop")),
    ("Ping", Some("Ping")),
    ("Submarine", Some("Submarine")),
];

/// Plays one of macOS's own sounds by name (`Tink`): to hear one before choosing it, and when an
/// agent starts waiting for you.
pub fn play_sound(name: &str) {
    if crate::spike::is_hidden() {
        return;
    }
    let _ = std::process::Command::new("afplay").arg(format!("/System/Library/Sounds/{name}.aiff")).spawn();
}

/// One setting, as Settings lists it and search finds it.
struct Row {
    section: Section,
    title: SharedString,
    detail: SharedString,
    control: AnyElement,
    /// The control goes under the words, across the row (a text field).
    wide: bool,
    /// One line, the detail only for search (a shortcut, whose detail is its group's heading).
    compact: bool,
    /// The heading it sits under in its section (an agent's name), if any.
    group: Option<SharedString>,
    /// A plain line of words instead of a slab: a repo's name with its chevron (open or not), or an
    /// action without one; and what a click on it does.
    plain: Option<(Option<bool>, Toggle)>,
    /// A faint word after the title: "Default" on the account new agents start on.
    badge: Option<SharedString>,
    /// The control alone, without the slab or words: a button under a list (Add account).
    bare: bool,
    /// What went wrong with it, under its words.
    problem: Option<SharedString>,
    /// What the slab holds instead of the words and the control, which search still finds it by: a
    /// line of its own, with what runs in it (a sign-in).
    line: Option<AnyElement>,
}

impl Row {
    fn new(
        section: Section,
        title: impl Into<SharedString>,
        detail: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            section,
            title: title.into(),
            detail: detail.into(),
            control: control.into_any_element(),
            wide: false,
            compact: false,
            group: None,
            plain: None,
            badge: None,
            bare: false,
            problem: None,
            line: None,
        }
    }

    fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }

    /// A plain line that folds what's under it, its chevron showing which.
    fn folds(mut self, open: bool, toggle: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.plain = Some((Some(open), std::rc::Rc::new(toggle)));
        self
    }

    /// A faint word after the title.
    fn badge(mut self, badge: impl Into<SharedString>) -> Self {
        self.badge = Some(badge.into());
        self
    }

    /// The control alone, on the rows' left edge.
    fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    fn line(mut self, line: AnyElement) -> Self {
        self.line = Some(line);
        self
    }

    fn under(mut self, group: impl Into<SharedString>) -> Self {
        self.group = Some(group.into());
        self
    }

    fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    fn wide(mut self) -> Self {
        self.wide = true;
        self
    }

    fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        self.title.to_lowercase().contains(&query)
            || self.detail.to_lowercase().contains(&query)
            || self.section.name().to_lowercase().contains(&query)
            || self.group.as_ref().is_some_and(|group| group.to_lowercase().contains(&query))
    }
}

/// Which Akyba this is, and whether it looks for a newer one by itself.
fn version_words(looks: bool) -> String {
    let when = if looks {
        "It looks for a new version once a day and offers it."
    } else {
        "It looks for a new version only when you ask."
    };
    format!("Akyba {}. {when}", env!("CARGO_PKG_VERSION"))
}

/// What a click on a row that folds does.
type Toggle = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

/// A repo in Settings → Repos: where it is, and what starts each agent on a ticket there.
struct Repo {
    path: std::path::PathBuf,
    /// Open in this window: listed first, marked so, and never dropped from the list.
    open: bool,
    command: Entity<InputState>,
    codex_command: Entity<InputState>,
    antigravity_command: Entity<InputState>,
    /// The first message an agent started on one of its pull requests gets.
    pull_request_message: Entity<gpui_kit::component::input::TextareaState>,
}

pub struct SettingsView {
    workspace: WeakEntity<Workspace>,
    section: Section,
    search: Entity<InputState>,
    token: Entity<InputState>,
    /// Linear's API key, with its own hint.
    linear_key: Entity<InputState>,
    /// Jira's site, email and API token.
    site: Entity<InputState>,
    email: Entity<InputState>,
    site_token: Entity<InputState>,
    /// Every repo Akyba has opened, the open one first, each with its fields for starting an agent
    /// on a ticket.
    repos: Vec<Repo>,
    /// The repos unfolded in Repos: the open one, to begin with.
    unfolded: std::collections::HashSet<std::path::PathBuf>,
    /// What starts each agent (Settings → Agents).
    start_claude: Entity<InputState>,
    start_codex: Entity<InputState>,
    start_antigravity: Entity<InputState>,
    /// The shortcut waiting for its new keys, and what takes them before any shortcut fires.
    recording: Option<(&'static str, Subscription)>,
    /// What the last shortcut change did besides itself ("Taken from Close tab").
    note: Option<String>,
    /// How far the section's rows have scrolled.
    content_scroll: gpui_kit::ScrollHandle,
    /// The section list's, to show there's more under it in a small window.
    nav_scroll: gpui_kit::ScrollHandle,
    /// Whether Claude Code shows Akyba's status line, read as Settings opens; and why the last
    /// change to it failed.
    status_line: bool,
    status_line_problem: Option<String>,
    /// The account whose ⋯ menu is open, by agent and id.
    account_menu: Option<(Agent, String)>,
    /// Signing in to GitHub, for GitHub Issues.
    github: Entity<GitHubSignIn>,
    /// Installing agents and logging them in.
    agents: Entity<AgentJobs>,
    /// The link to add this Mac that was copied last: its button says so while that's still the link.
    copied_link: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    /// The workspace is in the middle of an update when Settings opens, so nothing here reads it:
    /// the repos with their settings (the open one first) and what starts each agent come from the
    /// caller.
    fn new(
        workspace: WeakEntity<Workspace>,
        repos: Vec<(std::path::PathBuf, crate::settings::ProjectSettings)>,
        agent_commands: AgentCommands,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let content_scroll = gpui_kit::ScrollHandle::new();
        let agents = cx.new(AgentJobs::new);
        cx.observe(&agents, |_, _, cx| cx.notify()).detach();
        let github = cx.new(GitHubSignIn::new);
        // Signed in here: GitHub Issues is connected, with nothing more to press.
        cx.subscribe(&github, |this, _, _: &SignedIn, cx| {
            let _ = this.workspace.update(cx, |workspace, cx| workspace.check_tracker(tracker::Kind::GitHub, cx));
        })
        .detach();
        cx.observe(&github, |_, _, cx| cx.notify()).detach();
        // A spike scrolls the section to its end, to see its last rows (`AKYBA_SETTINGS_SCROLL=1`).
        if std::env::var_os("AKYBA_SETTINGS_SCROLL").is_some() {
            let scroll = content_scroll.clone();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                scroll.scroll_to_bottom();
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        Self::press_copy_link(cx);
        // Spikes type a search up front (`AKYBA_SETTINGS_SEARCH=issues`).
        let typed = std::env::var("AKYBA_SETTINGS_SEARCH").unwrap_or_default();
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search settings").default_value(typed));
        let token = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("pk_…"));
        let linear_key = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("lin_api_…"));
        let site = cx.new(|cx| InputState::new(window, cx).placeholder("acme.atlassian.net"));
        let email = cx.new(|cx| InputState::new(window, cx).placeholder("you@acme.com"));
        let site_token = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder("API token"));
        let mut ticket_saves = Vec::new();
        let repos: Vec<Repo> = repos
            .into_iter()
            .enumerate()
            .map(|(index, (path, settings))| Self::repo(index == 0, path, settings, &mut ticket_saves, window, cx))
            .collect();
        // A spike can fold them all, to see the list (`AKYBA_SETTINGS_FOLDED=1`).
        let unfolded = repos
            .iter()
            .filter(|repo| repo.open && std::env::var_os("AKYBA_SETTINGS_FOLDED").is_none())
            .map(|repo| repo.path.clone())
            .collect();
        let default = AgentCommands::default();
        let start_claude =
            cx.new(|cx| InputState::new(window, cx).placeholder(default.claude).default_value(agent_commands.claude));
        let start_codex =
            cx.new(|cx| InputState::new(window, cx).placeholder(default.codex).default_value(agent_commands.codex));
        let start_antigravity = cx.new(|cx| {
            InputState::new(window, cx).placeholder(default.antigravity).default_value(agent_commands.antigravity)
        });
        let subscriptions = vec![
            cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            Self::saves_agent_command(&start_claude, Agent::Claude, cx),
            Self::saves_agent_command(&start_codex, Agent::Codex, cx),
            Self::saves_agent_command(&start_antigravity, Agent::Antigravity, cx),
        ];
        let observed = workspace.upgrade().map(|workspace| cx.observe(&workspace, |_, _, cx| cx.notify()));
        // Phones allowed or removed, the server started or stopped: Settings → Phone shows it.
        let phone = cx.observe_global::<crate::phone::PhoneState>(|_, cx| cx.notify());
        // Who each account is logged in as arrives after Settings opens.
        let logins = cx.observe_global::<crate::accounts::Logins>(|_, cx| cx.notify());
        // Permissions are changed in System Settings: read as Settings opens and again on coming back.
        crate::permissions::refresh(cx);
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                crate::permissions::refresh(cx);
            }
        });
        // Spikes open a section by name (`AKYBA_SETTINGS_SECTION=keyboard`).
        let section = std::env::var("AKYBA_SETTINGS_SECTION")
            .ok()
            .and_then(|name| Section::ALL.into_iter().find(|section| section.name().to_lowercase().starts_with(&name)))
            .unwrap_or(Section::General);
        Self {
            workspace,
            section,
            search,
            token,
            linear_key,
            site,
            email,
            site_token,
            repos,
            unfolded,
            start_claude,
            start_codex,
            start_antigravity,
            recording: None,
            note: None,
            content_scroll,
            nav_scroll: gpui_kit::ScrollHandle::new(),
            status_line: crate::status_line::is_installed(),
            status_line_problem: None,
            account_menu: None,
            github,
            agents,
            copied_link: None,
            _subscriptions: subscriptions
                .into_iter()
                .chain(ticket_saves)
                .chain(observed)
                .chain([phone, logins, activation])
                .collect(),
        }
    }

    /// A repository's fields in Settings, each saving to it as it's typed.
    fn repo(
        open: bool,
        path: std::path::PathBuf,
        settings: crate::settings::ProjectSettings,
        saves: &mut Vec<Subscription>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Repo {
        let command = cx.new(|cx| InputState::new(window, cx).default_value(settings.ticket_command));
        let codex_command = cx.new(|cx| InputState::new(window, cx).default_value(settings.codex_command));
        let antigravity_command = cx.new(|cx| InputState::new(window, cx).default_value(settings.antigravity_command));
        // A box that wraps and grows, so the whole message shows.
        let pull_request_message = cx.new(|cx| {
            gpui_kit::component::input::TextareaState::new(window, cx)
                .auto_grow(3, 8)
                .placeholder("Starts the agent with no message")
                .default_value(settings.pull_request_message)
        });
        let repo = Repo { path, open, command, codex_command, antigravity_command, pull_request_message };
        // The ticket commands save as they're typed, each to its own repo.
        saves.extend([
            Self::saves_ticket_command(&repo.command, &repo.path, |project, value| project.ticket_command = value, cx),
            Self::saves_ticket_command(
                &repo.codex_command,
                &repo.path,
                |project, value| project.codex_command = value,
                cx,
            ),
            Self::saves_ticket_command(
                &repo.antigravity_command,
                &repo.path,
                |project, value| project.antigravity_command = value,
                cx,
            ),
            {
                let project = repo.path.clone();
                cx.subscribe(&repo.pull_request_message, move |this, input, event: &InputEvent, cx| {
                    if !matches!(event, InputEvent::Change) {
                        return;
                    }
                    let value = input.read(cx).value().to_string();
                    let project = project.clone();
                    this.change(cx, |settings| {
                        settings.projects.entry(project).or_default().pull_request_message = value;
                    });
                })
            },
        ]);
        repo
    }

    fn change(&self, cx: &mut App, change: impl FnOnce(&mut Settings)) {
        let _ = self.workspace.update(cx, |workspace, cx| workspace.change_settings(change, cx));
    }

    /// An on/off switch for a setting.
    fn switch(&self, id: &'static str, on: bool, apply: fn(&mut Settings, bool)) -> impl IntoElement {
        let workspace = self.workspace.clone();
        chrome::switch(id, on, move |on: &bool, _, cx| {
            let on = *on;
            let _ = workspace.update(cx, |workspace, cx| workspace.change_settings(|settings| apply(settings, on), cx));
        })
    }

    /// A choice of a few values, as a dropdown (`chrome::choice`).
    fn choice<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        options: &[(&'static str, T)],
        current: T,
        apply: fn(&mut Settings, T),
    ) -> impl IntoElement {
        let labels: Vec<SharedString> = options.iter().map(|&(label, _)| label.into()).collect();
        let values: Vec<T> = options.iter().map(|&(_, value)| value).collect();
        let current = values.iter().position(|value| *value == current).unwrap_or(0);
        let workspace = self.workspace.clone();
        let shown: Vec<chrome::Choice> = labels.into_iter().map(chrome::Choice::new).collect();
        chrome::choice(id, &shown, current, None, move |index, _, cx| {
            let value = values[index];
            let _ =
                workspace.update(cx, |workspace, cx| workspace.change_settings(|settings| apply(settings, value), cx));
        })
    }

    fn general(&self, settings: &Settings) -> Vec<Row> {
        let version = version_words(settings.check_for_updates);
        let sound = SOUNDS.iter().position(|(_, name)| *name == settings.needs_you_sound.as_deref()).unwrap_or(0);
        vec![
            Row::new(
                Section::General,
                "Open at login",
                "Akyba opens when you log in to this Mac.",
                self.switch("open-at-login", settings.open_at_login, |settings, on| settings.open_at_login = on),
            ),
            Row::new(
                Section::General,
                "Reopen panes",
                "A new window opens with the panes it had when Akyba last quit, each agent resumed.",
                self.switch("reopen-panes", settings.reopen_panes, |settings, on| settings.reopen_panes = on),
            ),
            Row::new(
                Section::General,
                "Ask before quitting",
                "While an agent works, quitting asks first.",
                self.switch("ask-before-quitting", settings.ask_before_quitting, |settings, on| {
                    settings.ask_before_quitting = on;
                }),
            ),
            Row::new(
                Section::General,
                "Keep the Mac awake",
                "While an agent works, the Mac doesn't go to sleep. The display still may.",
                self.switch("keep-awake", settings.keep_awake, |settings, on| settings.keep_awake = on),
            ),
            Row::new(
                Section::General,
                "Notifications",
                "When an agent needs you or finishes while Akyba is in the background, macOS shows a notification. Only in Akyba.app.",
                self.switch("notifications", settings.notifications, |settings, on| settings.notifications = on),
            ),
            Row::new(
                Section::General,
                "Sound",
                "Plays when an agent starts waiting for you and you're not looking at it.",
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_1))
                    .child(
                        chrome::icon_button("play-sound", "volume-2", true).tooltip(chrome::tip("Play it")).on_click(
                            move |_, _, _| {
                                if let Some(name) = SOUNDS[sound].1 {
                                    play_sound(name);
                                }
                            },
                        ),
                    )
                    .child(self.choice(
                        "needs-you-sound",
                        &SOUNDS.iter().enumerate().map(|(index, (label, _))| (*label, index)).collect::<Vec<_>>(),
                        sound,
                        |settings, index| settings.needs_you_sound = SOUNDS[index].1.map(str::to_owned),
                    )),
            ),
            Row::new(
                Section::General,
                "Dock badge",
                "Akyba's Dock icon says how many agents need you.",
                self.switch("dock-badge", settings.dock_badge, |settings, on| settings.dock_badge = on),
            ),
            Row::new(
                Section::General,
                "Menu bar icon",
                "Akyba in the menu bar, with how many agents are waiting for you, so you see it while Akyba is hidden. Its menu takes you to the next one.",
                self.switch("menu-bar", settings.menu_bar, |settings, on| settings.menu_bar = on),
            ),
            Row::new(
                Section::General,
                "Share env files with worktrees",
                "A worktree's .env files point at the main checkout's, so a value added in either is in both. So do CLAUDE.local.md and the commands you allowed Claude for good. A worktree's own different file is left alone.",
                self.switch("share-env-files", settings.share_env_files, |settings, on| settings.share_env_files = on),
            ),
            Row::new(
                Section::General,
                "Show hints",
                "A short hint the first time you meet something new. Help → Take the tour shows the window again.",
                self.switch("show-hints", settings.show_hints, |settings, on| settings.show_hints = on),
            ),
            Row::new(
                Section::General,
                "Check for updates automatically",
                "Once a day. A new version is offered, never installed without you.",
                self.switch("check-for-updates", settings.check_for_updates, |settings, on| {
                    settings.check_for_updates = on;
                }),
            ),
            Row::new(
                Section::General,
                "Updates",
                version,
                chrome::button("check-updates", "Check now", false)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::CheckForUpdates), cx)),
            ),
        ]
    }

    /// Each macOS permission Akyba uses or is better with: whether it's given, why it helps, and
    /// the way to System Settings' page for it (`permissions`, as setup shows them).
    fn permissions(cx: &App) -> Vec<Row> {
        crate::permissions::lines(cx)
            .into_iter()
            .map(|line| Row::new(Section::Permissions, line.title, line.detail, line.control))
            .collect()
    }

    fn appearance(&self, settings: &Settings) -> Vec<Row> {
        let size = settings.text_size;
        // The theme is chosen only once there's more than one to choose from.
        let theme = (akyba_design::THEMES.len() > 1).then(|| {
            Row::new(
                Section::Appearance,
                "Theme",
                akyba_design::look().description,
                self.choice(
                    "theme",
                    &akyba_design::THEMES
                        .iter()
                        .enumerate()
                        .map(|(index, theme)| (theme.name, index))
                        .collect::<Vec<_>>(),
                    akyba_design::THEMES.iter().position(|theme| theme.id == settings.theme).unwrap_or(0),
                    |settings, index| akyba_design::THEMES[index].id.clone_into(&mut settings.theme),
                ),
            )
        });
        let rows = vec![
            Row::new(
                Section::Appearance,
                "Appearance",
                "Light or dark, or whichever macOS is in.",
                self.choice(
                    "appearance",
                    &[
                        ("System", AppearanceSetting::System),
                        ("Light", AppearanceSetting::Light),
                        ("Dark", AppearanceSetting::Dark),
                    ],
                    settings.appearance,
                    |settings, value| settings.appearance = value,
                ),
            ),
            Row::new(
                Section::Appearance,
                "Text size",
                "Of terminals and files, in points. ⌘+ and ⌘− change it, ⌘0 goes back to 13.",
                {
                    // A dropdown of the sizes; ⌘+ and ⌘− step through them too.
                    let sizes: Vec<SharedString> = TEXT_SIZES.map(|size| size.to_string().into()).collect();
                    let current = usize::from(size.saturating_sub(*TEXT_SIZES.start()));
                    let workspace = self.workspace.clone();
                    let sizes: Vec<chrome::Choice> = sizes.into_iter().map(chrome::Choice::new).collect();
                    chrome::choice("text-size", &sizes, current, None, move |index, _, cx| {
                        let by = i16::try_from(index).unwrap_or(0) - i16::try_from(current).unwrap_or(0);
                        let _ = workspace.update(cx, |workspace, cx| workspace.change_text_size(Some(by), cx));
                    })
                },
            ),
            Row::new(
                Section::Appearance,
                "Plan usage",
                "Your Claude, Codex and Antigravity plans' limits in the status bar: the session, the week, and a model's own week.",
                self.switch("show-usage", settings.show_usage, |settings, on| settings.show_usage = on),
            ),
        ];
        // The theme last: chosen once, if ever, where light or dark is chosen often.
        rows.into_iter().chain(theme).collect()
    }

    fn editor(&self, settings: &Settings) -> Vec<Row> {
        let editor = &settings.editor;
        vec![
            Row::new(
                Section::Editor,
                "Format on save",
                "Saving a file runs the project's own formatter on it (oxfmt, Prettier, Biome or rustfmt), only when the project has a config for one and has it installed.",
                self.switch("format-on-save", settings.format_on_save, |settings, on| settings.format_on_save = on),
            ),
            Row::new(
                Section::Editor,
                "Tab width",
                "How many columns Tab indents by. The project's formatter has the last word when it saves.",
                self.choice(
                    "tab-size",
                    &[("2 spaces", 2), ("4 spaces", 4), ("8 spaces", 8)],
                    editor.tab_size,
                    |settings, value| {
                        settings.editor.tab_size = value;
                    },
                ),
            ),
            Row::new(
                Section::Editor,
                "Wrap long lines",
                "Lines longer than the panel wrap onto the next row instead of running off to the right.",
                self.switch("soft-wrap", editor.soft_wrap, |settings, on| settings.editor.soft_wrap = on),
            ),
            Row::new(
                Section::Editor,
                "Line numbers",
                "Numbers down the left edge of a file.",
                self.switch("line-numbers", editor.line_numbers, |settings, on| settings.editor.line_numbers = on),
            ),
            Row::new(
                Section::Editor,
                "Indent guides",
                "A faint line down each level of indentation.",
                self.switch("indent-guides", editor.indent_guides, |settings, on| settings.editor.indent_guides = on),
            ),
            Row::new(
                Section::Editor,
                "Show whitespace",
                "Spaces and tabs as faint dots and arrows.",
                self.switch("show-whitespace", editor.show_whitespace, |settings, on| {
                    settings.editor.show_whitespace = on;
                }),
            ),
        ]
    }

    fn terminal(&self, settings: &Settings) -> Vec<Row> {
        vec![
            Row::new(
                Section::Terminal,
                "Scroll panes sideways",
                "Panes keep a readable width, and with more in a row than fit, the grid scrolls sideways (two fingers on the trackpad, or Shift and the wheel). Off: every pane is squeezed into the window. The status bar's toggle turns it on and off.",
                self.switch("scroll-grid", settings.terminal.scroll_grid, |settings, on| {
                    settings.terminal.scroll_grid = on;
                }),
            ),
            Row::new(
                Section::Terminal,
                "Narrowest pane",
                "How many characters wide a pane stays at least while the grid scrolls sideways.",
                self.choice(
                    "narrowest-pane",
                    &[("60 characters", 60), ("80 characters", 80), ("100 characters", 100), ("120 characters", 120)],
                    settings.terminal.narrowest_pane,
                    |settings, value| settings.terminal.narrowest_pane = value,
                ),
            ),
            Row::new(
                Section::Terminal,
                "Copy on select",
                "Selecting text copies it when you let go of the mouse.",
                self.switch("copy-on-select", settings.terminal.copy_on_select, |settings, on| {
                    settings.terminal.copy_on_select = on;
                }),
            ),
            Row::new(
                Section::Terminal,
                "Option key as Meta",
                "Option+key sends Escape and the key, as shells and editors expect for Alt (Option+B jumps back a word). Off: Option types what the keyboard layout puts on it, like @ or { on many layouts.",
                self.switch("option-as-meta", settings.terminal.option_as_meta, |settings, on| {
                    settings.terminal.option_as_meta = on;
                }),
            ),
        ]
    }

    /// How panes with an agent show it, for every agent: its terminal or its conversation.
    fn pane_view(&self, settings: &Settings) -> Row {
        use akyba_core::conversation_view::PaneView;
        Row::new(
            Section::Agents,
            "Agents show",
            "Their terminal, as the agent draws it, or their conversation, formatted, with a message box. ⌥⌘T switches one pane.",
            self.choice(
                "pane-view",
                &[("Terminal", PaneView::Terminal), ("Conversation", PaneView::Conversation)],
                settings.pane_view,
                |settings, value| settings.pane_view = value,
            ),
        )
    }

    /// Which agent new panes start, when there are two to pick from.
    fn new_agents_start(cx: &mut Context<Self>) -> Option<Row> {
        crate::agent_choice::switch("settings-agent", cx).map(|switch| {
            Row::new(
                Section::Agents,
                "New agents start",
                "New agent, Best of N and automations start this one, and remember what you pick there.",
                switch,
            )
        })
    }

    /// How `agent` stands on this Mac, the first line under its heading, with Install or Log in.
    fn found(&self, agent: Agent, cx: &mut Context<Self>) -> Row {
        const TITLE: &str = "On this Mac";
        Row::new(Section::Agents, TITLE, "Install or log in to run its agents here.", div())
            .line(AgentJobs::line(&self.agents, agent, TITLE, cx).render(cx))
            .under(agent.name())
    }

    /// `agent`'s accounts, when it's on this Mac: each with who it's logged in as, which one new
    /// panes start on, Rename and Remove; then Add account. Antigravity has its one, with why.
    fn accounts(&self, agent: Agent, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        if !crate::agent_choice::ready(cx).contains(&agent) {
            return Vec::new();
        }
        if !akyba_core::accounts::can_add(agent) {
            let row = Row::new(
                Section::Agents,
                "One account",
                "Antigravity signs in once per Mac, so every Antigravity agent here runs on that account.",
                div(),
            );
            return vec![row.under(agent.name())];
        }
        let mut rows: Vec<Row> = crate::accounts::of(agent, settings)
            .into_iter()
            .enumerate()
            .map(|(index, account)| self.account_row(agent, index, account, settings, cx))
            .collect();
        let workspace = self.workspace.clone();
        let button =
            chrome::quiet_button(SharedString::from(format!("add-account-{}", agent.program())), "Add account")
                .on_click(move |_, window, cx| add_account(&workspace, agent, window, cx));
        let add =
            Row::new(Section::Agents, "Add account", format!("Log in to another {} account", agent.name()), button);
        rows.push(add.bare().under(agent.name()));
        rows
    }

    /// One of `agent`'s accounts in Settings: its name, "Default" after it on the one new agents
    /// start on, who it's logged in as, and a ⋯ with Make default, Rename and Remove (not for the
    /// main account, the agent's own login). Log in, when it isn't.
    fn account_row(
        &self,
        agent: Agent,
        index: usize,
        account: crate::accounts::Choice,
        settings: &Settings,
        cx: &mut Context<Self>,
    ) -> Row {
        use crate::accounts::Login;
        let main = account.id == akyba_core::accounts::MAIN;
        let is_default = account.id == crate::accounts::default_for(agent, settings);
        let several = crate::accounts::of(agent, settings).len() > 1;
        let login = crate::accounts::login(agent, &account.id, cx);
        let key = (agent, account.id.clone());
        let (waiting, just) = self.workspace.upgrade().map_or((false, false), |workspace| {
            let workspace = workspace.read(cx);
            (workspace.logging_in.contains_key(&key), workspace.just_logged_in.as_ref() == Some(&key))
        });
        let detail = match &login {
            _ if waiting => "Waiting for you to log in, in its pane".to_owned(),
            None => "Looking it up…".to_owned(),
            Some(Login::LoggedOut) => "Not logged in".to_owned(),
            Some(Login::As(None)) if just => format!("{} is logged in", account.name),
            Some(Login::As(None)) => "Logged in".to_owned(),
            Some(Login::As(Some(email))) if just => format!("{email}. {} is logged in.", account.name),
            Some(Login::As(Some(email))) => email.clone(),
        };
        // Two accounts with one login are one plan: worth knowing before counting on the other.
        let same = crate::accounts::same_login(agent, &account.id, settings, cx);
        let detail = match same.as_slice() {
            [] => detail,
            _ if waiting => detail,
            others => {
                let others: Vec<&str> = others.iter().map(String::as_str).collect();
                format!(
                    "{detail} · same login as {}, so they share its limits",
                    akyba_core::identity::shared_name(&others)
                )
            }
        };
        let id = SharedString::from(format!("account-{}-{index}", agent.program()));
        let workspace = self.workspace.clone();
        let mut controls = div().flex().items_center().gap(len(space::SPACE_1));
        if !waiting && ((!main && matches!(login, Some(Login::LoggedOut))) || !same.is_empty()) {
            let folder = crate::accounts::folder(agent, &account.id, settings);
            let workspace = workspace.clone();
            let id_for_login = account.id.clone();
            controls = controls.child(
                chrome::row_button(SharedString::from(format!("{id}-log-in")), "Log in", false).on_click(
                    move |_, window, cx| {
                        window.close_all_dialogs(cx);
                        let _ = workspace.update(cx, |workspace, cx| {
                            workspace.log_in_account(agent, &id_for_login, folder.as_deref(), window, cx);
                        });
                    },
                ),
            );
        }
        // A spike opens one account's menu by its name (`AKYBA_ACCOUNT_MENU=Work`).
        let spiked = std::env::var("AKYBA_ACCOUNT_MENU").is_ok_and(|name| name == account.name);
        let open = self.account_menu.as_ref() == Some(&key) || (spiked && self.account_menu.is_none());
        let menu = open.then(|| self.account_menu(agent, &account, main, is_default && several, cx));
        controls = controls.child(
            div()
                .relative()
                .child(
                    chrome::icon_button(SharedString::from(format!("{id}-more")), "ellipsis", true)
                        .tooltip(chrome::tip("More"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.account_menu =
                                if this.account_menu.as_ref() == Some(&key) { None } else { Some(key.clone()) };
                            cx.notify();
                        })),
                )
                .children(menu),
        );
        let row = Row::new(Section::Agents, account.name, detail, controls).under(agent.name());
        // Which one new agents start on, once there's a choice.
        if is_default && several { row.badge("Default") } else { row }
    }

    /// An account's ⋯ menu: Make default (not on the default), Rename, and Remove (asking first;
    /// never the main account).
    fn account_menu(
        &self,
        agent: Agent,
        account: &crate::accounts::Choice,
        main: bool,
        is_default: bool,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let mark = |name: &'static str| chrome::icon(name, icon::SM, theme::color(color::INK_MUTED));
        let view = cx.entity().downgrade();
        let close = move |cx: &mut App| {
            let _ = view.update(cx, |this, cx| {
                this.account_menu = None;
                cx.notify();
            });
        };
        let mut facts = Vec::new();
        if !is_default {
            let (workspace, id, close) = (self.workspace.clone(), account.id.clone(), close.clone());
            facts.push(crate::menu::Fact::new(mark("circle-check"), "Make default").act(move |_, cx| {
                close(cx);
                let id = id.clone();
                let _ = workspace.update(cx, |workspace, cx| {
                    workspace.change_settings(
                        |settings| {
                            settings.default_accounts.insert(agent, id);
                        },
                        cx,
                    );
                });
            }));
        }
        {
            let (workspace, id, name, close) =
                (self.workspace.clone(), account.id.clone(), account.name.clone(), close.clone());
            facts.push(crate::menu::Fact::new(mark("pencil"), "Rename").act(move |window, cx| {
                close(cx);
                rename_account(&workspace, agent, &id, &name, window, cx);
            }));
        }
        if !main {
            let (workspace, id, name, close) =
                (self.workspace.clone(), account.id.clone(), account.name.clone(), close.clone());
            facts.push(crate::menu::Fact::new(mark("trash"), "Remove").act(move |window, cx| {
                close(cx);
                let (workspace, removed) = (workspace.clone(), id.clone());
                chrome::confirm(
                    format!("Remove {name}?"),
                    format!(
                        "Akyba logs it out of {} and forgets it. Agents running on it keep going until they end.",
                        agent.name()
                    ),
                    "Remove",
                    move |_, cx| {
                        let removed = removed.clone();
                        let _ = workspace.update(cx, |workspace, cx| {
                            let mut settings = workspace.settings().clone();
                            crate::accounts::remove(agent, &removed, &mut settings, cx);
                            workspace.change_settings(|now| *now = settings, cx);
                        });
                    },
                    window,
                    cx,
                );
            }));
        }
        crate::menu::render_in_dialog("account-menu", facts, move |_, cx| close(cx), cx)
    }

    /// What starts Codex and its status line, when Codex is on this Mac.
    fn codex(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        if !crate::agent_choice::ready(cx).contains(&Agent::Codex) {
            return Vec::new();
        }
        vec![
            Row::new(
                Section::Agents,
                "Start Codex with",
                "What every Codex agent Akyba starts or resumes is started with: codex, or your own alias. Akyba types what it needs after it, its profile too (-p akyba), so it still hears what Codex does.",
                crate::chrome::input(&self.start_codex),
            )
            .wide(),
            Row::new(
                Section::Agents,
                "Status line in Codex",
                "Under Codex's prompt, in the Codex sessions Akyba starts: the model, the folder and branch, how full the context is, and the plan's limits. Your own Codex config isn't touched.",
                self.switch("codex-status-line", settings.codex_status_line, |settings, on| {
                    settings.codex_status_line = on;
                }),
            ),
        ]
    }

    /// Saves a repo's command for starting an agent on a ticket as it's typed.
    fn saves_ticket_command(
        input: &Entity<InputState>,
        project: &std::path::Path,
        set: fn(&mut crate::settings::ProjectSettings, String),
        cx: &mut Context<Self>,
    ) -> Subscription {
        let project = project.to_path_buf();
        cx.subscribe(input, move |this, input, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let value = input.read(cx).value().to_string();
            let project = project.clone();
            this.change(cx, |settings| set(settings.projects.entry(project).or_default(), value));
        })
    }

    /// Saves what starts `agent` as it's typed; an emptied field starts it by its own name again.
    fn saves_agent_command(input: &Entity<InputState>, agent: Agent, cx: &mut Context<Self>) -> Subscription {
        cx.subscribe(input, move |this, input, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let value = input.read(cx).value().trim().to_owned();
            let value = if value.is_empty() { agent.program().to_owned() } else { value };
            this.change(cx, |settings| settings.agent_commands.set(agent, value));
        })
    }

    /// What starts Antigravity, when it's on this Mac.
    fn antigravity(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        if !crate::agent_choice::ready(cx).contains(&Agent::Antigravity) {
            return Vec::new();
        }
        vec![
            Row::new(
                Section::Agents,
                "Start Antigravity with",
                "What every Antigravity agent Akyba starts or resumes is started with: agy, or your own alias. Akyba types what it needs after it, settings for that session only (--settings), so it hears what Antigravity does. Your own Antigravity settings aren't touched.",
                crate::chrome::input(&self.start_antigravity),
            )
            .wide(),
            Row::new(
                Section::Agents,
                "Akyba's simulator tools in Antigravity",
                "Adds Akyba's simulator tools to your Antigravity setup (agy mcp add akyba-simulator), so its agents can see and use the simulator chosen for their pane. They do nothing outside Akyba. Turning it off removes them.",
                self.switch("antigravity-simulator-tools", settings.antigravity_simulator_tools, |settings, on| {
                    settings.antigravity_simulator_tools = on;
                }),
            ),
        ]
    }

    fn claude(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        let detail = format!(
            "Under Claude Code's prompt, in Akyba and in any other terminal: the model, how full the context is, the step when Claude keeps a task list, and how much of the session's limit is used (in Akyba, with this session's part of it). Turning it on keeps the status line you had, to put back when you turn it off.{}",
            self.status_line_problem.as_ref().map(|problem| format!(" {problem}")).unwrap_or_default()
        );
        vec![
            Row::new(
                Section::Agents,
                "Start Claude Code with",
                "What every Claude Code agent Akyba starts or resumes is started with: claude, or your own alias (cdsk, say). Akyba types what it needs after it, so a resumed session is cdsk --resume ….",
                crate::chrome::input(&self.start_claude),
            )
            .wide(),
            Row::new(
                Section::Agents,
                "Status line in Claude Code",
                detail,
                chrome::switch("status-line", self.status_line, cx.listener(|this, on: &bool, _, cx| {
                    match crate::status_line::set_installed(*on) {
                        Ok(()) => {
                            this.status_line = *on;
                            this.status_line_problem = None;
                        }
                        Err(problem) => this.status_line_problem = Some(problem),
                    }
                    cx.notify();
                })),
            ),
            Row::new(
                Section::Agents,
                "Name panes after Claude's session",
                "A pane shows the session's name, from /rename or set automatically. Off: it shows its folder, or a name you gave it by double-clicking its title.",
                self.switch("name-tabs", settings.name_tabs_after_sessions, |settings, on| {
                    settings.name_tabs_after_sessions = on;
                }),
            ),
            Row::new(
                Section::Agents,
                "Name sessions after issues",
                "A slash command whose first word is an issue, like /start abc-224, renames the session to ABC-224, as /rename would. A name you gave yourself is never replaced.",
                self.switch("rename-sessions", settings.rename_sessions_from_commands, |settings, on| {
                    settings.rename_sessions_from_commands = on;
                }),
            ),
        ]
    }

    fn shortcut_row(&self, shortcut: &'static Shortcut, settings: &Settings, cx: &mut Context<Self>) -> Row {
        let recording = self.recording.as_ref().is_some_and(|(id, _)| *id == shortcut.id);
        let keys = keymap::keys_of(shortcut, &settings.keymap);
        let changed = settings.keymap.contains_key(shortcut.id);
        let label = if recording {
            "Press the keys…".to_owned()
        } else if keys.is_empty() {
            "None".to_owned()
        } else {
            keys.iter().map(|keys| keymap::symbols(keys)).collect::<Vec<_>>().join("  ")
        };
        let keys_button = div()
            .id(ElementId::Name(format!("keys-{}", shortcut.id).into()))
            .flex()
            .items_center()
            .h(len(chrome::CONTROL_HEIGHT))
            .min_w(px(88.))
            .justify_center()
            .px(len(space::SPACE_3))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .text_scale(text::LABEL)
            .map(|button| {
                if recording {
                    button.bg(theme::color(color::BLUE).opacity(0.16)).text_color(theme::word(color::BLUE))
                } else {
                    button
                        .bg(theme::fill_control())
                        .hover(|s| s.bg(theme::fill_pressed()))
                        .text_color(theme::color(if keys.is_empty() { color::INK_FAINT } else { color::INK }))
                }
            })
            .child(label)
            .tooltip(chrome::tip(if recording {
                "Press the new keys; Escape keeps the old ones, Backspace leaves it without keys"
            } else {
                "Click, then press the keys you want"
            }))
            .on_click(cx.listener(move |this, _, _, cx| this.record(shortcut, cx)));
        let reset = changed.then(|| {
            chrome::icon_button(ElementId::Name(format!("reset-{}", shortcut.id).into()), "rotate-ccw", true)
                .tooltip(chrome::tip("Back to the keys Akyba came with"))
                .on_click(cx.listener(move |this, _, _, cx| this.set_keys(shortcut, None, cx)))
        });
        Row::new(
            Section::Keymap,
            shortcut.name,
            shortcut.group,
            div().flex().items_center().gap(len(space::SPACE_1)).children(reset).child(keys_button),
        )
        .compact()
    }

    /// Waits for the keys to give `shortcut`, catching them before any shortcut runs.
    fn record(&mut self, shortcut: &'static Shortcut, cx: &mut Context<Self>) {
        let view = cx.weak_entity();
        let interceptor = cx.intercept_keystrokes(move |event, _, cx| {
            let keystroke = event.keystroke.clone();
            match keystroke.key.as_str() {
                "escape" if !keystroke.modifiers.modified() => {
                    let _ = view.update(cx, |this, cx| {
                        this.recording = None;
                        cx.notify();
                    });
                }
                "backspace" | "delete" if !keystroke.modifiers.modified() => {
                    let _ = view.update(cx, |this, cx| this.set_keys(shortcut, Some(String::new()), cx));
                }
                _ => match keymap::keys_for(&keystroke) {
                    Some(keys) => {
                        let _ = view.update(cx, |this, cx| this.set_keys(shortcut, Some(keys), cx));
                    }
                    // A lone modifier or a plain letter: wait for the whole shortcut.
                    None => return,
                },
            }
            cx.stop_propagation();
        });
        self.recording = Some((shortcut.id, interceptor));
        self.note = None;
        cx.notify();
    }

    /// Gives `shortcut` new keys (`None`: its own again; empty: none), taking them from any other
    /// shortcut that had them.
    fn set_keys(&mut self, shortcut: &'static Shortcut, keys: Option<String>, cx: &mut Context<Self>) {
        self.recording = None;
        let Some(workspace) = self.workspace.upgrade() else { return };
        let before = workspace.read(cx).settings().keymap.clone();
        let keys_now = keys.clone().unwrap_or_else(|| shortcut.keys.first().copied().unwrap_or_default().to_owned());
        let other = (!keys_now.is_empty()).then(|| keymap::taken_by(&keys_now, shortcut.id, &before)).flatten();
        self.note =
            other.map(|other| format!("{} was on {}; it has no keys now.", other.name, keymap::symbols(&keys_now)));
        self.change(cx, |settings| {
            match keys {
                Some(keys) => settings.keymap.insert(shortcut.id.to_owned(), keys),
                None => settings.keymap.remove(shortcut.id),
            };
            if let Some(other) = other {
                settings.keymap.insert(other.id.to_owned(), String::new());
            }
        });
        let after = workspace.read(cx).settings().keymap.clone();
        keymap::rebind(shortcut, &keymap::keys_of(shortcut, &before), &after, cx);
        if let Some(other) = other {
            keymap::rebind(other, &keymap::keys_of(other, &before), &after, cx);
        }
        crate::set_menus(cx);
        cx.notify();
    }

    /// The tracker row: a choice of the trackers Akyba knows, None first.
    /// Which tickets the repo showing keeps to, as far as the tracker can narrow: its groups (Jira's
    /// projects, ClickUp's spaces), the open sprint, or this repo's own issues on GitHub.
    fn scope_rows(&self, project: &std::path::Path, cx: &mut Context<Self>) -> Vec<Row> {
        let Some(workspace) = self.workspace.upgrade() else { return Vec::new() };
        let workspace_view = workspace.read(cx);
        let connected: Vec<(tracker::Kind, Arc<dyn tracker::Tracker>, Vec<akyba_core::tracker::Choice>)> =
            workspace_view
                .tracker()
                .live()
                .filter_map(|connection| {
                    Some((
                        connection.kind,
                        Arc::clone(connection.tracker.as_ref()?),
                        connection.choices.clone().unwrap_or_default(),
                    ))
                })
                .collect();
        let scopes = workspace_view.settings().project(project).ticket_scope;
        connected
            .into_iter()
            .flat_map(|(kind, connected, choices)| {
                let scope = scopes.get(&kind).cloned().unwrap_or_default();
                self.scope_rows_for(project, kind, connected.as_ref(), &scope, choices)
            })
            .collect()
    }

    /// One tracker's part of a repo's scope.
    fn scope_rows_for(
        &self,
        project: &std::path::Path,
        kind: tracker::Kind,
        connected: &dyn tracker::Tracker,
        scope: &Scope,
        choices: Vec<akyba_core::tracker::Choice>,
    ) -> Vec<Row> {
        let name = kind.name();
        let groups = format!("{}s", connected.group_name().to_lowercase());
        // Each control saves the whole scope with its one change.
        let change = |alter: fn(&mut Scope, Option<&str>), value: Option<String>| {
            let (workspace, project, scope) = (self.workspace.clone(), project.to_path_buf(), scope.clone());
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut gpui_kit::App| {
                let mut scope = scope.clone();
                alter(&mut scope, value.as_deref());
                let project = project.clone();
                let _ = workspace.update(cx, |workspace, cx| workspace.set_ticket_scope(project, kind, scope, cx));
            }
        };
        let mut rows = Vec::new();
        if connected.keeps_to_repo() {
            rows.push(Row::new(
                Section::Repos,
                // A tracker called "GitHub Issues" says issues already.
                format!("Only this repository's {} issues", name.trim_end_matches(" Issues")),
                "An issue from another repository can't start work here, so the repository shows its own. Off shows every issue assigned to you.",
                chrome::switch("scope-this-repo", !scope.everywhere, {
                    let (workspace, project, scope) = (self.workspace.clone(), project.to_path_buf(), scope.clone());
                    move |on: &bool, _, cx| {
                        let scope = Scope { everywhere: !*on, ..scope.clone() };
                        let project = project.clone();
                        let _ = workspace.update(cx, |workspace, cx| workspace.set_ticket_scope(project, kind, scope, cx));
                    }
                }),
            ));
        }
        if !choices.is_empty() {
            let chips = choices.into_iter().map(|choice| {
                let on = scope.groups.contains(&choice.id);
                let toggle = |scope: &mut Scope, id: Option<&str>| {
                    let id = id.unwrap_or_default().to_owned();
                    if let Some(at) = scope.groups.iter().position(|group| *group == id) {
                        scope.groups.remove(at);
                    } else {
                        scope.groups.push(id);
                    }
                };
                chrome::chip(gpui_kit::SharedString::from(format!("scope-{name}-{}", choice.id)), choice.name, on)
                    .on_click(change(toggle, Some(choice.id)))
            });
            rows.push(
                Row::new(
                    Section::Repos,
                    format!("{name}: keep to these {groups}"),
                    "With none chosen, everything assigned to you shows.",
                    div().flex().flex_wrap().gap(len(space::SPACE_1)).children(chips),
                )
                .wide(),
            );
        }
        if connected.has_sprints() {
            rows.push(Row::new(
                Section::Repos,
                format!("{name}: open {} only", connected.sprint_name()),
                format!("Only what's in a {} running now.", connected.sprint_name()),
                chrome::switch(sprint_switch(kind), scope.current_only, {
                    let (workspace, project, scope) = (self.workspace.clone(), project.to_path_buf(), scope.clone());
                    move |on: &bool, _, cx| {
                        let scope = Scope { current_only: *on, ..scope.clone() };
                        let project = project.clone();
                        let _ =
                            workspace.update(cx, |workspace, cx| workspace.set_ticket_scope(project, kind, scope, cx));
                    }
                }),
            ));
        }
        rows
    }

    /// A connected tracker's card: who it's connected to, and Disconnect.
    fn connected_card(&self, kind: tracker::Kind, connection: &Connection, status: &str) -> Row {
        let name = kind.name();
        let who = connection.account.clone();
        let account = match (who, kind.connect()) {
            (Some(who), tracker::Connect::Cli { tool }) => format!("Signed in with {tool} as {who}."),
            (Some(who), _) => format!("Connected to {who}."),
            (None, _) => "Connected.".to_owned(),
        };
        let disconnect = {
            let workspace = self.workspace.clone();
            chrome::row_button(SharedString::from(format!("disconnect-{name}")), "Disconnect", false).on_click(
                move |_, _, cx| {
                    let _ = workspace.update(cx, |workspace, cx| workspace.disconnect_tracker(kind, cx));
                },
            )
        };
        Row::new(Section::Integrations, name, format!("{account} {status}"), disconnect)
    }

    /// One tracker's card: connected, who to and Disconnect; or what connects it.
    fn integration(&self, kind: tracker::Kind, connection: Option<&Connection>, cx: &App) -> Row {
        let name = kind.name();
        let problem = connection.and_then(|connection| connection.problem.clone());
        let checking = problem.is_none() && connection.is_some_and(|connection| connection.busy);
        let status = if checking { format!("Checking with {name}…") } else { String::new() };
        if let Some(connection) = connection.filter(|connection| connection.tracker.is_some()) {
            return self.connected_card(kind, connection, &status).problem(problem);
        }
        let connect = |id: &str| chrome::row_button(SharedString::from(format!("{id}-{name}")), "Connect", true);
        match kind.connect() {
            tracker::Connect::Token { create_at } => {
                let field = if kind == tracker::Kind::Linear { &self.linear_key } else { &self.token };
                let connect = {
                    let (workspace, token) = (self.workspace.clone(), field.clone());
                    connect("connect").on_click(move |_, _, cx| {
                        let value = token.read(cx).value().trim().to_owned();
                        if !value.is_empty() {
                            let credentials = tracker::Credentials { token: value, ..tracker::Credentials::default() };
                            let _ =
                                workspace.update(cx, |workspace, cx| workspace.connect_tracker(kind, credentials, cx));
                        }
                    })
                };
                Row::new(
                    Section::Integrations,
                    name,
                    format!("A personal token. Akyba keeps it only on this Mac. {status}"),
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_2))
                        .child(div().flex_1().child(crate::chrome::input(field)))
                        .child(create_token(kind, create_at))
                        .child(connect),
                )
                .wide()
                .problem(problem)
            }
            tracker::Connect::Site { create_at } => {
                let connect = {
                    let (workspace, site, email, token) =
                        (self.workspace.clone(), self.site.clone(), self.email.clone(), self.site_token.clone());
                    connect("connect").on_click(move |_, _, cx| {
                        let credentials = tracker::Credentials {
                            site: site.read(cx).value().trim().to_owned(),
                            email: email.read(cx).value().trim().to_owned(),
                            token: token.read(cx).value().trim().to_owned(),
                        };
                        if [&credentials.site, &credentials.email, &credentials.token]
                            .iter()
                            .all(|value| !value.is_empty())
                        {
                            let _ =
                                workspace.update(cx, |workspace, cx| workspace.connect_tracker(kind, credentials, cx));
                        }
                    })
                };
                Row::new(
                    Section::Integrations,
                    name,
                    format!("Your site, email and an API token. Akyba keeps them only on this Mac. {status}"),
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_2))
                        .child(div().flex_1().child(crate::chrome::input(&self.site)))
                        .child(div().flex_1().child(crate::chrome::input(&self.email)))
                        .child(div().flex_1().child(crate::chrome::input(&self.site_token)))
                        .child(create_token(kind, create_at))
                        .child(connect),
                )
                .wide()
                .problem(problem)
            }
            tracker::Connect::Cli { .. } => {
                let workspace = self.workspace.clone();
                let connect = move |cx: &mut App| {
                    let _ = workspace.update(cx, |workspace, cx| workspace.check_tracker(kind, cx));
                };
                // What went wrong connecting, if anything did, is under its name while nothing runs.
                let line = if status.is_empty() || self.github.read(cx).busy() {
                    GitHubSignIn::issues_row(&self.github, name, connect, cx)
                } else {
                    crate::quiet_job::Line::new(name, status.clone()).render(cx)
                };
                Row::new(Section::Integrations, name, "Sign in with your browser, through gh.", div()).line(line)
            }
            tracker::Connect::Nothing => Row::new(Section::Integrations, name, status, div()),
        }
    }

    /// Integrations: a card for each tracker, any number connected at once. What each repo does
    /// with them is in Repos.
    fn integrations(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let Some(workspace) = self.workspace.upgrade() else { return Vec::new() };
        let workspace_view = workspace.read(cx);
        let state = workspace_view.tracker();
        tracker::Kind::CHOICES
            .iter()
            .filter(|&&kind| kind != tracker::Kind::None)
            .map(|&kind| self.integration(kind, state.get(kind), cx))
            .collect()
    }

    /// Repos: every repo Akyba has opened, the open one first. Each folds: folded, its name and
    /// where it is; open, which tickets it shows, how each agent starts on one, whether it gets a
    /// worktree, and forgetting it.
    fn repos(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let Some(workspace) = self.workspace.upgrade() else { return Vec::new() };
        let settings = workspace.read(cx).settings().clone();
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let mut rows = Vec::new();
        for (index, repo) in self.repos.iter().enumerate() {
            let path = repo.path.clone();
            let name =
                path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
            let shown = match home.as_deref().and_then(|home| path.strip_prefix(home).ok()) {
                Some(rest) => format!("~/{}", rest.display()),
                None => path.display().to_string(),
            };
            let unfolded = self.unfolded.contains(&path);
            let view = cx.weak_entity();
            let toggled = path.clone();
            let forget = {
                let (view, forgotten, name) = (cx.weak_entity(), path.clone(), name.clone());
                // It asks first; Return confirms.
                move |window: &mut Window, cx: &mut App| {
                    let (view, forgotten) = (view.clone(), forgotten.clone());
                    chrome::confirm(
                        format!("Forget {name}?"),
                        "Its settings are removed; its files stay.",
                        "Forget",
                        move |_, cx| {
                            let forgotten = forgotten.clone();
                            let _ = view.update(cx, |this, cx| this.forget(&forgotten, cx));
                        },
                        window,
                        cx,
                    );
                }
            };
            rows.push(Row::new(Section::Repos, name.clone(), shown, div()).folds(unfolded, move |_, cx| {
                let _ = view.update(cx, |this, cx| {
                    if !this.unfolded.remove(&toggled) {
                        this.unfolded.insert(toggled.clone());
                    }
                    cx.notify();
                });
            }));
            if !unfolded {
                continue;
            }
            rows.extend(self.repo_settings(index, repo, &settings, cx));
            // Forgetting it last, as what can't be undone is everywhere.
            rows.push(Row::new(
                Section::Repos,
                "Forget this repository",
                "Its settings are removed and it leaves your recent repositories; its files stay.",
                chrome::danger_button(SharedString::from(format!("forget-repository-{index}")), "Forget")
                    .on_click(move |_, window, cx| forget(window, cx)),
            ));
        }
        rows
    }

    /// An unfolded repo's settings: which tickets it shows, how each agent starts on one, whether it
    /// gets a worktree, and forgetting it.
    fn repo_settings(&self, index: usize, repo: &Repo, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        let path = repo.path.clone();
        let mut inside = self.scope_rows(&path, cx);
        let worktree = {
            let (workspace, project) = (self.workspace.clone(), path.clone());
            chrome::switch(
                WORKTREE_SWITCHES[index.min(WORKTREE_SWITCHES.len() - 1)],
                settings.project(&path).create_worktree,
                move |on: &bool, _, cx| {
                    let (on, project) = (*on, project.clone());
                    let _ = workspace.update(cx, |workspace, cx| {
                        workspace.change_settings(
                            |settings| settings.projects.entry(project).or_default().create_worktree = on,
                            cx,
                        );
                    });
                },
            )
        };
        inside.extend([
            Row::new(
                Section::Repos,
                "Starting Claude Code on an issue",
                "Runs in the new pane. {issue} becomes the issue's id (ABC-123), {title} its title. To have the agent start straight away, give it a first message: claude -n {issue} \"/start {issue}\". The older {ticket} works too. ⇧⌘I starts an agent on one of your issues.",
                crate::chrome::input(&repo.command),
            )
            .wide(),
            Row::new(
                Section::Repos,
                "Starting Codex on an issue",
                "The same for Codex, which has no flag to name its session: codex \"Work on {issue}: {title}\".",
                crate::chrome::input(&repo.codex_command),
            )
            .wide(),
            Row::new(
                Section::Repos,
                "Starting Antigravity on an issue",
                "The same for Antigravity: agy -i \"Work on {issue}: {title}\".",
                crate::chrome::input(&repo.antigravity_command),
            )
            .wide(),
            Row::new(
                Section::Repos,
                "A worktree per issue",
                "Akyba makes a git worktree next to the project, on a branch named after the issue, and opens the pane there. Off when the command sets up its own.",
                worktree,
            ),
            Row::new(
                Section::Repos,
                "When starting a pull request",
                "The first message the agent gets, whichever agent it is. {number}, {title}, {branch} and {url} become the pull request's. Empty starts it with no message.",
                gpui_kit::component::input::Textarea::new(&repo.pull_request_message),
            )
            .wide(),
        ]);
        inside
    }

    /// Forgets a repo: its settings, and its place in the recent repos. A repo open here stays
    /// listed, back to its defaults; its files are never touched.
    fn forget(&mut self, repo: &std::path::Path, cx: &mut Context<Self>) {
        self.change(cx, |settings| {
            settings.projects.remove(repo);
            settings.recent_projects.retain(|recent| recent != repo);
        });
        self.repos.retain(|listed| listed.open || listed.path != repo);
        self.unfolded.remove(repo);
        cx.notify();
    }

    fn rows(&self, cx: &mut Context<Self>) -> Vec<Row> {
        let settings =
            self.workspace.upgrade().map(|workspace| workspace.read(cx).settings().clone()).unwrap_or_default();
        // In the sidebar's order, so a search lists what it finds the same way.
        let mut rows = self.general(&settings);
        rows.extend(Self::permissions(cx));
        rows.extend(self.appearance(&settings));
        // Agents: which one new panes start, then each agent under its own name.
        rows.extend(Self::new_agents_start(cx));
        rows.push(self.pane_view(&settings));
        rows.push(self.found(Agent::Claude, cx));
        rows.extend(self.accounts(Agent::Claude, &settings, cx));
        rows.extend(self.claude(&settings, cx).into_iter().map(|row| row.under(Agent::Claude.name())));
        rows.push(self.found(Agent::Codex, cx));
        rows.extend(self.accounts(Agent::Codex, &settings, cx));
        rows.extend(self.codex(&settings, cx).into_iter().map(|row| row.under(Agent::Codex.name())));
        rows.push(self.found(Agent::Antigravity, cx));
        rows.extend(self.accounts(Agent::Antigravity, &settings, cx));
        rows.extend(self.antigravity(&settings, cx).into_iter().map(|row| row.under(Agent::Antigravity.name())));
        rows.extend(self.repos(cx));
        rows.extend(self.terminal(&settings));
        rows.extend(self.editor(&settings));
        rows.extend(self.integrations(cx));
        rows.extend(self.phone(&settings, cx));
        rows.extend(Self::machines(cx));
        rows.extend(SHORTCUTS.iter().map(|shortcut| self.shortcut_row(shortcut, &settings, cx)));
        rows
    }

    /// Phone: on or off, whether phones can reach the Mac, and the phones allowed.
    fn phone(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        let view = cx.weak_entity();
        let state = cx.try_global::<crate::phone::PhoneState>();
        // Working needs no words; only a failure says something.
        let status = match state.map(|state| &state.status) {
            Some(crate::phone::Status::Unreachable(why)) => Some(format!("Phones can't connect: {why}.")),
            _ => None,
        };
        let link_shown = state.is_some_and(|state| {
            matches!(state.status, crate::phone::Status::Listening(_)) && state.add_link().is_some()
        });
        let mut rows = vec![
            Row::new(
                Section::Phone,
                "Use Akyba from your phone",
                "See your agents and answer them from your iPhone. Each phone asks once, and you allow it here.",
                self.switch("phone", settings.phone, |settings, on| settings.phone = on),
            )
            .problem(status),
        ];
        if let Some(state) = state.filter(|state| matches!(state.status, crate::phone::Status::Listening(_))) {
            rows.extend(state.add_link().map_or_else(
                || Self::tailnet(&state.tailscale),
                |link| Self::add_this_mac(&link, self.copied_link.as_ref() == Some(&link), &view, &state.tailscale),
            ));
        }
        let allowed = state.map(crate::phone::PhoneState::allowed).unwrap_or_default();
        if allowed.is_empty() {
            rows.push(Row::new(
                Section::Phone,
                "No phones allowed yet",
                if link_shown {
                    "Scan the code above with your iPhone. A phone that picks this Mac from its list asks here first."
                } else {
                    "Once phones can reach this Mac, its code to scan is here. A phone that picks this Mac from its list asks here first."
                },
                div(),
            ));
        }
        let now = crate::worktrees_view::now();
        for phone in allowed {
            let id = phone.id.clone();
            rows.push(
                Row::new(
                    Section::Phone,
                    phone.name.clone(),
                    format!(
                        "Allowed {}. Removing it lets it go at once; it can ask again.",
                        crate::worktrees_view::ago(now - phone.paired_at)
                    ),
                    chrome::row_button(SharedString::from(format!("phone-remove-{}", phone.id)), "Remove", false)
                        .on_click({
                            let name = phone.name.clone();
                            move |_, window, cx| {
                                // The iPhone asks the same when it removes a Mac.
                                let id = id.clone();
                                chrome::confirm(
                                    format!("Remove {name}?"),
                                    format!(
                                        "This Mac forgets it. To come back, {name} has to ask again and be allowed."
                                    ),
                                    "Remove",
                                    move |_, cx| crate::phone::remove(&id, cx),
                                    window,
                                    cx,
                                );
                            }
                        }),
                )
                .under("Allowed phones"),
            );
        }
        rows
    }

    /// Other Macs: link one by its link or from the network, see how each link stands, remove one.
    fn machines(cx: &App) -> Vec<Row> {
        let mut rows = vec![Row::new(
            Section::Machines,
            "Your other Macs, here",
            "Their repositories and agents show beside this Mac's, marked with the Mac's name. Each one runs Akyba with Phone on, on your own Tailscale.",
            chrome::button("machines-add", "Add a Mac", true).on_click(|_, window, cx| add_a_mac(window, cx)),
        )];
        for found in crate::machines::unlinked_nearby(cx) {
            let linked = akyba_core::machines::Linked {
                name: found.name.clone(),
                host: found.host.clone(),
                port: found.port,
                token: None,
                id: None,
            };
            rows.push(
                Row::new(
                    Section::Machines,
                    found.name.clone(),
                    format!("Someone at {} allows this Mac once.", found.name),
                    chrome::row_button(SharedString::from(format!("machines-nearby-{}", found.host)), "Add", false)
                        .on_click(move |_, _, cx| crate::machines::add(linked.clone(), None, cx)),
                )
                .under("On this network"),
            );
        }
        let Some(machines) = cx.try_global::<crate::machines::Machines>() else { return rows };
        for machine in &machines.list {
            let (key, name) = (machine.key, machine.saved.name.clone());
            let detail = match &machine.standing {
                akyba_core::machines::Standing::Linked => {
                    let panes = machine.panes.len();
                    let s = if panes == 1 { "" } else { "s" };
                    match &machine.model {
                        Some(model) => format!("Linked. {model}, {panes} terminal{s} open."),
                        None => format!("Linked. {panes} terminal{s} open."),
                    }
                }
                standing => crate::machines::standing_words(&name, standing),
            };
            rows.push(
                Row::new(
                    Section::Machines,
                    name.clone(),
                    detail,
                    chrome::row_button(SharedString::from(format!("machines-remove-{key}")), "Remove", false).on_click(
                        move |_, window, cx| {
                            chrome::confirm(
                                format!("Remove {name}?"),
                                format!("Its repositories and agents leave this Mac. To link again, add {name} again."),
                                "Remove",
                                move |_, cx| crate::machines::remove(key, cx),
                                window,
                                cx,
                            );
                        },
                    ),
                )
                .under("Linked Macs"),
            );
        }
        rows
    }

    /// A spike presses Copy link once phones can reach this Mac (`AKYBA_COPY_LINK=1`).
    fn press_copy_link(cx: &mut Context<Self>) {
        if std::env::var_os("AKYBA_COPY_LINK").is_some() {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
                let _ = this.update(cx, |this, cx| {
                    let link = cx.try_global::<crate::phone::PhoneState>().and_then(crate::phone::PhoneState::add_link);
                    if let Some(link) = link {
                        this.copy_link(link, cx);
                    }
                });
            })
            .detach();
        }
    }

    /// Copies the link another Mac adds this one by. A spike prints it and leaves the clipboard alone.
    fn copy_link(&mut self, link: String, cx: &mut Context<Self>) {
        if crate::spike::is_automated() {
            println!("link: {link}");
        } else {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(link.clone()));
        }
        self.copied_link = Some(link);
        cx.notify();
    }

    /// The QR code a phone scans to add this Mac, with the name to type for one that can't, and the
    /// same as a link for another Mac.
    fn add_this_mac(
        link: &str,
        copied: bool,
        view: &WeakEntity<Self>,
        tailscale: &akyba_tailscale::State,
    ) -> Option<Row> {
        let akyba_tailscale::State::Running { name, .. } = tailscale else { return None };
        let squares = akyba_core::phone::add::Squares::of(link)?;
        let copy = {
            let (view, link) = (view.clone(), link.to_owned());
            chrome::button("copy-add-link", "Copy link", false).on_click(move |_, _, cx| {
                let _ = view.update(cx, |this, cx| this.copy_link(link.clone(), cx));
            })
        };
        let other_mac = div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .child(
                div()
                    .text_scale(text::META)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("To add this Mac on another Mac. It works once, for ten minutes."),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .child(copy)
                    .children(copied.then(|| crate::onboarding::status(true, "Copied"))),
            );
        Some(
            Row::new(
                Section::Phone,
                "Add this Mac on your phone",
                "",
                div().flex().items_center().gap(len(space::SPACE_4)).child(qr_code(squares)).child(
                    // Beside the QR code, centred on it; it wraps rather than running out of the card.
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(len(space::SPACE_3))
                        .child(
                            div()
                                .text_scale(text::BODY)
                                .child("Scan with your iPhone's camera, or in Akyba: Add a Mac."),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(len(space::SPACE_0))
                                .child(
                                    div()
                                        .text_scale(text::META)
                                        .text_color(theme::color(color::INK_MUTED))
                                        .child("Or enter"),
                                )
                                // The tailnet name has no spaces, so it breaks anywhere; it can be
                                // selected and copied, for typing on the phone.
                                .child(
                                    gpui_kit::component::text::TextView::markdown("phone-tailnet-name", name.clone())
                                        .selectable(true)
                                        .w_full()
                                        .text_scale(text::BODY),
                                ),
                        )
                        .child(other_mac),
                ),
            )
            .wide(),
        )
    }

    /// Akyba's own Tailscale: sign in, then the name phones reach this Mac by. Nothing in an Akyba
    /// built without it.
    fn tailnet(state: &akyba_tailscale::State) -> Option<Row> {
        use akyba_tailscale::State;
        let row = match state {
            State::Stopped => return None,
            State::Starting | State::NeedsLogin { url: None } => {
                Row::new(Section::Phone, "Starting Tailscale…", "", div())
            }
            State::NeedsLogin { url: Some(url) } => {
                let url = url.clone();
                Row::new(
                    Section::Phone,
                    "Sign in to Tailscale",
                    "With the account your phone uses. This Mac's own Tailscale stays as it is.",
                    chrome::button("phone-tailscale-sign-in", "Sign in", true)
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            }
            State::Running { tailnet, name, ips } => Row::new(
                Section::Phone,
                "On your tailnet",
                format!(
                    "Add this Mac on your phone as {name}{}, on {tailnet}.",
                    ips.first().map(|ip| format!(" ({ip})")).unwrap_or_default()
                ),
                div(),
            ),
        };
        Some(row)
    }

    /// A plain line of words: a repo's name after its chevron, or a quiet action.
    fn render_plain(title: SharedString, open: Option<bool>, act: Toggle, index: usize) -> AnyElement {
        div()
            .id(("plain-setting", index))
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .pt(len(if open.is_some() && index > 0 { space::SPACE_4 } else { space::SPACE_2 }))
            .pb(len(space::SPACE_2))
            .cursor_pointer()
            .text_scale(text::LABEL)
            .children(open.map(|open| {
                chrome::icon(
                    if open { "chevron-down" } else { "chevron-right" },
                    icon::SM,
                    theme::color(color::INK_MUTED),
                )
            }))
            .map(|line| match open {
                Some(_) => line.font_weight(FontWeight::MEDIUM).child(title),
                None => line
                    .text_color(theme::color(color::INK_MUTED))
                    .hover(|style| style.text_color(theme::color(color::INK)))
                    .child(title),
            })
            .on_click(move |_, window, cx| act(window, cx))
            .into_any_element()
    }

    fn render_row(row: Row, index: usize) -> AnyElement {
        if let Some((open, act)) = row.plain {
            return Self::render_plain(row.title, open, act, index);
        }
        if row.bare {
            return div().flex().child(row.control).into_any_element();
        }
        let words = chrome::slab_words()
            .gap(len(space::SPACE_0))
            .child(
                chrome::name_with_tag(row.title, row.badge)
                    .text_scale(text::LABEL)
                    .line_height(px(text::LABEL.line_height))
                    .font_weight(FontWeight::MEDIUM),
            )
            .when(!row.detail.is_empty() && !row.compact, |words| {
                words.child(
                    div()
                        .text_scale(text::META)
                        .line_height(px(text::META.line_height))
                        .text_color(theme::color(color::INK_MUTED))
                        .child(chrome::words_with_code(row.detail)),
                )
            })
            .children(row.problem.map(|problem| {
                chrome::problem(problem).text_scale(text::META).line_height(px(text::META.line_height))
            }));
        // Each setting its own slab, a few pixels from the next.
        let line =
            chrome::slab(row.compact).id(("setting", index)).when(index > 0, |line| line.mt(len(space::SPACE_1)));
        if let Some(own) = row.line {
            line.child(own).into_any_element()
        } else if row.wide {
            line.flex().flex_col().gap(len(space::SPACE_2)).child(words).child(row.control).into_any_element()
        } else {
            line.flex()
                .items_center()
                .justify_between()
                .gap(len(space::SPACE_6))
                .child(words)
                // Every control in a column as wide as the theme gives it, so the words wrap at one place.
                .child(
                    div().flex_none().flex().justify_end().min_w(px(chrome::look().control_column)).child(row.control),
                )
                .into_any_element()
        }
    }

    fn render_nav(&self, searching: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let mut nav = div().flex().flex_col().gap(len(space::SPACE_0));
        for section in Section::ALL {
            let selected = !searching && section == self.section;
            // Groups part at a menu's separator: the faint line, the row's full width, as far from
            // the row above as from the row below.
            if section.starts_group() {
                nav = nav.child(div().h(px(1.)).my(len(space::SPACE_2)).bg(chrome::line::inside()));
            }
            nav = nav.child(
                chrome::list_item(ElementId::Name(format!("section-{}", section.name()).into()), selected)
                    .justify_start()
                    .gap(len(space::SPACE_2))
                    .px(len(space::SPACE_2))
                    .child(chrome::icon(
                        section.icon(),
                        icon::MD,
                        theme::color(if selected { color::INK } else { color::INK_MUTED }),
                    ))
                    .child(section.name())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.section = section;
                        this.search.update(cx, |search, cx| search.set_value("", window, cx));
                        cx.notify();
                    })),
            );
        }
        nav
    }
}

/// A small heading over a group of rows: a section's name in search, a shortcut group.
fn heading(text: &str, first: bool) -> impl IntoElement {
    div()
        .pt(len(if first { space::SPACE_1 } else { space::SPACE_4 }))
        .pb(len(space::SPACE_1))
        .text_scale(text::MICRO)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::color(color::INK_FAINT))
        .child(text.to_uppercase())
}

type Content = gpui_kit::Stateful<gpui_kit::Div>;

impl SettingsView {
    /// What a search found, under the names of the sections it's in.
    fn render_found(mut content: Content, rows: Vec<Row>, query: &str) -> Content {
        let mut current: Option<Section> = None;
        let mut index = 0;
        let mut found = false;
        for row in rows.into_iter().filter(|row| row.matches(query)) {
            if current != Some(row.section) {
                content = content.child(heading(row.section.name(), current.is_none()));
                current = Some(row.section);
                index = 0;
            }
            content = content.child(Self::render_row(row, index));
            index += 1;
            found = true;
        }
        if !found {
            content = content.child(
                div()
                    .pt(len(space::SPACE_4))
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("No setting matches."),
            );
        }
        content
    }

    /// The chosen section: its name, then its settings, shortcuts under their group's heading.
    fn render_section(&self, mut content: Content, rows: Vec<Row>) -> Content {
        let muted = |text: String, tint| {
            div().pb(len(space::SPACE_2)).text_scale(text::META).text_color(theme::color(tint)).child(text)
        };
        content = content.child(
            div()
                .pb(len(space::SPACE_2))
                .text_scale(text::TITLE)
                .line_height(px(text::TITLE.line_height))
                .child(self.section.name()),
        );
        if self.section == Section::Keymap {
            content = content
                .child(muted(
                    "Click a shortcut, then press the keys you want. Copy, paste and quit stay ⌘C, ⌘V and ⌘Q."
                        .to_owned(),
                    color::INK_MUTED,
                ))
                // What a change did besides itself ("Taken from Close tab") is news, not a fault:
                // the same plain words in light and dark.
                .children(self.note.clone().map(|note| muted(note, color::INK)));
        }
        let mut group: Option<SharedString> = None;
        let mut index = 0;
        for row in rows.into_iter().filter(|row| row.section == self.section) {
            let under = if row.compact { Some(row.detail.clone()) } else { row.group.clone() };
            if let Some(under) = under.filter(|under| group.as_ref() != Some(under)) {
                content = content.child(heading(&under, false));
                group = Some(under);
                index = 0;
            }
            content = content.child(Self::render_row(row, index));
            index += 1;
        }
        content
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // What a command asks for is typed in its terminal.
        self.agents.update(cx, |agents, cx| agents.answer(window, cx));
        self.github.update(cx, |github, cx| github.answer(window, cx));
        let query = self.search.read(cx).value().trim().to_owned();
        let searching = !query.is_empty();
        let rows = self.rows(cx);
        let content =
            // It clips at its edges: a few points of room on the left, taken back by the margin, keep
            // a focused field's ring whole.
            div()
                .id("settings-content")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.content_scroll)
                .ml(len(-space::SPACE_1))
                .pl(len(space::SPACE_1));
        let content =
            if searching { Self::render_found(content, rows, &query) } else { self.render_section(content, rows) };
        let search = chrome::search_field(&self.search);
        div()
            .flex()
            .w_full()
            .h(chrome::dialog_room(window, px(540.)))
            .gap(len(space::SPACE_5))
            .child(
                div().flex_none().w(px(196.)).flex().flex_col().gap(len(space::SPACE_3)).child(search).child(
                    // In a small window the sections scroll, as what's beside them does.
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(
                            div()
                                .id("settings-nav")
                                .size_full()
                                .overflow_y_scroll()
                                .track_scroll(&self.nav_scroll)
                                .child(self.render_nav(searching, cx)),
                        )
                        .children(chrome::more_below(&self.nav_scroll)),
                ),
            )
            .child(div().w(px(1.)).h_full().bg(crate::chrome::line::inside()))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .child(content)
                    .children(chrome::more_below(&self.content_scroll)),
            )
    }
}

/// Opens Settings. `repos` are every repo Akyba has opened with their settings, the open one
/// first: the caller passes them, since the workspace that opens the dialog is in the middle of an
/// update and can't be read.
pub fn open(
    workspace: WeakEntity<Workspace>,
    repos: Vec<(std::path::PathBuf, crate::settings::ProjectSettings)>,
    agent_commands: AgentCommands,
    section: Option<Section>,
    window: &mut Window,
    cx: &mut App,
) {
    crate::accounts::refresh_logins(cx);
    let view = cx.new(|cx| {
        let mut view = SettingsView::new(workspace, repos, agent_commands, window, cx);
        if let Some(section) = section {
            view.section = section;
        }
        view
    });
    let workspace = view.read(cx).workspace.clone();
    let search = view.read(cx).search.clone();
    chrome::open_dialog_at(&search, window, cx, move |dialog, _, _| {
        chrome::dialog(dialog, "Settings", akyba_design::size::DIALOG_LARGE, view.clone())
    });
    // A spike opens Add account for an agent, to see it (`AKYBA_ADD_ACCOUNT=codex`).
    if let Some(agent) = std::env::var("AKYBA_ADD_ACCOUNT").ok().and_then(|name| Agent::of_program(&name)) {
        add_account(&workspace, agent, window, cx);
    }
    // A spike asks to forget the second repository, to see the question (`AKYBA_SETTINGS_FORGET=1`).
    if std::env::var_os("AKYBA_SETTINGS_FORGET").is_some() {
        chrome::confirm(
            "Forget acme-data?",
            "Its settings are removed; its files stay.",
            "Forget",
            |_, _| {},
            window,
            cx,
        );
    }
}

/// Add account: a name to tell it apart and whether it shares the main account's settings, then
/// a pane where the agent logs in to it. Settings closes, so the login is in front.
fn add_account(workspace: &WeakEntity<Workspace>, agent: Agent, window: &mut Window, cx: &mut App) {
    let name = cx.new(|cx| InputState::new(window, cx).placeholder("Work, Personal…"));
    let field = name.clone();
    let share = std::rc::Rc::new(std::cell::Cell::new(true));
    let problem: std::rc::Rc<std::cell::RefCell<Option<String>>> = std::rc::Rc::default();
    let workspace = workspace.clone();
    chrome::open_dialog_at(&field, window, cx, move |dialog, _, _| {
        let submit = {
            let (name, share, problem, workspace) = (name.clone(), share.clone(), problem.clone(), workspace.clone());
            move |window: &mut Window, cx: &mut App| {
                let typed = name.read(cx).value().to_string();
                let Some(entity) = workspace.upgrade() else { return };
                if let Some(why) = crate::accounts::name_problem(agent, None, &typed, entity.read(cx).settings()) {
                    *problem.borrow_mut() = Some(why);
                    window.refresh();
                    return;
                }
                let mut settings = entity.read(cx).settings().clone();
                let Some((id, folder)) = crate::accounts::add(agent, &typed, share.get(), &mut settings) else {
                    *problem.borrow_mut() = Some("Akyba couldn't make the account's folder.".to_owned());
                    window.refresh();
                    return;
                };
                window.close_all_dialogs(cx);
                entity.update(cx, |workspace, cx| {
                    workspace.change_settings(|now| *now = settings, cx);
                    workspace.log_in_account(agent, &id.id, Some(&folder), window, cx);
                });
            }
        };
        let on_ok = submit.clone();
        let shared = share.get();
        let toggle = share.clone();
        let form = div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_4))
            .child(
                div()
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(format!("A name to tell it apart. A pane opens where {} asks you to log in.", agent.name())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_2))
                    .child(chrome::input(&name))
                    .children(problem.borrow().clone().map(|why| chrome::problem(why).text_scale(text::LABEL))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_4))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_scale(text::LABEL)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("Share settings with the main account"),
                            )
                            .child(
                                div()
                                    .text_scale(text::META)
                                    .line_height(px(text::META.line_height))
                                    .text_color(theme::color(color::INK_MUTED))
                                    .child("Its settings, commands, plugins and sessions. Only the login is its own."),
                            ),
                    )
                    .child(chrome::switch("account-share", shared, move |on: &bool, window, _| {
                        toggle.set(*on);
                        window.refresh();
                    })),
            );
        let content = chrome::over_buttons(
            form,
            chrome::Above::Edge,
            div().flex().justify_end().child(chrome::button_group(
                space::SPACE_3,
                [
                    chrome::button("account-cancel", "Cancel", false).on_click(|_, window, cx| window.close_dialog(cx)),
                    chrome::button("account-log-in", "Log in", true).on_click(move |_, window, cx| submit(window, cx)),
                ],
            )),
        );
        chrome::dialog(dialog, format!("Add {} account", agent.name()), akyba_design::size::DIALOG_SMALL, content)
            .on_ok(move |_, window, cx| {
                on_ok(window, cx);
                false
            })
    });
}

/// Rename: the account's new name, unique among the agent's.
fn rename_account(
    workspace: &WeakEntity<Workspace>,
    agent: Agent,
    id: &str,
    name: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let (workspace, id) = (workspace.clone(), id.to_owned());
    crate::files_view::ask_name(
        "Rename account",
        format!("What this {} account is called wherever it shows.", agent.name()),
        name.to_owned(),
        "Rename",
        window,
        cx,
        move |typed, _, cx| {
            let Some(entity) = workspace.upgrade() else { return Ok(()) };
            if let Some(why) = crate::accounts::name_problem(agent, Some(&id), &typed, entity.read(cx).settings()) {
                return Err(why);
            }
            entity.update(cx, |workspace, cx| {
                workspace.change_settings(|settings| crate::accounts::rename(agent, &id, &typed, settings), cx);
            });
            Ok(())
        },
    );
}

/// The worktree switches' ids, one per repo listed (the open one and the recent ones).
const WORKTREE_SWITCHES: [&str; 10] = [
    "ticket-worktree-0",
    "ticket-worktree-1",
    "ticket-worktree-2",
    "ticket-worktree-3",
    "ticket-worktree-4",
    "ticket-worktree-5",
    "ticket-worktree-6",
    "ticket-worktree-7",
    "ticket-worktree-8",
    "ticket-worktree-9",
];

/// The open-sprint switch's id for `kind`: one per tracker, as several can show at once.
fn sprint_switch(kind: tracker::Kind) -> &'static str {
    match kind {
        tracker::Kind::Jira => "scope-sprint-jira",
        tracker::Kind::Linear => "scope-sprint-linear",
        tracker::Kind::ClickUp => "scope-sprint-clickup",
        _ => "scope-sprint",
    }
}

/// "Create a token": opens the page where the tracker makes one, signed in as you there.
fn create_token(kind: tracker::Kind, url: &'static str) -> gpui_kit::Stateful<gpui_kit::Div> {
    chrome::button(SharedString::from(format!("create-token-{}", kind.name())), "Create a token", false)
        .on_click(move |_, _, cx| cx.open_url(url))
}

/// How wide the QR code is drawn, its quiet zone included.
const QR_SIZE: f32 = 160.;
/// The light margin a QR code needs around it, in squares.
const QR_QUIET: usize = 4;

/// A QR code drawn square by square: near-black on a white tile, its quiet zone included, in both
/// appearances, since some scanners miss a code drawn light on dark.
fn qr_code(squares: akyba_core::phone::add::Squares) -> impl IntoElement {
    #[expect(clippy::cast_precision_loss, reason = "a QR code is at most 177 squares across")]
    let square = QR_SIZE / (squares.width + 2 * QR_QUIET) as f32;
    gpui_kit::canvas(
        |_, _, _| (),
        move |bounds: gpui_kit::Bounds<gpui_kit::Pixels>, (), window: &mut Window, _: &mut App| {
            window.paint_quad(gpui_kit::fill(bounds, theme::color(color::INK_ON_ACCENT)));
            let ink = theme::color(color::INK_ON_SIGNAL);
            for y in 0..squares.width {
                for x in 0..squares.width {
                    if squares.is_dark(x, y) {
                        #[expect(clippy::cast_precision_loss, reason = "a QR code is at most 177 squares across")]
                        let at = gpui_kit::point(
                            bounds.origin.x + px((x + QR_QUIET) as f32 * square),
                            bounds.origin.y + px((y + QR_QUIET) as f32 * square),
                        );
                        // A hair wider, so neighbouring squares meet without seams.
                        let side = px(square + 0.5);
                        window.paint_quad(gpui_kit::fill(gpui_kit::Bounds::new(at, gpui_kit::size(side, side)), ink));
                    }
                }
            }
        },
    )
    .flex_none()
    .size(px(QR_SIZE))
}

/// Asks for the link another Mac's Settings → Phone shows, and links to that Mac.
fn add_a_mac(window: &mut Window, cx: &mut App) {
    crate::files_view::ask_name(
        "Add a Mac",
        "Paste the link from Settings → Phone on the other Mac. It lets this Mac in without anyone clicking Allow there."
            .to_owned(),
        String::new(),
        "Add",
        window,
        cx,
        |link, _, cx| crate::machines::add_from_link(&link, cx),
    );
}
