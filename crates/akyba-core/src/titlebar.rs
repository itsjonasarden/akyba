//! What gives way in the title bar when the window is too narrow for all of it: the counts lose their
//! words first, then the tabs scroll. New agent, the + and the counts themselves always stay.

/// The least the tabs keep before the counts lose their words, in points: two or three repos.
const TABS_KEEP: f32 = 360.;

/// About how wide a tab with `name` is, with its padding, the gap after it and its mark, if it has one.
pub fn tab_width(name: &str, marked: bool) -> f32 {
    let letters = u16::try_from(name.chars().count()).map_or(f32::MAX, f32::from);
    letters * 7. + 32. + if marked { 16. } else { 0. }
}

/// Whether the counts have room for their words ("2 working", each about `word` wide) beside tabs
/// `tabs` wide, in a window `window` wide whose other controls take `rest`.
pub fn counts_in_words(window: f32, rest: f32, tabs: f32, counts: usize, word: f32) -> bool {
    let words = u16::try_from(counts).map_or(f32::MAX, f32::from) * word;
    window - rest - words >= tabs.min(TABS_KEEP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_keep_their_words_while_the_tabs_fit_or_have_enough() {
        let few = tab_width("acme-web", true);
        let many = 13. * tab_width("acme-integration-tests", false);
        assert!(counts_in_words(1600., 280., few, 3, 110.));
        // Many repos scroll in what's left, the words stay.
        assert!(counts_in_words(1600., 280., many, 3, 110.));
        // The smallest window: one repo fits beside the words, several don't.
        assert!(counts_in_words(720., 280., few, 3, 110.));
        assert!(!counts_in_words(720., 280., many, 3, 110.));
        assert!(counts_in_words(720., 280., many, 0, 110.));
    }
}
