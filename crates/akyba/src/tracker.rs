//! Where tickets come from: one small interface every tracker fills in, so the ticket picker, the
//! Tickets panel, the pane header, worktree names and pull request matching never know which
//! tracker it is. Its calls block, so callers run them off the main thread. With no tracker set up,
//! nothing about tickets shows but the row in Settings that sets one up.

use std::sync::Arc;

use akyba_core::tracker::Ticket;
use serde::{Deserialize, Serialize};

/// A tracker: who you are in it, and the open tickets assigned to you.
pub trait Tracker: Send + Sync {
    /// Its name, as Settings and its own messages say it ("ClickUp").
    fn name(&self) -> &'static str;
    /// What it calls the largest grouping a ticket sits in, for the Tickets panel's filter
    /// ("Space"; a team or a project elsewhere).
    fn group_name(&self) -> &'static str;
    /// Who the connection belongs to, to say it in Settings; its own words when it fails.
    fn account(&self) -> Result<String, String>;
    /// The open tickets assigned to you.
    fn my_tickets(&self) -> Result<Vec<Ticket>, String>;
}

/// How a tracker is connected, so Settings can draw it.
pub enum Connect {
    /// A personal token pasted in, with where to get one.
    Token { where_to_get_one: &'static str },
    /// Signed in with a command-line tool that keeps the sign-in, with the command that does it.
    Cli { command: &'static str },
    /// Nothing to set up (the demo's made-up tickets).
    Nothing,
}

/// The trackers Akyba knows, as Settings offers them and settings.json saves the choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// No tracker: no tickets anywhere.
    #[default]
    None,
    ClickUp,
    #[serde(rename = "github")]
    GitHub,
    /// The demo's made-up tickets, never saved as a choice.
    #[serde(skip)]
    MadeUp,
}

impl Kind {
    /// What Settings offers to choose.
    pub const CHOICES: [Self; 3] = [Self::None, Self::ClickUp, Self::GitHub];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::ClickUp => "ClickUp",
            Self::GitHub => "GitHub Issues",
            Self::MadeUp => "Made-up tickets",
        }
    }

    /// A key as this tracker writes them, for examples in Settings.
    pub fn example_key(self) -> &'static str {
        match self {
            Self::GitHub => "#12",
            Self::None | Self::ClickUp | Self::MadeUp => "ABC-123",
        }
    }

    pub fn connect(self) -> Connect {
        match self {
            Self::ClickUp => Connect::Token { where_to_get_one: "ClickUp → Settings → Apps" },
            Self::GitHub => Connect::Cli { command: "gh auth login" },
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
            Self::None | Self::MadeUp => None,
        }
    }

    /// Connects with `credential` (a token), checks it, and saves it: the tracker and who it's for.
    /// Blocks.
    pub fn connect_with(self, credential: &str) -> Result<(Arc<dyn Tracker>, String), String> {
        match self {
            Self::ClickUp => {
                let tracker = crate::clickup::ClickUp { token: credential.trim().to_owned() };
                let account = tracker.account()?;
                crate::clickup::save_token(&tracker.token)?;
                Ok((Arc::new(tracker), account))
            }
            Self::GitHub | Self::None | Self::MadeUp => Err("There is nothing to connect.".to_owned()),
        }
    }

    /// Forgets what was saved to connect it.
    pub fn forget(self) {
        if self == Self::ClickUp {
            crate::clickup::forget_token();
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

    fn my_tickets(&self) -> Result<Vec<Ticket>, String> {
        Ok(self.0.clone())
    }
}
