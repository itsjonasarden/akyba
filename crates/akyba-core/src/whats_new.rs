//! What's new in a version: its release notes, read into sections of lines with their strong words
//! marked, for Help → What's new in this version. The notes are Markdown (a heading per section, a
//! list under each, the lead words of an item in `**bold**`); only that much is read, so the dialog
//! draws them in Akyba's own type instead of showing the asterisks.

use std::ops::Range;

/// A part of the notes: its heading ("New", "Fixes"), when it has one, and its lines.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Section {
    pub title: Option<String>,
    pub lines: Vec<Line>,
}

/// One line of the notes: its words without Markdown's marks, and where its strong words are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    /// Byte ranges in `words` that were in `**`.
    pub strong: Vec<Range<usize>>,
    /// Whether it was a list item, drawn with a mark before it, or a paragraph.
    pub item: bool,
}

/// A release's notes as sections. Lines before the first heading make a section without a title;
/// a section with nothing in it is left out.
#[must_use]
pub fn sections(body: &str) -> Vec<Section> {
    let mut sections = vec![Section::default()];
    for line in body.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(title) = line.strip_prefix('#').map(|rest| rest.trim_start_matches('#').trim()) {
            sections.push(Section { title: Some(sentence(&strip_marks(title).0)), lines: Vec::new() });
            continue;
        }
        let (words, item) = match line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            Some(rest) => (rest.trim(), true),
            None => (line, false),
        };
        if words.is_empty() {
            continue;
        }
        let (words, strong) = strip_marks(words);
        let current = sections.last_mut().expect("there is always a section to add to");
        current.lines.push(Line { words: sentence(&words), strong, item });
    }
    sections.retain(|section| !section.lines.is_empty());
    sections
}

/// The words with `**` and backticks taken out, and the byte ranges that were between `**`. An
/// unclosed `**` marks nothing.
fn strip_marks(words: &str) -> (String, Vec<Range<usize>>) {
    let words = words.replace('`', "");
    let parts: Vec<&str> = words.split("**").collect();
    // An odd count of marks leaves the last one unclosed: keep it as written.
    let closed = if parts.len().is_multiple_of(2) { parts.len() - 1 } else { parts.len() };
    let mut plain = String::new();
    let mut strong = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        if index >= closed {
            plain.push_str("**");
        }
        let start = plain.len();
        plain.push_str(part);
        if index % 2 == 1 && index < closed && !part.is_empty() {
            strong.push(start..plain.len());
        }
    }
    (plain, strong)
}

/// The words with their first letter in upper case: older notes are commit subjects, which start in
/// lower case. Changing one letter's case keeps the byte ranges after it, for every letter the notes use.
fn sentence(words: &str) -> String {
    let mut chars = words.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sections_and_their_lists() {
        let notes = sections("## New\n\n- **A new font.** Lighter buttons.\n- search\n\n## Fixes\n\n- a fix\n");
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].title.as_deref(), Some("New"));
        assert_eq!(notes[0].lines[0].words, "A new font. Lighter buttons.");
        assert_eq!(notes[0].lines[0].strong, vec![0.."A new font.".len()]);
        assert_eq!(notes[0].lines[1].words, "Search");
        assert_eq!(notes[0].lines[1].strong, Vec::<Range<usize>>::new());
        assert_eq!(notes[1].title.as_deref(), Some("Fixes"));
        assert_eq!(notes[1].lines[0].words, "A fix");
    }

    #[test]
    fn strong_words_in_the_middle_and_code() {
        let notes = sections("- Run `gh`, then **Search pull requests** by number");
        let line = &notes[0].lines[0];
        assert_eq!(line.words, "Run gh, then Search pull requests by number");
        assert_eq!(&line.words[line.strong[0].clone()], "Search pull requests");
        assert!(line.item);
    }

    #[test]
    fn an_unclosed_mark_stays_as_written() {
        let notes = sections("- a ** b");
        assert_eq!(notes[0].lines[0].words, "A ** b");
        assert_eq!(notes[0].lines[0].strong, Vec::<Range<usize>>::new());
    }

    #[test]
    fn lines_without_a_heading_and_paragraphs() {
        let notes = sections("- tasks in the sidebar\n- Help menu\nThanks");
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].title, None);
        let words: Vec<_> = notes[0].lines.iter().map(|line| (line.words.as_str(), line.item)).collect();
        assert_eq!(words, [("Tasks in the sidebar", true), ("Help menu", true), ("Thanks", false)]);
    }
}
