//! A review's files, read out of its diff: what each is (code, a test, generated, a lock file), how
//! many lines it changes, whether it moved, and whether you've ticked it as reviewed. Only code
//! counts towards the lines left: tests, generated files and lock files are folded away.

use std::collections::HashMap;
use std::path::Path;

use super::model::{FileKind, FileStatus, ReviewFile};

/// Lock files, by name: written by a package manager, never read line by line.
const LOCKFILES: &[&str] = &[
    "Cargo.lock",
    "pnpm-lock.yaml",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "bun.lockb",
    "bun.lock",
    "Gemfile.lock",
    "poetry.lock",
    "Pipfile.lock",
    "uv.lock",
    "go.sum",
    "composer.lock",
    "Podfile.lock",
    "Package.resolved",
    "flake.lock",
    "mix.lock",
    "pubspec.lock",
];

/// Folders whose files are tests.
const TEST_FOLDERS: &[&str] = &["tests", "test", "__tests__", "spec", "specs", "__snapshots__"];

/// Folders whose files are built or copied in, not written.
const GENERATED_FOLDERS: &[&str] = &["dist", "build", "vendor", "node_modules", "generated", "__generated__"];

/// What `path` is, by its name and folders alone.
#[must_use]
pub fn kind(path: &str) -> FileKind {
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or_default();
    if LOCKFILES.contains(&name) {
        return FileKind::Lockfile;
    }
    let lower = name.to_ascii_lowercase();
    if parts.iter().any(|folder| GENERATED_FOLDERS.contains(folder))
        || lower.contains(".generated.")
        || lower.contains(".g.")
        || [".pb.go", "_pb2.py", ".pb.swift", ".min.js", ".min.css", ".map", ".snap"]
            .iter()
            .any(|end| lower.ends_with(end))
    {
        return FileKind::Generated;
    }
    let stem = lower.split('.').next().unwrap_or_default();
    let extension = lower.rsplit_once('.').map(|(_, extension)| extension);
    if parts.iter().any(|folder| TEST_FOLDERS.contains(folder))
        || lower.contains(".test.")
        || lower.contains(".spec.")
        || stem.ends_with("_test")
        || stem.ends_with("_spec")
        || (stem.ends_with("tests") && stem.len() > "tests".len() && extension == Some("swift"))
        || (stem.starts_with("test_") && extension == Some("py"))
    {
        return FileKind::Test;
    }
    FileKind::Code
}

/// The files of a unified diff (`git diff -M`), in its order, each ticked when `reviewed` says so.
#[must_use]
pub fn files(patch: &str, reviewed: impl Fn(&str) -> bool) -> Vec<ReviewFile> {
    let mut files: Vec<ReviewFile> = Vec::new();
    let mut in_hunk = false;
    for line in patch.lines() {
        if let Some(header) = line.strip_prefix("diff --git ") {
            in_hunk = false;
            // Named from the header first; the lines after it say better when there are any.
            let named = header_path(header).unwrap_or_default();
            files.push(ReviewFile {
                path: named,
                moved_from: None,
                kind: FileKind::Code,
                added: 0,
                removed: 0,
                status: FileStatus::Modified,
                reviewed: false,
            });
            continue;
        }
        let Some(file) = files.last_mut() else { continue };
        if in_hunk {
            match line.as_bytes().first() {
                Some(b'+') => file.added += 1,
                Some(b'-') => file.removed += 1,
                Some(b' ' | b'\\') | None => {}
                // Anything else ends the hunk (the next file's header is handled above).
                Some(_) => in_hunk = line.starts_with("@@"),
            }
            continue;
        }
        if line.starts_with("@@") {
            in_hunk = true;
        } else if line.starts_with("new file mode") {
            file.status = FileStatus::Added;
        } else if line.starts_with("deleted file mode") {
            file.status = FileStatus::Deleted;
        } else if let Some(from) = line.strip_prefix("rename from ") {
            file.moved_from = Some(unquote(from));
            file.status = FileStatus::Moved;
        } else if let Some(to) = line.strip_prefix("rename to ") {
            file.path = unquote(to);
        } else if let Some(to) = line.strip_prefix("+++ ") {
            if to != "/dev/null" {
                file.path = strip_side(&unquote(to));
            }
        } else if let Some(from) = line.strip_prefix("--- ")
            && from != "/dev/null"
            && file.status == FileStatus::Deleted
        {
            file.path = strip_side(&unquote(from));
        }
    }
    for file in &mut files {
        file.kind = kind(&file.path);
        file.reviewed = reviewed(&file.path);
    }
    files
}

/// The lines still to read and all the lines, of the files that count (code only).
#[must_use]
pub fn lines_left(files: &[ReviewFile]) -> (usize, usize) {
    files
        .iter()
        .filter(|file| file.kind.counted())
        .fold((0, 0), |(left, total), file| (left + if file.reviewed { 0 } else { file.lines() }, total + file.lines()))
}

/// The blob id of each file as it is in the working tree now, by its path: the version a tick is
/// for. A file that isn't there (deleted) has the empty id, so a tick on a deletion holds while it
/// stays deleted.
#[must_use]
pub fn blob_ids(checkout: &Path, paths: &[String]) -> HashMap<String, String> {
    let (present, gone): (Vec<&String>, Vec<&String>) = paths.iter().partition(|path| checkout.join(path).is_file());
    let mut ids: HashMap<String, String> = gone.into_iter().map(|path| (path.clone(), String::new())).collect();
    if present.is_empty() {
        return ids;
    }
    let hashed = crate::git::command(checkout)
        .args(["hash-object", "--"])
        .args(present.iter().map(|path| path.as_str()))
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    ids.extend(present.into_iter().cloned().zip(hashed.lines().map(str::to_owned)));
    ids
}

/// The new path out of a `diff --git a/x b/y` header, when its paths aren't quoted and hold no
/// ` b/` themselves; the `+++` and rename lines correct it otherwise.
fn header_path(header: &str) -> Option<String> {
    if header.starts_with('"') {
        let unquoted = unquote(header.rsplit_once(" \"").map(|(_, new)| format!("\"{new}"))?.as_str());
        return Some(strip_side(&unquoted));
    }
    header.rsplit_once(" b/").map(|(_, new)| new.to_owned())
}

/// A path without the `a/` or `b/` git puts before it.
fn strip_side(path: &str) -> String {
    path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")).unwrap_or(path).to_owned()
}

/// A path as git writes it, quoted with C escapes when it holds unusual characters, made plain.
fn unquote(path: &str) -> String {
    let Some(inner) = path.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) else {
        return path.to_owned();
    };
    let mut bytes = Vec::new();
    let mut chars = inner.bytes().peekable();
    while let Some(byte) = chars.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        match chars.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(digit @ b'0'..=b'7') => {
                let mut value = u32::from(digit - b'0');
                for _ in 0..2 {
                    if let Some(next) = chars.next_if(|next| (b'0'..=b'7').contains(next)) {
                        value = value * 8 + u32::from(next - b'0');
                    }
                }
                bytes.push(u8::try_from(value).unwrap_or(b'?'));
            }
            Some(other) => bytes.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::scope::tests::Repo;
    use crate::review::store::ReviewState;

    #[test]
    fn tells_tests_generated_files_and_lock_files_from_code() {
        let cases = [
            ("src/cart.ts", FileKind::Code),
            ("src/latest.rs", FileKind::Code),
            ("src/cart.test.ts", FileKind::Test),
            ("src/cart.spec.tsx", FileKind::Test),
            ("pkg/cart_test.go", FileKind::Test),
            ("tests/cart.rs", FileKind::Test),
            ("web/__tests__/cart.js", FileKind::Test),
            ("spec/cart_spec.rb", FileKind::Test),
            ("app/test_cart.py", FileKind::Test),
            ("app/contest.py", FileKind::Code),
            ("ios/CartTests.swift", FileKind::Test),
            ("api/cart.pb.go", FileKind::Generated),
            ("src/schema.generated.ts", FileKind::Generated),
            ("dist/app.js", FileKind::Generated),
            ("public/app.min.js", FileKind::Generated),
            ("vendor/lib/x.c", FileKind::Generated),
            ("Cargo.lock", FileKind::Lockfile),
            ("web/pnpm-lock.yaml", FileKind::Lockfile),
            ("go.sum", FileKind::Lockfile),
            ("uv.lock", FileKind::Lockfile),
        ];
        for (path, kind_of) in cases {
            assert_eq!(kind(path), kind_of, "{path}");
        }
    }

    /// A file as the test sees it: path, moved from, status, kind, added, removed, ticked.
    type Row<'a> = (&'a str, Option<&'a str>, FileStatus, FileKind, usize, usize, bool);

    #[test]
    fn reads_a_branch_into_files_and_counts_the_lines_left() {
        let repo = Repo::new(&[
            ("src/cart.ts", "one\ntwo\nthree\n"),
            ("src/old name.ts", "a\nb\nc\nd\ne\nf\n"),
            ("src/gone.ts", "x\ny\n"),
            ("Cargo.lock", "lock\n"),
        ]);
        repo.write("src/cart.ts", "one\nTWO\nthree\nfour\n");
        repo.git(&["mv", "src/old name.ts", "src/new name.ts"]);
        std::fs::remove_file(repo.path.join("src/gone.ts")).expect("remove");
        repo.write("src/cart.test.ts", "test\n");
        repo.write("Cargo.lock", "lock 2\n");
        repo.write("src/\u{e9}t\u{e9}.ts", "new\n");
        let range = crate::review::model::Range { from: repo.git(&["rev-parse", "HEAD"]), to: None };
        let patch = crate::review::scope::patch(&repo.path, &range);

        let listed = files(&patch, |path| path == "src/gone.ts");
        let summary: Vec<Row> = listed
            .iter()
            .map(|file| {
                (
                    file.path.as_str(),
                    file.moved_from.as_deref(),
                    file.status,
                    file.kind,
                    file.added,
                    file.removed,
                    file.reviewed,
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("Cargo.lock", None, FileStatus::Modified, FileKind::Lockfile, 1, 1, false),
                ("src/cart.test.ts", None, FileStatus::Added, FileKind::Test, 1, 0, false),
                ("src/cart.ts", None, FileStatus::Modified, FileKind::Code, 2, 1, false),
                ("src/gone.ts", None, FileStatus::Deleted, FileKind::Code, 0, 2, true),
                ("src/new name.ts", Some("src/old name.ts"), FileStatus::Moved, FileKind::Code, 0, 0, false),
                ("src/\u{e9}t\u{e9}.ts", None, FileStatus::Added, FileKind::Code, 1, 0, false),
            ]
        );
        // Code only: cart 3 and été 1 left; gone's 2 are ticked; the lock file and the test aren't counted.
        assert_eq!(lines_left(&listed), (4, 6));
    }

    #[test]
    fn a_tick_holds_until_the_file_changes() {
        let repo = Repo::new(&[("src/cart.ts", "one\n"), ("src/gone.ts", "x\n")]);
        std::fs::remove_file(repo.path.join("src/gone.ts")).expect("remove");
        let paths = ["src/cart.ts".to_owned(), "src/gone.ts".to_owned()];
        let mut state = ReviewState::default();
        let ids = blob_ids(&repo.path, &paths);
        for (path, blob) in &ids {
            state.set_reviewed(path, blob, true);
        }
        assert!(state.is_reviewed("src/cart.ts", &ids["src/cart.ts"]));
        assert!(state.is_reviewed("src/gone.ts", &blob_ids(&repo.path, &paths)["src/gone.ts"]), "still deleted");

        repo.write("src/cart.ts", "one, changed\n");
        let changed = blob_ids(&repo.path, &paths);
        assert_ne!(changed["src/cart.ts"], ids["src/cart.ts"]);
        assert!(!state.is_reviewed("src/cart.ts", &changed["src/cart.ts"]), "a changed file needs reading again");
        // Put back as it was, it's the version you read.
        repo.write("src/cart.ts", "one\n");
        assert!(state.is_reviewed("src/cart.ts", &blob_ids(&repo.path, &paths)["src/cart.ts"]));
        state.set_reviewed("src/cart.ts", "", false);
        assert!(!state.is_reviewed("src/cart.ts", &ids["src/cart.ts"]));
    }
}
