//! Where a pane whose account ran out can carry on, from what this Mac knows of its accounts and
//! agents. What to make of it is `akyba_core::agents::limits`'s.

use akyba_core::agents::Agent;
use akyba_core::agents::accounts::MAIN;
use akyba_core::agents::limits::Standing;
use gpui_kit::App;

use crate::agents::accounts::{self, Login};
use crate::settings::Settings;

/// Every account of every agent here, as far as is known now.
pub fn standings(settings: &Settings, cx: &App) -> Vec<Standing> {
    let ready = crate::agents::agent_choice::ready(cx);
    Agent::ALL
        .into_iter()
        .flat_map(|agent| accounts::of(agent, settings).into_iter().map(move |choice| (agent, choice)))
        .map(|(agent, choice)| {
            let limits = crate::agents::usage::limits_of(agent, &choice.id, cx);
            let login = accounts::login(agent, &choice.id, cx);
            Standing {
                agent,
                default: accounts::default_for(agent, settings) == choice.id,
                // A plan that answers is logged in, whatever an older login check said.
                ready: limits.is_some()
                    || (login != Some(Login::LoggedOut)
                        && (ready.contains(&agent) || (choice.id != MAIN && matches!(login, Some(Login::As(_)))))),
                shares_sessions: accounts::shares_sessions(agent, &choice.id, settings),
                login: accounts::identity(agent, &choice.id, cx),
                read_at: crate::agents::usage::read_at(agent, &choice.id, cx),
                account: choice.id,
                name: choice.name,
                limits,
            }
        })
        .collect()
}

/// Whose a limit is, to remember what was said or put away about it: the login's, so a new login
/// on an account starts afresh and one login on two accounts is spoken of once; the account's
/// while its login isn't known.
pub fn whose(agent: Agent, account: &str, cx: &App) -> String {
    let login = accounts::identity(agent, account, cx).map(|login| login.key());
    format!("{}/{}", agent.program(), login.as_deref().unwrap_or(account))
}

/// What an account is called in a pane's words: its name, or its agent's when it's the only one.
pub fn called(agent: Agent, account: &str, settings: &Settings) -> String {
    accounts::shown_name(agent, account, settings).unwrap_or_else(|| agent.name().to_owned())
}
