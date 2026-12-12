//! Linear, as a tracker: the open issues assigned to you, through its GraphQL API with a personal
//! API key, kept in a file only you can read as ClickUp's token is. A spike
//! (`AKYBA_LINEAR_ACCOUNT=Alex Doe`) stands in a made-up account and made-up issues (`signed-out`
//! for none), so Linear is never reached.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use akyba_core::linear;
use akyba_core::tracker::{Choice, Stage, Ticket};
use serde::{Deserialize, Serialize};

/// The most issues read, five pages of a hundred.
const MOST_PAGES: usize = 5;

/// Linear, connected with a personal API key.
#[derive(Clone, Serialize, Deserialize)]
pub struct Linear {
    pub key: String,
}

impl Linear {
    fn stand_in() -> Option<String> {
        std::env::var("AKYBA_LINEAR_ACCOUNT").ok().filter(|account| !account.is_empty())
    }

    /// One GraphQL request; what went wrong in Linear's words, or ours where it says little.
    fn ask(&self, agent: &ureq::Agent, body: &str) -> Result<String, String> {
        let mut response = agent
            .post(linear::ENDPOINT)
            .header("Authorization", &self.key)
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|error| format!("Could not reach Linear: {error}"))?;
        let status = response.status().as_u16();
        let text =
            response.body_mut().read_to_string().map_err(|error| format!("Linear's answer was cut off: {error}"))?;
        match status {
            200..=299 | 400 => Ok(text),
            401 | 403 => Err("Linear did not accept the API key.".to_owned()),
            429 => Err("Linear asks to slow down; trying again in a minute.".to_owned()),
            _ => Err(format!("Linear answered {status}.")),
        }
    }
}

/// Linear's own refusal of a key, in our words.
fn refused(message: String) -> String {
    if message.to_lowercase().contains("authenticat") {
        "Linear did not accept the API key.".to_owned()
    } else {
        message
    }
}

impl crate::tracker::Tracker for Linear {
    fn name(&self) -> &'static str {
        "Linear"
    }

    fn group_name(&self) -> &'static str {
        "Team"
    }

    fn list_name(&self) -> &'static str {
        "Project"
    }

    fn has_sprints(&self) -> bool {
        true
    }

    fn sprint_name(&self) -> &'static str {
        "cycle"
    }

    fn account(&self) -> Result<String, String> {
        if let Some(account) = Self::stand_in() {
            return if account == "signed-out" { Err("Linear isn't connected.".to_owned()) } else { Ok(account) };
        }
        let answer = self.ask(&crate::clickup::agent(), &linear::request(linear::VIEWER))?;
        linear::parse_viewer(&answer).map_err(refused)
    }

    fn my_tickets(&self, reach: &crate::tracker::Reach) -> Result<Vec<Ticket>, String> {
        if Self::stand_in().is_some() {
            return Ok(made_up_issues());
        }
        let agent = crate::clickup::agent();
        let mut tickets = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..MOST_PAGES {
            let answer = self.ask(&agent, &linear::issues_request(&reach.scope, after.as_deref()))?;
            let (found, next) = linear::parse_issues(&answer).map_err(refused)?;
            tickets.extend(found);
            after = next;
            if after.is_none() {
                break;
            }
        }
        Ok(tickets)
    }

    fn choices(&self) -> Result<Vec<Choice>, String> {
        if Self::stand_in().is_some() {
            return Ok(vec![
                Choice { id: "t1".to_owned(), name: "Acme Web".to_owned() },
                Choice { id: "t2".to_owned(), name: "Acme Ops".to_owned() },
            ]);
        }
        let answer = self.ask(&crate::clickup::agent(), &linear::request(linear::TEAMS))?;
        linear::parse_teams(&answer).map_err(refused)
    }
}

fn account_file() -> Option<PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join("linear-account"))
}

/// The saved connection, if one was made.
pub fn saved() -> Option<Linear> {
    if let Some(account) = Linear::stand_in() {
        return (account != "signed-out").then(|| Linear { key: "made-up".to_owned() });
    }
    let text = std::fs::read_to_string(account_file()?).ok()?;
    serde_json::from_str::<Linear>(&text).ok().filter(|linear| !linear.key.is_empty())
}

/// Saves the connection in a file only you can read.
pub fn save(linear: &Linear) -> Result<(), String> {
    let path = account_file().ok_or("Akyba can't find its folder to save the key in.")?;
    let refused = |error: std::io::Error| format!("Akyba couldn't save the key: {error}");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(refused)?;
    }
    let json = serde_json::to_string(linear).map_err(|error| error.to_string())?;
    let mut file =
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&path).map_err(refused)?;
    file.write_all(json.as_bytes()).map_err(refused)?;
    // A file made by someone else first keeps its own permissions; make sure they're 0600.
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600)).map_err(refused)
}

pub fn forget() {
    if let Some(path) = account_file() {
        let _ = std::fs::remove_file(path);
    }
}

/// The spike's made-up issues, in one made-up team.
fn made_up_issues() -> Vec<Ticket> {
    let issue = |number: u32, title: &str, status: &str, stage: Stage, project: &str, priority: &str| Ticket {
        id: format!("issue-{number}"),
        key: format!("ABC-{number}"),
        title: title.to_owned(),
        status: status.to_owned(),
        status_color: None,
        source: "Linear".to_owned(),
        stage: Some(stage),
        url: format!("https://linear.app/acme/issue/ABC-{number}"),
        group: Some("Acme Web".to_owned()),
        list: Some(project.to_owned()),
        priority: Some(priority.to_owned()),
        tags: Vec::new(),
        due: None,
    };
    vec![
        issue(240, "Filter on every list page", "In Progress", Stage::Doing, "Lists", "high"),
        issue(251, "Retry failed webhooks with backoff", "In Review", Stage::Doing, "Payments", "urgent"),
        issue(224, "Name sessions after their ticket", "Todo", Stage::ToDo, "Lists", "normal"),
        issue(262, "Export the customer list as CSV", "Backlog", Stage::ToDo, "Payments", "low"),
    ]
}
