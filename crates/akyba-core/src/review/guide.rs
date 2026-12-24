//! The guide a second agent wrote through a branch, read out of its answer: its title and summary, the
//! path through the code before and after, and chapters of files in reading order. Chapters name only
//! files the review has; anything the agent named that isn't there is dropped, and what it left out
//! is put in a last chapter, so every file is read once.

use std::path::Path;

use serde_json::Value;

use super::model::{Chapter, Guide, PathStep};

/// About how long an agent takes to write the guide of a patch of `files` files and `lines` changed
/// lines, in whole minutes: a minute to start and read the diff, then the time to open and read the
/// files themselves, which grows with both. Never more than a run may take.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "an estimate in whole minutes from counts far below where a float loses them"
)]
pub fn minutes(files: usize, lines: usize) -> u64 {
    let reading = files as f64 / 150. + lines as f64 / 6000.;
    ((1. + reading).round() as u64).clamp(1, 15)
}

/// What the page says before a guide is made, so the wait is known before it starts: "186 files,
/// about 5 minutes".
#[must_use]
pub fn estimate(files: usize, lines: usize) -> String {
    let count = if files == 1 { "1 file".to_owned() } else { format!("{files} files") };
    match minutes(files, lines) {
        1 => format!("{count}, about a minute"),
        minutes => format!("{count}, about {minutes} minutes"),
    }
}

/// The title of the chapter that holds the files the guide didn't place.
pub const LEFTOVERS: &str = "Everything else";

/// The guide in `answer`, written for the commit `head`, its chapters made of `files` (the review's
/// files, in the order they're listed).
///
/// # Errors
/// When the answer isn't a guide; the page shows the files instead.
pub fn parse(answer: &str, head: &str, files: &[String]) -> Result<Guide, String> {
    let unreadable = || "The guide couldn't be read.".to_owned();
    let value = json_in(answer).ok_or_else(unreadable)?;
    let object = value.as_object().ok_or_else(unreadable)?;
    let words = |key: &str| object.get(key).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_owned();
    let (title, summary) = (words("title"), words("summary"));
    let listed = |key: &str| object.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    if title.is_empty() && summary.is_empty() && listed("chapters").is_empty() {
        return Err(unreadable());
    }
    let mut placed: Vec<&String> = Vec::new();
    let mut chapters = Vec::new();
    for chapter in listed("chapters") {
        let words = |key: &str| chapter.get(key).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_owned();
        let mut own = Vec::new();
        for named in chapter.get("files").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            if let Some(file) = known(named, files).filter(|file| !placed.contains(file)) {
                placed.push(file);
                own.push(file.clone());
            }
        }
        if !own.is_empty() {
            chapters.push(Chapter { title: words("title"), about: words("about"), files: own });
        }
    }
    let left: Vec<String> = files.iter().filter(|file| !placed.contains(file)).cloned().collect();
    if !left.is_empty() {
        chapters.push(Chapter {
            title: LEFTOVERS.to_owned(),
            about: "What the guide didn't place.".to_owned(),
            files: left,
        });
    }
    Ok(Guide {
        head: head.to_owned(),
        title,
        summary,
        before: steps(&listed("before")),
        after: steps(&listed("after")),
        chapters,
    })
}

fn steps(listed: &[Value]) -> Vec<PathStep> {
    listed
        .iter()
        .filter_map(|step| {
            let words = |key: &str| step.get(key).and_then(Value::as_str).map(str::trim).unwrap_or_default().to_owned();
            let flag = |key: &str| step.get(key).and_then(Value::as_bool).unwrap_or(false);
            let (label, words, wrong, same) = match step {
                Value::String(label) => (label.trim().to_owned(), String::new(), false, false),
                _ => (words("label"), words("words"), flag("wrong"), flag("same")),
            };
            (!label.is_empty() || !words.is_empty()).then_some(PathStep { label, words, wrong, same })
        })
        .collect()
}

/// The review's file that `named` means: the same path, perhaps with `./` before it, or a whole path
/// that ends in it.
fn known<'a>(named: &str, files: &'a [String]) -> Option<&'a String> {
    let named = named.trim().trim_start_matches("./");
    files
        .iter()
        .find(|file| *file == named)
        .or_else(|| files.iter().filter(|file| named.ends_with(&format!("/{file}"))).max_by_key(|file| file.len()))
}

/// A path an agent gave, from `worktree`: as given, without `./`, or with the worktree taken off a
/// whole path (as it is, or as the system resolves it, `/private/var` for `/var`).
pub(super) fn relative(path: &str, worktree: &Path) -> String {
    let path = path.trim().trim_start_matches("./");
    let whole = Path::new(path);
    if whole.is_absolute() {
        let roots = [Some(worktree.to_owned()), worktree.canonicalize().ok()];
        for root in roots.iter().flatten() {
            if let Ok(rest) = whole.strip_prefix(root) {
                return rest.to_string_lossy().into_owned();
            }
        }
    }
    path.to_owned()
}

/// The JSON in an answer that should be only JSON: as it is, in a fence somewhere in it, or the
/// outermost object or list within words around it.
pub(super) fn json_in(answer: &str) -> Option<Value> {
    let read = |text: &str| serde_json::from_str::<Value>(text.trim()).ok().filter(|v| v.is_object() || v.is_array());
    let answer = answer.trim();
    if let Some(value) = read(answer) {
        return Some(value);
    }
    if let Some(start) = answer.find("```") {
        let fenced = &answer[start + 3..];
        // The fence's language, if any, ends its first line.
        let body = fenced.split_once('\n').map_or(fenced, |(_, body)| body);
        if let Some(value) = body.split("```").next().and_then(read) {
            return Some(value);
        }
    }
    let start = answer.find(['{', '['])?;
    let end = answer.rfind(['}', ']'])?;
    (end > start).then(|| read(&answer[start..=end])).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Agent;
    use crate::review::ask;

    #[test]
    fn the_wait_is_said_from_the_patch_size() {
        assert_eq!(estimate(1, 12), "1 file, about a minute");
        assert_eq!(estimate(8, 140), "8 files, about a minute");
        assert_eq!(estimate(40, 3000), "40 files, about 2 minutes");
        assert_eq!(estimate(186, 19_000), "186 files, about 5 minutes");
        // Past what a run may take, it says the most a run may take.
        assert_eq!(estimate(3000, 400_000), "3000 files, about 15 minutes");
    }

    fn files() -> Vec<String> {
        ["src/session.ts", "src/cart.ts", "src/orders.ts"].map(str::to_owned).to_vec()
    }

    #[test]
    fn every_agents_guide_reads_as_the_same_chapters() {
        let streams = [
            (Agent::Claude, include_str!("../../tests/fixtures/review/claude-guide.jsonl")),
            (Agent::Codex, include_str!("../../tests/fixtures/review/codex-guide.jsonl")),
            (Agent::Antigravity, include_str!("../../tests/fixtures/review/antigravity-guide.jsonl")),
        ];
        for (agent, stream) in streams {
            let answer = ask::answer(agent, stream).expect("an answer");
            let guide = parse(&answer, "4f2a9c1", &files()).expect("a guide");
            assert_eq!((guide.head.as_str(), guide.title.as_str()), ("4f2a9c1", "Signed-out carts keep their items"));
            assert!(guide.summary.starts_with("A signed-out visitor's cart"));
            assert_eq!(guide.before.iter().map(|step| step.wrong).collect::<Vec<_>>(), [false, true]);
            assert_eq!(guide.after.len(), 3);
            let chapters: Vec<_> =
                guide.chapters.iter().map(|chapter| (chapter.title.as_str(), chapter.files.clone())).collect();
            // The file it made up is dropped; the one it forgot is read last.
            assert_eq!(
                chapters,
                [
                    ("Where the cart lives", vec!["src/cart.ts".to_owned()]),
                    ("Signing in", vec!["src/orders.ts".to_owned()]),
                    (LEFTOVERS, vec!["src/session.ts".to_owned()]),
                ],
                "{}",
                agent.name()
            );
        }
    }

    #[test]
    fn chapters_name_each_file_once_however_the_agent_wrote_it() {
        let answer = r#"Here's the guide:
{"title": "Carts", "summary": "s", "before": ["/cart"], "after": [{"label": "/cart", "words": "kept", "same": true}],
 "chapters": [
  {"title": "One", "about": "a", "files": ["./src/cart.ts", "/tmp/akyba-review/acme-web-abc-123/src/orders.ts"]},
  {"title": "Again", "about": "b", "files": ["src/cart.ts", "src/ghost.ts"]},
  {"title": "Two", "about": "c", "files": ["src/session.ts"]}
 ]}"#;
        let guide = parse(answer, "h", &files()).expect("a guide");
        let chapters: Vec<_> =
            guide.chapters.iter().map(|chapter| (chapter.title.as_str(), chapter.files.len())).collect();
        assert_eq!(chapters, [("One", 2), ("Two", 1)], "a chapter left with nothing goes");
        assert_eq!((guide.before[0].label.as_str(), guide.after[0].words.as_str()), ("/cart", "kept"));
        // A step after the change marked as working as before keeps the mark; a bare label has none.
        assert_eq!((guide.before[0].same, guide.after[0].same), (false, true));
        // A guide with no chapters still places every file.
        let bare = parse(r#"{"title": "Carts", "summary": "s", "chapters": []}"#, "h", &files()).expect("a guide");
        assert_eq!(bare.chapters.len(), 1);
        assert_eq!(bare.chapters[0].files, files());
        for unreadable in ["", "I couldn't write a guide.", "[]", r#"{"chapters": []}"#] {
            assert!(parse(unreadable, "h", &files()).is_err(), "{unreadable}");
        }
    }
}
