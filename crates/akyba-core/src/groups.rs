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

/// Moves the `from`th of the items `mine` picks to be the `to`th of them, the others staying
/// where they are: one repo's groups reordered among every repo's. False when either is out of
/// range, or they're the same.
pub fn reorder<T>(items: &mut Vec<T>, mine: impl Fn(&T) -> bool, from: usize, to: usize) -> bool {
    let places = |items: &[T]| -> Vec<usize> {
        items.iter().enumerate().filter(|(_, item)| mine(item)).map(|(index, _)| index).collect()
    };
    let before = places(items);
    let (Some(&at), true) = (before.get(from), to < before.len()) else { return false };
    if from == to {
        return false;
    }
    let item = items.remove(at);
    let after = places(items);
    // Before the one now at `to`, or after the last of them.
    let place = after.get(to).copied().unwrap_or_else(|| after.last().map_or(items.len(), |last| last + 1));
    items.insert(place, item);
    true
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
    fn reorders_one_repos_groups_among_every_repos() {
        // Groups of repo a and b, mixed as they were made.
        let mut groups = vec![("a", 1), ("b", 1), ("a", 2), ("a", 3), ("b", 2)];
        let of_a = |group: &(&str, i32)| group.0 == "a";
        assert!(reorder(&mut groups, of_a, 0, 2));
        assert_eq!(groups, [("b", 1), ("a", 2), ("a", 3), ("a", 1), ("b", 2)]);
        assert!(reorder(&mut groups, of_a, 2, 0));
        assert_eq!(groups, [("b", 1), ("a", 1), ("a", 2), ("a", 3), ("b", 2)]);
        assert!(reorder(&mut groups, of_a, 1, 0));
        assert_eq!(groups, [("b", 1), ("a", 2), ("a", 1), ("a", 3), ("b", 2)]);
        assert!(!reorder(&mut groups, of_a, 1, 1), "where it is");
        assert!(!reorder(&mut groups, of_a, 0, 3), "past the last");
    }

    #[test]
    fn names_a_group_from_what_was_typed() {
        assert_eq!(name("  Billing \n fixes "), Some("Billing fixes".to_owned()));
        assert_eq!(name("   "), None);
    }
}
