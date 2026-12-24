//! A branch's commits past its base, for a review of work that wasn't done in Akyba's panes: with
//! no turns kept, the commits are what the Turns list shows, each with its message, time and size.
//! Where turns are kept, the commits made outside them (by hand, or before Akyba saw the branch)
//! are listed after them, so nothing on the branch goes unseen.

use std::collections::HashSet;
use std::path::Path;

use super::model::{Commit, Turn};
use super::scope::run;

/// The commits on the branch checked out in `checkout` that `base` hasn't, oldest first. A commit
/// that `looked_head` (the head when you last marked the review looked at) already had is `seen`.
/// Empty outside a repository, or when the branch has nothing past its base. Blocks.
#[must_use]
pub fn list(checkout: &Path, base: &str, looked_head: Option<&str>) -> Vec<Commit> {
    let Some(from) = super::scope::base(checkout, base) else { return Vec::new() };
    // One record per commit: a separator, its hash, time and subject, then a line per file it changed.
    let log = run(
        checkout,
        &[
            "log",
            "--reverse",
            "--no-color",
            "-M",
            "--numstat",
            "--format=%x1e%H%x1f%ct%x1f%s",
            &format!("{from}..HEAD"),
        ],
    )
    .unwrap_or_default();
    let seen = looked_head.map(|head| reachable(checkout, &from, head)).unwrap_or_default();
    log.split('\u{1e}')
        .filter_map(|record| {
            let mut lines = record.lines();
            let mut fields = lines.next()?.splitn(3, '\u{1f}');
            let (hash, time, subject) = (fields.next()?, fields.next()?, fields.next().unwrap_or_default());
            let (mut files, mut added, mut removed) = (0, 0, 0);
            for line in lines.filter(|line| !line.trim().is_empty()) {
                let mut counts = line.splitn(3, '\t');
                // A binary file says "-" for both: it counts as a file with no lines.
                added += counts.next().and_then(|count| count.parse::<usize>().ok()).unwrap_or(0);
                removed += counts.next().and_then(|count| count.parse::<usize>().ok()).unwrap_or(0);
                files += 1;
            }
            Some(Commit {
                seen: seen.contains(hash),
                hash: hash.to_owned(),
                time: time.trim().parse().unwrap_or(0),
                subject: subject.trim().to_owned(),
                files,
                added,
                removed,
            })
        })
        .collect()
}

/// The commits of `commits` that no turn in `turns` made: a turn made a commit when the commit came
/// between the head at its start and the head at its end (each snapshot's parent). Blocks.
#[must_use]
pub fn outside_turns(checkout: &Path, commits: Vec<Commit>, turns: &[Turn]) -> Vec<Commit> {
    if turns.is_empty() {
        return commits;
    }
    let mut made: HashSet<String> = HashSet::new();
    for turn in turns {
        let range = format!("{}^..{}^", turn.before, turn.after);
        made.extend(run(checkout, &["rev-list", &range]).unwrap_or_default().lines().map(str::to_owned));
    }
    commits.into_iter().filter(|commit| !made.contains(&commit.hash)).collect()
}

/// The commits `head` has past `from`: none when `head` is gone (the branch was rebased since).
fn reachable(checkout: &Path, from: &str, head: &str) -> HashSet<String> {
    run(checkout, &["rev-list", &format!("{from}..{head}")]).unwrap_or_default().lines().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Agent;
    use crate::review::scope::tests::Repo;
    use crate::review::{Range, Scope, Shown, scope};

    #[test]
    fn a_branch_without_turns_lists_its_commits_and_what_came_since_you_looked() {
        let repo = Repo::new(&[("cart.ts", "one\ntwo\n")]);
        // Commits on main after the branch left it aren't the branch's.
        repo.git(&["checkout", "-q", "-b", "abc-123"]);
        repo.write("cart.ts", "one\ntwo, rounded\nthree\n");
        repo.write("totals.ts", "sum\n");
        let first = repo.commit("Round the cart's total\n\nA longer body that isn't shown.");
        repo.git(&["checkout", "-q", "main"]);
        repo.write("readme.md", "main moves on\n");
        repo.commit("on main");
        repo.git(&["checkout", "-q", "abc-123"]);
        repo.write("image.png", "\u{0}\u{1}binary");
        let second = repo.commit("Add the cart's picture");

        let commits = list(&repo.path, "main", None);
        let summary: Vec<(&str, &str, usize, usize, usize, bool)> = commits
            .iter()
            .map(|c| (c.hash.as_str(), c.subject.as_str(), c.files, c.added, c.removed, c.seen))
            .collect();
        assert_eq!(
            summary,
            [
                (first.as_str(), "Round the cart's total", 2, 3, 1, false),
                (second.as_str(), "Add the cart's picture", 1, 0, 0, false),
            ]
        );
        assert!(commits[0].time > 1_600_000_000, "its commit time");

        // Marked looked at the first: only the second is new, and since you looked shows its files.
        let seen: Vec<bool> = list(&repo.path, "main", Some(&first)).iter().map(|c| c.seen).collect();
        assert_eq!(seen, [true, false]);
        let subject = repo.subject("abc-123");
        let since = scope::range_from(&subject, &Shown::Scope(Scope::SinceLastLooked), &[], None, Some(&first));
        assert_eq!(since, Some(Range { from: first.clone(), to: None }));
        // A head that's gone (rebased away) leaves every commit new.
        let gone = list(&repo.path, "main", Some("0123456789abcdef0123456789abcdef01234567"));
        assert!(gone.iter().all(|c| !c.seen));
        repo.git(&["checkout", "-q", "main"]);
        assert_eq!(list(&repo.path, "main", None), [], "nothing past its base");
    }

    #[test]
    fn commits_a_turn_made_are_left_to_the_turn() {
        let repo = Repo::new(&[("cart.ts", "v1\n")]);
        repo.git(&["checkout", "-q", "-b", "abc-123"]);
        repo.write("by-hand.ts", "mine\n");
        let by_hand = repo.commit("Done by hand");
        let turn = repo
            .turn("abc-123", Agent::Codex, "fix it and commit", |repo| {
                repo.write("cart.ts", "v2\n");
                repo.commit("The agent's commit");
            })
            .expect("kept");
        repo.write("after.ts", "later\n");
        let after = repo.commit("After the turn");
        let commits = list(&repo.path, "main", None);
        assert_eq!(commits.len(), 3);
        let left: Vec<String> =
            outside_turns(&repo.path, commits.clone(), &[turn]).into_iter().map(|c| c.hash).collect();
        assert_eq!(left, [by_hand, after]);
        assert_eq!(outside_turns(&repo.path, commits.clone(), &[]), commits, "without turns, every commit");
    }
}
