//! The Settings dialog (⌘,): sections on the left, under a search that looks through all of them;
//! the section's settings on the right, each a title, a sentence and its control.

use crate::workspace::Connection;
use akyba_design::{color, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity,
    Window, div, prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

use crate::agents::agent_setup::AgentJobs;
use crate::chrome;
use crate::git::github_sign_in::{GitHubSignIn, SignedIn};
use crate::settings::keymap::{self, SHORTCUTS, Shortcut};
use crate::settings::{AgentCommands, AppearanceSetting, LineSpacing, Settings, TEXT_SIZES};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::tracker;
use akyba_core::agents::Agent;
use akyba_core::channel::Channel;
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
    Devices,
    Repos,
    Integrations,
}

impl Section {
    /// In the order the sidebar lists them: how Akyba looks, then the work (agents,
    /// repositories, terminals, the editor), then what connects to it, then the keys.
    const ALL: [Self; 10] = [
        Self::General,
        Self::Permissions,
        Self::Appearance,
        Self::Agents,
        Self::Repos,
        Self::Terminal,
        Self::Editor,
        Self::Integrations,
        Self::Devices,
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
            Self::Devices => "Devices",
            Self::Repos => "Repositories",
            Self::Integrations => "Integrations",
        }
    }

    /// Other words search finds it by: what it was called before (the iPhone app says "Phone"), and
    /// what people call what's in it.
    fn also(self) -> &'static str {
        match self {
            Self::Devices => "phone iphone ipad other macs tailscale remote link notifications quiet",
            _ => "",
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
            Self::Devices => "monitor-smartphone",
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
pub struct Row {
    section: Section,
    title: SharedString,
    detail: SharedString,
    control: AnyElement,
    /// The control goes under the words, across the row (a text field).
    wide: bool,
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
    /// What kind of thing the row is about (a device), as an icon before its words.
    icon: Option<&'static str>,
    /// What goes under its line while something is open there (a sign-in's code and terminal, a QR
    /// code).
    below: Option<AnyElement>,
}

impl Row {
    pub fn new(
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
            group: None,
            plain: None,
            badge: None,
            bare: false,
            problem: None,
            line: None,
            icon: None,
            below: None,
        }
    }

    fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }

    /// An icon before the words, centred on them.
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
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

    pub fn below(mut self, below: Option<AnyElement>) -> Self {
        self.below = below;
        self
    }

    pub fn under(mut self, group: impl Into<SharedString>) -> Self {
        self.group = Some(group.into());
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
            || self.section.also().contains(&query)
            || self.group.as_ref().is_some_and(|group| group.to_lowercase().contains(&query))
    }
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
    /// Devices: the QR code is open in its row, and this Mac's link was just copied.
    pub code_open: bool,
    pub link_copied: bool,
    looking: Option<gpui_kit::Task<()>>,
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
        // Phones allowed or removed, the server started or stopped: Settings → Devices shows it.
        let phone = cx.observe_global::<crate::phone::PhoneState>(|_, cx| cx.notify());
        // Who each account is logged in as arrives after Settings opens.
        let logins = cx.observe_global::<crate::agents::accounts::Logins>(|_, cx| cx.notify());
        // Permissions are changed in System Settings: read as Settings opens and again on coming back.
        crate::shell::permissions::refresh(cx);
        let activation = cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() {
                crate::shell::permissions::refresh(cx);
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
            status_line: crate::agents::status_line::is_installed(),
            status_line_problem: None,
            account_menu: None,
            github,
            agents,
            code_open: false,
            link_copied: false,
            looking: None,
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
        // An example in each, for while it's empty: one that gives the agent a first message.
        let command = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("claude -n {issue} \"/start {issue}\"")
                .default_value(settings.ticket_command)
        });
        let codex_command = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("codex \"Work on {issue}: {title}\"")
                .default_value(settings.codex_command)
        });
        let antigravity_command = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("agy -i \"Work on {issue}: {title}\"")
                .default_value(settings.antigravity_command)
        });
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

    pub fn workspace(&self) -> WeakEntity<Workspace> {
        self.workspace.clone()
    }

    /// Whether a section's rows may be on screen: it's the one picked, or a search looks through all.
    pub fn is_shown(&self, section: Section, cx: &App) -> bool {
        self.section == section || !self.search.read(cx).value().trim().is_empty()
    }

    /// Goes to a section. Leaving Devices puts its code away, so none is made while none shows.
    fn show(&mut self, section: Section, cx: &mut App) {
        self.section = section;
        // Other Macs are looked for only while Devices shows: leaving it, or closing Settings, drops
        // the search.
        self.looking = (section == Section::Devices).then(|| crate::machines::look(cx));
        self.code_open = false;
        self.link_copied = false;
    }

    pub fn change(&self, cx: &mut App, change: impl FnOnce(&mut Settings)) {
        let _ = self.workspace.update(cx, |workspace, cx| workspace.change_settings(change, cx));
    }

    /// An on/off switch for a setting.
    pub fn switch(&self, id: &'static str, on: bool, apply: fn(&mut Settings, bool)) -> impl IntoElement + use<> {
        let workspace = self.workspace.clone();
        chrome::switch(id, on, move |on: &bool, _, cx| {
            let on = *on;
            let _ = workspace.update(cx, |workspace, cx| workspace.change_settings(|settings| apply(settings, on), cx));
        })
    }

    /// A choice of a few values, as a dropdown (`chrome::choice`).
    pub(super) fn choice<T: Copy + PartialEq + 'static>(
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

    /// Sort panes by state: also in a group's ⋯, the View menu and ⌃⌘S.
    fn sort_row(&self, settings: &Settings) -> Row {
        Row::new(
            Section::General,
            "Sort panes by state",
            "Needs you first. The pane you're typing in stays put.",
            self.switch("sort-panes-by-state", settings.sort_panes_by_state, |settings, on| {
                settings.sort_panes_by_state = on;
            }),
        )
    }

    fn general(&self, settings: &Settings) -> Vec<Row> {
        let mut rows = vec![
            Row::new(
                Section::General,
                "Open at login",
                "",
                self.switch("open-at-login", settings.open_at_login, |settings, on| settings.open_at_login = on),
            ),
            Row::new(
                Section::General,
                "Reopen panes and resume agents",
                "",
                self.switch("reopen-panes", settings.reopen_panes, |settings, on| settings.reopen_panes = on),
            ),
            self.sort_row(settings),
            Row::new(
                Section::General,
                "Ask before quitting while agents work",
                "",
                self.switch("ask-before-quitting", settings.ask_before_quitting, |settings, on| {
                    settings.ask_before_quitting = on;
                }),
            ),
            Row::new(
                Section::General,
                "Keep the Mac awake while agents work",
                "The display can still sleep.",
                self.switch("keep-awake", settings.keep_awake, |settings, on| settings.keep_awake = on),
            ),
            Row::new(
                Section::General,
                "Dock badge for agents that need you",
                "",
                self.switch("dock-badge", settings.dock_badge, |settings, on| settings.dock_badge = on),
            ),
            Row::new(
                Section::General,
                "Show in the menu bar",
                "",
                self.switch("menu-bar", settings.menu_bar, |settings, on| settings.menu_bar = on),
            ),
            Row::new(
                Section::General,
                "Share .env files with worktrees",
                "Linked, so a change in one is in both.",
                self.switch("share-env-files", settings.share_env_files, |settings, on| settings.share_env_files = on),
            ),
            Row::new(
                Section::General,
                "Show hints",
                "",
                self.switch("show-hints", settings.show_hints, |settings, on| settings.show_hints = on),
            ),
        ];
        rows.extend(self.version(settings));
        rows.extend(self.notifications(settings));
        rows
    }

    /// The version running and how it's kept up to date, which Akyba Test isn't.
    fn version(&self, settings: &Settings) -> Vec<Row> {
        let version = format!("{} {}", Channel::current().name(), env!("CARGO_PKG_VERSION"));
        if !crate::shell::updates::offered() {
            return vec![Row::new(Section::General, version, "It doesn't update itself.", div())];
        }
        vec![
            Row::new(
                Section::General,
                "Check for updates daily",
                "",
                self.switch("check-for-updates", settings.check_for_updates, |settings, on| {
                    settings.check_for_updates = on;
                }),
            ),
            Row::new(
                Section::General,
                version,
                "",
                chrome::button("check-updates", "Check now", false)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(crate::CheckForUpdates), cx)),
            ),
        ]
    }

    /// Last in General, under their own heading: the iPhone's two switches, in the same words, and
    /// the sound. macOS delivers notifications only to the installed app, so the first says so.
    fn notifications(&self, settings: &Settings) -> Vec<Row> {
        let sound = SOUNDS.iter().position(|(_, name)| *name == settings.needs_you_sound.as_deref()).unwrap_or(0);
        vec![
            Row::new(
                Section::General,
                "When an agent needs you",
                "Only in the installed app.",
                self.switch("notify-needs-you", settings.notify_needs_you, |settings, on| {
                    settings.notify_needs_you = on;
                }),
            )
            .under("Notifications"),
            Row::new(
                Section::General,
                "When it's your turn",
                "",
                self.switch("notify-your-turn", settings.notify_your_turn, |settings, on| {
                    settings.notify_your_turn = on;
                }),
            )
            .under("Notifications"),
            Row::new(
                Section::General,
                "Sound when an agent needs you",
                "",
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
            )
            .under("Notifications"),
            Row::new(
                Section::General,
                "Assistant sounds",
                "Each assistant's own, quiet in its quiet hours.",
                self.switch("assistant-sounds", settings.assistant_sounds, |settings, on| {
                    settings.assistant_sounds = on;
                }),
            )
            .under("Notifications"),
        ]
    }

    /// Each macOS permission Akyba uses or is better with: whether it's given, why it helps, and
    /// the way to System Settings' page for it (`permissions`, as setup shows them).
    fn permissions(cx: &App) -> Vec<Row> {
        crate::shell::permissions::lines(cx)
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
                "",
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
                "",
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
            Row::new(Section::Appearance, "Text size in terminals and files", "", {
                // A dropdown of the sizes; ⌘+ and ⌘− step through them too.
                let sizes: Vec<SharedString> = TEXT_SIZES.map(|size| size.to_string().into()).collect();
                let current = usize::from(size.saturating_sub(*TEXT_SIZES.start()));
                let workspace = self.workspace.clone();
                let sizes: Vec<chrome::Choice> = sizes.into_iter().map(chrome::Choice::new).collect();
                chrome::choice("text-size", &sizes, current, None, move |index, _, cx| {
                    let by = i16::try_from(index).unwrap_or(0) - i16::try_from(current).unwrap_or(0);
                    let _ = workspace.update(cx, |workspace, cx| workspace.change_text_size(Some(by), cx));
                })
            }),
            Row::new(
                Section::Appearance,
                "Plan limits in the status bar",
                "",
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
                "Only when the project has its formatter set up.",
                self.switch("format-on-save", settings.format_on_save, |settings, on| settings.format_on_save = on),
            ),
            Row::new(
                Section::Editor,
                "Tab width",
                "",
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
                "",
                self.switch("soft-wrap", editor.soft_wrap, |settings, on| settings.editor.soft_wrap = on),
            ),
            Row::new(
                Section::Editor,
                "Line numbers",
                "",
                self.switch("line-numbers", editor.line_numbers, |settings, on| settings.editor.line_numbers = on),
            ),
            Row::new(
                Section::Editor,
                "Indent guides",
                "",
                self.switch("indent-guides", editor.indent_guides, |settings, on| settings.editor.indent_guides = on),
            ),
            Row::new(
                Section::Editor,
                "Show whitespace",
                "",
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
                "Scroll panes sideways when they don't fit",
                "Off squeezes every pane into the window.",
                self.switch("scroll-grid", settings.terminal.scroll_grid, |settings, on| {
                    settings.terminal.scroll_grid = on;
                }),
            ),
            Row::new(
                Section::Terminal,
                "Narrowest pane, in characters",
                "",
                self.choice(
                    "narrowest-pane",
                    &[("60 characters", 60), ("80 characters", 80), ("100 characters", 100), ("120 characters", 120)],
                    settings.terminal.narrowest_pane,
                    |settings, value| settings.terminal.narrowest_pane = value,
                ),
            ),
            Row::new(
                Section::Terminal,
                "Line spacing",
                "",
                self.choice(
                    "line-spacing",
                    &[("Compact", LineSpacing::Compact), ("Comfortable", LineSpacing::Comfortable)],
                    settings.terminal.line_spacing,
                    |settings, value| settings.terminal.line_spacing = value,
                ),
            ),
            Row::new(
                Section::Terminal,
                "Copy on select",
                "",
                self.switch("copy-on-select", settings.terminal.copy_on_select, |settings, on| {
                    settings.terminal.copy_on_select = on;
                }),
            ),
            Row::new(
                Section::Terminal,
                "Open links with a click",
                "Off, links open with ⌘-click.",
                self.switch("open-links-with-click", settings.terminal.open_links_with_click, |settings, on| {
                    settings.terminal.open_links_with_click = on;
                }),
            ),
            Row::new(
                Section::Terminal,
                "Use Option as Meta",
                "On, Option can't type @ or { on many layouts.",
                self.switch("option-as-meta", settings.terminal.option_as_meta, |settings, on| {
                    settings.terminal.option_as_meta = on;
                }),
            ),
        ]
    }

    /// How panes with an agent show it, for every agent: its terminal or its conversation.
    fn pane_view(&self, settings: &Settings) -> Row {
        use akyba_core::agents::conversation::PaneView;
        Row::new(
            Section::Agents,
            "Show agents as",
            "",
            self.choice(
                "pane-view",
                &[("Terminal", PaneView::Terminal), ("Conversation", PaneView::Conversation)],
                settings.pane_view,
                |settings, value| settings.pane_view = value,
            ),
        )
    }

    /// How a conversation's steps show until one run is opened or closed, for every agent.
    fn tool_steps(&self, settings: &Settings) -> Row {
        use akyba_core::agents::steps::Shown;
        Row::new(
            Section::Agents,
            "Show tool steps",
            "Between two answers: one line that sums them up, or each step.",
            self.choice(
                "tool-steps",
                &[("Collapsed", Shown::Collapsed), ("Expanded", Shown::Expanded)],
                settings.tool_steps,
                |settings, value| settings.tool_steps = value,
            ),
        )
    }

    /// Whether opening a review has an agent write its guide, without being asked each time.
    fn make_guides(&self, settings: &Settings) -> Row {
        Row::new(
            Section::Agents,
            "Make a guide when a review opens",
            "Another agent than the one that wrote the branch reads it, once per new commit.",
            self.switch("make-guides", settings.make_guides, |settings, on| settings.make_guides = on),
        )
    }

    /// Which agent new panes start, when there are two to pick from.
    fn new_agents_start(cx: &mut Context<Self>) -> Option<Row> {
        crate::agents::agent_choice::switch("settings-agent", cx)
            .map(|switch| Row::new(Section::Agents, "Default agent", "", switch))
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
    fn switch_at_limit(&self, settings: &Settings) -> Row {
        Row::new(
            Section::Agents,
            "Switch accounts at a limit",
            "",
            self.switch("switch-at-limit", settings.switch_at_limit, |settings, on| settings.switch_at_limit = on),
        )
    }

    fn accounts(&self, agent: Agent, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        if !crate::agents::agent_choice::ready(cx).contains(&agent) {
            return Vec::new();
        }
        if !akyba_core::agents::accounts::can_add(agent) {
            let row = Row::new(Section::Agents, "One Antigravity account per Mac", "", div());
            return vec![row.under(agent.name())];
        }
        let mut rows: Vec<Row> = crate::agents::accounts::of(agent, settings)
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
        account: crate::agents::accounts::Choice,
        settings: &Settings,
        cx: &mut Context<Self>,
    ) -> Row {
        use crate::agents::accounts::Login;
        let main = account.id == akyba_core::agents::accounts::MAIN;
        let is_default = account.id == crate::agents::accounts::default_for(agent, settings);
        let several = crate::agents::accounts::of(agent, settings).len() > 1;
        let borrowed = crate::agents::accounts::is_borrowed(agent, &account.id, settings);
        let login = crate::agents::accounts::login(agent, &account.id, cx);
        let key = (agent, account.id.clone());
        let (waiting, just) = self.workspace.upgrade().map_or((false, false), |workspace| {
            let workspace = workspace.read(cx);
            (workspace.logging_in.contains_key(&key), workspace.just_logged_in.as_ref() == Some(&key))
        });
        let detail = match &login {
            _ if waiting => "Log in in its pane".to_owned(),
            None => "Looking it up…".to_owned(),
            Some(Login::LoggedOut) if borrowed => "Not logged in. Log in to it in Akyba".to_owned(),
            Some(Login::LoggedOut) => "Not logged in".to_owned(),
            Some(Login::As(None)) if just => format!("{} is logged in", account.name),
            Some(Login::As(None)) => "Logged in".to_owned(),
            Some(Login::As(Some(email))) if just => format!("{email}. {} is logged in.", account.name),
            Some(Login::As(Some(email))) => email.clone(),
        };
        // Two accounts with one login are one plan: worth knowing before counting on the other.
        let same = crate::agents::accounts::same_login(agent, &account.id, settings, cx);
        let detail = match same.as_slice() {
            [] => detail,
            _ if waiting => detail,
            others => {
                let others: Vec<&str> = others.iter().map(String::as_str).collect();
                format!(
                    "{detail} · same login as {}: shares its limits",
                    akyba_core::machines::identity::shared_name(&others)
                )
            }
        };
        let id = SharedString::from(format!("account-{}-{index}", agent.program()));
        let workspace = self.workspace.clone();
        let mut controls = div().flex().items_center().gap(len(space::SPACE_1));
        if !waiting && !borrowed && ((!main && matches!(login, Some(Login::LoggedOut))) || !same.is_empty()) {
            let folder = crate::agents::accounts::folder(agent, &account.id, settings);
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
        let menu = open.then(|| self.account_menu(agent, &account, (main, borrowed), is_default && several, cx));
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
        account: &crate::agents::accounts::Choice,
        (main, borrowed): (bool, bool),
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
            facts.push(crate::shell::menu::Fact::new(mark("circle-check"), "Make default").act(move |_, cx| {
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
            facts.push(crate::shell::menu::Fact::new(mark("pencil"), "Rename").act(move |window, cx| {
                close(cx);
                rename_account(&workspace, agent, &id, &name, window, cx);
            }));
        }
        if !main {
            let (workspace, id, name, close) =
                (self.workspace.clone(), account.id.clone(), account.name.clone(), close.clone());
            facts.push(crate::shell::menu::Fact::new(mark("trash"), "Remove").act(move |window, cx| {
                close(cx);
                let (workspace, removed) = (workspace.clone(), id.clone());
                chrome::confirm(
                    format!("Remove {name}?"),
                    if borrowed {
                        "Only here. It stays in Akyba, logged in.".to_owned()
                    } else {
                        format!(
                            "Akyba logs it out of {} and forgets it. Agents running on it keep going until they end.",
                            agent.name()
                        )
                    },
                    "Remove",
                    move |_, cx| {
                        let removed = removed.clone();
                        let _ = workspace.update(cx, |workspace, cx| {
                            let mut settings = workspace.settings().clone();
                            crate::agents::accounts::remove(agent, &removed, &mut settings, cx);
                            workspace.change_settings(|now| *now = settings, cx);
                        });
                    },
                    window,
                    cx,
                );
            }));
        }
        crate::shell::menu::render_in_dialog("account-menu", facts, move |_, cx| close(cx), cx)
    }

    /// What starts Codex and its status line, when Codex is on this Mac.
    fn codex(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        if !crate::agents::agent_choice::ready(cx).contains(&Agent::Codex) {
            return Vec::new();
        }
        vec![
            Row::new(
                Section::Agents,
                "Start Codex with",
                "An alias works. Akyba adds its flags after it.",
                crate::chrome::input(&self.start_codex),
            )
            .wide(),
            Row::new(
                Section::Agents,
                "Status line in Codex",
                "Only in Akyba. Your Codex config isn't changed.",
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
        if !crate::agents::agent_choice::ready(cx).contains(&Agent::Antigravity) {
            return Vec::new();
        }
        let mut rows = vec![
            Row::new(
                Section::Agents,
                "Start Antigravity with",
                "An alias works. Akyba adds its flags after it.",
                crate::chrome::input(&self.start_antigravity),
            )
            .wide(),
        ];
        // Antigravity has one list for the Mac, which the released app keeps.
        if !Channel::current().is_test() {
            rows.push(Row::new(
                Section::Agents,
                "Simulator tools in Antigravity",
                "Adds them to your Antigravity setup. Off removes them.",
                self.switch("antigravity-simulator-tools", settings.antigravity_simulator_tools, |settings, on| {
                    settings.antigravity_simulator_tools = on;
                }),
            ));
        }
        rows
    }

    fn claude(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<Row> {
        let mut rows = vec![
            Row::new(
                Section::Agents,
                "Start Claude Code with",
                "An alias works. Akyba adds its flags after it.",
                crate::chrome::input(&self.start_claude),
            )
            .wide(),
            Row::new(
                Section::Agents,
                "Name panes after Claude's session",
                "",
                self.switch("name-tabs", settings.name_tabs_after_sessions, |settings, on| {
                    settings.name_tabs_after_sessions = on;
                }),
            ),
            Row::new(
                Section::Agents,
                "Name sessions after issues",
                "/start abc-224 names it ABC-224.",
                self.switch("rename-sessions", settings.rename_sessions_from_commands, |settings, on| {
                    settings.rename_sessions_from_commands = on;
                }),
            ),
        ];
        // Claude Code has one status line for the Mac, which the released app sets.
        if !Channel::current().is_test() {
            rows.insert(1, self.claude_status_line(cx));
        }
        rows
    }

    fn claude_status_line(&self, cx: &mut Context<Self>) -> Row {
        let detail = format!(
            "Changes it in every terminal. Yours comes back when off.{}",
            self.status_line_problem.as_ref().map(|problem| format!(" {problem}")).unwrap_or_default()
        );
        Row::new(
            Section::Agents,
            "Status line in Claude Code",
            detail,
            chrome::switch(
                "status-line",
                self.status_line,
                cx.listener(|this, on: &bool, _, cx| {
                    match crate::agents::status_line::set_installed(*on) {
                        Ok(()) => {
                            this.status_line = *on;
                            this.status_line_problem = None;
                        }
                        Err(problem) => this.status_line_problem = Some(problem),
                    }
                    cx.notify();
                }),
            ),
        )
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
        // A quiet button: the keys alone, a fill under the pointer; pressed, ink words, while it
        // waits for new ones (blue would say an agent works).
        let keys_button = div()
            .id(ElementId::Name(format!("keys-{}", shortcut.id).into()))
            .flex()
            .items_center()
            .h(len(chrome::CONTROL_HEIGHT))
            .min_w(px(88.))
            .justify_center()
            .px(len(space::SPACE_4))
            .cursor_pointer()
            .text_scale(text::LABEL)
            .map(|button| {
                if recording {
                    button.bg(theme::fill_pressed()).text_color(theme::color(color::INK))
                } else {
                    button.hover(|s| s.bg(theme::fill_hover())).text_color(theme::color(if keys.is_empty() {
                        color::INK_FAINT
                    } else {
                        color::INK
                    }))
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
        // A plain 28 row, not a slab: forty shortcuts read as one list under their group's heading,
        // their keys out to the dialog's edge.
        let line = div()
            .flex()
            .items_center()
            .flex_1()
            .mr(len(-space::SPACE_5))
            .h(len(chrome::CONTROL_HEIGHT))
            .gap(len(space::SPACE_1))
            .text_scale(text::LABEL)
            .child(div().flex_1().min_w_0().truncate().text_color(chrome::row_name()).child(shortcut.name))
            .children(reset)
            .child(keys_button);
        Row::new(Section::Keymap, shortcut.name, shortcut.group, line).bare().under(shortcut.group)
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
                "",
                chrome::switch("scope-this-repo", !scope.everywhere, {
                    let (workspace, project, scope) = (self.workspace.clone(), project.to_path_buf(), scope.clone());
                    move |on: &bool, _, cx| {
                        let scope = Scope { everywhere: !*on, ..scope.clone() };
                        let project = project.clone();
                        let _ =
                            workspace.update(cx, |workspace, cx| workspace.set_ticket_scope(project, kind, scope, cx));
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
                    format!("{name}: only these {groups}"),
                    "None chosen shows everything assigned to you.",
                    div().flex().flex_wrap().gap(len(space::SPACE_1)).children(chips),
                )
                .wide(),
            );
        }
        if connected.has_sprints() {
            rows.push(Row::new(
                Section::Repos,
                format!("{name}: current {} only", connected.sprint_name()),
                "",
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
        // Who it's connected to is all the line says: the title already names the tracker.
        let account = connection.account.clone().unwrap_or_else(|| "Connected.".to_owned());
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
                    format!("Kept only on this Mac. {status}"),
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
                    format!("Kept only on this Mac. {status}"),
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
            tracker::Connect::Cli => {
                let workspace = self.workspace.clone();
                let connect = move |cx: &mut App| {
                    let _ = workspace.update(cx, |workspace, cx| workspace.check_tracker(kind, cx));
                };
                // What went wrong connecting, if anything did, is under its name while nothing runs.
                let line = if status.is_empty() || self.github.read(cx).busy() {
                    GitHubSignIn::issues_row(&self.github, name, connect, cx)
                } else {
                    crate::shell::quiet_job::Line::new(name, status.clone()).render(cx)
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
                "",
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
                "Command for Claude Code on an issue",
                "{issue} and {title} are filled in.",
                crate::chrome::input(&repo.command),
            )
            .wide(),
            Row::new(
                Section::Repos,
                "Command for Codex on an issue",
                "{issue} and {title} are filled in.",
                crate::chrome::input(&repo.codex_command),
            )
            .wide(),
            Row::new(
                Section::Repos,
                "Command for Antigravity on an issue",
                "{issue} and {title} are filled in.",
                crate::chrome::input(&repo.antigravity_command),
            )
            .wide(),
            Row::new(Section::Repos, "A worktree per issue", "Turn off if the command makes its own.", worktree),
            Row::new(
                Section::Repos,
                "First message on a pull request",
                "{number}, {title}, {branch} and {url} are filled in.",
                crate::chrome::text_area(&repo.pull_request_message, None),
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
        rows.push(self.switch_at_limit(&settings));
        rows.push(self.pane_view(&settings));
        rows.push(self.tool_steps(&settings));
        rows.push(self.make_guides(&settings));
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
        rows.extend(self.devices(&settings, cx));
        rows.extend(SHORTCUTS.iter().map(|shortcut| self.shortcut_row(shortcut, &settings, cx)));
        rows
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
                Some(_) => line.font_weight(theme::name_weight()).child(title),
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
                    .font_weight(theme::name_weight()),
            )
            .when(!row.detail.is_empty(), |words| {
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
        let line = chrome::slab(false).id(("setting", index)).when(index > 0, |line| line.mt(len(space::SPACE_1)));
        if let Some(own) = row.line {
            line.child(own).into_any_element()
        } else if row.wide {
            line.flex().flex_col().gap(len(space::SPACE_3)).child(words).child(row.control).into_any_element()
        } else {
            // What's under the words starts where they do.
            let indent = if row.icon.is_some() { icon::LG + space::SPACE_4 } else { 0. };
            // Every control in a column as wide as the theme gives it, so the words wrap at one place;
            // one with something open under it is only as wide as it needs.
            let column = row.below.is_none() || row.icon.is_some();
            let words = match row.icon {
                // The icon is centred on the words' letters, as `slab_words` trims them.
                Some(name) => div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(len(space::SPACE_4))
                    .child(chrome::icon(name, icon::LG, theme::color(color::INK_MUTED)))
                    .child(words),
                None => words,
            };
            let first = div().flex().items_center().justify_between().gap(len(space::SPACE_6)).child(words).child(
                div()
                    .flex_none()
                    .flex()
                    .justify_end()
                    .when(column, |control| control.min_w(px(chrome::look().control_column)))
                    .child(row.control),
            );
            line.flex()
                .flex_col()
                .justify_center()
                .gap(len(space::SPACE_4))
                .child(first)
                .children(row.below.map(|below| div().pl(len(indent)).child(below)))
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
                    .child(chrome::row_words(div()).child(section.name()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show(section, cx);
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
    // Settings' rows start at the content's edge, so its headings do too.
    let heading =
        if first { chrome::heading_under_line(text.to_owned(), None) } else { chrome::heading(text.to_owned(), None) };
    heading.px_0()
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
            if let Some(under) = row.group.clone().filter(|under| group.as_ref() != Some(under)) {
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
    #[profiling::function]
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
                .pl(len(space::SPACE_1))
                // Out to the dialog's edge, so the shortcuts' rows can run there; the slabs keep
                // the dialog's padding.
                .mr(len(-space::SPACE_5))
                .pr(len(space::SPACE_5));
        let content =
            if searching { Self::render_found(content, rows, &query) } else { self.render_section(content, rows) };
        // The search field, with its magnifier, as every list's search is (app a bare field).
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
    crate::agents::accounts::refresh_logins(cx);
    let view = cx.new(|cx| {
        let mut view = SettingsView::new(workspace, repos, agent_commands, window, cx);
        view.show(section.unwrap_or(view.section), cx);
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
                if let Some(why) =
                    crate::agents::accounts::name_problem(agent, None, &typed, entity.read(cx).settings())
                {
                    *problem.borrow_mut() = Some(why);
                    window.refresh();
                    return;
                }
                let mut settings = entity.read(cx).settings().clone();
                let Some((id, folder)) = crate::agents::accounts::add(agent, &typed, share.get(), &mut settings) else {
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
                                    .font_weight(theme::weight(text::LABEL))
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
    crate::editor::files_view::ask_name(
        "Rename account",
        String::new(),
        name.to_owned(),
        "Rename",
        window,
        cx,
        move |typed, _, cx| {
            let Some(entity) = workspace.upgrade() else { return Ok(()) };
            if let Some(why) =
                crate::agents::accounts::name_problem(agent, Some(&id), &typed, entity.read(cx).settings())
            {
                return Err(why);
            }
            entity.update(cx, |workspace, cx| {
                workspace.change_settings(|settings| crate::agents::accounts::rename(agent, &id, &typed, settings), cx);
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
