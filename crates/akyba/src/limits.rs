//! Where a pane whose account ran out can carry on, from what this Mac knows of its accounts and
//! agents. What to make of it is `akyba_core::limits`'s.

use akyba_core::accounts::MAIN;
use akyba_core::agents::Agent;
use akyba_core::limits::Standing;
use gpui_kit::App;

use crate::accounts::{self, Login};
use crate::settings::Settings;

/// Every account of every agent here, as far as is known now.
pub fn standings(settings: &Settings, cx: &App) -> Vec<Standing> {
    let ready = crate::agent_choice::ready(cx);
    Agent::ALL
        .into_iter()
        .flat_map(|agent| accounts::of(agent, settings).into_iter().map(move |choice| (agent, choice)))
        .map(|(agent, choice)| {
            let limits = crate::usage::limits_of(agent, &choice.id, cx);
            let login = accounts::login(agent, &choice.id, cx);
            Standing {
                agent,
                default: accounts::default_for(agent, settings) == choice.id,
                // A plan that answers is logged in, whatever an older login check said.
                ready: limits.is_some()
                    || (login != Some(Login::LoggedOut)
                        && (ready.contains(&agent) || (choice.id != MAIN && matches!(login, Some(Login::As(_)))))),
                shares_sessions: accounts::shares_sessions(agent, &choice.id, settings),
                account: choice.id,
                name: choice.name,
                limits,
            }
        })
        .collect()
}

/// Whose a limit is, to remember what was said or put away about it.
pub fn whose(agent: Agent, account: &str) -> String {
    format!("{}/{account}", agent.program())
}

/// What an account is called in a pane's words: its name, or its agent's when it's the only one.
pub fn called(agent: Agent, account: &str, settings: &Settings) -> String {
    accounts::shown_name(agent, account, settings).unwrap_or_else(|| agent.name().to_owned())
}
