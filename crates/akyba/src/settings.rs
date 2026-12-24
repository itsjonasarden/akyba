//! What Akyba remembers between launches, in `~/Library/Application Support/Akyba/settings.json`.

pub mod devices;
pub mod keymap;
pub mod migrate;
pub mod view;

use std::path::{Path, PathBuf};

use akyba_core::agents::Agent;
use akyba_core::channel::Channel;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "independent on/off switches, each its own JSON field")]
pub struct Settings {
    /// Projects opened before, most recent first, for the welcome screen.
    pub recent_projects: Vec<PathBuf>,
    /// The most recent project in settings written before `recent_projects` existed.
    #[serde(skip_serializing)]
    last_project: Option<PathBuf>,
    /// Tabs show the Claude session's name (or the terminal's title). Off: the folder, or a
    /// name typed by hand.
    pub name_tabs_after_sessions: bool,
    /// A slash command whose first word is a ticket (`/start abc-224`) names the session after it.
    pub rename_sessions_from_commands: bool,
    /// Saving a file runs the project's own formatter on it, when the project has one.
    pub format_on_save: bool,
    /// A notification when an agent needs you (or its turn failed) while Akyba is in the background.
    pub notify_needs_you: bool,
    /// A notification when an agent finishes its turn while Akyba is in the background.
    pub notify_your_turn: bool,
    /// The one switch both kinds had before they were split: read once into the two.
    #[serde(skip_serializing)]
    notifications: Option<bool>,
    /// Akyba's item in the menu bar, with how many agents are waiting for you.
    pub menu_bar: bool,
    /// Akyba opens when you log in to the Mac.
    pub open_at_login: bool,
    /// A new window opens with the panes it had when Akyba last quit.
    pub reopen_panes: bool,
    /// Quitting while an agent works asks first.
    pub ask_before_quitting: bool,
    /// The Mac doesn't sleep while an agent works.
    pub keep_awake: bool,
    /// Each group's panes stay in order of their agents' states: what needs you first, then
    /// finished turns, then work going on, then the rest. Off, nothing moves by itself.
    pub sort_panes_by_state: bool,
    /// A review opened on a commit with no guide yet has another agent than the author write one.
    pub make_guides: bool,
    /// Assistants make their characters' sounds: petted, picked up, set down, and in what they tell you.
    /// Each assistant's own switch, when it has one, wins.
    pub assistant_sounds: bool,
    /// The macOS sound played when an agent needs you (`Tink`); none when missing.
    pub needs_you_sound: Option<String>,
    /// Akyba's Dock icon says how many agents need you.
    pub dock_badge: bool,
    /// A short hint the first time you meet a part the tour couldn't show.
    pub show_hints: bool,
    /// The hints already seen ("Got it"), by name: each shows once.
    pub hints_seen: Vec<String>,
    /// First run's setup was started and not yet finished (Done, Skip all): it shows again on the
    /// next start. Never set for anyone who used Akyba before setup existed.
    pub setup_open: bool,
    /// The version of onboarding last seen (`akyba_core::onboarding::VERSION`); below it, setup
    /// and the tour show once on the next start.
    pub onboarding_seen: u32,
    /// Akyba looks for a new version once a day by itself.
    pub check_for_updates: bool,
    pub appearance: AppearanceSetting,
    /// The theme, by its id in design/tokens.json (`cyberdeck`); missing or unknown (`saturn`, a
    /// theme Akyba once had), the default.
    #[serde(default = "default_theme")]
    pub theme: String,
    /// The text size of terminals and files, in points (⌘+, ⌘−, ⌘0).
    pub text_size: u16,
    /// What starting an agent on a ticket does, per project folder.
    pub projects: std::collections::HashMap<PathBuf, ProjectSettings>,
    /// Shortcuts the user changed, by id (`keymap::SHORTCUTS`): their keys, or empty for none.
    pub keymap: std::collections::BTreeMap<String, String>,
    pub editor: EditorSettings,
    pub terminal: TerminalSettings,
    /// The Claude plan's limits at the foot of the sidebar.
    pub show_usage: bool,
    /// Which tickets the Tickets panel shows.
    pub ticket_filter: akyba_core::tracker::Filter,
    /// The trackers connected, in no particular order. Missing in settings from before there
    /// was a choice: a saved ClickUp token then means ClickUp, so nothing changes for anyone.
    pub trackers: Option<Vec<crate::tracker::Kind>>,
    /// The one tracker settings chose before several could be connected; read once, as `trackers`.
    #[serde(skip_serializing)]
    pub tracker: Option<crate::tracker::Kind>,
    /// A worktree's env files are links to the main checkout's, so every worktree has the same
    /// values (`akyba_core::machines::shared_env`).
    pub share_env_files: bool,
    /// Phones on the person's Tailscale network may ask to use Akyba (Settings → Devices).
    pub phone: bool,
    /// Minutes the Mac must go untouched before phones are notified again: while someone uses it,
    /// they see their agents here (`akyba_core::phone::quiet`). Zero notifies even then.
    pub phone_quiet_minutes: u16,
    /// The panels showing when Akyba last quit or one was shown or hidden; new windows open
    /// with the same.
    pub panels: Panels,
    /// The sidebar follows the focused pane, as its button was left; new windows start with the same.
    pub follow_pane: bool,
    /// The agent picked last (Claude Code or Codex), which new panes start while it's ready.
    pub agent: Option<Agent>,
    /// How panes with an agent show it: its terminal, or its conversation formatted. Missing in
    /// settings from before there was a choice: the terminal, so nothing changes for anyone.
    pub pane_view: akyba_core::agents::conversation::PaneView,
    /// How a conversation's steps between two answers show until one is opened or closed: one line
    /// that sums them up, or every step.
    pub tool_steps: akyba_core::agents::steps::Shown,
    /// Codex shows its status line (model, folder, branch, context, limits) in the sessions Akyba
    /// starts.
    pub codex_status_line: bool,
    /// An agent stopped by its account's limit carries on by itself in another account.
    pub switch_at_limit: bool,
    /// Akyba's simulator tools are in the person's own Antigravity setup (`agy mcp add`), so its
    /// agents can drive the pane's simulator; off removes them. On for everyone until they turn it
    /// off (onboarding may ask instead, through `agent_choice::set_antigravity_tools`).
    pub antigravity_simulator_tools: bool,
    /// Akyba has said once that it added its tools to Antigravity.
    pub antigravity_tools_told: bool,
    /// The right panel was last on its Simulator tab, not the tickets.
    pub simulator_tab: bool,
    /// What starts each agent: its own name, or the person's alias for it (`cdsk`).
    pub agent_commands: AgentCommands,
    /// Logins added besides each agent's own (Settings → Agents), in the order added.
    pub accounts: Vec<akyba_core::agents::accounts::Account>,
    /// The account each agent's new panes start on, by its id; missing, the main one.
    pub default_accounts: std::collections::HashMap<Agent, String>,
    /// What each agent's main account is called, once renamed ("Personal"); missing, "Main".
    pub main_account_names: std::collections::HashMap<Agent, String>,
    /// Claude Code's resume command, as 0.1.29 kept it (`cdsk --resume`): read once into
    /// `agent_commands`.
    #[serde(skip_serializing)]
    claude_resume: Option<String>,
    /// The assistant standing in the window's corner, by its id; missing, the first one.
    pub assistant_shown: Option<String>,
    /// Where it was put down, its top left corner in points from the window's; missing, the
    /// window's bottom right corner.
    pub assistant_spot: Option<[f32; 2]>,
}

/// What Akyba types to start each agent, before what it adds itself (a first message,
/// `--resume …`, Codex's `-p akyba`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentCommands {
    pub claude: String,
    pub codex: String,
    pub antigravity: String,
}

impl Default for AgentCommands {
    fn default() -> Self {
        Self {
            claude: Agent::Claude.program().to_owned(),
            codex: Agent::Codex.program().to_owned(),
            antigravity: Agent::Antigravity.program().to_owned(),
        }
    }
}

impl AgentCommands {
    pub fn get(&self, agent: Agent) -> &str {
        match agent {
            Agent::Claude => &self.claude,
            Agent::Codex => &self.codex,
            Agent::Antigravity => &self.antigravity,
        }
    }

    pub fn set(&mut self, agent: Agent, command: String) {
        match agent {
            Agent::Claude => self.claude = command,
            Agent::Codex => self.codex = command,
            Agent::Antigravity => self.antigravity = command,
        }
    }
}

/// The window's panels around the grid, and whether each is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panels {
    /// The files and changes, on the left (⌘B).
    pub sidebar: bool,
    /// The editor, above the grid (⌘E).
    pub editor: bool,
    /// The side panel on the right (⌘I): your issues, and the simulator on its tab.
    pub tickets: bool,
}

impl Default for Panels {
    fn default() -> Self {
        Self { sidebar: true, editor: true, tickets: false }
    }
}

/// How files look in the editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools, reason = "independent on/off switches, each its own JSON field")]
pub struct EditorSettings {
    /// Long lines wrap at the panel's edge instead of scrolling sideways.
    pub soft_wrap: bool,
    pub line_numbers: bool,
    /// Faint lines down each level of indentation.
    pub indent_guides: bool,
    /// Spaces and tabs drawn as faint dots and arrows.
    pub show_whitespace: bool,
    /// Columns per indent, where the file doesn't say.
    pub tab_size: u8,
}

/// The editor settings in force, for every editor in every window.
impl gpui_kit::Global for EditorSettings {}

impl Default for EditorSettings {
    fn default() -> Self {
        Self { soft_wrap: false, line_numbers: true, indent_guides: true, show_whitespace: false, tab_size: 2 }
    }
}

/// How the terminals behave.
#[expect(clippy::struct_excessive_bools, reason = "independent on/off switches, each its own JSON field")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    /// Option sends Escape before the key (Meta, as shells and editors expect) instead of typing
    /// the character the keyboard layout puts on it.
    pub option_as_meta: bool,
    /// Selecting text copies it, as soon as the mouse is let go.
    pub copy_on_select: bool,
    /// A plain click opens a link printed in a terminal, not only ⌘-click.
    pub open_links_with_click: bool,
    /// Panes keep `narrowest_pane` characters at least, and the grid scrolls sideways when more
    /// are in a row than fit. Off: every pane is squeezed into the window.
    pub scroll_grid: bool,
    /// How many characters wide a pane stays at least, while the grid scrolls. Zero, as an
    /// earlier Akyba wrote "Fit", squeezes them all in.
    pub narrowest_pane: u16,
    /// How far apart a terminal's lines are.
    pub line_spacing: LineSpacing,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        Self {
            option_as_meta: false,
            copy_on_select: false,
            open_links_with_click: true,
            scroll_grid: true,
            narrowest_pane: NARROWEST_PANE,
            line_spacing: LineSpacing::Compact,
        }
    }
}

/// How far apart a terminal's lines are: compact, 14 on 12, or comfortable, 18 on 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineSpacing {
    #[default]
    Compact,
    Comfortable,
}

impl LineSpacing {
    /// The line height as a multiple of the text size.
    pub fn multiple(self) -> f32 {
        match self {
            Self::Compact => akyba_terminal::element::COMPACT_LINES,
            Self::Comfortable => akyba_terminal::element::COMFORTABLE_LINES,
        }
    }
}

/// Wide enough for what most programs expect of a terminal.
pub const NARROWEST_PANE: u16 = 80;

/// How a project starts an agent on a ticket. Kept in Akyba's settings, never in the
/// project's repository.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectSettings {
    /// Run in the new pane to start Claude Code, with `{issue}` (ABC-236; the older `{ticket}` too) and
    /// `{title}` filled in.
    pub ticket_command: String,
    /// The same, to start Codex.
    pub codex_command: String,
    /// The same, to start Antigravity.
    pub antigravity_command: String,
    /// Akyba makes a git worktree per ticket and opens the pane in it. Off when the command sets
    /// up its own (a skill that creates worktrees, for example).
    pub create_worktree: bool,
    /// Which tickets the repo shows, per tracker. Nothing saved is everything assigned to you.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub ticket_scope: std::collections::BTreeMap<crate::tracker::Kind, akyba_core::tracker::Scope>,
    /// The first message an agent started on a pull request gets, with `{number}`, `{title}`,
    /// `{branch}` and `{url}` filled in; empty starts it without one.
    pub pull_request_message: String,
}

impl Default for ProjectSettings {
    fn default() -> Self {
        Self {
            ticket_command: Agent::Claude.ticket_command().to_owned(),
            codex_command: Agent::Codex.ticket_command().to_owned(),
            antigravity_command: Agent::Antigravity.ticket_command().to_owned(),
            create_worktree: true,
            ticket_scope: std::collections::BTreeMap::new(),
            pull_request_message: akyba_core::git::open_pull_requests::FIRST_MESSAGE.to_owned(),
        }
    }
}

impl ProjectSettings {
    /// What starts `agent` on a ticket, as the project has it.
    pub fn command(&self, agent: Agent) -> &str {
        match agent {
            Agent::Claude => &self.ticket_command,
            Agent::Codex => &self.codex_command,
            Agent::Antigravity => &self.antigravity_command,
        }
    }

    /// The command that starts `agent` on `ticket`, quoted for the shell where filled in. `{issue}`
    /// and the older `{ticket}` both stand for its id.
    pub fn command_for(&self, agent: Agent, ticket: &str, title: &str) -> String {
        self.command(agent)
            .replace("{issue}", &shell_quote(ticket))
            .replace("{ticket}", &shell_quote(ticket))
            .replace("{title}", &shell_quote(title))
    }
}

/// `text` as one shell word: as is when it is plain, else in single quotes.
pub fn shell_quote(text: &str) -> String {
    if !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:@".contains(c)) {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// Light or dark, or whichever macOS is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceSetting {
    #[default]
    System,
    Light,
    Dark,
}

impl AppearanceSetting {
    /// The appearance to draw in, given the one macOS is in.
    pub fn resolve(self, system: akyba_design::Appearance) -> akyba_design::Appearance {
        match self {
            Self::System => system,
            Self::Light => akyba_design::Appearance::Light,
            Self::Dark => akyba_design::Appearance::Dark,
        }
    }
}

/// The theme a fresh install starts in, as design/tokens.json names it.
fn default_theme() -> String {
    akyba_design::DEFAULT_THEME.to_owned()
}

/// How long the Mac goes untouched before phones are notified again, unless Settings says otherwise:
/// `akyba_core::phone::quiet::QUIET_AFTER`, in minutes.
pub const PHONE_QUIET_MINUTES: u16 = 5;

/// The text size terminals and files start at, and go back to with ⌘0.
pub const TEXT_SIZE: u16 = 12;

/// The smallest and largest text sizes ⌘− and ⌘+ go to.
pub const TEXT_SIZES: std::ops::RangeInclusive<u16> = 9..=24;

impl Default for Settings {
    fn default() -> Self {
        Self {
            recent_projects: Vec::new(),
            last_project: None,
            name_tabs_after_sessions: true,
            rename_sessions_from_commands: true,
            format_on_save: true,
            notify_needs_you: true,
            notify_your_turn: true,
            notifications: None,
            menu_bar: true,
            open_at_login: false,
            reopen_panes: true,
            ask_before_quitting: true,
            keep_awake: false,
            sort_panes_by_state: false,
            make_guides: true,
            needs_you_sound: None,
            assistant_sounds: true,
            dock_badge: true,
            show_hints: true,
            hints_seen: Vec::new(),
            setup_open: false,
            onboarding_seen: 0,
            check_for_updates: true,
            appearance: AppearanceSetting::System,
            theme: default_theme(),
            text_size: TEXT_SIZE,
            projects: std::collections::HashMap::new(),
            keymap: std::collections::BTreeMap::new(),
            editor: EditorSettings::default(),
            terminal: TerminalSettings::default(),
            show_usage: true,
            ticket_filter: akyba_core::tracker::Filter::default(),
            trackers: None,
            tracker: None,
            share_env_files: true,
            phone: false,
            phone_quiet_minutes: PHONE_QUIET_MINUTES,
            panels: Panels::default(),
            follow_pane: false,
            agent: None,
            pane_view: akyba_core::agents::conversation::PaneView::Terminal,
            tool_steps: akyba_core::agents::steps::Shown::Collapsed,
            codex_status_line: false,
            switch_at_limit: true,
            antigravity_simulator_tools: true,
            antigravity_tools_told: false,
            simulator_tab: false,
            agent_commands: AgentCommands::default(),
            accounts: Vec::new(),
            default_accounts: std::collections::HashMap::new(),
            main_account_names: std::collections::HashMap::new(),
            claude_resume: None,
            assistant_shown: None,
            assistant_spot: None,
        }
    }
}

/// Where Akyba keeps what it remembers, Akyba Test in a folder of its own. Tests and spikes point it
/// at theirs.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("AKYBA_USER_DATA") {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME")?;
    Some(Channel::current().data_dir(Path::new(&home)))
}

/// The released app's folder, for Akyba Test, which only ever reads it.
pub fn released_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Channel::current().is_test().then(|| Channel::Released.data_dir(Path::new(&home)))
}

/// Saves a file only this user can read (tokens, the devices allowed), off the main thread. Saves
/// go one at a time and the newest wins, and each replaces the file whole, so two close together
/// never leave a mix of both, or half of one.
pub fn save_private(path: PathBuf, text: String, cx: &gpui_kit::App) {
    use gpui_kit::AppContext as _;
    static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    static WRITTEN: std::sync::Mutex<std::collections::BTreeMap<PathBuf, u64>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    let turn = ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    cx.background_spawn(async move {
        let mut written = WRITTEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if written.get(&path).is_some_and(|newer| *newer > turn) {
            return;
        }
        match replace_private(&path, &text) {
            Ok(()) => {
                written.insert(path, turn);
            }
            Err(error) => eprintln!("Settings: couldn't save {}: {error}", path.display()),
        }
    })
    .detach();
}

fn replace_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let beside = path.with_extension("new");
    let mut file = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&beside)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&beside, path)
}

fn file() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("settings.json"))
}

/// The settings last read, and the size and time of the file they were read from.
type Loaded = (PathBuf, u64, std::time::SystemTime, Settings);
static LOADED: std::sync::Mutex<Option<Loaded>> = std::sync::Mutex::new(None);

/// The saved settings. Read again only when the file changed (by its size and time) since the last
/// read: some views ask on every frame they draw, and start asks a dozen times.
#[profiling::function]
pub fn load() -> Settings {
    file().map_or_else(Settings::default, load_from)
}

fn load_from(path: PathBuf) -> Settings {
    if let Some(settings) = unwritten(&path) {
        return settings;
    }
    let (len, modified) = stamp(&path);
    let mut loaded = LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((at, was_len, was_modified, settings)) = loaded.as_ref()
        && *at == path
        && *was_len == len
        && *was_modified == modified
    {
        return settings.clone();
    }
    let settings = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .map(upgrade)
        .unwrap_or_default();
    *loaded = Some((path, len, modified, settings.clone()));
    settings
}

/// The settings file's size and time, which change when it's written; a missing file has its own.
fn stamp(path: &Path) -> (u64, std::time::SystemTime) {
    std::fs::metadata(path)
        .ok()
        .and_then(|meta| Some((meta.len(), meta.modified().ok()?)))
        .unwrap_or((u64::MAX, std::time::SystemTime::UNIX_EPOCH))
}

/// Settings written by an older Akyba, in today's terms.
fn upgrade(mut settings: Settings) -> Settings {
    // Before needs-you and your-turn notifications were apart: both follow the one switch.
    if let Some(on) = settings.notifications.take() {
        settings.notify_needs_you = on;
        settings.notify_your_turn = on;
    }
    // Before several trackers: the one chosen becomes the list, and None an empty one.
    if let Some(kind) = settings.tracker.take()
        && settings.trackers.is_none()
    {
        settings.trackers = Some([kind].into_iter().filter(|kind| *kind != crate::tracker::Kind::None).collect());
    }
    // 0.1.29 kept only Claude Code's resume command; what comes before `--resume` starts it.
    if let Some(resume) = settings.claude_resume.take()
        && let Some(command) = resume.trim().strip_suffix("--resume").map(str::trim)
        && !command.is_empty()
        && settings.agent_commands == AgentCommands::default()
    {
        command.clone_into(&mut settings.agent_commands.claude);
    }
    settings
}

impl Settings {
    /// Whether macOS is to tell of an agent that's come to `state`, by the switch for its kind
    /// (Settings → General): needing you, its turn failing among them, or its turn done.
    pub fn notifies(&self, state: akyba_core::agents::state::AgentState) -> bool {
        use akyba_core::agents::state::AgentState;
        match state {
            AgentState::NeedsYou | AgentState::Error => self.notify_needs_you,
            AgentState::YourTurn => self.notify_your_turn,
            AgentState::Shell | AgentState::Idle | AgentState::Working => false,
        }
    }

    /// How `project` starts agents on tickets.
    pub fn project(&self, project: &Path) -> ProjectSettings {
        self.projects.get(project).cloned().unwrap_or_default()
    }
}

/// How many projects the welcome screen offers.
const RECENT: usize = 8;

impl Settings {
    /// Recent projects that still exist, most recent first.
    pub fn recent(&self) -> Vec<PathBuf> {
        let mut recent = self.recent_projects.clone();
        if recent.is_empty() {
            recent.extend(self.last_project.clone());
        }
        recent.retain(|path| path.is_dir());
        akyba_core::files::shown_path::distinct(recent)
    }

    fn remember(&mut self, project: &Path) {
        let mut recent = self.recent();
        recent.retain(|path| !akyba_core::files::shown_path::same_folder(path, project));
        recent.insert(0, project.to_owned());
        recent.truncate(RECENT);
        self.recent_projects = recent;
    }
}

pub fn remember_project(project: &Path) {
    let mut settings = load();
    settings.remember(project);
    save(&settings);
}

#[profiling::function]
/// Saves the settings. The file is written on a thread of its own, the newest save winning, so a
/// switch flipped doesn't wait for the disk; until it lands, `load` answers with what was saved.
/// Quitting and closing a window wait for it (`flush`).
pub fn save(settings: &Settings) {
    if let Some(path) = file() {
        save_to(path, settings);
    }
}

fn save_to(path: PathBuf, settings: &Settings) {
    let Ok(text) = serde_json::to_string_pretty(settings) else { return };
    let Some(writer) = writer() else {
        write_settings(&path, &text);
        return;
    };
    let mut state = writer.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    state.latest = Some((path.clone(), settings.clone()));
    state.pending = Some((path, text));
    writer.changed.notify_all();
}

/// The settings saved and not yet on the disk, which `load` answers with instead of the file.
fn unwritten(path: &Path) -> Option<Settings> {
    let writer = WRITER.get().copied().flatten()?;
    let state = writer.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (at, settings) = state.latest.as_ref()?;
    (at == path).then(|| settings.clone())
}

/// Writes the file, and has the next `load` read it.
fn write_settings(path: &Path, text: &str) {
    if let Some(dir) = path.parent()
        && std::fs::create_dir_all(dir).is_ok()
    {
        let _ = std::fs::write(path, text);
    }
    // A save within the file time's precision, of the same length, would otherwise look unchanged.
    *LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
}

/// Waits until every save has reached the disk: before quitting, and as a window closes.
pub fn flush() {
    let Some(writer) = WRITER.get().copied().flatten() else { return };
    let mut state = writer.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    while state.latest.is_some() {
        state = writer.changed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
    }
}

/// The settings file's writer: the newest text not taken yet, and the newest settings saved, kept
/// until the disk has them.
#[derive(Default)]
struct WriterState {
    pending: Option<(PathBuf, String)>,
    latest: Option<(PathBuf, Settings)>,
}

struct Writer {
    state: std::sync::Mutex<WriterState>,
    changed: std::sync::Condvar,
}

static WRITER: std::sync::OnceLock<Option<&'static Writer>> = std::sync::OnceLock::new();

/// The writer's thread, started on the first save; none when it couldn't start, and saves are written
/// where they're made.
fn writer() -> Option<&'static Writer> {
    *WRITER.get_or_init(|| {
        let writer: &'static Writer =
            Box::leak(Box::new(Writer { state: std::sync::Mutex::default(), changed: std::sync::Condvar::new() }));
        let spawned = std::thread::Builder::new().name("settings-writer".into()).spawn(move || {
            loop {
                let (path, text) = {
                    let mut state = writer.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    loop {
                        if let Some(next) = state.pending.take() {
                            break next;
                        }
                        state = writer.changed.wait(state).unwrap_or_else(std::sync::PoisonError::into_inner);
                    }
                };
                write_settings(&path, &text);
                let mut state = writer.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if state.pending.is_none() {
                    state.latest = None;
                    writer.changed.notify_all();
                }
            }
        });
        match spawned {
            Ok(_) => Some(writer),
            Err(error) => {
                eprintln!("Settings: couldn't start their writer: {error}");
                None
            }
        }
    })
}

/// The folder to open straight away: `AKYBA_PROJECT`, else the folder Akyba was started in from
/// a terminal. `None` (started from Finder, the Dock or Spotlight, which start apps in `/`) shows
/// the welcome screen instead.
pub fn startup_project() -> Option<PathBuf> {
    if let Some(project) = std::env::var_os("AKYBA_PROJECT") {
        return Some(PathBuf::from(project));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    std::env::current_dir().ok().filter(|dir| dir != Path::new("/") && Some(dir) != home.as_ref())
}

#[cfg(test)]
mod tests {
    use akyba_design::Appearance;

    #[test]
    fn a_save_reads_back_at_once_and_is_on_the_disk_after_a_flush() {
        let dir = std::env::temp_dir().join(format!("akyba-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        let mut settings = Settings::default();
        // Many saves in a row, each the same length: the file's time and size can't tell them apart.
        for round in 0..200 {
            settings.format_on_save = round % 2 == 0;
            save_to(path.clone(), &settings);
            assert_eq!(load_from(path.clone()).format_on_save, settings.format_on_save, "save {round} reads back");
        }
        // As quitting does, right after the last save.
        flush();
        let on_disk: Settings = serde_json::from_str(&std::fs::read_to_string(&path).expect("written")).expect("reads");
        assert_eq!(on_disk.format_on_save, settings.format_on_save, "the last save landed");
        assert_eq!(load_from(path.clone()).format_on_save, settings.format_on_save);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_private_file_is_replaced_whole_and_only_yours() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = std::env::temp_dir().join(format!("akyba-private-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let path = dir.join("phones.json");
        std::fs::write(&path, "an older, longer file anyone could read").expect("writes");
        replace_private(&path, "{}").expect("replaces");
        assert_eq!(std::fs::read_to_string(&path).expect("reads"), "{}");
        let mode = std::fs::metadata(&path).expect("is there").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_one_tracker_chosen_before_becomes_the_list() {
        use crate::tracker::Kind;
        let read = |json: &str| upgrade(serde_json::from_str::<Settings>(json).expect("reads")).trackers;
        assert_eq!(read(r#"{"tracker": "jira"}"#), Some(vec![Kind::Jira]));
        assert_eq!(read(r#"{"tracker": "none"}"#), Some(Vec::new()), "chosen none stays none");
        assert_eq!(read("{}"), None, "never chosen: the saved ClickUp token decides later");
        assert_eq!(read(r#"{"trackers": ["linear", "jira"]}"#), Some(vec![Kind::Linear, Kind::Jira]));
        assert_eq!(
            read(r#"{"tracker": "clickup", "trackers": ["linear"]}"#),
            Some(vec![Kind::Linear]),
            "the list wins"
        );
        let written =
            serde_json::to_value(upgrade(serde_json::from_str::<Settings>(r#"{"tracker": "jira"}"#).expect("reads")))
                .expect("writes");
        assert!(written.get("tracker").is_none(), "the old key isn't written again");
        assert_eq!(written["trackers"], serde_json::json!(["jira"]));
    }

    use super::*;

    #[test]
    fn appearance_follows_the_system_unless_chosen() {
        assert_eq!(AppearanceSetting::System.resolve(Appearance::Light), Appearance::Light);
        assert_eq!(AppearanceSetting::Dark.resolve(Appearance::Light), Appearance::Dark);
        assert_eq!(AppearanceSetting::Light.resolve(Appearance::Dark), Appearance::Light);
    }

    #[test]
    fn settings_saved_before_appearance_existed_still_load() {
        let settings: Settings = serde_json::from_str(r#"{"name_tabs_after_sessions": false}"#).expect("loads");
        assert_eq!(settings.appearance, AppearanceSetting::System);
        assert!(!settings.name_tabs_after_sessions);
    }

    #[test]
    fn a_fresh_install_starts_in_cyberdeck_and_a_theme_that_is_gone_falls_back_to_it() {
        let fresh: Settings = serde_json::from_str("{}").expect("loads");
        assert_eq!(fresh.theme, akyba_design::DEFAULT_THEME);
        // Saturn, the glass theme, was dropped: a settings file that chose it still loads, and
        // draws in the default (akyba-design's an_unknown_theme_is_the_default_one).
        let chosen: Settings = serde_json::from_str(r#"{"theme": "saturn"}"#).expect("loads");
        assert!(!akyba_design::THEMES.iter().any(|theme| theme.id == chosen.theme));
    }

    #[test]
    fn the_one_notifications_switch_becomes_both() {
        use akyba_core::agents::state::AgentState;
        let read = |json: &str| upgrade(serde_json::from_str::<Settings>(json).expect("reads"));
        let off = read(r#"{"notifications": false}"#);
        assert!(!off.notify_needs_you && !off.notify_your_turn, "off stays off for both");
        let on = read(r#"{"notifications": true, "notify_your_turn": false}"#);
        assert!(on.notify_needs_you && on.notify_your_turn, "the old switch decides both");
        let fresh = read("{}");
        assert!(fresh.notify_needs_you && fresh.notify_your_turn);
        assert!(!serde_json::to_string(&off).expect("saves").contains("\"notifications\""));
        let only_needs_you = read(r#"{"notify_your_turn": false}"#);
        assert!(only_needs_you.notifies(AgentState::NeedsYou));
        assert!(only_needs_you.notifies(AgentState::Error), "a failed turn needs you too");
        assert!(!only_needs_you.notifies(AgentState::YourTurn));
        assert!(!fresh.notifies(AgentState::Working));
        let only_your_turn = read(r#"{"notify_needs_you": false}"#);
        assert!(only_your_turn.notifies(AgentState::YourTurn) && !only_your_turn.notifies(AgentState::NeedsYou));
    }

    #[test]
    fn a_resume_command_of_your_own_becomes_what_starts_claude() {
        let settings: Settings = serde_json::from_str(r#"{"claude_resume": "cdsk --resume"}"#).expect("loads");
        let settings = upgrade(settings);
        assert_eq!(
            (settings.agent_commands.claude.as_str(), settings.agent_commands.codex.as_str()),
            ("cdsk", "codex")
        );
        let plain: Settings = serde_json::from_str(r#"{"claude_resume": "claude --resume"}"#).expect("loads");
        assert_eq!(upgrade(plain).agent_commands, AgentCommands::default());
        assert!(!serde_json::to_string(&settings).expect("saves").contains("claude_resume"));
    }

    #[test]
    fn panels_open_as_they_were_left() {
        let before: Settings = serde_json::from_str("{}").expect("loads");
        assert_eq!(before.panels, Panels { sidebar: true, editor: true, tickets: false });
        let closed: Settings = serde_json::from_str(r#"{"panels": {"editor": false}}"#).expect("loads");
        assert_eq!(closed.panels, Panels { sidebar: true, editor: false, tickets: false });
    }

    #[test]
    fn recent_projects_keep_the_latest_first_without_duplicates() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::create_dir_all(&a).expect("a");
        std::fs::create_dir_all(&b).expect("b");
        let mut settings = Settings::default();
        settings.remember(&a);
        settings.remember(&b);
        settings.remember(&a);
        assert_eq!(settings.recent(), [a.clone(), b]);
    }

    #[test]
    fn an_old_last_project_becomes_the_first_recent_one() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let text = format!(r#"{{"last_project": {:?}}}"#, dir.path());
        let settings: Settings = serde_json::from_str(&text).expect("loads");
        assert_eq!(settings.recent(), [dir.path().to_owned()]);
    }

    #[test]
    fn ticket_commands_are_filled_in_and_quoted() {
        let project = ProjectSettings {
            ticket_command: "claude -n {ticket} \"/start {ticket}\"".to_owned(),
            create_worktree: false,
            ..ProjectSettings::default()
        };
        assert_eq!(project.command_for(Agent::Claude, "ABC-236", "x"), "claude -n ABC-236 \"/start ABC-236\"");
        assert_eq!(project.command_for(Agent::Codex, "ABC-236", "x"), "codex");
        let issue = ProjectSettings { ticket_command: "claude -n {issue}".to_owned(), ..ProjectSettings::default() };
        assert_eq!(issue.command_for(Agent::Claude, "ABC-236", "x"), "claude -n ABC-236");
        let titled = ProjectSettings { ticket_command: "echo {title}".to_owned(), ..ProjectSettings::default() };
        assert_eq!(titled.command_for(Agent::Claude, "ABC-1", "Don't break; rm -rf"), "echo 'Don'\\''t break; rm -rf'");
    }
}
