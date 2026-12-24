//! The patch the Review page reads, put in shape: each change labelled by the function it's in, a
//! file's part swapped for the whole file, what git says of the branch around it, and how much of it
//! is still to read once the ticks are counted.

use std::path::Path;

use super::model::{Scope, Shown, Subject};
use super::{files, outline, scope, store::ReviewState};

/// What a change with no function above it is labelled.
pub const TOP_OF_FILE: &str = "Top of the file";

/// The function a change is in, from its `@@` line: what git found above it, or the file's top.
#[must_use]
pub fn enclosing(label: &str) -> String {
    let context = label.splitn(3, "@@").nth(2).map(str::trim).unwrap_or_default();
    if context.is_empty() { TOP_OF_FILE.to_owned() } else { context.to_owned() }
}

/// The patch with each change that git couldn't place labelled by the function, type or block
/// around it, read from the file as it is now in `checkout`.
#[must_use]
pub fn label_changes(checkout: &Path, patch: &str) -> String {
    let mut out = String::with_capacity(patch.len());
    let mut text: Option<String> = None;
    let mut language = String::new();
    for line in patch.split_inclusive('\n') {
        if let Some(new) = line.strip_prefix("+++ b/") {
            let file = new.trim_end();
            text = std::fs::read_to_string(checkout.join(file)).ok();
            file.rsplit('.').next().unwrap_or_default().clone_into(&mut language);
        } else if line.starts_with("+++ ") {
            text = None;
        }
        if line.starts_with("@@")
            && enclosing(line) == TOP_OF_FILE
            && let Some(text) = &text
            && let Some(start) = new_start(line)
            && let Some(around) = outline::enclosing(text, start, &language)
        {
            out.push_str(line.trim_end());
            out.push(' ');
            out.push_str(&around);
            out.push('\n');
            continue;
        }
        out.push_str(line);
    }
    out
}

/// The first line of a hunk on the new side, from its `@@ -a,b +c,d @@` line.
fn new_start(header: &str) -> Option<usize> {
    let plus = header.split_whitespace().find(|part| part.starts_with('+'))?;
    plus.trim_start_matches('+').split(',').next()?.parse().ok()
}

/// `patch` with the part about `file` swapped for `section`.
#[must_use]
pub fn replace_section(patch: &str, file: &str, section: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    let mut replaced = false;
    for line in patch.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            skipping = line.trim_end().ends_with(&format!(" b/{file}"));
            if skipping && !replaced {
                out.push_str(section);
                replaced = true;
            }
        }
        if !skipping {
            out.push_str(line);
        }
    }
    out
}

/// The part of the patch about `path` read again with every unchanged line, so the lines folded
/// between its changes can be read: for the scopes that end at the work tree, `None` for the others
/// or when git has nothing. Blocks.
#[must_use]
pub fn whole_file(subject: &Subject, shown: &Shown, path: &str) -> Option<String> {
    let base = match shown {
        Shown::Scope(Scope::Uncommitted) => "HEAD".to_owned(),
        Shown::Scope(Scope::WholeBranch) => crate::git::merge_base(&subject.checkout)?,
        _ => return None,
    };
    git(&subject.checkout, &["diff", "--no-color", "--no-ext-diff", "-M", "-U100000", &base, "--", path])
        .filter(|patch| !patch.is_empty())
}

/// The branch's last commit's subject, as a title when there's no pull request. Blocks.
#[must_use]
pub fn last_subject(checkout: &Path) -> String {
    git(checkout, &["log", "-1", "--format=%s"]).map(|subject| subject.trim().to_owned()).unwrap_or_default()
}

/// How many commits the branch in `checkout` has that `base` hasn't. Blocks.
#[must_use]
pub fn commits_past(checkout: &Path, base: &str) -> usize {
    git(checkout, &["rev-list", "--count", &format!("{base}..HEAD")])
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or(0)
}

/// How many lines of the whole branch are still to read, for a pane's Review chip: the counted
/// files' changed lines, less those of files ticked as reviewed at the version there now. Ticks are
/// kept in `folder`, the app's data folder. Blocks.
#[must_use]
pub fn lines_to_read(folder: &Path, subject: &Subject) -> usize {
    let patch = scope::range(subject, &Shown::Scope(Scope::WholeBranch), &[], None)
        .map(|range| scope::patch(&subject.checkout, &range))
        .unwrap_or_default();
    let state = ReviewState::load(folder, subject);
    let paths: Vec<String> = files::files(&patch, |_| false).into_iter().map(|file| file.path).collect();
    let blobs = files::blob_ids(&subject.checkout, &paths);
    let reviewed = |path: &str| blobs.get(path).is_some_and(|blob| state.is_reviewed(path, blob));
    files::lines_left(&files::files(&patch, reviewed)).0
}

/// What git prints, when it succeeds.
fn git(checkout: &Path, args: &[&str]) -> Option<String> {
    let out = crate::git::command(checkout).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_shown_whole_takes_its_place_in_the_patch() {
        let patch = "diff --git a/a b/a\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/b b/b\n@@ -9 +9 @@\n-p\n+q\n";
        let whole = "diff --git a/a b/a\n@@ -1,3 +1,3 @@\n-x\n+y\n k\n k\n";
        assert_eq!(
            replace_section(patch, "a", whole),
            "diff --git a/a b/a\n@@ -1,3 +1,3 @@\n-x\n+y\n k\n k\ndiff --git a/b b/b\n@@ -9 +9 @@\n-p\n+q\n"
        );
    }

    #[test]
    fn a_change_is_labelled_by_the_function_git_found_above_it() {
        assert_eq!(
            enclosing("@@ -32,7 +34,12 @@ export async function afterSignIn(user) {"),
            "export async function afterSignIn(user) {"
        );
        assert_eq!(enclosing("@@ -1,3 +1,4 @@"), "Top of the file");
    }

    #[test]
    fn a_change_git_couldnt_place_is_labelled_from_the_file() {
        let folder = tempfile::tempdir().expect("a temporary folder");
        std::fs::write(
            folder.path().join("cart.ts"),
            "export function total(items) {\n  let sum = 0;\n  return sum;\n}\n",
        )
        .expect("the file is written");
        let patch = "diff --git a/cart.ts b/cart.ts\n--- a/cart.ts\n+++ b/cart.ts\n@@ -2,2 +2,2 @@\n-  let sum = 1;\n+  let sum = 0;\n   return sum;\n";
        let labelled = label_changes(folder.path(), patch);
        let header = labelled.lines().find(|line| line.starts_with("@@")).expect("a hunk");
        assert_eq!(enclosing(header), "export function total(items) {");
        // Where git already found the function, its label stays.
        let placed = "+++ b/cart.ts\n@@ -2,2 +2,2 @@ function other() {\n";
        assert_eq!(label_changes(folder.path(), placed), placed);
    }

    #[test]
    fn the_chip_counts_what_is_left_after_the_ticks_and_a_tick_lapses_when_the_file_changes() {
        let repo = crate::review::scope::tests::Repo::new(&[("README.md", "acme-web\n")]);
        let data = tempfile::tempdir().expect("a data folder");
        let dir = repo.path.as_path();
        repo.git(&["checkout", "-q", "-b", "fix-login"]);
        repo.write("login.ts", "a\nb\nc\n");
        repo.write("cart.ts", "x\ny\n");
        repo.commit("work");
        let subject = Subject {
            repo: dir.to_owned(),
            checkout: dir.to_owned(),
            branch: "fix-login".to_owned(),
            base: "main".to_owned(),
            pull_request: None,
        };
        assert_eq!(commits_past(dir, "main"), 1);
        assert_eq!(last_subject(dir), "work");
        assert_eq!(lines_to_read(data.path(), &subject), 5, "nothing ticked: every line");

        let blobs = files::blob_ids(dir, &["login.ts".to_owned()]);
        let mut state = ReviewState::default();
        state.set_reviewed("login.ts", &blobs["login.ts"], true);
        state.save(data.path(), &subject).expect("saved");
        assert_eq!(lines_to_read(data.path(), &subject), 2, "login.ts ticked: cart.ts's lines are left");

        // The agent changes the ticked file: it's to read again.
        repo.write("login.ts", "a\nb\nc\nd\n");
        assert_eq!(lines_to_read(data.path(), &subject), 6);

        // Shown whole: the work tree's version of a file with every line.
        let whole = whole_file(&subject, &Shown::Scope(Scope::Uncommitted), "login.ts").expect("a diff");
        assert!(whole.contains("+d\n") && whole.contains(" a\n"), "{whole}");
        assert_eq!(whole_file(&subject, &Shown::Scope(Scope::LastTurn), "login.ts"), None);
    }
}
