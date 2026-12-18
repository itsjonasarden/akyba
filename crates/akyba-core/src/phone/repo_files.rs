//! A repo's files for another Mac's Akyba (Machines): its tree, a file's text, a save, and making,
//! renaming or deleting an entry, so a linked Mac's Files and editor work as this Mac's do. Every
//! path is relative to a root (a repo, or a worktree of one) and stays inside it, links included,
//! and never inside `.git`.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::git::FileState;

/// The most entries one folder lists.
pub const MOST_ENTRIES: usize = 2_000;
/// The biggest file opened as text.
pub const MOST_BYTES: u64 = 2 * 1024 * 1024;

/// One entry of a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
    /// What git says of it (a folder: of something inside it), when anything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// Git ignores it (`node_modules`): the tree shows it faint.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ignored: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    File,
    Dir,
}

/// What can be done to an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    NewFile,
    NewFolder,
    Rename,
    Delete,
}

/// Why a path or a file isn't served, in words for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Outside the root, or inside `.git`.
    NotAllowed,
    NotFound,
    TooBig,
    Binary,
    /// The file changed since it was read: saving would lose that.
    Moved,
    Failed(String),
}

impl Refused {
    pub fn words(&self) -> String {
        match self {
            Self::NotAllowed => "That isn't in this repository.".to_owned(),
            Self::NotFound => "It isn't there any more.".to_owned(),
            Self::TooBig => "It's too big to open here.".to_owned(),
            Self::Binary => "It isn't text.".to_owned(),
            Self::Moved => "It changed since you opened it. Open it again to see what changed.".to_owned(),
            Self::Failed(why) => why.clone(),
        }
    }
}

/// The path `relative` names under `root`: plain names only, never into `.git`, and, once links
/// are followed, still under the root. `existing`: it must be there (to read, list, rename,
/// delete); else only its folder must (to make it).
pub fn resolve(root: &Path, relative: &str, existing: bool) -> Result<PathBuf, Refused> {
    let relative = Path::new(relative);
    let plain = relative.components().all(|part| matches!(part, Component::Normal(_) | Component::CurDir));
    if !plain || relative.components().any(|part| part.as_os_str() == ".git") {
        return Err(Refused::NotAllowed);
    }
    let root = root.canonicalize().map_err(|_| Refused::NotFound)?;
    let path = root.join(relative);
    let real = if existing {
        path.canonicalize().map_err(|_| Refused::NotFound)?
    } else {
        let folder = path.parent().ok_or(Refused::NotAllowed)?.canonicalize().map_err(|_| Refused::NotFound)?;
        folder.join(path.file_name().ok_or(Refused::NotAllowed)?)
    };
    let inside = real.strip_prefix(&root).map_err(|_| Refused::NotAllowed)?;
    if inside.components().any(|part| part.as_os_str() == ".git") {
        return Err(Refused::NotAllowed);
    }
    Ok(real)
}

/// A folder's entries, as this Mac's tree lists them, with git's word on each; and whether there
/// were more than are listed.
pub fn list<S: std::hash::BuildHasher>(
    root: &Path,
    dir: &str,
    states: &HashMap<PathBuf, FileState, S>,
) -> Result<(Vec<Entry>, bool), Refused> {
    let folder = resolve(root, dir, true)?;
    let root = root.canonicalize().map_err(|_| Refused::NotFound)?;
    let mut entries: Vec<Entry> = crate::files::entries(&root, &folder)
        .into_iter()
        .map(|(name, is_dir, ignored)| {
            let path = folder.join(&name);
            let state = if is_dir {
                crate::git::has_changes_under(states, &path).then(|| "modified".to_owned())
            } else {
                states.get(&path).map(|state| state_name(*state).to_owned())
            };
            Entry { name, kind: if is_dir { Kind::Dir } else { Kind::File }, state, ignored }
        })
        .collect();
    let truncated = entries.len() > MOST_ENTRIES;
    entries.truncate(MOST_ENTRIES);
    Ok((entries, truncated))
}

fn state_name(state: FileState) -> &'static str {
    match state {
        FileState::Added => "added",
        FileState::Deleted => "deleted",
        FileState::Untracked => "untracked",
        FileState::Conflicted => "conflicted",
        _ => "modified",
    }
}

/// A file's version: the SHA-256 of its bytes, in hex. A save carries the version it was read at.
pub fn version(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes).iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// The most bytes of a patch sent; a longer one is cut at a file's start and marked truncated.
pub const MOST_PATCH: usize = 4 * 1024 * 1024;

/// What a Changes list reads of a root, as this Mac reads it for its own: the uncommitted patch,
/// git's list of changes with what's staged, how far the branch is past its base, the branch's
/// patch when asked, and the conflicts a merge or rebase stopped on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitState {
    /// The branch checked out, for the sidebar's header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub patch: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub patch_truncated: bool,
    pub changes: Vec<crate::git::Change>,
    pub commits_past_base: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_patch: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub branch_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflicts: Option<crate::git::conflicts::Conflicts>,
    /// What the agents working here were asked that changed each file, by its path.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub asked: HashMap<String, Vec<crate::agents::prompts::Asked>>,
}

/// What's done with one change (a hunk) of a review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HunkOp {
    /// Staged for the next commit.
    Stage,
    /// Undone in the working tree.
    Revert,
    /// A reverted one put back.
    Reapply,
}

/// Stages, reverts or puts back the one hunk `patch` holds, in `root`. Refused when git can't
/// apply it, as when the file changed since the patch was read.
pub fn apply_hunk(root: &Path, op: HunkOp, patch: &str) -> Result<(), Refused> {
    let hunks = crate::git::hunks::parse(patch);
    let [hunk] = hunks.as_slice() else { return Err(Refused::Failed("That isn't one change.".to_owned())) };
    if !hunk.path.split('/').all(|part| !part.is_empty() && part != ".." && part != ".git") {
        return Err(Refused::NotAllowed);
    }
    match op {
        HunkOp::Stage => crate::git::hunks::stage(root, hunk),
        HunkOp::Revert => crate::git::hunks::revert(root, hunk),
        HunkOp::Reapply => crate::git::hunks::reapply(root, hunk),
    }
    .map_err(|_| {
        Refused::Failed("That change moved on since it was read. Here are the changes as they are now.".to_owned())
    })
}

/// Reads a root's git state; with `branch`, the branch's patch too.
pub fn git_state(root: &Path, branch: bool) -> GitState {
    let (patch, patch_truncated) = capped(crate::git::patch(root, crate::git::Scope::Uncommitted));
    let (branch_patch, branch_truncated) = if branch {
        let (patch, cut) = capped(crate::git::patch(root, crate::git::Scope::Branch));
        (Some(patch), cut)
    } else {
        (None, false)
    };
    GitState {
        branch: crate::git::branch(root),
        patch,
        patch_truncated,
        changes: crate::git::changes(root),
        commits_past_base: crate::git::commits_past_base(root),
        branch_patch,
        branch_truncated,
        conflicts: crate::git::conflicts::read(root),
        asked: crate::agents::prompts::for_checkout(root),
    }
}

/// A patch, cut at the last file that starts within the cap.
fn capped(patch: String) -> (String, bool) {
    if patch.len() <= MOST_PATCH {
        return (patch, false);
    }
    let cut = patch[..MOST_PATCH].rfind("\ndiff --git ").map_or(0, |at| at + 1);
    (patch[..cut].to_owned(), true)
}

/// A file's text and version.
pub fn read(root: &Path, path: &str) -> Result<(String, String), Refused> {
    let real = resolve(root, path, true)?;
    let size = std::fs::metadata(&real).map_err(|_| Refused::NotFound)?.len();
    if size > MOST_BYTES {
        return Err(Refused::TooBig);
    }
    let bytes = std::fs::read(&real).map_err(|_| Refused::NotFound)?;
    let version = version(&bytes);
    let text = String::from_utf8(bytes).map_err(|_| Refused::Binary)?;
    Ok((text, version))
}

/// Saves a file's text, unless it changed since `read_at` (its version then; none for a new file).
/// The new version.
pub fn write(root: &Path, path: &str, text: &str, read_at: Option<&str>) -> Result<String, Refused> {
    let real = resolve(root, path, false)?;
    let now = std::fs::read(&real).ok().map(|bytes| version(&bytes));
    if now.as_deref() != read_at {
        return Err(Refused::Moved);
    }
    std::fs::write(&real, text).map_err(|error| Refused::Failed(format!("Couldn't save it: {error}")))?;
    Ok(version(text.as_bytes()))
}

/// Makes or renames an entry. Deleting is the app's, which moves it to the Trash.
pub fn apply(root: &Path, op: Op, path: &str, to: Option<&str>) -> Result<PathBuf, Refused> {
    match op {
        Op::NewFile | Op::NewFolder => {
            let made = resolve(root, path, false)?;
            if made.exists() {
                return Err(Refused::Failed(format!("{path} is already there")));
            }
            let done = if op == Op::NewFolder {
                std::fs::create_dir_all(&made)
            } else {
                made.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&made, ""))
            };
            done.map_err(|error| Refused::Failed(error.to_string()))?;
            Ok(made)
        }
        Op::Rename => {
            let from = resolve(root, path, true)?;
            let name = to.ok_or_else(|| Refused::Failed("Give it a new name.".to_owned()))?;
            let renamed = crate::files::renamed(&from, name).map_err(Refused::Failed)?;
            resolve(
                root,
                &renamed
                    .strip_prefix(root.canonicalize().map_err(|_| Refused::NotFound)?)
                    .map_err(|_| Refused::NotAllowed)?
                    .to_string_lossy(),
                false,
            )?;
            std::fs::rename(&from, &renamed).map_err(|error| Refused::Failed(error.to_string()))?;
            Ok(renamed)
        }
        Op::Delete => resolve(root, path, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> tempfile::TempDir {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::create_dir_all(folder.path().join("src")).expect("src");
        std::fs::create_dir_all(folder.path().join(".git")).expect(".git");
        std::fs::write(folder.path().join("src/a.ts"), "export {}\n").expect("a file");
        std::fs::write(folder.path().join(".git/config"), "secret").expect("git's");
        folder
    }

    #[test]
    fn reverts_one_change_and_refuses_one_that_moved() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let git = |args: &[&str]| {
            let done = std::process::Command::new("git").args(args).current_dir(root).output().expect("git runs");
            assert!(done.status.success(), "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["config", "user.email", "a@acme.test"]);
        git(&["config", "user.name", "A"]);
        std::fs::write(root.join("a.ts"), "one\ntwo\n").expect("a file");
        git(&["add", "."]);
        git(&["commit", "-qm", "a"]);
        std::fs::write(root.join("a.ts"), "one\n2\n").expect("an edit");
        let patch = crate::git::patch(root, crate::git::Scope::Uncommitted);
        apply_hunk(root, HunkOp::Revert, &patch).expect("reverts");
        assert_eq!(std::fs::read_to_string(root.join("a.ts")).expect("read"), "one\ntwo\n");
        assert!(matches!(apply_hunk(root, HunkOp::Revert, &patch), Err(Refused::Failed(_))));
        apply_hunk(root, HunkOp::Reapply, &patch).expect("puts it back");
        assert!(matches!(apply_hunk(root, HunkOp::Stage, "../x"), Err(Refused::Failed(_))));
    }

    #[test]
    fn stays_inside_the_root_and_out_of_git() {
        let folder = repo();
        let root = folder.path();
        assert!(resolve(root, "src/a.ts", true).is_ok());
        assert_eq!(resolve(root, "../etc/passwd", true), Err(Refused::NotAllowed));
        assert_eq!(resolve(root, "/etc/passwd", true), Err(Refused::NotAllowed));
        assert_eq!(resolve(root, ".git/config", true), Err(Refused::NotAllowed));
        let outside = tempfile::tempdir().expect("another folder");
        std::os::unix::fs::symlink(outside.path(), root.join("out")).expect("a link");
        assert_eq!(resolve(root, "out", true), Err(Refused::NotAllowed));
        assert_eq!(resolve(root, "out/new.ts", false), Err(Refused::NotAllowed));
    }

    #[test]
    fn lists_folders_first_with_what_changed() {
        let folder = repo();
        let root = folder.path().canonicalize().expect("real");
        std::fs::write(root.join("README.md"), "# acme").expect("a readme");
        let states = HashMap::from([(root.join("src/a.ts"), FileState::Modified)]);
        let (entries, truncated) = list(&root, "", &states).expect("lists");
        assert!(!truncated);
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["src", "README.md"]);
        assert_eq!(entries[0].state.as_deref(), Some("modified"));
        let (inside, _) = list(&root, "src", &states).expect("lists src");
        assert_eq!((inside[0].name.as_str(), inside[0].state.as_deref()), ("a.ts", Some("modified")));
    }

    #[test]
    fn saves_only_what_was_read() {
        let folder = repo();
        let root = folder.path();
        let (text, read_at) = read(root, "src/a.ts").expect("reads");
        assert_eq!(text, "export {}\n");
        let saved = write(root, "src/a.ts", "export const a = 1;\n", Some(&read_at)).expect("saves");
        assert_eq!(write(root, "src/a.ts", "lost", Some(&read_at)), Err(Refused::Moved));
        assert!(write(root, "src/a.ts", "export const a = 2;\n", Some(&saved)).is_ok());
        assert!(write(root, "src/new.ts", "new", None).is_ok());
        std::fs::write(root.join("src/bin"), [0xff, 0xfe, 0x00]).expect("bytes");
        assert_eq!(read(root, "src/bin"), Err(Refused::Binary));
    }

    #[test]
    fn cuts_a_huge_patch_at_a_file() {
        let one = format!("diff --git a/a b/a\n{}\n", "+x".repeat(10));
        let huge = format!("{one}diff --git a/b b/b\n{}", "+".repeat(MOST_PATCH));
        let (kept, cut) = capped(huge);
        assert!(cut);
        assert_eq!(kept, one);
        assert_eq!(capped(one.clone()), (one, false));
    }

    #[test]
    fn makes_and_renames_entries_inside() {
        let folder = repo();
        let root = folder.path();
        apply(root, Op::NewFolder, "src/lists", None).expect("a folder");
        apply(root, Op::NewFile, "src/lists/filter.ts", None).expect("a file");
        assert!(root.join("src/lists/filter.ts").is_file());
        apply(root, Op::Rename, "src/lists/filter.ts", Some("keep.ts")).expect("renamed");
        assert!(root.join("src/lists/keep.ts").is_file());
        assert!(apply(root, Op::NewFile, "../escape.ts", None).is_err());
        assert!(apply(root, Op::Rename, "src/lists/keep.ts", Some("../x")).is_err());
    }
}
