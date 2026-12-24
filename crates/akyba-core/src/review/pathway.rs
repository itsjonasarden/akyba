//! The overview's path, before and after: where its boxes go in the width the overview has, and
//! which code a box names. Boxes are never wider than a third of the room, so three fit a line and
//! a long description wraps inside its box; the rest go on the next line, each with the arrow that
//! leads to it. Too narrow for three, the path stands one box a line, the arrows pointing down.

use std::ops::Range;

use super::model::{Chapter, Guide};

/// The room a path has, and the sizes of what goes in it besides the boxes, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// The width the whole path, its label included, may take.
    pub width: f32,
    /// The label's column ("Before"), beside the boxes while they go across.
    pub label: f32,
    /// An arrow between two boxes.
    pub arrow: f32,
    /// The space between a box and an arrow, and between the label and the first box.
    pub gap: f32,
    /// The narrowest a box may be before the path goes one box a line.
    pub narrowest: f32,
}

/// Where a path's boxes go.
#[derive(Debug, Clone, PartialEq)]
pub struct Placement {
    /// Each box's width, in the path's order.
    pub widths: Vec<f32>,
    /// The boxes on each line, by place in the path. A box after the path's first has its arrow
    /// in front of it, on whichever line it lands.
    pub lines: Vec<Range<usize>>,
    /// One box a line, the label over them and the arrows pointing down.
    pub column: bool,
}

/// Where boxes as wide as `natural` (each the width of its words on one line, padding included)
/// go in `room`.
#[must_use]
pub fn place(natural: &[f32], room: Room) -> Placement {
    let across = room.width - room.label - room.gap;
    let lead = room.arrow + 2. * room.gap;
    let third = (across - 2. * lead) / 3.;
    if third < room.narrowest {
        let widths = natural.iter().map(|width| width.min(room.width).max(0.)).collect();
        return Placement { widths, lines: (0..natural.len()).map(|at| at..at + 1).collect(), column: true };
    }
    let widths: Vec<f32> = natural.iter().map(|width| width.min(third)).collect();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut used = 0.;
    for (at, width) in widths.iter().enumerate() {
        // A wrapped line starts with the arrow to its first box, then the space before the box.
        let first = if at == 0 { 0. } else { room.arrow + room.gap };
        // Half a point of slack, so boxes that fill a line exactly aren't pushed off it by rounding.
        if at > start && used + lead + width > across + 0.5 {
            lines.push(start..at);
            start = at;
            used = first + width;
        } else if at == start {
            used = first + width;
        } else {
            used += lead + width;
        }
    }
    if start < widths.len() {
        lines.push(start..widths.len());
    }
    Placement { widths, lines, column: false }
}

/// Where a box's label is in the code: the chapter whose files hold it, the file, and the line, on
/// the side it's found on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeAt {
    /// The chapter, by its place in the guide.
    pub chapter: usize,
    pub path: String,
    pub line: usize,
    /// Found only among removed lines: the line is the old file's.
    pub removed: bool,
}

/// The code each box of `guide`'s path names, the boxes before first and then those after, found
/// in `patch` as `code_at` finds one.
#[must_use]
pub fn codes(guide: &Guide, patch: &str) -> Vec<Option<CodeAt>> {
    let sections = sections(patch);
    guide.before.iter().chain(&guide.after).map(|step| find(&step.label, &guide.chapters, &sections)).collect()
}

/// The code a box labelled `label` names, found in its chapter's files in `patch` (as `git diff`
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
/// count as the change's first line, so a box naming a function whose body changed finds the change.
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

    const ROOM: Room = Room { width: 700., label: 96., arrow: 16., gap: 8., narrowest: 120. };

    #[test]
    fn boxes_go_across_and_wrap_with_their_arrows_or_stand_in_a_column() {
        // A short path keeps its boxes as wide as their words, on one line.
        let short = place(&[80., 90., 120.], ROOM);
        assert_eq!(short.widths, vec![80., 90., 120.]);
        assert_eq!(short.lines, vec![0..3]);
        assert!(!short.column);

        // Long boxes are a third of the 596 points beside the label, less two arrows' room, so three
        // fill the first line exactly; the rest wrap, the arrow leading the second line.
        let long = place(&[300., 300., 300., 300., 300., 60.], ROOM);
        let third = (596. - 64.) / 3.;
        assert_eq!(long.widths, vec![third, third, third, third, third, 60.]);
        assert_eq!(long.lines, vec![0..3, 3..6]);

        // A line that wrapped counts its leading arrow: 170 + 32 + 170 + 32 + 170 = 574 fits, but a
        // second line of 24 + 170 + 32 + 170 + 32 + 170 = 598 doesn't, so its third box goes on.
        let leading = place(&[170., 170., 170., 170., 170., 170., 170.], ROOM);
        assert_eq!(leading.lines, vec![0..3, 3..5, 5..7]);

        // Too narrow for three boxes of 120: one box a line, none wider than the room.
        let narrow = place(&[80., 500.], Room { width: 360., ..ROOM });
        assert!(narrow.column);
        assert_eq!(narrow.widths, vec![80., 360.]);
        assert_eq!(narrow.lines, vec![0..1, 1..2]);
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
    fn a_box_finds_the_code_it_names_in_its_chapter() {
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
