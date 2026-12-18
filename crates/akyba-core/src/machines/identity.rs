//! Who an agent's account is logged in as: enough to tell two logins apart, and to see when a login
//! changed under Akyba (a `/login` typed in a pane). Two accounts holding one login share its
//! limits. Only the fields that say who are read, never a token, and neither is ever printed.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest as _, Sha256};

use crate::agents::Agent;

/// One login.
#[derive(Clone, PartialEq, Eq)]
pub struct Identity {
    /// The agent's own ids: the person's and the organisation's they're in, which each have limits
    /// of their own.
    id: Option<String>,
    pub email: Option<String>,
}

/// Says nothing of who it is, so a log or a failed test can't either.
impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Identity(…)")
    }
}

impl Identity {
    /// One with neither an id nor an email says nothing, so it's none.
    #[must_use]
    pub fn new(id: Option<String>, email: Option<String>) -> Option<Self> {
        let said = |field: Option<String>| field.filter(|field| !field.trim().is_empty());
        let (id, email) = (said(id), said(email));
        (id.is_some() || email.is_some()).then_some(Self { id, email })
    }

    /// Whether both are one login: the same ids, or when either has none, the same email.
    #[must_use]
    pub fn same_login(&self, other: &Self) -> bool {
        match (&self.id, &other.id) {
            (Some(one), Some(other)) => one == other,
            _ => matches!((&self.email, &other.email), (Some(one), Some(other)) if one.eq_ignore_ascii_case(other)),
        }
    }

    /// A name for it to remember things by, which doesn't say who it is.
    #[must_use]
    pub fn key(&self) -> String {
        let who = self.id.clone().or_else(|| self.email.as_ref().map(|email| email.to_lowercase())).unwrap_or_default();
        let hash = Sha256::digest(who.as_bytes());
        format!("{:016x}", hash.iter().take(8).fold(0_u64, |key, byte| key << 8 | u64::from(*byte)))
    }
}

/// Who it is couldn't be read (a file half written, an agent that didn't answer), which says
/// nothing of whether anyone is logged in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unread;

/// The file an account's login changes with: Claude Code's account file, or Codex's, whose time
/// alone is looked at. `folder` is an added account's, none for the main one.
#[must_use]
pub fn file(agent: Agent, folder: Option<&Path>) -> Option<PathBuf> {
    match agent {
        Agent::Claude => {
            match folder.map(Path::to_path_buf).or_else(|| std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from)) {
                Some(folder) => Some(folder.join(".claude.json")),
                None => std::env::var_os("HOME").map(|home| Path::new(&home).join(".claude.json")),
            }
        }
        Agent::Codex => Some(folder.map(Path::to_path_buf).or_else(|| agent.home())?.join("auth.json")),
        Agent::Antigravity => None,
    }
}

/// Claude Code's login, from its account file; none when it's logged out.
///
/// # Errors
/// When the file isn't whole.
pub fn claude(account_file: &str) -> Result<Option<Identity>, Unread> {
    #[derive(Deserialize)]
    struct File {
        #[serde(rename = "oauthAccount")]
        account: Option<Account>,
    }
    #[derive(Deserialize)]
    struct Account {
        #[serde(rename = "accountUuid")]
        person: Option<String>,
        #[serde(rename = "organizationUuid")]
        organisation: Option<String>,
        #[serde(rename = "emailAddress")]
        email: Option<String>,
    }
    let file: File = serde_json::from_str(account_file).map_err(|_| Unread)?;
    Ok(file.account.and_then(|account| {
        let id = account.person.map(|id| format!("{id}/{}", account.organisation.unwrap_or_default()));
        Identity::new(id, account.email)
    }))
}

/// Codex's login, from its app server's answer to `account/read`.
#[must_use]
pub fn codex(result: &Value) -> Option<Identity> {
    let text = |at: &str| result.pointer(at).and_then(Value::as_str).map(str::to_owned);
    let workspace = text("/workspaceRouting/chatgptAccountId").unwrap_or_default();
    Identity::new(text("/userId").map(|id| format!("{id}/{workspace}")), text("/account/email"))
}

/// Which accounts hold one login, by their places in the list: each login's accounts together, in
/// the list's order. One whose login isn't known is on its own.
#[must_use]
pub fn together(logins: &[Option<Identity>]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for (at, login) in logins.iter().enumerate() {
        let same = login.as_ref().and_then(|login| {
            groups.iter_mut().find(|group| logins[group[0]].as_ref().is_some_and(|other| other.same_login(login)))
        });
        match same {
            Some(group) => group.push(at),
            None => groups.push(vec![at]),
        }
    }
    groups
}

/// What one plan is called when several accounts hold its login: "Main and Work".
#[must_use]
pub fn shared_name(names: &[&str]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_of(id: &str, organisation: &str, email: &str) -> String {
        format!(
            r#"{{"projects":{{}},"oauthAccount":{{"accountUuid":"{id}","organizationUuid":"{organisation}","emailAddress":"{email}","displayName":"Sam"}}}}"#
        )
    }

    fn login_of(id: &str, organisation: &str, email: &str) -> Identity {
        claude(&file_of(id, organisation, email)).expect("whole").expect("a login")
    }

    #[test]
    fn reads_who_claude_code_is_logged_in_as() {
        let main = login_of("u1", "o1", "main@example.com");
        assert_eq!(main.email.as_deref(), Some("main@example.com"));
        assert_eq!(claude(r#"{"projects":{}}"#), Ok(None), "logged out");
        assert_eq!(claude("{"), Err(Unread), "caught half written");
        let again = login_of("u1", "o1", "Main@example.com");
        assert!(main.same_login(&again));
        let elsewhere = login_of("u1", "o2", "main@example.com");
        assert!(!main.same_login(&elsewhere), "another organisation's plan has its own limits");
    }

    #[test]
    fn reads_who_codex_is_logged_in_as() {
        let answer = |user: &str, workspace: &str| {
            codex(&serde_json::json!({
                "account": { "type": "chatgpt", "email": "main@example.com" },
                "userId": user,
                "workspaceRouting": { "chatgptAccountId": workspace }
            }))
            .expect("a login")
        };
        assert!(answer("u1", "w1").same_login(&answer("u1", "w1")));
        assert!(!answer("u1", "w1").same_login(&answer("u2", "w1")), "two people in one workspace");
        assert_eq!(codex(&serde_json::json!({ "account": null })), None);
    }

    #[test]
    fn falls_back_to_the_email_without_ids() {
        let email = |email: &str| Identity::new(None, Some(email.to_owned())).expect("a login");
        assert!(email("main@example.com").same_login(&email("MAIN@example.com")));
        assert!(!email("main@example.com").same_login(&email("work@example.com")));
        assert!(email("main@example.com").same_login(&login_of("u1", "o1", "main@example.com")));
        assert_eq!(Identity::new(Some(String::new()), None), None);
    }

    #[test]
    fn puts_accounts_with_one_login_together() {
        let login = |id: &str| Identity::new(Some(id.to_owned()), None);
        assert_eq!(
            together(&[login("a"), login("b"), login("a"), None, None]),
            [vec![0, 2], vec![1], vec![3], vec![4]]
        );
        assert_eq!(shared_name(&["Main", "Work"]), "Main and Work");
        assert_eq!(shared_name(&["Main", "Side", "Work"]), "Main, Side and Work");
    }

    #[test]
    fn never_says_who_it_is() {
        let login = login_of("u1", "o1", "main@example.com");
        let (printed, key) = (format!("{login:?}"), login.key());
        assert!(!printed.contains("main") && !printed.contains("u1"), "{printed}");
        assert_eq!(key.len(), 16);
        assert_ne!(key, login_of("u2", "o1", "main@example.com").key());
    }
}
