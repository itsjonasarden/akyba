//! ClickUp as a tracker: a personal API token kept in a file only you can read, and the few calls
//! Akyba makes with it. Everything here blocks, so callers run it off the main thread.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::time::Duration;

use akyba_core::tracker::Ticket;
use akyba_core::tracker::clickup;

/// Where versions before 0.1.13 kept the token. Even with a stable signature, macOS asked for the
/// login password to read it after every update, which a Mac app without an Apple Developer ID
/// can't avoid. The token now lives in a file, and is moved out of here once.
const KEYCHAIN_SERVICE: &str = "Akyba ClickUp";
const KEYCHAIN_ACCOUNT: &str = "api-token";
const API: &str = "https://api.clickup.com/api/v2";
/// ClickUp pages team tasks 100 at a time; more than this many pages of open tickets assigned to
/// one person is not a list anyone picks from.
const MAX_PAGES: usize = 5;

/// The token's file, in Akyba's own folder (a test's folder, for a test).
fn token_file() -> Option<PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join("clickup-token"))
}

/// Whether the Keychain's item may be this app's. A run with its own settings folder (the demo, a
/// spike) is a test: it leaves the Keychain alone, so it never asks about it. Akyba Test never kept
/// one there, and mustn't move the released app's.
fn has_keychain_item() -> bool {
    std::env::var_os("AKYBA_USER_DATA").is_none() && !akyba_core::channel::Channel::current().is_test()
}

/// The saved token, if one was set.
pub fn token() -> Option<String> {
    let saved = token_file().and_then(|path| std::fs::read_to_string(path).ok());
    if let Some(token) = saved {
        return Some(token.trim().to_owned()).filter(|token| !token.is_empty());
    }
    if !has_keychain_item() {
        return None;
    }
    let token = security_framework::passwords::get_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .filter(|token| !token.trim().is_empty())?;
    // Moved once: the Keychain item goes only when the file holds the token.
    if save_token(&token).is_ok() {
        let _ = security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT);
    }
    Some(token.trim().to_owned())
}

/// Saves the token where only your user can read it (permissions 0600).
pub fn save_token(token: &str) -> Result<(), String> {
    let path = token_file().ok_or("Akyba can't find its folder to save the token in.")?;
    let refused = |error: std::io::Error| format!("Akyba couldn't save the token: {error}");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(refused)?;
    }
    let mut file =
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path).map_err(refused)?;
    file.write_all(token.trim().as_bytes()).map_err(refused)?;
    // A file made by someone else first keeps its own permissions; make sure they're 0600.
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).map_err(refused)
}

pub fn forget_token() {
    if let Some(path) = token_file() {
        let _ = std::fs::remove_file(path);
    }
    if has_keychain_item() {
        let _ = security_framework::passwords::delete_generic_password(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT);
    }
}

/// An HTTP client for trackers' APIs: the system's TLS, 15 seconds at most, statuses as answers.
pub(crate) fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

/// `GET {API}{path}` with the token; ClickUp's error message on failure.
fn get(agent: &ureq::Agent, token: &str, path: &str) -> Result<String, String> {
    let mut response = agent
        .get(&format!("{API}{path}"))
        .header("Authorization", token)
        .call()
        .map_err(|error| format!("Could not reach ClickUp: {error}"))?;
    let status = response.status().as_u16();
    let body =
        response.body_mut().read_to_string().map_err(|error| format!("ClickUp's answer was cut off: {error}"))?;
    match status {
        200..=299 => Ok(body),
        401 => Err("ClickUp did not accept the token.".to_owned()),
        429 => Err("ClickUp asks to slow down; trying again in a minute.".to_owned()),
        _ => Err(format!("ClickUp answered {status}.")),
    }
}

/// ClickUp, connected with a token.
pub struct ClickUp {
    pub token: String,
}

impl crate::tracker::Tracker for ClickUp {
    fn name(&self) -> &'static str {
        "ClickUp"
    }

    fn group_name(&self) -> &'static str {
        "Space"
    }

    fn account(&self) -> Result<String, String> {
        check(&self.token)
    }

    fn my_tickets(&self, reach: &crate::tracker::Reach) -> Result<Vec<Ticket>, String> {
        my_tickets(&self.token, &reach.scope)
    }

    fn choices(&self) -> Result<Vec<akyba_core::tracker::Choice>, String> {
        let agent = agent();
        let workspaces = clickup::parse_workspaces(&get(&agent, &self.token, "/team")?).map_err(|e| e.to_string())?;
        let mut choices = Vec::new();
        for (workspace, _) in workspaces {
            let spaces = clickup::parse_spaces(&get(&agent, &self.token, &format!("/team/{workspace}/space"))?)
                .map_err(|e| e.to_string())?;
            choices.extend(spaces.into_iter().map(|(id, name)| akyba_core::tracker::Choice { id, name }));
        }
        Ok(choices)
    }
}

/// Who the token belongs to and their first workspace, to check a token when it is pasted.
pub fn check(token: &str) -> Result<String, String> {
    let agent = agent();
    let workspaces = clickup::parse_workspaces(&get(&agent, token, "/team")?).map_err(|e| e.to_string())?;
    let (_, name) = workspaces.into_iter().next().ok_or("The token sees no ClickUp workspace.")?;
    Ok(name)
}

/// The open tickets assigned to the token's owner, in every workspace it sees.
pub fn my_tickets(token: &str, scope: &akyba_core::tracker::Scope) -> Result<Vec<Ticket>, String> {
    let agent = agent();
    let user = clickup::parse_user_id(&get(&agent, token, "/user")?).map_err(|e| e.to_string())?;
    let workspaces = clickup::parse_workspaces(&get(&agent, token, "/team")?).map_err(|e| e.to_string())?;
    let mut tickets = Vec::new();
    for (workspace, _) in workspaces {
        // Tasks name their space only by id; the names come from the space list, once.
        let spaces: std::collections::HashMap<String, String> = get(&agent, token, &format!("/team/{workspace}/space"))
            .ok()
            .and_then(|json| clickup::parse_spaces(&json).ok())
            .unwrap_or_default()
            .into_iter()
            .collect();
        for page in 0..MAX_PAGES {
            let path = clickup::tasks_path(&workspace, user, page, scope);
            let (found, more) = clickup::parse_task_page(&get(&agent, token, &path)?).map_err(|e| e.to_string())?;
            tickets.extend(found.into_iter().map(|task| {
                let group = task.space_id.as_ref().and_then(|id| spaces.get(id)).cloned();
                Ticket { group, ..task.ticket }
            }));
            if !more {
                break;
            }
        }
    }
    Ok(tickets)
}

#[cfg(test)]
mod tests {
    /// Reaches the real ClickUp with a token it can't accept: the connection, the endpoint and the
    /// error message, without an account. Needs the network, so it runs on request.
    #[test]
    #[ignore = "talks to api.clickup.com"]
    fn a_wrong_token_is_turned_away_politely() {
        assert_eq!(super::check("pk_0_not_a_real_token"), Err("ClickUp did not accept the token.".to_owned()));
    }
}
