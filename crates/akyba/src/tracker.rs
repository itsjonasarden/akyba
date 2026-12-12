//! Where tickets come from: one small interface every tracker fills in, so the ticket picker, the
//! Tickets panel, the pane header, worktree names and pull request matching never know which
//! tracker it is. Its calls block, so callers run them off the main thread. With no tracker set up,
//! nothing about tickets shows but the row in Settings that sets one up.

use std::sync::Arc;

use akyba_core::tracker::{Choice, Scope, Ticket};
use serde::{Deserialize, Serialize};

/// A tracker: who you are in it, and the open tickets assigned to you.
pub trait Tracker: Send + Sync {
    /// Its name, as Settings and its own messages say it ("ClickUp").
    fn name(&self) -> &'static str;
    /// What it calls the largest grouping a ticket sits in, for the Tickets panel's filter
    /// ("Space"; a team or a project elsewhere).
    fn group_name(&self) -> &'static str;
    /// What it calls the grouping within that, for the filter too: ClickUp's lists, Jira's issue
    /// types.
    fn list_name(&self) -> &'static str {
        "List"
    }
    /// Who the connection belongs to, to say it in Settings; its own words when it fails.
    fn account(&self) -> Result<String, String>;
    /// The open tickets assigned to you, as far as `reach` goes.
    fn my_tickets(&self, reach: &Reach) -> Result<Vec<Ticket>, String>;
    /// What a repo's scope can keep to (Jira's projects, ClickUp's spaces); none when it can't.
    fn choices(&self) -> Result<Vec<Choice>, String> {
        Ok(Vec::new())
    }
    /// Whether it has sprints, so Settings offers "Open sprint only".
    fn has_sprints(&self) -> bool {
        false
    }
    /// What it calls a sprint ("cycle" in Linear).
    fn sprint_name(&self) -> &'static str {
        "sprint"
    }
    /// Whether its tickets belong to a repository, so a repo shows its own (GitHub).
    fn keeps_to_repo(&self) -> bool {
        false
    }
}

/// How far a fetch of tickets reaches: a repo's scope, and the repository on GitHub for trackers
/// that keep to one. Repos that reach as far share one fetch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Reach {
    pub scope: Scope,
    pub repo: Option<String>,
}

/// How a tracker is connected, so Settings can draw it.
pub enum Connect {
    /// A personal token pasted in, and the page that makes one.
    Token { create_at: &'static str },
    /// A site, an email and an API token, and the page that makes the token.
    Site { create_at: &'static str },
    /// Signed in with a command-line tool that keeps the sign-in, with the command that does it.
    Cli { command: &'static str },
    /// Nothing to set up (the demo's made-up tickets).
    Nothing,
}

/// What connecting takes, as typed into Settings: a token, and for a site's tracker its address
/// and your email too.
#[derive(Default)]
pub struct Credentials {
    pub site: String,
    pub email: String,
    pub token: String,
}

/// The trackers Akyba knows, as Settings offers them and settings.json saves the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// No tracker: no tickets anywhere.
    #[default]
    None,
    ClickUp,
    #[serde(rename = "github")]
    GitHub,
    Jira,
    Linear,
    /// The demo's made-up tickets, never saved as a choice.
    #[serde(skip)]
    MadeUp,
}

impl Kind {
    /// What Settings offers to choose.
    pub const CHOICES: [Self; 5] = [Self::None, Self::ClickUp, Self::GitHub, Self::Jira, Self::Linear];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::ClickUp => "ClickUp",
            Self::GitHub => "GitHub Issues",
            Self::Jira => "Jira",
            Self::Linear => "Linear",
            Self::MadeUp => "Made-up tickets",
        }
    }

    /// A key as this tracker writes them, for examples in Settings.
    pub fn example_key(self) -> &'static str {
        match self {
            Self::GitHub => "#12",
            Self::None | Self::ClickUp | Self::Jira | Self::Linear | Self::MadeUp => "ABC-123",
        }
    }

    pub fn connect(self) -> Connect {
        match self {
            Self::ClickUp => Connect::Token { create_at: "https://app.clickup.com/settings/apps" },
            Self::GitHub => Connect::Cli { command: "gh auth login" },
            Self::Jira => Connect::Site { create_at: "https://id.atlassian.com/manage-profile/security/api-tokens" },
            Self::Linear => Connect::Token { create_at: "https://linear.app/settings/account/security" },
            Self::None | Self::MadeUp => Connect::Nothing,
        }
    }

    /// The tracker, connected with what was saved for it before, if anything was. Blocks.
    pub fn saved(self) -> Option<Arc<dyn Tracker>> {
        match self {
            Self::ClickUp => crate::clickup::token().map(|token| Arc::new(crate::clickup::ClickUp { token }) as _),
            // Signed in with gh is connected; nothing of Akyba's is saved.
            Self::GitHub => {
                crate::github::GitHubIssues.account().is_ok().then(|| Arc::new(crate::github::GitHubIssues) as _)
            }
            Self::Jira => crate::jira::saved().map(|jira| Arc::new(jira) as _),
            Self::Linear => crate::linear::saved().map(|linear| Arc::new(linear) as _),
            Self::None | Self::MadeUp => None,
        }
    }

    /// Connects with what was typed in, checks it, and saves it: the tracker and who it's for.
    /// Blocks.
    pub fn connect_with(self, credentials: &Credentials) -> Result<(Arc<dyn Tracker>, String), String> {
        match self {
            Self::ClickUp => {
                let tracker = crate::clickup::ClickUp { token: credentials.token.trim().to_owned() };
                let account = tracker.account()?;
                crate::clickup::save_token(&tracker.token)?;
                Ok((Arc::new(tracker), account))
            }
            Self::Jira => {
                let tracker = crate::jira::Jira::new(&credentials.site, &credentials.email, &credentials.token);
                let account = tracker.account()?;
                crate::jira::save(&tracker)?;
                Ok((Arc::new(tracker), account))
            }
            Self::Linear => {
                let tracker = crate::linear::Linear { key: credentials.token.trim().to_owned() };
                let account = tracker.account()?;
                crate::linear::save(&tracker)?;
                Ok((Arc::new(tracker), account))
            }
            Self::GitHub | Self::None | Self::MadeUp => Err("There is nothing to connect.".to_owned()),
        }
    }

    /// Forgets what was saved to connect it.
    pub fn forget(self) {
        match self {
            Self::ClickUp => crate::clickup::forget_token(),
            Self::Jira => crate::jira::forget(),
            Self::Linear => crate::linear::forget(),
            Self::None | Self::GitHub | Self::MadeUp => {}
        }
    }
}

/// The demo's tickets (`pnpm demo`, spikes, screenshots): a tracker of its own, so everything that
/// shows tickets is shown working without reaching a real one.
pub struct MadeUp(pub Vec<Ticket>);

impl Tracker for MadeUp {
    fn name(&self) -> &'static str {
        Kind::MadeUp.name()
    }

    fn group_name(&self) -> &'static str {
        "Space"
    }

    fn account(&self) -> Result<String, String> {
        Ok("the demo".to_owned())
    }

    fn my_tickets(&self, _reach: &Reach) -> Result<Vec<Ticket>, String> {
        Ok(self.0.clone())
    }
}
