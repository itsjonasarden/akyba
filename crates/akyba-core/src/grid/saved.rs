//! Panes as they're kept while they aren't open: each tab's folder, name and agent's session, and
//! the grids they were laid out in. A window's own grids are kept for the next start
//! (`sessions.json`); a repository closed in a window keeps its panes here (`ClosedRepos`, in
//! `closed.json`) until it's opened again, when they come back the way a start brings them back.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::layout::Shape;
use crate::agents::Agent;

/// A group of panes: where its grid is kept, its repo, its name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedGroup {
    pub key: PathBuf,
    pub repo: PathBuf,
    pub name: String,
}

/// One grid of panes, by the repo (or group) it belongs to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedPage {
    pub project: PathBuf,
    pub shape: Shape,
    pub tabs: Vec<SavedTab>,
}

impl SavedPage {
    /// Whether its tabs fill its shape, so it can be laid out again.
    #[must_use]
    pub fn fits(&self) -> bool {
        !self.tabs.is_empty() && self.shape.tab_count() == self.tabs.len()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    pub cwd: PathBuf,
    /// A name typed by hand for the tab.
    #[serde(default)]
    pub name: Option<String>,
    /// The agent's session that was running in it, offered for resuming.
    #[serde(default, alias = "claude_session")]
    pub session: Option<String>,
    /// Whose session it is; grids saved before Codex knew only Claude Code.
    #[serde(default)]
    pub agent: Option<Agent>,
    /// The account it ran on, by its id; missing, the agent's main one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
}

/// A repository's panes as it closed: the grids of its Ungrouped and of each of its groups, its
/// groups' names, and the one that showed.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ClosedRepo {
    pub pages: Vec<SavedPage>,
    #[serde(default)]
    pub groups: Vec<SavedGroup>,
    /// The group (or the repo's Ungrouped) that showed last, to show again.
    #[serde(default)]
    pub shown: Option<PathBuf>,
}

impl ClosedRepo {
    /// How many panes close with it.
    #[must_use]
    pub fn pane_count(&self) -> usize {
        self.pages.iter().map(|page| page.tabs.len()).sum()
    }
}

/// The repositories closed with panes, by their folder, until each is opened again.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClosedRepos(BTreeMap<PathBuf, ClosedRepo>);

impl ClosedRepos {
    /// Reads them from `file`; none when it's missing or can't be read.
    #[must_use]
    pub fn load(file: &Path) -> Self {
        std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
    }

    /// Writes them to `file`.
    ///
    /// # Errors
    /// When the file can't be written.
    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(file, text)
    }

    /// Keeps `repo`'s panes as it closes: the latest close is the one kept. One closed with no
    /// panes keeps nothing, and forgets what an earlier close kept.
    pub fn closed(&mut self, repo: &Path, panes: ClosedRepo) {
        let mut panes = panes;
        panes.pages.retain(SavedPage::fits);
        if panes.pages.is_empty() {
            self.0.remove(repo);
        } else {
            self.0.insert(repo.to_owned(), panes);
        }
    }

    /// Takes `repo`'s panes as it opens again: they're open after, so they're kept no more.
    pub fn reopened(&mut self, repo: &Path) -> Option<ClosedRepo> {
        self.0.remove(repo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::layout::Layout;

    fn tab(cwd: &str, session: Option<&str>, agent: Agent) -> SavedTab {
        SavedTab {
            cwd: PathBuf::from(cwd),
            name: None,
            session: session.map(str::to_owned),
            agent: session.map(|_| agent),
            account: None,
        }
    }

    /// A grid of `tabs` side by side, as `Layout` would save it.
    fn page(project: &str, tabs: Vec<SavedTab>) -> SavedPage {
        let mut layout = Layout::default();
        for index in 0..tabs.len() {
            layout.add_tab(crate::grid::layout::TabId(index as u64 + 1), None);
        }
        SavedPage { project: PathBuf::from(project), shape: layout.shape(), tabs }
    }

    fn acme(sessions: &[(&str, Agent)]) -> ClosedRepo {
        let tabs = sessions.iter().map(|(id, agent)| tab("/code/acme-web", Some(id), *agent)).collect();
        ClosedRepo {
            pages: vec![page("/code/acme-web", tabs)],
            groups: vec![SavedGroup {
                key: PathBuf::from("/code/acme-web/.akyba-group-1"),
                repo: PathBuf::from("/code/acme-web"),
                name: "ABC-123".to_owned(),
            }],
            shown: Some(PathBuf::from("/code/acme-web")),
        }
    }

    #[test]
    fn a_closed_repo_keeps_its_panes_until_it_opens_again() {
        let repo = Path::new("/code/acme-web");
        let mut closed = ClosedRepos::default();
        let panes = acme(&[("1111", Agent::Claude), ("2222", Agent::Codex), ("3333", Agent::Antigravity)]);
        closed.closed(repo, panes.clone());
        assert_eq!(closed.reopened(Path::new("/code/other")), None);
        let back = closed.reopened(repo).expect("its panes come back");
        assert_eq!(back, panes);
        assert_eq!(back.pane_count(), 3);
        // Every agent's session comes back, to resume.
        let agents: Vec<_> = back.pages[0].tabs.iter().map(|tab| tab.agent).collect();
        assert_eq!(agents, [Some(Agent::Claude), Some(Agent::Codex), Some(Agent::Antigravity)]);
        assert_eq!(closed.reopened(repo), None, "opened, they're no longer kept");
    }

    #[test]
    fn a_repo_closed_twice_keeps_the_latest() {
        let repo = Path::new("/code/acme-web");
        let mut closed = ClosedRepos::default();
        closed.closed(repo, acme(&[("1111", Agent::Claude)]));
        closed.closed(repo, acme(&[("2222", Agent::Codex), ("3333", Agent::Claude)]));
        assert_eq!(closed.reopened(repo).map(|back| back.pane_count()), Some(2));
        // Closed with no panes, it forgets an earlier close's.
        closed.closed(repo, acme(&[("1111", Agent::Claude)]));
        closed.closed(repo, ClosedRepo::default());
        assert_eq!(closed.reopened(repo), None);
    }

    #[test]
    fn they_are_kept_on_disk_between_starts() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let file = dir.path().join("closed.json");
        let mut closed = ClosedRepos::load(&file);
        closed.closed(Path::new("/code/acme-web"), acme(&[("1111", Agent::Codex)]));
        closed.save(&file).expect("saved");
        let mut read = ClosedRepos::load(&file);
        assert_eq!(read, closed);
        assert_eq!(read.reopened(Path::new("/code/acme-web")).map(|back| back.pane_count()), Some(1));
        std::fs::write(&file, "not json").expect("written");
        assert_eq!(ClosedRepos::load(&file), ClosedRepos::default());
    }

    #[test]
    fn a_grid_whose_tabs_dont_fill_it_isnt_kept() {
        let mut broken = page("/code/acme-web", vec![tab("/code/acme-web", None, Agent::Claude)]);
        broken.tabs.clear();
        let mut closed = ClosedRepos::default();
        closed.closed(Path::new("/code/acme-web"), ClosedRepo { pages: vec![broken], ..ClosedRepo::default() });
        assert_eq!(closed.reopened(Path::new("/code/acme-web")), None);
    }
}
