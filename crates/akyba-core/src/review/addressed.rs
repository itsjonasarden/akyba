//! Whether the agent answered a comment: after it was sent, a later turn changed the lines it's
//! about, or its file. Not proof the agent got it right, only that it acted there; the person sees
//! it marked "addressed in turn N" and looks.

use std::collections::HashMap;

use super::model::{Anchor, Comment};

/// The lines a diff changed, per file, on the new side, one-based and inclusive: the lines it added
/// or changed, and for lines it only removed, the line now where they were. A deleted file is
/// changed throughout.
#[must_use]
pub fn changed_lines(patch: &str) -> HashMap<String, Vec<(usize, usize)>> {
    let mut changed: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    for hunk in crate::git::hunks::parse(patch) {
        let ranges = changed.entry(hunk.path.clone()).or_default();
        if hunk.header.contains("\n+++ /dev/null") {
            ranges.push((1, usize::MAX));
            continue;
        }
        let mut new = hunk.new.0;
        let mut run: Option<(usize, usize)> = None;
        for line in hunk.body.lines().skip(1) {
            match line.as_bytes().first() {
                Some(b'+') => {
                    run = Some(run.map_or((new, new), |(start, _)| (start, new)));
                    new += 1;
                }
                // A removal marks the line now in its place, and joins the run it's beside.
                Some(b'-') => run = run.or(Some((new.max(1), new.max(1)))),
                Some(b'\\') => {}
                _ => {
                    ranges.extend(run.take());
                    new += 1;
                }
            }
        }
        ranges.extend(run);
    }
    changed
}

/// The ids of the comments in `sent` that `turn_changes` (a later turn's `changed_lines`) acted
/// on: lines that overlap the ones commented on, or any change to a file commented on as a whole
/// or on removed lines. A comment on a commit, a turn or the whole change is answered by any turn
/// that changed something.
#[must_use]
pub fn addressed<S: std::hash::BuildHasher>(
    sent: &[&Comment],
    turn_changes: &HashMap<String, Vec<(usize, usize)>, S>,
) -> Vec<String> {
    let touched = |path: &str| turn_changes.get(path).is_some_and(|ranges| !ranges.is_empty());
    sent.iter()
        .filter(|comment| match &comment.anchor {
            Anchor::Lines { path, start, end, removed: false } => {
                turn_changes.get(path).is_some_and(|ranges| ranges.iter().any(|(from, to)| from <= end && start <= to))
            }
            Anchor::Lines { path, removed: true, .. } | Anchor::File { path } => touched(path),
            Anchor::Commit { .. } | Anchor::Turn { .. } | Anchor::Note => {
                turn_changes.values().any(|ranges| !ranges.is_empty())
            }
        })
        .map(|comment| comment.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::model::{Author, Delivery};

    const PATCH: &str = "\
diff --git a/src/cart.ts b/src/cart.ts
index 1111111..2222222 100644
--- a/src/cart.ts
+++ b/src/cart.ts
@@ -10,4 +10,4 @@ fn total
 a
-b
+B
 c
 d
@@ -30,4 +30,2 @@
 w
-x
-y
 z
diff --git a/src/gone.ts b/src/gone.ts
deleted file mode 100644
index 3333333..0000000
--- a/src/gone.ts
+++ /dev/null
@@ -1,2 +0,0 @@
-one
-two
diff --git a/src/new.ts b/src/new.ts
new file mode 100644
--- /dev/null
+++ b/src/new.ts
@@ -0,0 +1,3 @@
+one
+two
+three
";

    fn comment(id: &str, anchor: Anchor) -> Comment {
        Comment {
            id: id.to_owned(),
            author: Author::You,
            anchor,
            code: Vec::new(),
            text: String::new(),
            delivery: Delivery::Queued,
            written: 0,
        }
    }

    fn lines(path: &str, start: usize, end: usize) -> Anchor {
        Anchor::Lines { path: path.to_owned(), start, end, removed: false }
    }

    #[test]
    fn finds_the_lines_a_turn_changed() {
        let changed = changed_lines(PATCH);
        assert_eq!(changed["src/cart.ts"], [(11, 11), (31, 31)]);
        assert_eq!(changed["src/gone.ts"], [(1, usize::MAX)]);
        assert_eq!(changed["src/new.ts"], [(1, 3)]);
    }

    #[test]
    fn a_comment_is_addressed_when_a_later_turn_touches_its_place() {
        let sent = [
            comment("on-changed-line", lines("src/cart.ts", 11, 11)),
            comment("around-a-removal", lines("src/cart.ts", 28, 31)),
            comment("untouched-lines", lines("src/cart.ts", 1, 9)),
            comment("deleted-file", lines("src/gone.ts", 2, 2)),
            comment("whole-file", Anchor::File { path: "src/new.ts".to_owned() }),
            comment("other-file", Anchor::File { path: "src/other.ts".to_owned() }),
            comment(
                "removed-lines",
                Anchor::Lines { path: "src/cart.ts".to_owned(), start: 90, end: 91, removed: true },
            ),
            comment("note", Anchor::Note),
        ];
        let sent: Vec<&Comment> = sent.iter().collect();
        assert_eq!(
            addressed(&sent, &changed_lines(PATCH)),
            ["on-changed-line", "around-a-removal", "deleted-file", "whole-file", "removed-lines", "note"]
        );
        assert_eq!(
            addressed(&sent, &changed_lines("")),
            Vec::<String>::new(),
            "a turn that changed nothing answers nothing"
        );
    }
}
