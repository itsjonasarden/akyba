//! A pane's changes as a phone shows them: the changed files with how many lines each adds and
//! removes, and one file's diff as hunks of numbered lines. Read from the unified diff the Changes
//! tab reads (`git::patch`), and capped so one large file can't flood the phone.

use std::collections::HashSet;

use serde::Serialize;

/// The most files listed.
pub const MOST_FILES: usize = 500;
/// The most lines of one file's diff, and its most bytes.
pub const MOST_LINES: usize = 2_000;
pub const MOST_BYTES: usize = 256 * 1024;
/// The most characters of one line.
pub const LINE_CHARS: usize = 1_000;

/// A changed file in the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangedFile {
    pub path: String,
    /// `added`, `modified`, `deleted`, `renamed` or `untracked`.
    pub state: &'static str,
    /// Where a renamed file was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub added: u32,
    pub removed: u32,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub binary: bool,
}

/// A stretch of a file's diff, under its `@@` header.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<Line>,
}

/// One line of a hunk, with its number on each side it's on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    /// `context`, `added` or `removed`.
    pub kind: &'static str,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

/// What a patch did to a file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Change {
    #[default]
    Modified,
    Added,
    Deleted,
    Renamed,
}

/// One file of a patch, read.
#[derive(Debug, Clone, Default)]
struct FilePatch {
    path: String,
    from: Option<String>,
    change: Change,
    binary: bool,
    hunks: Vec<Hunk>,
    added: u32,
    removed: u32,
}

/// A path as git writes it after `a/` or `b/`.
fn side(path: &str) -> String {
    let path = path.trim().trim_matches('"');
    path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")).unwrap_or(path).to_owned()
}

/// The numbers a hunk starts at on each side, from `@@ -10,6 +10,9 @@`.
fn starts(header: &str) -> (u32, u32) {
    let number = |mark: char| {
        header
            .split_whitespace()
            .find_map(|part| part.strip_prefix(mark))
            .and_then(|range| range.split(',').next()?.parse().ok())
            .unwrap_or(1)
    };
    (number('-'), number('+'))
}

/// A line cut to `LINE_CHARS`.
fn capped(text: &str) -> String {
    if text.chars().count() <= LINE_CHARS {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(LINE_CHARS).collect();
    cut.push('…');
    cut
}

/// Every file in a unified diff.
fn read(patch: &str) -> Vec<FilePatch> {
    let mut files: Vec<FilePatch> = Vec::new();
    let (mut old, mut new) = (0, 0);
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            // `a/old b/new`: the new side is the path the file has now.
            let (from, to) = rest.split_once(" b/").map_or((rest, rest), |(from, to)| (from, to));
            files.push(FilePatch { path: side(to), from: Some(side(from)), ..FilePatch::default() });
            continue;
        }
        let Some(file) = files.last_mut() else { continue };
        if file.hunks.is_empty() {
            if line.starts_with("new file mode") {
                file.change = Change::Added;
            } else if line.starts_with("deleted file mode") {
                file.change = Change::Deleted;
            } else if let Some(to) = line.strip_prefix("rename to ") {
                file.change = Change::Renamed;
                to.trim().clone_into(&mut file.path);
            } else if let Some(from) = line.strip_prefix("rename from ") {
                file.from = Some(from.trim().to_owned());
            } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
                file.binary = true;
            } else if let Some(to) = line.strip_prefix("+++ ")
                && to != "/dev/null"
            {
                file.path = side(to);
            }
        }
        if line.starts_with("@@") {
            (old, new) = starts(line);
            file.hunks.push(Hunk { header: line.to_owned(), lines: Vec::new() });
            continue;
        }
        let Some(hunk) = file.hunks.last_mut() else { continue };
        let (kind, text) = match line.chars().next() {
            Some('+') => ("added", &line[1..]),
            Some('-') => ("removed", &line[1..]),
            Some(' ') => ("context", &line[1..]),
            _ => continue,
        };
        let (at_old, at_new) = match kind {
            "added" => (None, Some(new)),
            "removed" => (Some(old), None),
            _ => (Some(old), Some(new)),
        };
        if kind != "added" {
            old += 1;
        }
        if kind != "removed" {
            new += 1;
        }
        match kind {
            "added" => file.added += 1,
            "removed" => file.removed += 1,
            _ => {}
        }
        hunk.lines.push(Line { kind, old: at_old, new: at_new, text: capped(text) });
    }
    files
}

/// The changed files in `patch`, at most `MOST_FILES`, and whether there were more. Files in
/// `untracked` are new to git, not added to it yet.
pub fn files<S: std::hash::BuildHasher>(patch: &str, untracked: &HashSet<String, S>) -> (Vec<ChangedFile>, bool) {
    let all = read(patch);
    let more = all.len() > MOST_FILES;
    let listed = all
        .into_iter()
        .take(MOST_FILES)
        .map(|file| {
            let state = if untracked.contains(&file.path) {
                "untracked"
            } else {
                match file.change {
                    Change::Added => "added",
                    Change::Deleted => "deleted",
                    Change::Renamed => "renamed",
                    Change::Modified => "modified",
                }
            };
            ChangedFile {
                from: file.from.filter(|_| file.change == Change::Renamed),
                path: file.path,
                state,
                added: file.added,
                removed: file.removed,
                binary: file.binary,
            }
        })
        .collect();
    (listed, more)
}

/// One file's diff from `patch`: its hunks, whether it's binary, and whether it was cut short at
/// `MOST_LINES` lines or `MOST_BYTES`. `None` when the file isn't in the patch.
pub fn diff(patch: &str, wanted: &str) -> Option<(Vec<Hunk>, bool, bool)> {
    let file = read(patch).into_iter().find(|file| file.path == wanted)?;
    let (mut kept, mut lines, mut bytes, mut cut) = (Vec::new(), 0, 0, false);
    for hunk in file.hunks {
        let size: usize = hunk.lines.iter().map(|line| line.text.len() + 1).sum();
        if lines + hunk.lines.len() > MOST_LINES || bytes + size > MOST_BYTES {
            cut = true;
            if kept.is_empty() {
                // One hunk alone is too big: as much of it as fits.
                let mut partial = Hunk { header: hunk.header, lines: Vec::new() };
                for line in hunk.lines {
                    if partial.lines.len() >= MOST_LINES || bytes + line.text.len() + 1 > MOST_BYTES {
                        break;
                    }
                    bytes += line.text.len() + 1;
                    partial.lines.push(line);
                }
                kept.push(partial);
            }
            break;
        }
        lines += hunk.lines.len();
        bytes += size;
        kept.push(hunk);
    }
    Some((kept, file.binary, cut))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/src/lists/filter.ts b/src/lists/filter.ts
index 1111111..2222222 100644
--- a/src/lists/filter.ts
+++ b/src/lists/filter.ts
@@ -10,3 +10,4 @@ export function filter(
   const rows = load();
-  return rows;
+  const kept = rows.filter(keep);
+  return kept;
 }
diff --git a/src/old-name.ts b/src/new-name.ts
similarity index 90%
rename from src/old-name.ts
rename to src/new-name.ts
--- a/src/old-name.ts
+++ b/src/new-name.ts
@@ -1 +1 @@
-export const a = 1;
+export const a = 2;
diff --git a/src/gone.ts b/src/gone.ts
deleted file mode 100644
--- a/src/gone.ts
+++ /dev/null
@@ -1,2 +0,0 @@
-one
-two
diff --git a/assets/logo.png b/assets/logo.png
Binary files a/assets/logo.png and b/assets/logo.png differ
diff --git a/notes.md b/notes.md
new file mode 100644
--- /dev/null
+++ b/notes.md
@@ -0,0 +1 @@
+hello
";

    #[test]
    fn files_say_what_changed_and_how_much() {
        let untracked = HashSet::from(["notes.md".to_owned()]);
        let (files, more) = files(PATCH, &untracked);
        assert!(!more);
        let short: Vec<(&str, &str, u32, u32)> =
            files.iter().map(|file| (file.path.as_str(), file.state, file.added, file.removed)).collect();
        assert_eq!(
            short,
            [
                ("src/lists/filter.ts", "modified", 2, 1),
                ("src/new-name.ts", "renamed", 1, 1),
                ("src/gone.ts", "deleted", 0, 2),
                ("assets/logo.png", "modified", 0, 0),
                ("notes.md", "untracked", 1, 0),
            ]
        );
        assert_eq!(files[1].from.as_deref(), Some("src/old-name.ts"));
        assert!(files[3].binary && !files[0].binary);
        assert_eq!(files[0].from, None, "only a rename says where it was");
    }

    #[test]
    fn a_files_diff_numbers_its_lines() {
        let (hunks, binary, cut) = diff(PATCH, "src/lists/filter.ts").expect("in the patch");
        assert!(!binary && !cut);
        let lines: Vec<(&str, Option<u32>, Option<u32>)> =
            hunks[0].lines.iter().map(|line| (line.kind, line.old, line.new)).collect();
        assert_eq!(
            lines,
            [
                ("context", Some(10), Some(10)),
                ("removed", Some(11), None),
                ("added", None, Some(11)),
                ("added", None, Some(12)),
                ("context", Some(12), Some(13)),
            ]
        );
        assert_eq!(hunks[0].lines[2].text, "  const kept = rows.filter(keep);");
        assert!(diff(PATCH, "nowhere.ts").is_none());
        assert!(diff(PATCH, "assets/logo.png").expect("listed").1);
    }

    #[test]
    fn big_diffs_and_lists_are_capped() {
        use std::fmt::Write as _;

        let mut big = String::from(
            "diff --git a/big.txt b/big.txt
--- a/big.txt
+++ b/big.txt
@@ -0,0 +1,3000 @@
",
        );
        for index in 0..3_000 {
            writeln!(big, "+line {index}").expect("writes");
        }
        let (hunks, _, cut) = diff(&big, "big.txt").expect("in it");
        assert!(cut);
        assert_eq!(hunks[0].lines.len(), MOST_LINES);
        let long = format!(
            "diff --git a/l b/l
--- a/l
+++ b/l
@@ -0,0 +1 @@
+{}
",
            "x".repeat(LINE_CHARS + 50)
        );
        let (hunks, _, _) = diff(&long, "l").expect("in it");
        assert!(hunks[0].lines[0].text.ends_with('…'));
        assert_eq!(hunks[0].lines[0].text.chars().count(), LINE_CHARS + 1);
        let mut many = String::new();
        for index in 0..=MOST_FILES {
            writeln!(many, "diff --git a/f{index} b/f{index}").expect("writes");
        }
        let (listed, more) = files(&many, &HashSet::new());
        assert!(more);
        assert_eq!(listed.len(), MOST_FILES);
    }
}
