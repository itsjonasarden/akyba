//! Groups: panes the person puts together, whatever branch or folder each works in, listed atop
//! the sidebar and shown one at a time, each in its own layout. A repo's panes in no group are its
//! "Ungrouped", first in the list, so nothing is ever out of reach.

/// The group after (or before) `current` in `groups`, round from the last to the first.
#[must_use]
pub fn next<T: Clone + PartialEq>(groups: &[T], current: &T, forward: bool) -> Option<T> {
    let count = groups.len();
    if count < 2 {
        return None;
    }
    let at = groups.iter().position(|group| group == current).unwrap_or(0);
    let next = if forward { (at + 1) % count } else { (at + count - 1) % count };
    groups.get(next).cloned()
}

/// A group's name as typed: trimmed, its lines joined; `None` when nothing is left.
#[must_use]
pub fn name(typed: &str) -> Option<String> {
    let name = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn goes_round_the_groups() {
        let groups = [PathBuf::from("/a"), PathBuf::from("/b"), PathBuf::from("/c")];
        assert_eq!(next(&groups, &groups[2], true), Some(PathBuf::from("/a")));
        assert_eq!(next(&groups, &groups[0], false), Some(PathBuf::from("/c")));
        assert_eq!(next(&groups[..1], &groups[0], true), None);
    }

    #[test]
    fn names_a_group_from_what_was_typed() {
        assert_eq!(name("  Billing \n fixes "), Some("Billing fixes".to_owned()));
        assert_eq!(name("   "), None);
    }
}
