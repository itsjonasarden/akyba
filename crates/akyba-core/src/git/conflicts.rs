//! Git conflicts in a checkout: what stopped (a merge, a rebase, a cherry-pick, a revert) and on
//! which files, in words, and the message that asks an agent to resolve them. Akyba never continues
//! or aborts the operation itself: the agent does, once the files are resolved and the tests pass.

use std::path::{Path, PathBuf};

/// The git operation that stopped on conflicts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
}

impl Operation {
    /// Its name in git's own commands: `git <name> --continue`.
    #[must_use]
    pub fn command(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Rebase => "rebase",
            Self::CherryPick => "cherry-pick",
            Self::Revert => "revert",
        }
    }
}

/// Conflicts in a checkout: the operation that stopped, when one did, what it was, in words, and the
/// conflicted files from the repository's top.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Conflicts {
    pub operation: Option<Operation>,
    /// "A merge of main into abc-244-list-filters stopped on them."
    pub said: String,
    pub files: Vec<String>,
}

impl Conflicts {
    /// What the agent is asked: resolve the files keeping both sides' intent, run the tests, and
    /// carry the operation on.
    #[must_use]
    pub fn message(&self) -> String {
        let files = self.files.join(", ");
        let what = self.operation.map_or("Git", |operation| match operation {
            Operation::Merge => "A merge",
            Operation::Rebase => "A rebase",
            Operation::CherryPick => "A cherry-pick",
            Operation::Revert => "A revert",
        });
        let finish = self.operation.map_or_else(
            || "git add the files".to_owned(),
            |operation| format!("git add the files, and continue with git {} --continue", operation.command()),
        );
        format!(
            "{what} stopped with conflicts in: {files}. Resolve them keeping what both sides meant, not just one side; \
             then run the project's tests, {finish}. Tell me if a conflict needs a decision from me."
        )
    }
}

/// The conflicts in the checkout at `dir`, if it has any. Blocks: git runs.
#[must_use]
pub fn read(dir: &Path) -> Option<Conflicts> {
    let files: Vec<String> = run(dir, &["diff", "--name-only", "--diff-filter=U"])?
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    if files.is_empty() {
        return None;
    }
    // A worktree's merge is its own: its git folder, not the main checkout's.
    let git_dir = PathBuf::from(run(dir, &["rev-parse", "--absolute-git-dir"])?.trim());
    let read = |name: &str| std::fs::read_to_string(git_dir.join(name)).ok();
    let operation = if git_dir.join("MERGE_HEAD").exists() {
        Some(Operation::Merge)
    } else if git_dir.join("rebase-merge").is_dir() || git_dir.join("rebase-apply").is_dir() {
        Some(Operation::Rebase)
    } else if git_dir.join("CHERRY_PICK_HEAD").exists() {
        Some(Operation::CherryPick)
    } else if git_dir.join("REVERT_HEAD").exists() {
        Some(Operation::Revert)
    } else {
        None
    };
    let head_name = read("rebase-merge/head-name").or_else(|| read("rebase-apply/head-name"));
    let said = describe(operation, read("MERGE_MSG").as_deref(), head_name.as_deref());
    Some(Conflicts { operation, said, files })
}

/// What stopped, in words: a merge from the first line of its message ("Merge branch 'main' into
/// abc-244"), a rebase by the branch it moves.
#[must_use]
pub fn describe(operation: Option<Operation>, merge_message: Option<&str>, head_name: Option<&str>) -> String {
    match operation {
        Some(Operation::Merge) => {
            let first = merge_message.and_then(|message| message.lines().next()).unwrap_or_default();
            let quoted: Vec<&str> = first.split('\'').collect();
            let from = quoted.get(1).copied().filter(|name| !name.is_empty());
            let into = first.split(" into ").nth(1).map(str::trim).filter(|name| !name.is_empty());
            match (from, into) {
                (Some(from), Some(into)) => format!("A merge of {from} into {into} stopped on them."),
                (Some(from), None) => format!("A merge of {from} stopped on them."),
                _ => "A merge stopped on them.".to_owned(),
            }
        }
        Some(Operation::Rebase) => {
            match head_name.map(|name| name.trim().trim_start_matches("refs/heads/")).filter(|name| !name.is_empty()) {
                Some(branch) => format!("A rebase of {branch} stopped on them."),
                None => "A rebase stopped on them.".to_owned(),
            }
        }
        Some(Operation::CherryPick) => "A cherry-pick stopped on them.".to_owned(),
        Some(Operation::Revert) => "A revert stopped on them.".to_owned(),
        None => "Git left them conflicted.".to_owned(),
    }
}

fn run(dir: &Path, args: &[&str]) -> Option<String> {
    let output = crate::git::command(dir).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_stopped() {
        let merge = Some("Merge branch 'main' into abc-244-list-filters\n\n# Conflicts:\n");
        assert_eq!(
            describe(Some(Operation::Merge), merge, None),
            "A merge of main into abc-244-list-filters stopped on them."
        );
        assert_eq!(
            describe(Some(Operation::Merge), Some("Merge branch 'main'\n"), None),
            "A merge of main stopped on them."
        );
        assert_eq!(describe(Some(Operation::Merge), None, None), "A merge stopped on them.");
        assert_eq!(
            describe(Some(Operation::Rebase), None, Some("refs/heads/abc-244-list-filters\n")),
            "A rebase of abc-244-list-filters stopped on them."
        );
        assert_eq!(describe(None, None, None), "Git left them conflicted.");
    }

    #[test]
    fn asks_the_agent_to_resolve_and_carry_on() {
        let conflicts = Conflicts {
            operation: Some(Operation::Rebase),
            said: String::new(),
            files: vec!["src/a.ts".into(), "src/b.ts".into()],
        };
        let message = conflicts.message();
        assert!(message.starts_with("A rebase stopped with conflicts in: src/a.ts, src/b.ts."));
        assert!(message.contains("keeping what both sides meant"));
        assert!(message.contains("git rebase --continue"));
    }

    #[test]
    fn reads_a_merge_that_stopped() {
        let dir = std::env::temp_dir().join(format!("akyba-conflicts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let git = |args: &[&str]| {
            crate::git::command(&dir)
                .args(["-c", "user.name=Acme", "-c", "user.email=dev@acme.test"])
                .args(args)
                .output()
                .expect("git runs")
        };
        git(&["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("a.ts"), "one\n").expect("written");
        git(&["add", "."]);
        git(&["commit", "-qm", "start"]);
        git(&["checkout", "-qb", "abc-244"]);
        std::fs::write(dir.join("a.ts"), "two\n").expect("written");
        git(&["commit", "-qam", "two"]);
        git(&["checkout", "-q", "main"]);
        std::fs::write(dir.join("a.ts"), "three\n").expect("written");
        git(&["commit", "-qam", "three"]);
        git(&["checkout", "-q", "abc-244"]);
        assert_eq!(read(&dir), None, "no conflicts before the merge");
        git(&["merge", "main"]);
        let found = read(&dir).expect("the merge stopped");
        assert_eq!(found.operation, Some(Operation::Merge));
        assert_eq!(found.files, vec!["a.ts".to_owned()]);
        assert_eq!(found.said, "A merge of main into abc-244 stopped on them.");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
