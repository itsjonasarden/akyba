//! The accounts each agent can start on (Settings → Agents): the agent's own login, the main
//! account, and the ones added in Akyba (`akyba_core::agents::accounts`). Which ones there are and their
//! names are settings; who each is logged in as is asked of the agents, off the main thread.

use std::collections::HashMap;
use std::path::PathBuf;

use akyba_core::agents::Agent;
use akyba_core::agents::accounts::{self, Account, MAIN};
use akyba_core::agents::routines::Routine;
use akyba_core::machines::identity::{self, Identity, Unread};
use akyba_core::phone::protocol::AccountRow;
use gpui_kit::{App, AppContext as _, Global};

use crate::settings::{self, Settings};

/// What the main account is called until it's renamed.
const MAIN_NAME: &str = "Main";

/// One account an agent can start on, as lists show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

/// `agent`'s accounts, the main one first; only the main one for an agent that can't have others.
pub fn of(agent: Agent, settings: &Settings) -> Vec<Choice> {
    let main = Choice { id: MAIN.to_owned(), name: main_name(agent, settings) };
    let added = settings
        .accounts
        .iter()
        .filter(|account| account.agent == agent && accounts::can_add(agent))
        .map(|account| Choice { id: account.id.clone(), name: account.name.clone() });
    std::iter::once(main).chain(added).collect()
}

/// What `agent`'s main account is called.
pub fn main_name(agent: Agent, settings: &Settings) -> String {
    settings.main_account_names.get(&agent).cloned().unwrap_or_else(|| MAIN_NAME.to_owned())
}

/// The account new `agent` panes start on: the one chosen in Settings while it's still there, else
/// the main one.
pub fn default_for(agent: Agent, settings: &Settings) -> String {
    settings
        .default_accounts
        .get(&agent)
        .filter(|id| settings.accounts.iter().any(|account| account.agent == agent && &account.id == *id))
        .cloned()
        .unwrap_or_else(|| MAIN.to_owned())
}

/// The default among a linked Mac's accounts for an agent, as it listed them: the main one when it
/// lists none, as it does for an agent with only that.
pub fn default_there(rows: &[AccountRow]) -> String {
    rows.iter().find(|row| row.default).map_or_else(|| MAIN.to_owned(), |row| row.id.clone())
}

/// An account's name, or `None` when `agent` has only the one, so there's nothing to tell apart.
pub fn shown_name(agent: Agent, id: &str, settings: &Settings) -> Option<String> {
    let all = of(agent, settings);
    if all.len() < 2 {
        return None;
    }
    all.into_iter().find(|choice| choice.id == id).map(|choice| choice.name)
}

/// Whether an account keeps its sessions with the main one's: the main account itself, or one that
/// shares its settings (and so its transcripts) with it.
pub fn shares_sessions(agent: Agent, id: &str, settings: &Settings) -> bool {
    id == MAIN || find(agent, id, settings).is_some_and(|account| account.share_settings)
}

/// The file that remembers which added account each session ran on, so resuming it (Search
/// sessions, an automation's run) runs it there again.
fn sessions_file() -> Option<PathBuf> {
    settings::data_dir().map(|dir| dir.join("session-accounts.json"))
}

/// How many sessions' accounts are kept: the most recent.
const SESSIONS_KEPT: usize = 500;

/// Remembers that `session` runs on the account `id`, the newest last; the main account's aren't
/// written, only taken out, as that's what a session not found ran on. Off the main thread.
pub fn remember_session(session: String, id: String, cx: &mut App) {
    cx.background_spawn(async move {
        let Some(file) = sessions_file() else { return };
        let mut known: Vec<(String, String)> =
            std::fs::read_to_string(&file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        let before = known.len();
        known.retain(|(seen, _)| *seen != session);
        if id != MAIN {
            known.push((session, id));
        } else if known.len() == before {
            return;
        }
        let drop = known.len().saturating_sub(SESSIONS_KEPT);
        known.drain(..drop);
        if let Ok(text) = serde_json::to_string(&known) {
            let _ = std::fs::write(file, text);
        }
    })
    .detach();
}

/// The added account `session` ran on, when Akyba saw it start there.
pub fn account_of_session(session: &str) -> Option<String> {
    session_accounts().remove(session)
}

/// Every session Akyba saw start on an added account, with the account's id.
pub fn session_accounts() -> HashMap<String, String> {
    let Some(text) = sessions_file().and_then(|file| std::fs::read_to_string(file).ok()) else {
        return HashMap::new();
    };
    serde_json::from_str::<Vec<(String, String)>>(&text).map(|known| known.into_iter().collect()).unwrap_or_default()
}

/// The added accounts that keep their sessions in folders of their own (not sharing the main
/// one's), with those folders: where else an agent's sessions are.
pub fn own_session_folders(settings: &Settings) -> Vec<(Agent, String, PathBuf)> {
    settings
        .accounts
        .iter()
        .filter(|account| !account.share_settings)
        .filter_map(|account| Some((account.agent, account.id.clone(), folder(account.agent, &account.id, settings)?)))
        .collect()
}

/// Where `agent`'s sessions on the account `id` are kept: its own folder when it doesn't share the
/// main one's, else the main folder.
pub fn sessions_home(agent: Agent, id: &str, settings: &Settings) -> Option<PathBuf> {
    if shares_sessions(agent, id, settings) { agent.home() } else { folder(agent, id, settings) }
}

/// Where Akyba keeps the accounts' folders.
pub fn dir() -> Option<PathBuf> {
    settings::data_dir().map(|dir| dir.join("accounts"))
}

/// An added account by its id.
pub fn find<'a>(agent: Agent, id: &str, settings: &'a Settings) -> Option<&'a Account> {
    settings.accounts.iter().find(|account| account.agent == agent && account.id == id)
}

/// An added account's folder; `None` for the main one, which is the agent's own.
pub fn folder(agent: Agent, id: &str, settings: &Settings) -> Option<PathBuf> {
    Some(accounts::folder(&dir()?, find(agent, id, settings)?))
}

/// Whether the account `id` is the released app's, which Akyba Test only uses
/// (`akyba_core::channel::copy`).
pub fn is_borrowed(agent: Agent, id: &str, settings: &Settings) -> bool {
    find(agent, id, settings).is_some_and(Account::is_borrowed)
}

/// The added account `agent` runs on when `chosen` was picked for it: that one while it's still
/// there, else the agent's default. `None` for the main one.
pub fn running_on(agent: Agent, chosen: Option<&str>, settings: &Settings) -> Option<Account> {
    let chosen = chosen.filter(|id| *id == MAIN || find(agent, id, settings).is_some());
    let id = chosen.map_or_else(|| default_for(agent, settings), str::to_owned);
    find(agent, &id, settings).cloned()
}

/// `command`, as typed to start `agent`, for the account `id`: on a borrowed Codex account, with the
/// profile its folder has.
pub fn profiled(command: &str, agent: Agent, id: &str, settings: &Settings) -> String {
    match folder(agent, id, settings) {
        Some(folder) if agent == Agent::Codex && is_borrowed(agent, id, settings) => {
            akyba_core::agents::with_released_profile(command, folder.join("akyba.config.toml").exists())
        }
        _ => command.to_owned(),
    }
}

/// What a pane runs to start `agent` on the account `id`: `command` with the account's folder set,
/// and what has to happen first, off the main thread (its folder furnished). The main account's
/// command is left as it is, and a borrowed account's folder too.
pub fn prepare(
    command: &str,
    agent: Agent,
    id: &str,
    settings: &Settings,
) -> (String, Option<impl FnOnce() + Send + use<>>) {
    let (Some(account), Some(variable)) = (find(agent, id, settings), accounts::variable(agent)) else {
        return (command.to_owned(), None);
    };
    let Some(folder) = dir().map(|dir| accounts::folder(&dir, account)) else { return (command.to_owned(), None) };
    let (main, share) = (agent.home().filter(|_| !account.is_borrowed()), account.share_settings);
    let typed = accounts::with_account(command, variable, &folder);
    let furnish = main.map(|main| {
        move || {
            let _ = accounts::furnish(&main, &folder, agent, share);
        }
    });
    (typed, furnish)
}

/// Adds an account named `name` for `agent`, its folder made and furnished; returns it, for the
/// pane that logs it in.
pub fn add(agent: Agent, name: &str, share_settings: bool, settings: &mut Settings) -> Option<(Account, PathBuf)> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let account = Account {
        id: accounts::new_id(&settings.accounts, nanos),
        agent,
        name: name.trim().to_owned(),
        share_settings,
        borrowed_from: None,
    };
    let folder = accounts::folder(&dir()?, &account);
    if let Some(main) = agent.home() {
        accounts::furnish(&main, &folder, agent, share_settings).ok()?;
    }
    settings.accounts.push(account.clone());
    Some((account, folder))
}

/// Renames an account; the main one's name is kept apart, as it has no entry of its own.
pub fn rename(agent: Agent, id: &str, name: &str, settings: &mut Settings) {
    let name = name.trim().to_owned();
    if id == MAIN {
        settings.main_account_names.insert(agent, name);
    } else if let Some(account) =
        settings.accounts.iter_mut().find(|account| account.agent == agent && account.id == id)
    {
        account.name = name;
    }
}

/// The account a start of `agent` is on: the one it asks for while it's still there, else the
/// default. One that asks for none is the person's own, and uses up what they picked in New agent.
pub fn starts_on(
    agent: Agent,
    asked: Option<&str>,
    picked: &mut Option<(Agent, String)>,
    settings: &Settings,
) -> String {
    let pick = if asked.is_none() { picked.take() } else { None };
    let pick = pick.filter(|(of, _)| *of == agent).map(|(_, id)| id);
    running_on(agent, asked.or(pick.as_deref()), settings).map_or_else(|| MAIN.to_owned(), |account| account.id)
}

/// What an automation's pane is opened for. It always asks for an account, its agent's default by
/// name too, so it never takes the one picked in New agent for a start still to come.
pub fn for_automation(routine: &Routine, settings: &Settings) -> (Agent, Option<String>) {
    let account = running_on(routine.agent, routine.account.as_deref(), settings);
    (routine.agent, Some(account.map_or_else(|| MAIN.to_owned(), |account| account.id)))
}

/// Why `name` can't be an account of `agent`'s besides `id` (itself, when renaming): empty, or
/// another's.
pub fn name_problem(agent: Agent, id: Option<&str>, name: &str, settings: &Settings) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return Some("Give it a name.".to_owned());
    }
    of(agent, settings)
        .iter()
        .any(|choice| Some(choice.id.as_str()) != id && choice.name.eq_ignore_ascii_case(name))
        .then(|| format!("{} already has an account called {name}.", agent.name()))
}

/// Forgets an added account and, off the main thread, logs it out and deletes its folder (Akyba's
/// own, under `dir`; links in it go, never what they point at). A borrowed one is only forgotten: its
/// login and folder are the released app's.
pub fn remove(agent: Agent, id: &str, settings: &mut Settings, cx: &mut App) {
    let Some(index) = settings.accounts.iter().position(|account| account.agent == agent && account.id == id) else {
        return;
    };
    let account = settings.accounts.remove(index);
    if settings.default_accounts.get(&agent).is_some_and(|default| *default == account.id) {
        settings.default_accounts.remove(&agent);
    }
    if account.is_borrowed() {
        return;
    }
    let Some(folder) = dir().map(|dir| accounts::folder(&dir, &account)) else { return };
    let path = crate::editor::lsp::login_path();
    cx.background_spawn(async move {
        // Claude Code keeps the token in the Keychain, not the folder: logging out takes it too.
        if let (Agent::Claude, Some(variable)) = (agent, accounts::variable(agent)) {
            let _ = std::process::Command::new("claude")
                .args(["auth", "logout"])
                .env("PATH", &path)
                .env(variable, &folder)
                .output();
        }
        let _ = std::fs::remove_dir_all(&folder);
    })
    .detach();
}

/// Who an account is logged in as, as its agent says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Login {
    /// Logged in, with the email when the agent gives one (Claude Code does, Codex doesn't).
    As(Option<String>),
    LoggedOut,
}

/// Who each account is logged in as, by agent and id. Missing: not asked yet.
#[derive(Default)]
pub struct Logins(pub HashMap<(Agent, String), Login>);

impl Global for Logins {}

/// Who each account's login is, by agent and id, kept up with as it changes (`watch_identities`).
#[derive(Default)]
pub struct Identities(HashMap<(Agent, String), Seen>);

/// An account's login as last read, and the time of the file it changes with then.
#[derive(Clone, PartialEq, Eq)]
struct Seen {
    changed: Option<std::time::SystemTime>,
    login: Option<Identity>,
}

impl Global for Identities {}

/// Who `agent`'s account `id` is logged in as, once read.
pub fn identity(agent: Agent, id: &str, cx: &App) -> Option<Identity> {
    cx.try_global::<Identities>()?.0.get(&(agent, id.to_owned()))?.login.clone()
}

/// The account's email, when its agent gives one.
pub fn email(agent: Agent, id: &str, cx: &App) -> Option<String> {
    identity(agent, id, cx).and_then(|login| login.email).or_else(|| match login(agent, id, cx) {
        Some(Login::As(email)) => email,
        _ => None,
    })
}

/// The names of `agent`'s other accounts that hold the same login as `id`, and so share its limits.
pub fn same_login(agent: Agent, id: &str, settings: &Settings, cx: &App) -> Vec<String> {
    let Some(login) = identity(agent, id, cx) else { return Vec::new() };
    of(agent, settings)
        .into_iter()
        .filter(|other| other.id != id)
        .filter(|other| identity(agent, &other.id, cx).is_some_and(|other| other.same_login(&login)))
        .map(|other| other.name)
        .collect()
}

/// Reads who an account is logged in as, of the agent or its account file. Off the main thread.
///
/// # Errors
/// When it can't be read now.
pub fn read_identity(agent: Agent, folder: Option<&std::path::Path>, path: &str) -> Result<Option<Identity>, Unread> {
    match agent {
        Agent::Claude => match identity::file(agent, folder).map(std::fs::read_to_string) {
            Some(Ok(text)) => identity::claude(&text),
            Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            _ => Err(Unread),
        },
        Agent::Codex => akyba_core::agents::codex_usage::who(path, folder),
        Agent::Antigravity => Ok(None),
    }
}

/// How often the accounts' login files are looked at: a `/login` in a pane shows this soon.
const LOGINS_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// Keeps up with who each account is logged in as. An account whose login changed under Akyba (a
/// `/login` in a pane) loses the limits read for the old one, and they're read again. Spikes make
/// the logins up: one each, or the same for all (`AKYBA_FAKE_ACCOUNTS=same`).
pub fn watch_identities(cx: &mut App) {
    cx.set_global(Identities::default());
    // A spike reads made-up files as the app would, when asked (`AKYBA_LOGINS_LIVE=1`).
    if crate::spike::is_automated() && std::env::var_os("AKYBA_LOGINS_LIVE").is_none() {
        let same = std::env::var("AKYBA_FAKE_ACCOUNTS").is_ok_and(|how| how == "same");
        let settings = settings::load();
        let fake = Agent::ALL.into_iter().filter(|agent| accounts::can_add(*agent)).flat_map(|agent| {
            of(agent, &settings).into_iter().map(move |choice| {
                let name = if same { "main".to_owned() } else { choice.name.to_lowercase() };
                let login = Identity::new(None, Some(format!("{name}@example.com")));
                ((agent, choice.id), Seen { changed: None, login })
            })
        });
        cx.set_global(Identities(fake.collect()));
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(LOGINS_EVERY).await;
            let ready = cx.update(|cx| crate::agents::agent_choice::ready(cx));
            let known = cx.update(|cx| cx.global::<Identities>().0.clone());
            let path = crate::editor::lsp::login_path();
            let found = cx.background_spawn(async move { read_changed(&ready, &known, &path) }).await;
            if !found.is_empty() {
                cx.update(|cx| logins_read(found, cx));
            }
        }
    })
    .detach();
}

/// The accounts whose login file changed since it was `known`, read again.
fn read_changed(ready: &[Agent], known: &HashMap<(Agent, String), Seen>, path: &str) -> Vec<((Agent, String), Seen)> {
    let settings = settings::load();
    let mut found = Vec::new();
    for agent in Agent::ALL.into_iter().filter(|agent| accounts::can_add(*agent)) {
        for choice in of(agent, &settings) {
            let folder = folder(agent, &choice.id, &settings);
            let changed = identity::file(agent, folder.as_deref())
                .and_then(|file| std::fs::metadata(file).ok())
                .and_then(|file| file.modified().ok());
            let key = (agent, choice.id);
            let seen = known.get(&key);
            // An agent that isn't here has nobody to ask, unless it was and has just logged out.
            if seen.map_or(!ready.contains(&agent) && changed.is_none(), |seen| seen.changed == changed) {
                continue;
            }
            // What can't be read now stays as it was, until the file changes again.
            let login = read_identity(agent, folder.as_deref(), path)
                .unwrap_or_else(|Unread| seen.and_then(|seen| seen.login.clone()));
            found.push((key, Seen { changed, login }));
        }
    }
    found
}

fn logins_read(found: Vec<((Agent, String), Seen)>, cx: &mut App) {
    let mut changed = false;
    for ((agent, id), seen) in found {
        let key = (agent, id);
        let was = cx.global_mut::<Identities>().0.insert(key.clone(), seen.clone());
        let first = was.is_none();
        let was = was.and_then(|was| was.login);
        let same = match (&was, &seen.login) {
            (Some(was), Some(now)) => was.same_login(now),
            (was, now) => was.is_none() && now.is_none(),
        };
        if same {
            continue;
        }
        let login = match &seen.login {
            Some(login) => Login::As(login.email.clone()),
            None => Login::LoggedOut,
        };
        cx.default_global::<Logins>().0.insert(key.clone(), login);
        if !first {
            changed = true;
            crate::agents::usage::forget(key.0, &key.1, cx);
            for (_, workspace) in crate::workspace::all() {
                workspace.update(cx, |workspace, cx| workspace.login_changed(key.0, &key.1, cx));
            }
        }
    }
    if changed {
        crate::agents::usage::refresh(true, cx);
    }
    cx.refresh_windows();
}

/// Asks each agent's accounts who they're logged in as, off the main thread; Settings shows it.
/// Spikes make it up instead (`AKYBA_FAKE_ACCOUNTS`).
pub fn refresh_logins(cx: &mut App) {
    let settings = settings::load();
    let agents: Vec<Agent> =
        crate::agents::agent_choice::ready(cx).into_iter().filter(|agent| accounts::can_add(*agent)).collect();
    let asked: Vec<(Agent, String, Option<PathBuf>)> = agents
        .iter()
        .flat_map(|agent| {
            of(*agent, &settings)
                .into_iter()
                .map(|choice| (*agent, choice.id.clone(), folder(*agent, &choice.id, &settings)))
        })
        .collect();
    if std::env::var_os("AKYBA_FAKE_ACCOUNTS").is_some() || crate::spike::is_automated() {
        let fake = asked
            .into_iter()
            .map(|(agent, id, _)| {
                let email = email(agent, &id, cx);
                ((agent, id), Login::As(email))
            })
            .collect();
        cx.set_global(Logins(fake));
        return;
    }
    let path = crate::editor::lsp::login_path();
    cx.spawn(async move |cx| {
        let found = cx
            .background_spawn(async move {
                asked
                    .into_iter()
                    .map(|(agent, id, folder)| {
                        let login = match accounts::logged_in_as(agent, folder.as_deref(), &path) {
                            Some(email) => Login::As(Some(email).filter(|email| !email.is_empty())),
                            None => Login::LoggedOut,
                        };
                        ((agent, id), login)
                    })
                    .collect::<HashMap<_, _>>()
            })
            .await;
        cx.update(|cx| {
            cx.set_global(Logins(found));
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Who `agent`'s account `id` is logged in as, once asked.
pub fn login(agent: Agent, id: &str, cx: &App) -> Option<Login> {
    cx.try_global::<Logins>()?.0.get(&(agent, id.to_owned())).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_accounts() -> Settings {
        let mut settings = Settings::default();
        settings.accounts = vec![
            Account {
                id: "a1".to_owned(),
                agent: Agent::Claude,
                name: "Work".to_owned(),
                share_settings: true,
                borrowed_from: None,
            },
            Account {
                id: "b2".to_owned(),
                agent: Agent::Codex,
                name: "Team".to_owned(),
                share_settings: true,
                borrowed_from: None,
            },
        ];
        settings
    }

    #[test]
    fn each_agent_lists_its_own_accounts_the_main_one_first() {
        let settings = with_accounts();
        let names = |agent| of(agent, &settings).into_iter().map(|choice| choice.name).collect::<Vec<_>>();
        assert_eq!(names(Agent::Claude), ["Main", "Work"]);
        assert_eq!(names(Agent::Codex), ["Main", "Team"]);
        assert_eq!(names(Agent::Antigravity), ["Main"]);
        assert_eq!(shown_name(Agent::Antigravity, MAIN, &settings), None, "one account: nothing to tell apart");
        assert_eq!(shown_name(Agent::Claude, "a1", &settings).as_deref(), Some("Work"));
    }

    #[test]
    fn the_default_is_the_main_account_unless_one_still_there_was_chosen() {
        let mut settings = with_accounts();
        assert_eq!(default_for(Agent::Claude, &settings), MAIN);
        settings.default_accounts.insert(Agent::Claude, "a1".to_owned());
        assert_eq!(default_for(Agent::Claude, &settings), "a1");
        settings.default_accounts.insert(Agent::Codex, "a1".to_owned());
        assert_eq!(default_for(Agent::Codex, &settings), MAIN, "another agent's account isn't Codex's");
    }

    /// What a picker's "Default (Work)" means, and Main when it's picked by name.
    #[test]
    fn no_choice_runs_on_the_default_and_main_only_when_chosen() {
        let mut settings = with_accounts();
        let on = |agent, chosen, settings: &Settings| running_on(agent, chosen, settings).map(|account| account.id);
        for agent in Agent::ALL {
            assert_eq!(on(agent, None, &settings), None, "{}: main is the default", agent.name());
        }
        for (agent, id) in [(Agent::Claude, "a1"), (Agent::Codex, "b2")] {
            settings.default_accounts.insert(agent, id.to_owned());
            assert_eq!(on(agent, None, &settings).as_deref(), Some(id));
            assert_eq!(on(agent, Some("removed"), &settings).as_deref(), Some(id));
            assert_eq!(on(agent, Some(MAIN), &settings), None);
        }
        assert_eq!(on(Agent::Antigravity, None, &settings), None);
    }

    /// An automation that fires between a pick in New agent and its start: it runs on its default, and
    /// the pick is still there for the person's start, which uses it once.
    #[test]
    fn an_automation_on_the_default_leaves_the_account_picked_in_new_agent() {
        let mut settings = with_accounts();
        for (agent, picked, default) in [
            (Agent::Claude, "a1", MAIN),
            (Agent::Codex, "b2", MAIN),
            (Agent::Claude, MAIN, "a1"),
            (Agent::Codex, MAIN, "b2"),
        ] {
            settings.default_accounts.insert(agent, default.to_owned());
            let routine = serde_json::json!({
                "id": "r1", "name": "Morning check", "folder": "/acme-web", "prompt": "Check",
                "schedule": akyba_core::agents::routines::Schedule::daily("09:00"), "agent": agent,
            });
            let routine: Routine = serde_json::from_value(routine).expect("a routine");
            let mut pick = Some((agent, picked.to_owned()));
            let (of, asked) = for_automation(&routine, &settings);
            // Its pane opens, then its command is typed.
            for _ in 0..2 {
                assert_eq!(starts_on(of, asked.as_deref(), &mut pick, &settings), default, "{}", agent.name());
            }
            assert_eq!(starts_on(agent, None, &mut pick, &settings), picked, "{}: the person's start", agent.name());
            assert_eq!(starts_on(agent, None, &mut pick, &settings), default, "{}: once", agent.name());
        }
        // Antigravity has the one login, picked or not.
        assert_eq!(starts_on(Agent::Antigravity, None, &mut None, &settings), MAIN);
    }

    /// Starting on the released app's account makes nothing in its folder: no preparation at all.
    #[test]
    fn a_borrowed_account_is_started_on_where_it_is_and_never_furnished() {
        let mut settings = with_accounts();
        let (_, furnish) = prepare("claude", Agent::Claude, "a1", &settings);
        assert!(furnish.is_some(), "one of its own is made ready");
        for account in &mut settings.accounts {
            account.borrowed_from = Some("/released/accounts".into());
        }
        let (typed, furnish) = prepare("claude", Agent::Claude, "a1", &settings);
        assert_eq!(typed, "CLAUDE_CONFIG_DIR='/released/accounts/claude-a1' claude");
        assert!(furnish.is_none());
        let codex = profiled("codex -p akyba-test 'Fix it'", Agent::Codex, "b2", &settings);
        assert_eq!(codex, "codex 'Fix it'", "its folder has no profile to name");
        assert_eq!(profiled("claude", Agent::Claude, "a1", &settings), "claude");
    }

    #[test]
    fn names_are_unique_per_agent_and_the_main_one_can_be_renamed() {
        let mut settings = with_accounts();
        assert!(name_problem(Agent::Claude, None, "work", &settings).is_some());
        assert!(name_problem(Agent::Claude, Some("a1"), "Work", &settings).is_none(), "its own name");
        assert!(name_problem(Agent::Codex, None, "Work", &settings).is_none(), "Codex has no Work");
        assert!(name_problem(Agent::Claude, None, "  ", &settings).is_some());
        rename(Agent::Claude, MAIN, "Personal", &mut settings);
        assert_eq!(main_name(Agent::Claude, &settings), "Personal");
        assert_eq!(main_name(Agent::Codex, &settings), "Main");
    }
}
