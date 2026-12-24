//! The overview's path, before and after: two numbered lists of steps, side by side where the
//! overview is wide enough and After under Before where it isn't, each step marked as the problem,
//! as working the way it did, or neither; and which code a step names, to open its chapter there.

use super::model::{Chapter, Guide, PathStep};

/// The narrowest the path may be with Before and After side by side: narrower, two columns would
/// cut most identifiers short, so After goes under Before.
pub const SIDE_BY_SIDE_FROM: f32 = 560.;

/// Whether Before and After stand side by side in `width` points, or After under Before. A path with
/// one side empty is one column, whatever the width.
#[must_use]
pub fn side_by_side(width: f32, before: usize, after: usize) -> bool {
    before > 0 && after > 0 && width >= SIDE_BY_SIDE_FROM
}

/// How a step is drawn beside the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Plain,
    /// Where it went wrong: a red number, a red bar and a short red word.
    Problem,
    /// Works as it did before the change: drawn fainter, so what's new stands out.
    Same,
}

/// A step as its list draws it: its number, its mark, and whether the rail runs on above and below
/// its number, which it doesn't past the first and last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub number: usize,
    pub mark: Mark,
    pub rail_above: bool,
    pub rail_below: bool,
}

/// The rows of one side's `steps`, numbered from 1. A step marked both wrong and the same is the
/// problem: a red mark is never hidden by a faint one.
#[must_use]
pub fn rows(steps: &[PathStep]) -> Vec<Row> {
    let last = steps.len().saturating_sub(1);
    steps
        .iter()
        .enumerate()
        .map(|(at, step)| Row {
            number: at + 1,
            mark: match (step.wrong, step.same) {
                (true, _) => Mark::Problem,
                (false, true) => Mark::Same,
                (false, false) => Mark::Plain,
            },
            rail_above: at > 0,
            rail_below: at < last,
        })
        .collect()
}

/// Where a step's identifier is in the code: the chapter whose files hold it, the file, and the
/// line, on the side it's found on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeAt {
    /// The chapter, by its place in the guide.
    pub chapter: usize,
    pub path: String,
    pub line: usize,
    /// Found only among removed lines: the line is the old file's.
    pub removed: bool,
}

/// The code each step of `guide`'s path names, the steps before first and then those after, found
/// in `patch` as `code_at` finds one.
#[must_use]
pub fn codes(guide: &Guide, patch: &str) -> Vec<Option<CodeAt>> {
    let sections = sections(patch);
    guide.before.iter().chain(&guide.after).map(|step| find(&step.label, &guide.chapters, &sections)).collect()
}

/// The code a step labelled `label` names, found in its chapter's files in `patch` (as `git diff`
/// writes it): where the function or type is defined, else, for a label written as code
/// (`safeNext()`, `Queue::settle`, `retry_policy`), where it's used. A label that isn't code
/// (`/orders/18`, `Signs in`) names nothing.
#[must_use]
pub fn code_at(label: &str, chapters: &[Chapter], patch: &str) -> Option<CodeAt> {
    find(label, chapters, &sections(patch))
}

fn find(label: &str, chapters: &[Chapter], sections: &[Section]) -> Option<CodeAt> {
    let (name, written_as_code) = name_in(label)?;
    let found = |want: fn(&str, &str) -> bool, removed: bool| {
        chapters.iter().enumerate().find_map(|(chapter, own)| {
            own.files.iter().find_map(|path| {
                let section = sections.iter().find(|section| section.path == *path)?;
                section.lines.iter().find(|line| line.removed == removed && want(line.text, name)).map(|line| CodeAt {
                    chapter,
                    path: path.clone(),
                    line: line.number,
                    removed,
                })
            })
        })
    };
    found(defines, false)
        .or_else(|| found(defines, true))
        .or_else(|| written_as_code.then(|| found(uses, false).or_else(|| found(uses, true))).flatten())
}

/// The name a label is about, and whether it's written as code rather than a word that could be
/// anything: the last part of `Queue::settle()` is `settle`, written as code.
fn name_in(label: &str) -> Option<(&str, bool)> {
    let label = label.trim();
    let bare = label.split_once('(').map_or(label, |(before, _)| before).trim_end();
    let name = bare.rsplit(['.', ':', '#']).next()?;
    let word = |part: &str| {
        part.chars().next().is_some_and(|first| first.is_alphabetic() || first == '_')
            && part.chars().all(|letter| letter.is_alphanumeric() || letter == '_' || letter == '$')
    };
    if !word(name) || !bare.split(['.', ':', '#']).filter(|part| !part.is_empty()).all(word) {
        return None;
    }
    let inner_capital = name.chars().skip(1).any(char::is_uppercase) && name.chars().any(char::is_lowercase);
    let written_as_code = bare.len() < label.len() || bare != name || name.contains('_') || inner_capital;
    Some((name, written_as_code))
}

/// The words that open a definition, in the languages the outline reads.
const OPENERS: &[&str] = &[
    "fn",
    "function",
    "def",
    "class",
    "struct",
    "enum",
    "trait",
    "interface",
    "type",
    "impl",
    "const",
    "let",
    "var",
    "func",
    "module",
    "protocol",
    "extension",
    "object",
    "record",
    "val",
    "static",
    "mod",
];

/// Whether `line` defines `name`: an opener's word right before it (`export async function name`,
/// `pub struct Name`), or a method's head (`async name(...) {`).
fn defines(line: &str, name: &str) -> bool {
    let mut words = line.split(|letter: char| !(letter.is_alphanumeric() || letter == '_' || letter == '$'));
    let mut before = "";
    let opened = words.any(|word| {
        let hit = word == name && OPENERS.contains(&before);
        if !word.is_empty() {
            before = word;
        }
        hit
    });
    if opened {
        return true;
    }
    // A method: the name, its arguments and an opening brace, after nothing but modifiers.
    let trimmed = line.trim();
    let modifiers = ["public", "private", "protected", "async", "static", "override", "pub", "get", "set"];
    let mut rest = trimmed;
    while let Some((word, after)) = rest.split_once(' ') {
        if !modifiers.contains(&word) {
            break;
        }
        rest = after.trim_start();
    }
    rest.strip_prefix(name).is_some_and(|after| after.starts_with('(')) && trimmed.ends_with('{')
}

/// Whether `line` has `name` as a whole word.
fn uses(line: &str, name: &str) -> bool {
    line.split(|letter: char| !(letter.is_alphanumeric() || letter == '_' || letter == '$')).any(|word| word == name)
}

/// A file's part of a patch: its code lines with their numbers.
struct Section<'a> {
    path: &'a str,
    lines: Vec<Line<'a>>,
}

struct Line<'a> {
    text: &'a str,
    /// The new file's line, or the old one's for a removed line.
    number: usize,
    removed: bool,
}

/// Each file's part of `patch`. The words git writes after a change's `@@` (the function it's in)
/// count as the change's first line, so a step naming a function whose body changed finds the change.
fn sections(patch: &str) -> Vec<Section<'_>> {
    let mut sections: Vec<Section> = Vec::new();
    let (mut old, mut new) = (0, 0);
    let mut in_hunk = false;
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            in_hunk = false;
            sections.push(Section { path: "", lines: Vec::new() });
            continue;
        }
        let Some(section) = sections.last_mut() else { continue };
        if !in_hunk {
            if let Some(path) = line.strip_prefix("+++ b/") {
                section.path = path.trim_end();
            } else if let Some(path) = line.strip_prefix("--- a/")
                && section.path.is_empty()
            {
                section.path = path.trim_end();
            }
        }
        if let Some(header) = line.strip_prefix("@@ ") {
            in_hunk = true;
            let mut numbers = header.split_whitespace();
            let start = |part: Option<&str>, sign: char| {
                part.and_then(|part| part.strip_prefix(sign)?.split(',').next()?.parse::<usize>().ok()).unwrap_or(0)
            };
            old = start(numbers.next(), '-');
            new = start(numbers.next(), '+');
            if let Some(context) =
                header.split_once("@@").map(|(_, context)| context.trim()).filter(|context| !context.is_empty())
            {
                section.lines.push(Line { text: context, number: new.max(1), removed: false });
            }
            continue;
        }
        if !in_hunk {
            continue;
        }
        if let Some(text) = line.strip_prefix('-') {
            section.lines.push(Line { text, number: old, removed: true });
            old += 1;
        } else if let Some(text) = line.strip_prefix('+') {
            section.lines.push(Line { text, number: new, removed: false });
            new += 1;
        } else if let Some(text) = line.strip_prefix(' ') {
            section.lines.push(Line { text, number: new, removed: false });
            old += 1;
            new += 1;
        }
    }
    sections
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(wrong: bool, same: bool) -> PathStep {
        PathStep { label: "/cart".to_owned(), words: String::new(), wrong, same }
    }

    #[test]
    fn after_stands_beside_before_only_when_both_fit_and_both_have_steps() {
        assert!(side_by_side(700., 3, 4));
        assert!(side_by_side(560., 3, 4), "exactly wide enough");
        assert!(!side_by_side(559., 3, 4), "too narrow: After goes under Before");
        // One side empty is one column, however wide.
        assert!(!side_by_side(1100., 0, 4));
        assert!(!side_by_side(1100., 3, 0));
    }

    #[test]
    fn steps_are_numbered_marked_and_railed_between_the_first_and_last() {
        let listed = rows(&[step(false, true), step(true, false), step(true, true), step(false, false)]);
        let marks: Vec<_> = listed.iter().map(|row| (row.number, row.mark)).collect();
        // The problem wins over the same: a step can't be both wrong and as it was without the red.
        assert_eq!(marks, [(1, Mark::Same), (2, Mark::Problem), (3, Mark::Problem), (4, Mark::Plain)]);
        let rails: Vec<_> = listed.iter().map(|row| (row.rail_above, row.rail_below)).collect();
        assert_eq!(rails, [(false, true), (true, true), (true, true), (true, false)]);
        // One step alone has no rail at all.
        let alone = rows(&[step(false, false)]);
        assert_eq!((alone[0].rail_above, alone[0].rail_below), (false, false));
    }

    const PATCH: &str = "\
diff --git a/src/auth/redirect.ts b/src/auth/redirect.ts
--- a/src/auth/redirect.ts
+++ b/src/auth/redirect.ts
@@ -1,4 +1,5 @@
 import { db } from '@/db';
+import { safeNext } from './safe-url';
 
 export async function afterSignIn(user: User, next?: string) {
-  return '/';
+  return safeNext(next ?? '/');
diff --git a/src/auth/safe-url.ts b/src/auth/safe-url.ts
new file mode 100644
--- /dev/null
+++ b/src/auth/safe-url.ts
@@ -0,0 +1,3 @@
+export function safeNext(next: string) {
+  return next.startsWith('/') && !next.startsWith('//') ? next : '/';
+}
diff --git a/src/queue.ts b/src/queue.ts
--- a/src/queue.ts
+++ b/src/queue.ts
@@ -10,3 +10,4 @@ export class SettlementQueueAdapter {
-    settle: legacySettle(region),
+    settle: queue.settle(region),
     done: true,
+  async settle(region: string) {
";

    fn chapters(files: &[&[&str]]) -> Vec<Chapter> {
        files
            .iter()
            .map(|files| Chapter {
                title: "A chapter".to_owned(),
                about: String::new(),
                files: files.iter().map(|file| (*file).to_owned()).collect(),
            })
            .collect()
    }

    #[test]
    fn a_step_finds_the_code_it_names_in_its_chapter() {
        let guide = chapters(&[&["src/auth/safe-url.ts", "src/auth/redirect.ts"], &["src/queue.ts"]]);
        let at = |chapter, path: &str, line, removed| Some(CodeAt { chapter, path: path.to_owned(), line, removed });
        // Where it's defined, not the import above that uses it.
        assert_eq!(code_at("safeNext()", &guide, PATCH), at(0, "src/auth/safe-url.ts", 1, false));
        // A function on an unchanged line around the change.
        assert_eq!(code_at("afterSignIn", &guide, PATCH), at(0, "src/auth/redirect.ts", 4, false));
        // Only in the words git writes after @@: the change's first line.
        assert_eq!(code_at("SettlementQueueAdapter", &guide, PATCH), at(1, "src/queue.ts", 10, false));
        // A method's head, named with its type.
        assert_eq!(code_at("Queue.settle()", &guide, PATCH), at(1, "src/queue.ts", 12, false));
        // Gone in the change: the old file's line.
        assert_eq!(code_at("legacySettle()", &guide, PATCH), at(1, "src/queue.ts", 10, true));
        // Not code, a plain word only used, or code in no chapter's files: nothing to open.
        assert_eq!(code_at("/orders/18", &guide, PATCH), None);
        assert_eq!(code_at("Signs in", &guide, PATCH), None);
        assert_eq!(code_at("done", &guide, PATCH), None);
        assert_eq!(code_at("SettlementQueueAdapter", &guide[..1], PATCH), None);
    }
}
