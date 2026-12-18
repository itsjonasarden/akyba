//! Jira, as a tracker: the open issues assigned to you on one Jira site, through its REST API with
//! your email and an API token. What connects it (site, email, token) is kept in a file only you
//! can read, as ClickUp's token is. A spike (`AKYBA_JIRA_ACCOUNT=Alex Doe`) stands in a made-up
//! account and made-up issues (`signed-out` for none), so no real site is reached.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use akyba_core::tracker::jira;
use akyba_core::tracker::{Choice, Stage, Ticket};
use serde::{Deserialize, Serialize};

/// The most issues read, five pages of a hundred.
const MOST_PAGES: usize = 5;

/// Jira, connected to a site with an email and an API token.
#[derive(Clone, Serialize, Deserialize)]
pub struct Jira {
    /// `https://acme.atlassian.net`.
    pub site: String,
    pub email: String,
    pub token: String,
}

impl Jira {
    /// A connection from what was typed in, with the site as a full address.
    pub fn new(site: &str, email: &str, token: &str) -> Self {
        let site = site.trim().trim_end_matches('/');
        let site = if site.starts_with("https://") || site.starts_with("http://") {
            site.to_owned()
        } else {
            format!("https://{site}")
        };
        Self { site, email: email.trim().to_owned(), token: token.trim().to_owned() }
    }

    fn stand_in() -> Option<String> {
        std::env::var("AKYBA_JIRA_ACCOUNT").ok().filter(|account| !account.is_empty())
    }

    /// `GET {site}{path}`, signed with the email and token; what went wrong in Jira's terms.
    fn get(&self, agent: &ureq::Agent, path: &str) -> Result<String, String> {
        let basic = base64(&format!("{}:{}", self.email, self.token));
        let mut response = agent
            .get(&format!("{}{path}", self.site))
            .header("Authorization", &format!("Basic {basic}"))
            .header("Accept", "application/json")
            .call()
            .map_err(|_| format!("Could not reach a Jira site at {}.", self.site))?;
        let status = response.status().as_u16();
        let body =
            response.body_mut().read_to_string().map_err(|error| format!("Jira's answer was cut off: {error}"))?;
        match status {
            200..=299 => Ok(body),
            400 => Err(jira::explain_refusal(&body).unwrap_or_else(|| "Jira refused the search.".to_owned())),
            401 | 403 => Err("Jira did not accept the email and API token.".to_owned()),
            404 => Err(format!("No Jira site at {}.", self.site)),
            429 => Err("Jira asks to slow down; trying again in a minute.".to_owned()),
            _ => Err(format!("Jira answered {status}.")),
        }
    }
}

impl crate::tracker::Tracker for Jira {
    fn name(&self) -> &'static str {
        "Jira"
    }

    fn group_name(&self) -> &'static str {
        "Project"
    }

    fn list_name(&self) -> &'static str {
        "Type"
    }

    fn has_sprints(&self) -> bool {
        true
    }

    fn choices(&self) -> Result<Vec<Choice>, String> {
        if Self::stand_in().is_some() {
            return Ok(vec![
                Choice { id: "ABC".to_owned(), name: "Acme Web".to_owned() },
                Choice { id: "OPS".to_owned(), name: "Acme Ops".to_owned() },
            ]);
        }
        let agent = crate::tracker::clickup::agent();
        let mut choices = Vec::new();
        for page in 0..MOST_PAGES {
            let path = format!("/rest/api/3/project/search?maxResults=50&startAt={}", page * 50);
            let (found, more) = jira::parse_projects(&self.get(&agent, &path)?).map_err(|error| error.to_string())?;
            choices.extend(found);
            if !more {
                break;
            }
        }
        Ok(choices)
    }

    fn account(&self) -> Result<String, String> {
        if let Some(account) = Self::stand_in() {
            return if account == "signed-out" { Err("Jira isn't connected.".to_owned()) } else { Ok(account) };
        }
        let body = self.get(&crate::tracker::clickup::agent(), "/rest/api/3/myself")?;
        jira::parse_myself(&body).ok_or_else(|| "Jira didn't say whose token it is.".to_owned())
    }

    fn my_tickets(&self, reach: &crate::tracker::Reach) -> Result<Vec<Ticket>, String> {
        if Self::stand_in().is_some() {
            return Ok(made_up_issues());
        }
        let agent = crate::tracker::clickup::agent();
        let mut tickets = Vec::new();
        let mut next: Option<String> = None;
        for _ in 0..MOST_PAGES {
            let page_token = next.as_ref().map(|token| format!("&nextPageToken={}", encode(token))).unwrap_or_default();
            let path = format!(
                "/rest/api/3/search/jql?jql={}&fields={}&maxResults=100{page_token}",
                encode(&jira::jql(&reach.scope)),
                jira::FIELDS
            );
            let page = jira::parse_search(&self.get(&agent, &path)?, &self.site).map_err(|error| error.to_string())?;
            tickets.extend(page.tickets);
            next = page.next;
            if next.is_none() {
                break;
            }
        }
        Ok(tickets)
    }
}

fn account_file() -> Option<PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join("jira-account"))
}

/// The saved connection, if one was made.
pub fn saved() -> Option<Jira> {
    if let Some(account) = Jira::stand_in() {
        return (account != "signed-out").then(|| Jira::new("acme.atlassian.net", "alex@acme.test", "made-up"));
    }
    let text = std::fs::read_to_string(account_file()?).ok()?;
    serde_json::from_str::<Jira>(&text).ok().filter(|jira| !jira.token.is_empty())
}

/// Saves the connection in a file only you can read.
pub fn save(jira: &Jira) -> Result<(), String> {
    let path = account_file().ok_or("Akyba can't find its folder to save the token in.")?;
    let refused = |error: std::io::Error| format!("Akyba couldn't save the token: {error}");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(refused)?;
    }
    let json = serde_json::to_string(jira).map_err(|error| error.to_string())?;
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

/// A query value, percent-encoded.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// Standard base64, for the Basic sign-in.
fn base64(text: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in text.as_bytes().chunks(3) {
        let bytes = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let joined = (u32::from(bytes[0]) << 16) | (u32::from(bytes[1]) << 8) | u32::from(bytes[2]);
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(char::from(ALPHABET[((joined >> (18 - 6 * index)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The spike's made-up issues, in one made-up project.
fn made_up_issues() -> Vec<Ticket> {
    let issue = |number: u32, title: &str, status: &str, stage: Stage, kind: &str, priority: &str| Ticket {
        id: format!("1{number:04}"),
        key: format!("ABC-{number}"),
        title: title.to_owned(),
        status: status.to_owned(),
        status_color: None,
        source: "Jira".to_owned(),
        stage: Some(stage),
        url: format!("https://acme.atlassian.net/browse/ABC-{number}"),
        group: Some("Acme Web".to_owned()),
        list: Some(kind.to_owned()),
        priority: Some(priority.to_owned()),
        tags: Vec::new(),
        due: None,
    };
    vec![
        issue(240, "Filter on every list page", "In Progress", Stage::Doing, "Story", "high"),
        issue(251, "Retry failed webhooks with backoff", "In Review", Stage::Doing, "Bug", "urgent"),
        issue(224, "Name sessions after their issue", "To Do", Stage::ToDo, "Task", "normal"),
        issue(262, "Export the customer list as CSV", "Backlog", Stage::ToDo, "Story", "low"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_signs_in() {
        assert_eq!(base64("alex@acme.test:abc"), "YWxleEBhY21lLnRlc3Q6YWJj");
        assert_eq!(base64("ab"), "YWI=");
        assert_eq!(base64("a"), "YQ==");
    }

    #[test]
    fn a_site_becomes_an_address() {
        assert_eq!(Jira::new(" acme.atlassian.net/ ", "a", "b").site, "https://acme.atlassian.net");
        assert_eq!(Jira::new("https://acme.atlassian.net", "a", "b").site, "https://acme.atlassian.net");
    }

    #[test]
    fn queries_are_encoded() {
        assert_eq!(encode("a = b()"), "a%20%3D%20b%28%29");
    }
}
