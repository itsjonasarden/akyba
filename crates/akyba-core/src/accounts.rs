//! Several logins for one agent, side by side: two Claude Code plans, say, one for work and one of
//! your own. The login the agent already has (in ~/.claude or ~/.codex) stays where it is, the main
//! account; each other one is a folder of Akyba's (…/Akyba/accounts/claude-3f9a1c) that the agent is
//! pointed at (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`) in the panes started on it. Antigravity signs in
//! once per Mac, so it has its one account and no others.
//!
//! An account's folder can share everything but the login with the main one: each entry of the main
//! folder (settings, commands, plugins, transcripts) is a link there, so the agent behaves the same
//! whichever account it runs on, and a session started on one resumes on the other.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::agents::Agent;

/// The main account's id: the login the agent had before Akyba, in its own folder.
pub const MAIN: &str = "main";

/// An account Akyba added for an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Its folder's name after the agent's (`claude-3f9a1c`), and what panes keep to start on it.
    pub id: String,
    pub agent: Agent,
    /// What it's called wherever it's shown: "Work", "Personal".
    pub name: String,
    /// Everything but the login comes from the main account's folder.
    #[serde(default = "share_by_default")]
    pub share_settings: bool,
}

fn share_by_default() -> bool {
    true
}

/// The variable that points `agent` at an account's folder; Antigravity has none.
#[must_use]
pub fn variable(agent: Agent) -> Option<&'static str> {
    match agent {
        Agent::Claude => Some("CLAUDE_CONFIG_DIR"),
        Agent::Codex => Some("CODEX_HOME"),
        Agent::Antigravity => None,
    }
}

/// Whether `agent` can have accounts besides its main one.
#[must_use]
pub fn can_add(agent: Agent) -> bool {
    variable(agent).is_some()
}

/// The command that logs `agent` in, run in a pane pointed at the new account's folder.
#[must_use]
pub fn login_command(agent: Agent) -> Option<&'static str> {
    match agent {
        Agent::Claude => Some("claude auth login"),
        Agent::Codex => Some("codex login"),
        Agent::Antigravity => None,
    }
}

/// What in an agent's folder is the login, and so never shared: Claude Code's account file (its
/// token is in the Keychain, under a name of the folder's own), Codex's `auth.json`.
fn login_files(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Claude => &[".claude.json", ".claude.json.backup", ".credentials.json"],
        Agent::Codex => &["auth.json"],
        Agent::Antigravity => &[],
    }
}

/// What Akyba itself keeps in an agent's folder, linked from every account's whether it shares
/// settings or not: Akyba's Codex profile, which the Codex sessions it starts run with (`-p akyba`).
fn akyba_files(agent: Agent) -> &'static [&'static str] {
    match agent {
        Agent::Codex => &["akyba.config.toml"],
        Agent::Claude | Agent::Antigravity => &[],
    }
}

/// The folder an account lives in, under Akyba's `accounts` folder.
#[must_use]
pub fn folder(accounts: &Path, account: &Account) -> PathBuf {
    accounts.join(format!("{}-{}", account.agent.program(), account.id))
}

/// An id no account in `taken` has: six hex digits from the clock.
#[must_use]
pub fn new_id(taken: &[Account], now_nanos: u128) -> String {
    let mut seed = now_nanos;
    loop {
        let id = format!("{:06x}", seed & 0x00ff_ffff);
        if id != MAIN && !taken.iter().any(|account| account.id == id) {
            return id;
        }
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    }
}

/// Makes an account's folder ready for its agent: there, and when `share`, with a link to each
/// entry of the main folder `main` but the login. Links already there stay; what the agent wrote in
/// the folder itself is never replaced. Without `share`, links into the main folder are taken out,
/// so the account starts with nothing but its own. Run before each start: the main folder can gain
/// entries.
///
/// # Errors
/// When the folder can't be made or read.
pub fn furnish(main: &Path, folder: &Path, agent: Agent, share: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let (login, own) = (login_files(agent), akyba_files(agent));
    if let Ok(entries) = std::fs::read_dir(main) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let linked =
                if share { !login.iter().any(|file| name == *file) } else { own.iter().any(|file| name == *file) };
            if !linked {
                continue;
            }
            let link = folder.join(&name);
            if link.symlink_metadata().is_err() {
                std::os::unix::fs::symlink(entry.path(), &link)?;
            }
        }
    }
    if !share {
        for entry in std::fs::read_dir(folder)?.flatten() {
            let path = entry.path();
            let akyba = own.iter().any(|file| entry.file_name() == *file);
            if !akyba && std::fs::read_link(&path).is_ok_and(|target| target.starts_with(main)) {
                std::fs::remove_file(&path)?;
            }
        }
    }
    Ok(())
}

/// `command` started on an account: the agent it runs (after any setup, `setup && claude …`) with
/// its variable set to `folder` for that run alone (`CLAUDE_CONFIG_DIR='…' claude …`).
#[must_use]
pub fn with_account(command: &str, variable: &str, folder: &Path) -> String {
    let quoted = format!("'{}'", folder.to_string_lossy().replace('\'', "'\\''"));
    match command.rsplit_once("&& ") {
        Some((setup, last)) => format!("{setup}&& {variable}={quoted} {last}"),
        None => format!("{variable}={quoted} {command}"),
    }
}

/// Who an account is logged in as, asked of the agent pointed at its folder (`None` for the main
/// one): see [`login_from`]. Runs the agent's login check: off the main thread.
#[must_use]
pub fn logged_in_as(agent: Agent, folder: Option<&Path>, path_env: &str) -> Option<String> {
    let (program, args): (&str, &[&str]) = match agent {
        Agent::Claude => ("claude", &["auth", "status"]),
        Agent::Codex => ("codex", &["login", "status"]),
        Agent::Antigravity => return None,
    };
    let mut command = Command::new(program);
    command.args(args).env("PATH", path_env);
    if let (Some(folder), Some(variable)) = (folder, variable(agent)) {
        command.env(variable, folder);
    }
    let output = command.output().ok()?;
    let said = String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned();
    login_from(agent, &said, output.status.success())
}

/// What a login check said: the email when it gives one (Claude Code does, Codex only says it's
/// logged in), else empty; `None` when not logged in.
#[must_use]
pub fn login_from(agent: Agent, said: &str, success: bool) -> Option<String> {
    if !agent.logged_in_from(said, success) {
        return None;
    }
    let email = serde_json::Deserializer::from_str(said)
        .into_iter::<serde_json::Value>()
        .next()
        .and_then(Result::ok)
        .and_then(|status| status.get("email")?.as_str().map(str::to_owned));
    Some(email.unwrap_or_default())
}

/// What an agent says when an account has run out, read off its screen: Claude Code's "5-hour
/// limit reached ∙ resets 3pm" or "You've hit your limit", Codex's "You've hit your usage limit".
/// Says which limit, in the words a person uses ("5-hour limit", "weekly limit"), or "usage limit"
/// when the agent doesn't say. Only the last lines count: an old message scrolled up isn't news.
#[must_use]
pub fn limit_on_screen(screen: &[String]) -> Option<&'static str> {
    const LAST_LINES: usize = 12;
    let start = screen.len().saturating_sub(LAST_LINES);
    screen[start..].iter().rev().find_map(|line| {
        let line = line.to_lowercase();
        let hit =
            line.contains("limit reached") || line.contains("hit your limit") || line.contains("hit your usage limit");
        if !hit {
            return None;
        }
        Some(if line.contains("5-hour") || line.contains("session limit") {
            "5-hour limit"
        } else if line.contains("weekly") {
            "weekly limit"
        } else {
            "usage limit"
        })
    })
}

/// A limit's name as a person says it, from the usage's label: "Session" is the 5-hour limit,
/// "Week" the weekly one, and a model's own week ("Fable") its weekly limit.
#[must_use]
pub fn limit_words(label: &str) -> String {
    match label {
        "Session" => "5-hour limit".to_owned(),
        "Week" => "weekly limit".to_owned(),
        model if model.ends_with("· Session") => "5-hour limit".to_owned(),
        model => format!("weekly {} limit", model.trim_end_matches(" · Week")),
    }
}

/// What a pane runs to carry on, on another account of the same agent, from a session that
/// stopped at its limit: the same session resumed when both accounts keep their sessions in one
/// place (the main one's folder, shared), else a new one told to carry on.
#[must_use]
pub fn carry_on(agent: Agent, session: Option<&str>, both_shared: bool, quote: impl Fn(&str) -> String) -> String {
    match session.filter(|_| both_shared) {
        Some(session) => agent.resume(session),
        None => agent.start(Some(CARRY_ON), quote),
    }
}

/// The first message of a new session carrying on where one stopped at its limit.
pub const CARRY_ON: &str = "Carry on with the work in this folder. The last session stopped at its usage limit; read what changed so far (git status and the recent commits) and continue.";

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, agent: Agent) -> Account {
        Account { id: id.to_owned(), agent, name: "Work".to_owned(), share_settings: true }
    }

    #[test]
    fn an_account_lives_in_a_folder_named_after_its_agent() {
        let accounts = Path::new("/data/accounts");
        assert_eq!(folder(accounts, &account("3f9a1c", Agent::Codex)), accounts.join("codex-3f9a1c"));
        assert_eq!(variable(Agent::Claude), Some("CLAUDE_CONFIG_DIR"));
        assert!(!can_add(Agent::Antigravity));
    }

    #[test]
    fn new_ids_never_repeat_one_taken() {
        let taken = [account("00002a", Agent::Claude)];
        let id = new_id(&taken, 42);
        assert_ne!(id, "00002a");
        assert_eq!(id.len(), 6);
        assert_eq!(new_id(&[], 0x1234_5678), "345678");
    }

    #[test]
    fn the_account_is_set_for_the_agent_alone_after_any_setup() {
        let folder = Path::new("/Users/sam/Library/Application Support/Akyba/accounts/claude-3f9a1c");
        assert_eq!(
            with_account("claude 'Fix it'", "CLAUDE_CONFIG_DIR", folder),
            "CLAUDE_CONFIG_DIR='/Users/sam/Library/Application Support/Akyba/accounts/claude-3f9a1c' claude 'Fix it'"
        );
        assert_eq!(
            with_account("pnpm install && codex", "CODEX_HOME", Path::new("/a")),
            "pnpm install && CODEX_HOME='/a' codex"
        );
    }

    #[test]
    fn a_shared_folder_links_everything_but_the_login() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (main, folder) = (dir.path().join("main"), dir.path().join("accounts/claude-1"));
        std::fs::create_dir_all(main.join("commands")).expect("folders");
        std::fs::write(main.join("settings.json"), "{}").expect("write");
        std::fs::write(main.join(".credentials.json"), "secret").expect("write");
        std::fs::write(main.join(".claude.json"), "{}").expect("write");
        furnish(&main, &folder, Agent::Claude, true).expect("furnished");
        assert_eq!(std::fs::read_link(folder.join("settings.json")).expect("a link"), main.join("settings.json"));
        assert!(folder.join("commands").is_dir());
        assert!(folder.join(".credentials.json").symlink_metadata().is_err(), "the login stays its own");
        assert!(folder.join(".claude.json").symlink_metadata().is_err());
        // What the agent wrote in the folder itself stays.
        std::fs::write(main.join("CLAUDE.md"), "main").expect("write");
        std::fs::write(folder.join("CLAUDE.md"), "own").expect("write");
        furnish(&main, &folder, Agent::Claude, true).expect("again");
        assert_eq!(std::fs::read_to_string(folder.join("CLAUDE.md")).expect("read"), "own");
        // Not sharing takes the links out, and only them.
        furnish(&main, &folder, Agent::Claude, false).expect("unshared");
        assert!(folder.join("settings.json").symlink_metadata().is_err());
        assert!(folder.join("CLAUDE.md").is_file());
    }

    #[test]
    fn every_codex_account_has_akybas_profile() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (main, folder) = (dir.path().join("main"), dir.path().join("codex-1"));
        std::fs::create_dir_all(&main).expect("folders");
        std::fs::write(main.join("akyba.config.toml"), "").expect("write");
        std::fs::write(main.join("config.toml"), "").expect("write");
        furnish(&main, &folder, Agent::Codex, false).expect("furnished");
        assert!(folder.join("akyba.config.toml").symlink_metadata().is_ok());
        assert!(folder.join("config.toml").symlink_metadata().is_err(), "settings not shared");
    }

    #[test]
    fn reads_who_an_account_is_logged_in_as() {
        let claude = r#"{"loggedIn": true, "email": "sam@acme.com"}"#;
        assert_eq!(login_from(Agent::Claude, claude, true).as_deref(), Some("sam@acme.com"));
        assert_eq!(login_from(Agent::Claude, r#"{"loggedIn": false}"#, false), None);
        assert_eq!(login_from(Agent::Codex, "Logged in using ChatGPT", true).as_deref(), Some(""));
        assert_eq!(login_from(Agent::Codex, "Not logged in", false), None);
    }

    #[test]
    fn reads_a_limit_off_the_agents_screen() {
        let screen = |lines: &[&str]| lines.iter().map(|line| (*line).to_owned()).collect::<Vec<_>>();
        assert_eq!(limit_on_screen(&screen(&["⎿  5-hour limit reached ∙ resets 3pm"])), Some("5-hour limit"));
        assert_eq!(limit_on_screen(&screen(&["You've hit your limit · resets Dec 18"])), Some("usage limit"));
        assert_eq!(
            limit_on_screen(&screen(&["■ You've hit your usage limit. Upgrade to Pro, or try again in 2 days."])),
            Some("usage limit")
        );
        assert_eq!(limit_on_screen(&screen(&["Weekly limit reached ∙ resets Mon 9am"])), Some("weekly limit"));
        assert_eq!(limit_on_screen(&screen(&["Fix the login", "Done."])), None);
        let mut old = screen(&["5-hour limit reached"]);
        old.extend(std::iter::repeat_n(String::new(), 20));
        assert_eq!(limit_on_screen(&old), None, "scrolled away is old news");
    }

    #[test]
    fn names_limits_and_carries_on() {
        assert_eq!(limit_words("Session"), "5-hour limit");
        assert_eq!(limit_words("Week"), "weekly limit");
        assert_eq!(limit_words("Fable"), "weekly Fable limit");
        let quote = |text: &str| format!("'{text}'");
        assert_eq!(carry_on(Agent::Claude, Some("0b6f"), true, quote), "claude --resume 0b6f");
        assert_eq!(carry_on(Agent::Codex, Some("019d"), true, quote), "codex resume 019d");
        assert!(carry_on(Agent::Claude, Some("0b6f"), false, quote).starts_with("claude 'Carry on"));
        assert!(carry_on(Agent::Claude, None, true, quote).starts_with("claude 'Carry on"));
    }
}
