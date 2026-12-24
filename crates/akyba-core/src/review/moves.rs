//! Code that moved: blocks of removed lines that come back added somewhere else in the same patch,
//! in another file or further along the same one. The diff shows such a block as "Moved from", so a
//! reader doesn't read it twice. Lines are compared without their spacing, so a block moved into a
//! deeper indent still counts; a block shorter than three lines doesn't, nor one of only braces and
//! blank lines, which match anywhere.

/// A block of lines that moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    /// Where it was: the file, and its first line on the old side (one-based).
    pub from: String,
    pub from_start: usize,
    /// Where it is now: the file, and its first line on the new side (one-based).
    pub to: String,
    pub to_start: usize,
    pub lines: usize,
}

/// The fewest lines a move has.
const SHORTEST: usize = 3;

/// One line of the patch that was taken out or put in.
#[derive(Debug, Clone)]
struct Line {
    file: usize,
    /// Its number on its own side.
    number: usize,
    /// The run of changed lines it's in, with no unchanged line between: a removed and an added
    /// line of the same run are an edit in place, not a move.
    run: usize,
    /// The line without its spacing.
    text: String,
}

/// The blocks in `patch` (a unified diff, as git writes it) that moved, in the order they were.
#[must_use]
pub fn detect(patch: &str) -> Vec<Move> {
    let (files, removed, added) = read(patch);
    let mut moves = Vec::new();
    let mut taken_out = vec![false; removed.len()];
    let mut put_in = vec![false; added.len()];
    // Longest first, so a long block isn't cut up by a shorter one that matches part of it.
    let mut found: Vec<(usize, usize, usize)> = Vec::new();
    for start in 0..removed.len() {
        for at in 0..added.len() {
            let same = |from: usize, to: usize| {
                let (old, new) = (&removed[from], &added[to]);
                old.text == new.text && (old.file != new.file || old.run != new.run)
            };
            let continues =
                start > 0 && at > 0 && follows(&removed, start) && follows(&added, at) && same(start - 1, at - 1);
            if continues || !same(start, at) {
                continue;
            }
            let mut length = 1;
            while start + length < removed.len()
                && at + length < added.len()
                && follows(&removed, start + length)
                && follows(&added, at + length)
                && same(start + length, at + length)
            {
                length += 1;
            }
            let block = &removed[start..start + length];
            if length >= SHORTEST
                && block.iter().filter(|line| line.text.chars().any(char::is_alphanumeric)).count() >= 2
            {
                found.push((start, at, length));
            }
        }
    }
    found.sort_by_key(|&(start, at, length)| (std::cmp::Reverse(length), start, at));
    for (start, at, length) in found {
        let free = |used: &[bool], from: usize| used[from..from + length].iter().all(|used| !used);
        if !free(&taken_out, start) || !free(&put_in, at) {
            continue;
        }
        taken_out[start..start + length].fill(true);
        put_in[at..at + length].fill(true);
        moves.push(Move {
            from: files[removed[start].file].clone(),
            from_start: removed[start].number,
            to: files[added[at].file].clone(),
            to_start: added[at].number,
            lines: length,
        });
    }
    moves.sort_by(|one, other| (&one.from, one.from_start).cmp(&(&other.from, other.from_start)));
    moves
}

/// Whether the line at `at` comes right after the one before it, in the same file.
fn follows(lines: &[Line], at: usize) -> bool {
    let (before, line) = (&lines[at - 1], &lines[at]);
    before.file == line.file && before.number + 1 == line.number
}

/// The patch's files, and its removed and added lines in the order they come.
fn read(patch: &str) -> (Vec<String>, Vec<Line>, Vec<Line>) {
    let mut files: Vec<String> = Vec::new();
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let (mut old, mut new) = (0, 0);
    let mut old_path = String::new();
    let mut run = 0;
    let mut in_run = false;
    let file_of = |files: &mut Vec<String>, path: &str| {
        if let Some(at) = files.iter().position(|file| file == path) {
            at
        } else {
            files.push(path.to_owned());
            files.len() - 1
        }
    };
    let (mut old_file, mut new_file) = (0, 0);
    let lines: Vec<&str> = patch.lines().collect();
    let mut header = false;
    for (at, line) in lines.iter().copied().enumerate() {
        // A removed line can start with "-- " too: a header is the pair, before a hunk.
        if let Some(path) = line.strip_prefix("--- ")
            && lines.get(at + 1).is_some_and(|next| next.starts_with("+++ "))
        {
            old_path = path_of(path, "a/");
            header = true;
            continue;
        }
        if let Some(path) = line.strip_prefix("+++ ")
            && std::mem::take(&mut header)
        {
            let new_path = path_of(path, "b/");
            // A deleted file's lines belong to its old name, a new file's to its new one.
            let (old_name, new_name) = match (old_path.as_str(), new_path.as_str()) {
                ("", new) => (new.to_owned(), new.to_owned()),
                (old, "") => (old.to_owned(), old.to_owned()),
                (old, new) => (old.to_owned(), new.to_owned()),
            };
            old_file = file_of(&mut files, &old_name);
            new_file = file_of(&mut files, &new_name);
            continue;
        }
        if line.starts_with("@@") {
            if let Some((from, to)) = hunk_starts(line) {
                (old, new) = (from, to);
            }
            in_run = false;
            continue;
        }
        if line.starts_with("diff ") {
            old_path.clear();
            in_run = false;
            continue;
        }
        let changed = line.starts_with('-') || line.starts_with('+');
        if changed && !in_run {
            run += 1;
        }
        in_run = changed;
        let text = || line[1..].chars().filter(|c| !c.is_whitespace()).collect::<String>();
        match line.chars().next() {
            Some('-') => {
                removed.push(Line { file: old_file, number: old, run, text: text() });
                old += 1;
            }
            Some('+') => {
                added.push(Line { file: new_file, number: new, run, text: text() });
                new += 1;
            }
            Some(' ') => {
                old += 1;
                new += 1;
            }
            _ => {}
        }
    }
    (files, removed, added)
}

/// A file's path from its `---` or `+++` line: without git's `a/` or `b/`, unquoted, and empty for
/// `/dev/null`.
fn path_of(said: &str, prefix: &str) -> String {
    let said = said.split('\t').next().unwrap_or(said).trim();
    let said = said.strip_prefix('"').and_then(|said| said.strip_suffix('"')).unwrap_or(said);
    if said == "/dev/null" {
        return String::new();
    }
    said.strip_prefix(prefix).unwrap_or(said).to_owned()
}

/// The first old and new line numbers of a hunk, from `@@ -12,5 +14,7 @@`.
fn hunk_starts(line: &str) -> Option<(usize, usize)> {
    let mut words = line.split_whitespace().skip(1);
    let number =
        |word: Option<&str>, sign: char| -> Option<usize> { word?.strip_prefix(sign)?.split(',').next()?.parse().ok() };
    let old = number(words.next(), '-')?;
    let new = number(words.next(), '+')?;
    Some((old, new))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(from: &str, from_start: usize, to: &str, to_start: usize, lines: usize) -> Move {
        Move { from: from.to_owned(), from_start, to: to.to_owned(), to_start, lines }
    }

    #[test]
    fn a_block_moved_to_another_file_is_found_whatever_its_indent() {
        let patch = r#"diff --git a/src/cart.ts b/src/cart.ts
index 1111111..2222222 100644
--- a/src/cart.ts
+++ b/src/cart.ts
@@ -1,9 +1,2 @@
 import { Item } from "./item";
-export function average(items: Item[]) {
-  const sum = items.reduce((a, i) => a + i.price, 0);
-  return sum / items.length;
-}
-
 export const empty = [];
-// one
-// two
diff --git a/src/total.ts b/src/total.ts
new file mode 100644
--- /dev/null
+++ b/src/total.ts
@@ -0,0 +1,8 @@
+import { Item } from "./item";
+
+export function average(items: Item[]) {
+    const sum = items.reduce((a, i) => a + i.price, 0);
+    return sum / items.length;
+}
+// one
+// two
"#;
        // The two comment lines moved too, but two lines are too few to say so.
        assert_eq!(detect(patch), [moved("src/cart.ts", 2, "src/total.ts", 3, 4)]);
    }

    #[test]
    fn a_block_moved_within_a_file_is_found_and_an_edit_in_place_is_not() {
        let patch = r"diff --git a/src/orders.ts b/src/orders.ts
--- a/src/orders.ts
+++ b/src/orders.ts
@@ -1,7 +1,7 @@
-function load(id) {
-  check(id);
-  return find(id);
-}
 function save(order) {
   write(order);
 }
+function load(id) {
+  check(id);
+  return find(id);
+}
@@ -20,3 +20,5 @@
-a();
-b();
-c();
+if (ready) {
+  a();
+  b();
+  c();
+}
";
        assert_eq!(detect(patch), [moved("src/orders.ts", 1, "src/orders.ts", 4, 4)]);
    }

    #[test]
    fn braces_and_short_blocks_are_not_moves() {
        let patch = r"diff --git a/a.rs b/a.rs
--- a/a.rs
+++ b/a.rs
@@ -1,6 +1,6 @@
-        }
-    }
-}
 fn one() {}
+        }
+    }
+}
@@ -10,2 +10,2 @@
-let total = 0;
-let count = 0;
 fn two() {}
+let total = 0;
+let count = 0;
";
        assert_eq!(detect(patch), []);
    }

    #[test]
    fn a_removed_line_that_starts_like_a_header_is_still_a_line() {
        let patch = r"diff --git a/db/old.sql b/db/old.sql
--- a/db/old.sql
+++ b/db/old.sql
@@ -1,4 +1,1 @@
--- the users
-create table users (id int);
-create index users_id on users (id);
 select 1;
diff --git a/db/new.sql b/db/new.sql
--- a/db/new.sql
+++ b/db/new.sql
@@ -1,1 +1,4 @@
 select 2;
+-- the users
+create table users (id int);
+create index users_id on users (id);
";
        assert_eq!(detect(patch), [moved("db/old.sql", 1, "db/new.sql", 2, 3)]);
    }
}
