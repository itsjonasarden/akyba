//! Which of the editor's file tabs each way of closing them closes, and which file is in front
//! after: a tab's right-click menu, its middle click and their shortcuts all ask here.

/// A way to close file tabs, as a tab's right-click menu offers them, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Close {
    /// The tab itself.
    This,
    /// Every tab but this one.
    Others,
    ToTheRight,
    ToTheLeft,
    /// Every tab without unsaved changes: nothing needs asking about.
    Saved,
    All,
}

/// The places of the tabs `close` closes when it's asked on the tab at `at`, of as many tabs as
/// `unsaved` has, each saying whether its file has unsaved changes. Empty when there's nothing for
/// it to close, so its menu line is off.
pub fn closed(close: Close, at: usize, unsaved: &[bool]) -> Vec<usize> {
    let count = unsaved.len();
    // Every way but these is about a tab, which has to be there.
    if at >= count && !matches!(close, Close::Saved | Close::All) {
        return Vec::new();
    }
    (0..count)
        .filter(|&place| match close {
            Close::This => place == at,
            Close::Others => place != at,
            Close::ToTheRight => place > at,
            Close::ToTheLeft => place < at,
            Close::Saved => !unsaved[place],
            Close::All => true,
        })
        .collect()
}

/// Which tab is in front once those at `closed` are gone, of `count`, as its place among the tabs
/// left: the one in front when it stays, else the nearest that stays after it, else before it.
/// `None` when none is left. Whichever way closed them, that's the tab a menu was on when it's left
/// beside the one in front (Close others, to the right, to the left).
pub fn front_after(front: usize, closed: &[usize], count: usize) -> Option<usize> {
    let stays = |place: &usize| *place < count && !closed.contains(place);
    let chosen = (front..count).find(stays).or_else(|| (0..front.min(count)).rev().find(stays))?;
    Some(chosen - closed.iter().filter(|&&place| place < chosen).count())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five tabs, the second and the fourth with unsaved changes.
    const UNSAVED: [bool; 5] = [false, true, false, true, false];
    /// No tabs at all.
    const NONE: [usize; 0] = [];

    #[test]
    fn each_way_closes_its_tabs() {
        assert_eq!(closed(Close::This, 2, &UNSAVED), [2]);
        assert_eq!(closed(Close::Others, 2, &UNSAVED), [0, 1, 3, 4]);
        assert_eq!(closed(Close::ToTheRight, 2, &UNSAVED), [3, 4]);
        assert_eq!(closed(Close::ToTheLeft, 2, &UNSAVED), [0, 1]);
        assert_eq!(closed(Close::Saved, 2, &UNSAVED), [0, 2, 4]);
        assert_eq!(closed(Close::All, 2, &UNSAVED), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn a_way_with_nothing_to_close_is_off() {
        // The last tab has none to its right, the first none to its left, a lone one no others.
        assert_eq!(closed(Close::ToTheRight, 4, &UNSAVED), NONE);
        assert_eq!(closed(Close::ToTheLeft, 0, &UNSAVED), NONE);
        assert_eq!(closed(Close::Others, 0, &[true]), NONE);
        assert_eq!(closed(Close::Saved, 0, &[true, true]), NONE);
        assert_eq!(closed(Close::All, 0, &[]), NONE);
        // A tab that's gone meanwhile.
        assert_eq!(closed(Close::This, 5, &UNSAVED), NONE);
        assert_eq!(closed(Close::Others, 5, &UNSAVED), NONE);
    }

    #[test]
    fn closing_one_keeps_the_one_in_front() {
        // One before it, the one in front, the last one while in front, and the only one.
        assert_eq!(front_after(2, &[0], 3), Some(1));
        assert_eq!(front_after(1, &[1], 3), Some(1));
        assert_eq!(front_after(2, &[2], 3), Some(1));
        assert_eq!(front_after(0, &[2], 3), Some(0));
        assert_eq!(front_after(0, &[0], 1), None);
    }

    #[test]
    fn closing_several_brings_the_nearest_forward() {
        // Close others on the fourth while the second is in front: the fourth, now first.
        assert_eq!(front_after(1, &[0, 1, 2, 4], 5), Some(0));
        // Close to the right of the second while the fifth is in front: the second comes forward.
        assert_eq!(front_after(4, &[2, 3, 4], 5), Some(1));
        // Close saved with a saved one in front: the next unsaved after it, else before it.
        assert_eq!(front_after(2, &[0, 2, 4], 5), Some(1));
        assert_eq!(front_after(4, &[0, 2, 4], 5), Some(1));
        // Close to the left while in front stays in front, at its new place.
        assert_eq!(front_after(3, &[0, 1, 2], 5), Some(0));
        assert_eq!(front_after(1, &[0, 1, 2, 3, 4], 5), None);
    }
}
