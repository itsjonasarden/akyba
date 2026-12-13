//! Picking several rows of a list as Finder does: a click picks one, ⌘-click adds or takes one
//! away, ⇧-click picks everything from the anchor (the last row clicked or ⌘-clicked) to the row,
//! and Esc picks nothing. Rows are named by their keys (a path); `order` is the list as shown.

/// Which rows are picked, in the order they were, and where a ⇧-click extends from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection<K> {
    picked: Vec<K>,
    anchor: Option<K>,
}

impl<K> Default for Selection<K> {
    fn default() -> Self {
        Self { picked: Vec::new(), anchor: None }
    }
}

impl<K: Clone + PartialEq> Selection<K> {
    /// A plain click: `key` alone.
    pub fn pick(&mut self, key: K) {
        self.picked = vec![key.clone()];
        self.anchor = Some(key);
    }

    /// ⌘-click: `key` in or out, the rest as they are. It becomes the anchor either way.
    pub fn toggle(&mut self, key: K) {
        if let Some(at) = self.picked.iter().position(|picked| *picked == key) {
            self.picked.remove(at);
        } else {
            self.picked.push(key.clone());
        }
        self.anchor = Some(key);
    }

    /// ⇧-click: every row from the anchor to `key`, in `order`, as Finder's list does. Without an
    /// anchor still shown, `key` alone.
    pub fn extend(&mut self, key: K, order: &[K]) {
        let from = self.anchor.as_ref().and_then(|anchor| order.iter().position(|row| row == anchor));
        let (Some(from), Some(to)) = (from, order.iter().position(|row| *row == key)) else {
            self.pick(key);
            return;
        };
        let (start, end) = (from.min(to), from.max(to));
        self.picked = order[start..=end].to_vec();
    }

    /// Esc: nothing.
    pub fn clear(&mut self) {
        self.picked.clear();
        self.anchor = None;
    }

    /// Keeps only the rows still in the list, after it changed under the selection.
    pub fn retain_in(&mut self, order: &[K]) {
        self.picked.retain(|picked| order.contains(picked));
        if self.anchor.as_ref().is_some_and(|anchor| !order.contains(anchor)) {
            self.anchor = None;
        }
    }

    #[must_use]
    pub fn contains(&self, key: &K) -> bool {
        self.picked.contains(key)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.picked.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.picked.is_empty()
    }

    /// The rows picked, in the order of `order`, so actions go through them as the list shows them.
    #[must_use]
    pub fn in_order(&self, order: &[K]) -> Vec<K> {
        order.iter().filter(|row| self.picked.contains(row)).cloned().collect()
    }

    /// The rows a right click on `key` acts on: the selection when `key` is in it, else `key`
    /// alone, which becomes the selection, as Finder does.
    pub fn for_menu(&mut self, key: K, order: &[K]) -> Vec<K> {
        if !self.contains(&key) {
            self.pick(key);
        }
        self.in_order(order)
    }
}

#[cfg(test)]
mod tests {
    use super::Selection;

    const ROWS: [&str; 5] = ["a", "b", "c", "d", "e"];

    #[test]
    fn a_click_picks_one_and_command_adds_or_takes_away() {
        let mut picked = Selection::default();
        picked.pick("b");
        assert_eq!(picked.in_order(&ROWS), ["b"]);
        picked.toggle("d");
        assert_eq!(picked.in_order(&ROWS), ["b", "d"]);
        picked.toggle("b");
        assert_eq!(picked.in_order(&ROWS), ["d"]);
        picked.pick("a");
        assert_eq!(picked.in_order(&ROWS), ["a"]);
    }

    #[test]
    fn shift_picks_from_the_anchor_either_way() {
        let mut picked = Selection::default();
        picked.pick("b");
        picked.extend("d", &ROWS);
        assert_eq!(picked.in_order(&ROWS), ["b", "c", "d"]);
        // The anchor stays where it was: a second ⇧-click moves the other end.
        picked.extend("a", &ROWS);
        assert_eq!(picked.in_order(&ROWS), ["a", "b"]);
        picked.toggle("e");
        picked.extend("c", &ROWS);
        assert_eq!(picked.in_order(&ROWS), ["c", "d", "e"]);
    }

    #[test]
    fn shift_without_an_anchor_picks_one() {
        let mut picked = Selection::default();
        picked.extend("c", &ROWS);
        assert_eq!(picked.in_order(&ROWS), ["c"]);
    }

    #[test]
    fn a_right_click_keeps_the_selection_it_falls_in() {
        let mut picked = Selection::default();
        picked.pick("a");
        picked.extend("c", &ROWS);
        assert_eq!(picked.for_menu("b", &ROWS), ["a", "b", "c"]);
        assert_eq!(picked.for_menu("e", &ROWS), ["e"]);
    }

    #[test]
    fn rows_that_went_away_leave_the_selection() {
        let mut picked = Selection::default();
        picked.pick("a");
        picked.toggle("c");
        picked.retain_in(&["a", "b"]);
        assert_eq!(picked.in_order(&["a", "b"]), ["a"]);
        picked.clear();
        assert!(picked.is_empty());
    }
}
