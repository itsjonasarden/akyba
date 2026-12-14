//! What's new in a version: its release notes, read as the lines of their list, for Help → What's
//! new in this version.

/// A release's notes as lines: its body's list items, without their markers, each a sentence
/// (the notes are commit subjects, which start in lower case).
#[must_use]
pub fn lines(body: &str) -> Vec<String> {
    body.lines()
        .filter_map(|line| line.trim().strip_prefix("- ").or_else(|| line.trim().strip_prefix("* ")))
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut chars = line.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_release_notes_list() {
        assert_eq!(lines("- tasks in the sidebar\n- Help menu\nThanks"), ["Tasks in the sidebar", "Help menu"]);
    }
}
