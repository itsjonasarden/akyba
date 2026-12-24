//! The author agent's turns on a branch, numbered and kept: the files before and after each, what
//! it was asked and which files it changed. A pane keeps only its own last turn (to undo it); these
//! stay, per branch, across panes, agents and restarts, so a review can show "turn 3" or what changed
//! since you last looked. They live in the repository as refs of Akyba's, the same for every agent.

use std::path::Path;

use super::model::Turn;
use super::scope::run;
use super::store::key;
use crate::agents::Agent;
use crate::grid::snapshot::{self, Snapshot};

/// How much of what the agent was asked is kept: enough to recognise the turn by.
const ASKED: usize = 200;

/// Keeps a turn that just ended on `branch` as the next numbered one, and returns it. A turn that
/// changed nothing isn't kept, and says so.
pub fn record(
    checkout: &Path,
    branch: &str,
    agent: Agent,
    asked: Option<String>,
    before: &Snapshot,
    after: &Snapshot,
    ended: i64,
) -> Result<Turn, String> {
    if before.tree == after.tree {
        return Err("the turn changed nothing".to_owned());
    }
    let files = snapshot::changed_between(checkout, before, after);
    let asked = asked.map(|asked| cut(asked.trim())).filter(|asked| !asked.is_empty());
    // Two panes on one branch can end turns at once; the number is claimed by creating its ref,
    // which fails for the second, which then takes the next one.
    let mut number = numbers(checkout, branch).into_iter().max().unwrap_or(0);
    for _ in 0..8 {
        number += 1;
        let turn = Turn {
            number,
            agent,
            ended,
            asked: asked.clone(),
            before: before.commit.clone(),
            after: after.commit.clone(),
            files: files.clone(),
        };
        let about = serde_json::to_string(&turn).map_err(|error| error.to_string())?;
        // What the turn was is kept as the message of a commit beside it, so one git call lists them all.
        let meta = run(checkout, &["commit-tree", &after.tree, "-p", &after.commit, "-m", &about])
            .ok_or("git can't keep the turn")?
            .trim()
            .to_owned();
        if run(checkout, &["update-ref", &name(branch, number, "meta"), &meta, ""]).is_none() {
            continue;
        }
        for (side, commit) in [("before", &before.commit), ("after", &after.commit)] {
            run(checkout, &["update-ref", &name(branch, number, side), commit]).ok_or("git can't keep the turn")?;
        }
        return Ok(turn);
    }
    Err("git can't number the turn".to_owned())
}

/// The turns kept for `branch`, oldest first.
#[must_use]
pub fn list(checkout: &Path, branch: &str) -> Vec<Turn> {
    let listed =
        run(checkout, &["for-each-ref", "--format=%(refname)%00%(contents)%01", &prefix(branch)]).unwrap_or_default();
    let mut turns: Vec<Turn> = listed
        .split('\u{1}')
        .filter_map(|record| {
            let (name, contents) = record.trim_start_matches('\n').split_once('\0')?;
            name.ends_with("/meta").then(|| serde_json::from_str(contents.trim()).ok()).flatten()
        })
        .collect();
    turns.sort_by_key(|turn| turn.number);
    turns
}

/// The numbers already taken on `branch`.
fn numbers(checkout: &Path, branch: &str) -> Vec<u32> {
    let prefix = prefix(branch);
    run(checkout, &["for-each-ref", "--format=%(refname)", &prefix])
        .unwrap_or_default()
        .lines()
        .filter_map(|name| name.strip_prefix(&prefix)?.split('/').next()?.parse().ok())
        .collect()
}

/// Where a branch's turns are kept, ending in a slash.
fn prefix(branch: &str) -> String {
    format!("{}/", snapshot::kept_as(&format!("review/{}", key(branch))))
}

fn name(branch: &str, number: u32, side: &str) -> String {
    format!("{}{number}/{side}", prefix(branch))
}

fn cut(text: &str) -> String {
    if text.chars().count() <= ASKED {
        return text.to_owned();
    }
    let mut short: String = text.chars().take(ASKED - 1).collect();
    short.push('…');
    short
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::scope::tests::Repo;

    #[test]
    fn turns_of_every_agent_are_numbered_kept_and_listed_per_branch() {
        let repo = Repo::new(&[("cart.ts", "v1\n")]);
        repo.git(&["checkout", "-q", "-b", "feat/cart"]);
        let first =
            repo.turn("feat/cart", Agent::Claude, "  Round totals to cents  ", |repo| repo.write("cart.ts", "v2\n"));
        let nothing = repo.turn("feat/cart", Agent::Codex, "just look", |_| {});
        assert_eq!(nothing, Err("the turn changed nothing".to_owned()));
        let long = "explain ".repeat(60);
        repo.turn("feat/cart", Agent::Codex, &long, |repo| repo.write("new.ts", "new\n")).expect("kept");
        repo.turn("feat/cart", Agent::Antigravity, "tidy", |repo| {
            std::fs::remove_file(repo.path.join("new.ts")).expect("remove");
            repo.write("cart.ts", "v3\n");
        })
        .expect("kept");
        // A branch whose name starts the same keeps its own count.
        repo.turn("feat", Agent::Claude, "other", |repo| repo.write("other.ts", "o\n")).expect("kept");

        let turns = list(&repo.path, "feat/cart");
        let summary: Vec<(u32, Agent, Vec<String>)> =
            turns.iter().map(|turn| (turn.number, turn.agent, turn.files.clone())).collect();
        assert_eq!(
            summary,
            [
                (1, Agent::Claude, vec!["cart.ts".to_owned()]),
                (2, Agent::Codex, vec!["new.ts".to_owned()]),
                (3, Agent::Antigravity, vec!["cart.ts".to_owned(), "new.ts".to_owned()]),
            ]
        );
        assert_eq!(turns[0], first.expect("kept"), "listed as it was recorded");
        assert_eq!(turns[0].asked.as_deref(), Some("Round totals to cents"));
        let asked = turns[1].asked.as_deref().expect("asked");
        assert_eq!(asked.chars().count(), 200);
        assert!(asked.ends_with('…'));
        assert_eq!(turns[2].ended, 1_800_000_000);
        // The snapshots stay readable: what turn 1 left is there to show.
        assert_eq!(repo.git(&["show", &format!("{}:cart.ts", turns[0].after)]), "v2");

        let other = list(&repo.path, "feat");
        assert_eq!(other.iter().map(|turn| turn.number).collect::<Vec<_>>(), [1]);
        assert_eq!(list(&repo.path, "main"), []);
    }
}
