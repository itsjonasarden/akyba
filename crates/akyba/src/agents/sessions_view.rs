//! Search sessions: every Claude Code and Codex session on this Mac, newest first, found by what you
//! asked in it, its title, its folder or its branch (`akyba_core::agents::past_sessions`,
//! `akyba_core::agents::codex_sessions`). Picking one resumes it in a new pane in its folder, with its own
//! agent, or goes to the pane it's already open in.

use std::sync::{LazyLock, Mutex};

use akyba_core::agents::Agent;
use akyba_core::agents::past_sessions::{Index, Session};
use akyba_core::grid::layout::TabId;
use akyba_design::{color, radius, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::Workspace;
use akyba_design::text;

/// The sessions read so far, kept for the next search so only changed transcripts are read again.
static INDEX: LazyLock<Mutex<Index>> = LazyLock::new(|| Mutex::new(Index::default()));
static CODEX_INDEX: LazyLock<Mutex<akyba_core::agents::codex_sessions::Index>> =
    LazyLock::new(|| Mutex::new(akyba_core::agents::codex_sessions::Index::default()));
/// The same for each added account that keeps its sessions in a folder of its own, by its folder.
static ACCOUNT_INDEXES: LazyLock<Mutex<std::collections::HashMap<std::path::PathBuf, AccountIndex>>> =
    LazyLock::new(Mutex::default);

/// One account folder's sessions read so far, as its agent keeps them.
enum AccountIndex {
    Claude(Index),
    Codex(akyba_core::agents::codex_sessions::Index),
}

/// The sessions in an added account's own folder, read again where they changed, each marked
/// with the account.
fn account_sessions(agent: Agent, account: &str, folder: &std::path::Path) -> Vec<Session> {
    let mut indexes = ACCOUNT_INDEXES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let index = indexes.entry(folder.to_owned()).or_insert_with(|| match agent {
        Agent::Codex => AccountIndex::Codex(akyba_core::agents::codex_sessions::Index::default()),
        _ => AccountIndex::Claude(Index::default()),
    });
    let sessions = match index {
        AccountIndex::Claude(index) => index.refresh(folder),
        AccountIndex::Codex(index) => index.refresh(folder),
    };
    sessions.into_iter().map(|session| Session { account: Some(account.to_owned()), ..session }).collect()
}
static ANTIGRAVITY_INDEX: LazyLock<Mutex<akyba_core::agents::antigravity_sessions::Index>> =
    LazyLock::new(|| Mutex::new(akyba_core::agents::antigravity_sessions::Index::default()));

/// Where Akyba keeps the folder each Antigravity conversation it started ran in: Antigravity
/// doesn't write it down, and a session is resumed there.
fn antigravity_folders_file() -> Option<std::path::PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join("antigravity-folders.json"))
}

fn antigravity_folders() -> std::collections::HashMap<String, std::path::PathBuf> {
    antigravity_folders_file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Remembers the folder an Antigravity conversation runs in, once.
pub fn remember_antigravity_folder(conversation: &str, folder: &std::path::Path) {
    let Some(path) = antigravity_folders_file() else { return };
    let mut folders = antigravity_folders();
    if folders.get(conversation).is_some_and(|known| known == folder) {
        return;
    }
    folders.insert(conversation.to_owned(), folder.to_owned());
    if let Ok(text) = serde_json::to_string_pretty(&folders) {
        let _ = std::fs::write(path, text);
    }
}

/// The most rows shown; a search narrows them.
const SHOWN: usize = 80;

pub struct SessionsView {
    workspace: WeakEntity<Workspace>,
    query: Entity<InputState>,
    /// `None` while they're read.
    sessions: Option<Vec<Session>>,
    /// Sessions open in a pane, by their id.
    open: Vec<(String, TabId)>,
    /// Both agents are on this Mac, so each row says whose session it is.
    both: bool,
    /// Accounts' names by agent and id, for agents with more than one: each row says which.
    account_names: std::collections::HashMap<(Agent, String), String>,
    _query_events: Subscription,
}

impl SessionsView {
    fn new(
        workspace: WeakEntity<Workspace>,
        open: Vec<(String, TabId)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // A spike can type the search.
        let typed = std::env::var("AKYBA_SESSIONS_QUERY").unwrap_or_default();
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search what you asked, titles, folders and branches")
                .default_value(typed)
        });
        let query_events = cx.subscribe(&query, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let settings = crate::settings::load();
        let own_folders = crate::agents::accounts::own_session_folders(&settings);
        cx.spawn(async move |this, cx| {
            let sessions = cx
                .background_spawn(async move {
                    let home = akyba_core::agents::prompts::claude_home();
                    let mut index = INDEX.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let mut sessions = home.map(|home| index.refresh(&home)).unwrap_or_default();
                    if let Some(home) = Agent::Codex.home().filter(|home| home.is_dir()) {
                        let mut codex = CODEX_INDEX.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        sessions.extend(codex.refresh(&home));
                    }
                    if let Some(home) = Agent::Antigravity.home().filter(|home| home.is_dir()) {
                        let mut antigravity =
                            ANTIGRAVITY_INDEX.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        sessions.extend(antigravity.refresh(&home, &antigravity_folders()));
                    }
                    // The accounts with sessions of their own, then which account each of the main
                    // folder's sessions started on, as far as Akyba saw.
                    for (agent, account, folder) in &own_folders {
                        sessions.extend(account_sessions(*agent, account, folder));
                    }
                    let started_on = crate::agents::accounts::session_accounts();
                    for session in &mut sessions {
                        if session.account.is_none() {
                            session.account = Some(
                                started_on
                                    .get(&session.id)
                                    .cloned()
                                    .unwrap_or_else(|| akyba_core::agents::accounts::MAIN.to_owned()),
                            );
                        }
                    }
                    sessions.sort_by_key(|session| std::cmp::Reverse(session.modified));
                    sessions
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.sessions = Some(sessions);
                cx.notify();
            });
        })
        .detach();
        let both = crate::agents::agent_choice::ready(cx).len() > 1;
        let account_names = Agent::ALL
            .into_iter()
            .flat_map(|agent| {
                let accounts = crate::agents::accounts::of(agent, &settings);
                let several = accounts.len() > 1;
                accounts.into_iter().filter(move |_| several).map(move |choice| ((agent, choice.id), choice.name))
            })
            .collect();
        Self { workspace, query, sessions: None, open, both, account_names, _query_events: query_events }
    }

    fn row(&self, index: usize, session: &Session, query: &str) -> impl IntoElement + use<> {
        let pane = self.open.iter().find(|(id, _)| *id == session.id).map(|(_, tab)| *tab);
        let folder = session.cwd.clone().filter(|cwd| cwd.is_dir());
        let mut place: Vec<String> = Vec::new();
        // Whose, when this Mac runs both.
        if self.both {
            place.push(session.agent.name().to_owned());
        }
        // Which account, when the agent has more than one.
        if let Some(name) = session.account.as_ref().and_then(|id| self.account_names.get(&(session.agent, id.clone())))
        {
            place.push(name.clone());
        }
        if let Some(cwd) = &session.cwd {
            place.push(
                cwd.file_name().map_or_else(|| cwd.display().to_string(), |name| name.to_string_lossy().into_owned()),
            );
        }
        place.extend(session.branch.clone());
        place.extend(session.pull_request.map(|number| format!("#{number}")));
        let when = session.modified.map(when).unwrap_or_default();
        // Antigravity resumes a conversation from any folder: one whose folder isn't known, here.
        let here = session.agent == Agent::Antigravity && session.cwd.is_none();
        let (what, usable) = match (pane, &folder) {
            (Some(_), _) => ("Open in a pane", true),
            (None, Some(_)) => ("Resume", true),
            (None, None) if here => ("Resume here", true),
            (None, None) => ("Its folder is gone", false),
        };
        let snippet = session.snippet(query).map(|prompt| prompt.lines().next().unwrap_or_default().to_owned());
        let row = div()
            .id(("session", index))
            .flex()
            .flex_col()
            .gap(len(space::SPACE_0))
            .px(len(space::SPACE_2))
            .py(len(space::SPACE_1))
            .rounded(theme::corner(radius::RADIUS_SM))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_scale(text::LABEL)
                            .font_weight(theme::weight(text::LABEL))
                            .text_color(if usable {
                                crate::chrome::row_name(false)
                            } else {
                                theme::color(color::INK_FAINT)
                            })
                            .child(session.title.clone()),
                    )
                    .child(
                        div().flex_none().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).child(when),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(110.))
                            .text_right()
                            .text_scale(text::META)
                            .text_color(if pane.is_some() {
                                theme::word(color::BLUE)
                            } else {
                                theme::color(color::INK_MUTED)
                            })
                            .child(what),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(len(space::SPACE_2))
                    .text_scale(text::META)
                    .child(div().flex_none().text_color(theme::color(color::INK_FAINT)).child(place.join(" · ")))
                    .children(snippet.map(|snippet| {
                        div().flex_1().min_w_0().truncate().text_color(theme::color(color::INK_MUTED)).child(snippet)
                    })),
            );
        if !usable {
            return row;
        }
        let workspace = self.workspace.clone();
        let (id, agent, account) = (session.id.clone(), session.agent, session.account.clone());
        row.cursor_pointer().hover(|s| s.bg(theme::fill_hover())).on_click(move |_, window, cx| {
            let _ = workspace.update(cx, |workspace, cx| match (pane, &folder) {
                (Some(tab), _) => workspace.go_to_tab(tab, window, cx),
                (None, Some(folder)) => workspace.resume_session_on(folder, agent, &id, account.clone(), window, cx),
                (None, None) => {
                    let here = workspace.project_path().to_owned();
                    workspace.resume_session_on(&here, agent, &id, account.clone(), window, cx);
                }
            });
            window.close_dialog(cx);
        })
    }
}

impl Render for SessionsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.query.read(cx).value().trim().to_owned();
        let mut list = div().id("sessions").flex().flex_col().gap(len(space::SPACE_0)).h(px(480.)).overflow_y_scroll();
        let quiet = |text: String| {
            div()
                .py(len(space::SPACE_3))
                .px(len(space::SPACE_2))
                .text_scale(text::LABEL)
                .text_color(theme::color(color::INK_MUTED))
                .child(text)
        };
        match &self.sessions {
            None => list = list.child(quiet("Reading the sessions…".to_owned())),
            Some(sessions) => {
                let found: Vec<&Session> = sessions.iter().filter(|session| session.matches(&query)).collect();
                if found.is_empty() {
                    let said = if sessions.is_empty() { "No sessions on this Mac yet." } else { "No session matches." };
                    list = list.child(quiet(said.to_owned()));
                }
                for (index, session) in found.iter().take(SHOWN).enumerate() {
                    list = list.child(self.row(index, session, &query));
                }
                if found.len() > SHOWN {
                    list = list.child(quiet(format!("{} more: search to narrow them down.", found.len() - SHOWN)));
                }
            }
        }
        div().flex().flex_col().gap(len(space::SPACE_3)).child(crate::chrome::search_field(&self.query)).child(list)
    }
}

/// How long ago something changed, in words.
fn when(modified: std::time::SystemTime) -> String {
    let seconds = modified.elapsed().map_or(0, |elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX));
    match seconds {
        ..60 => "just now".to_owned(),
        60..3_600 => format!("{} min ago", seconds / 60),
        3_600..86_400 => format!("{} h ago", seconds / 3_600),
        _ => crate::git::worktrees_view::ago(seconds),
    }
}

/// Opens Search sessions; `open` are the sessions panes run now, by id.
pub fn open(workspace: WeakEntity<Workspace>, open: Vec<(String, TabId)>, window: &mut Window, cx: &mut gpui_kit::App) {
    let view = cx.new(|cx| SessionsView::new(workspace, open, window, cx));
    let field = view.read(cx).query.clone();
    chrome::open_dialog_at(&field, window, cx, move |dialog, _, _| {
        chrome::dialog(dialog, "Search sessions", akyba_design::size::DIALOG_LARGE, view.clone())
    });
}
