//! First run: setup and the tour. A Mac where Akyba has never saved its settings gets all of
//! setup. Someone who used Akyba before this version of onboarding gets it once too, shortened to
//! the steps that still need them; after that, never again unless Help brings it back.

use std::path::Path;

/// The file whose absence makes a start the first.
pub const SETTINGS_FILE: &str = "settings.json";

/// The version of onboarding: anyone who has seen an older one (or none) sees this one once.
pub const VERSION: u32 = 1;

/// Whether this start is the first: nothing saved in `data_dir` yet.
#[must_use]
pub fn is_first_run(data_dir: &Path) -> bool {
    !data_dir.join(SETTINGS_FILE).exists()
}

/// What shows as Akyba opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// Nothing: onboarding was seen.
    Nothing,
    /// All of setup, then the tour: a new Mac.
    Full,
    /// The steps that still need doing, then the tour: someone who used Akyba before.
    Short,
}

/// What shows as Akyba opens, from its settings folder and the onboarding version last seen.
#[must_use]
pub fn plan(data_dir: &Path, seen: u32) -> Plan {
    if is_first_run(data_dir) {
        Plan::Full
    } else if seen < VERSION {
        Plan::Short
    } else {
        Plan::Nothing
    }
}

/// What someone who used Akyba before still lacks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "one yes or no per step of setup")]
pub struct Lacks {
    /// No agent is installed and logged in.
    pub agent: bool,
    /// No repository was ever added.
    pub repository: bool,
    /// No issue tracker is connected.
    pub tracker: bool,
    /// A permission Akyba can ask for isn't given.
    pub permission: bool,
}

/// The short setup's steps, in order; none means straight to the tour.
#[must_use]
pub fn short_steps(lacks: Lacks) -> Vec<&'static str> {
    [(lacks.agent, "agents"), (lacks.repository, "repo"), (lacks.tracker, "issues"), (lacks.permission, "permissions")]
        .into_iter()
        .filter_map(|(lacking, step)| lacking.then_some(step))
        .collect()
}

/// Whether the step at `at` has something to show: trackers are connected in a repository's window,
/// so "issues" has nothing until a `repository` is open.
fn has_content(steps: &[&'static str], at: usize, repository: bool) -> bool {
    steps.get(at).is_some_and(|step| *step != "issues" || repository)
}

/// The step to show at `at`: that one, or the first after it with something to show. None when
/// setup has nothing more.
#[must_use]
pub fn step_from(steps: &[&'static str], at: usize, repository: bool) -> Option<usize> {
    (at..steps.len()).find(|at| has_content(steps, *at, repository))
}

/// The step Back goes to from `at`, if there is one.
#[must_use]
pub fn step_before(steps: &[&'static str], at: usize, repository: bool) -> Option<usize> {
    (0..at.min(steps.len())).rev().find(|at| has_content(steps, *at, repository))
}

/// Where the step at `at` is, and of how many, counted without the welcome. "issues" counts while a
/// repository is open or can still be picked, so going on without one leaves no gap in the numbers.
#[must_use]
pub fn step_number(steps: &[&'static str], at: usize, repository: bool) -> (usize, usize) {
    let to_pick = steps.iter().position(|step| *step == "repo").is_some_and(|repo| at <= repo);
    let counts = |at: &usize| steps[*at] != "welcome" && has_content(steps, *at, repository || to_pick);
    let number = (0..steps.len()).take(at + 1).filter(counts).count();
    (number, (0..steps.len()).filter(counts).count())
}

/// The welcome's headline in a window `width` wide: `size` where the window is `at` wide, growing
/// and shrinking with it, never under `least` or over `most`.
#[must_use]
pub fn headline_size(width: f32, size: f32, at: f32, least: f32, most: f32) -> f32 {
    (width * size / at).clamp(least, most)
}

/// Where the welcome's mark stands behind its words, from the window's top left corner: how far in,
/// how far down, and how tall. `aspect` is its width over its height.
///
/// It's drawn in a square 118% of the window's height, centred on it and 30px past the right edge,
/// with the margin an icon has round its drawing.
#[must_use]
pub fn mark_behind(width: f32, height: f32, aspect: f32) -> (f32, f32, f32) {
    let square = height * 1.18;
    let tall = square * 52. / 64.;
    let right = width + 30. - square * 4. / 64.;
    (right - tall * aspect, (height - tall) / 2., tall)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_headline_grows_with_the_window_between_its_ends() {
        let size = |width| headline_size(width, 112., 1200., 64., 128.);
        assert!((size(1200.) - 112.).abs() < 0.01);
        assert!((size(900.) - 84.).abs() < 0.01);
        assert!((size(400.) - 64.).abs() < 0.01);
        assert!((size(1920.) - 128.).abs() < 0.01);
    }

    #[test]
    fn the_mark_behind_is_centred_and_leaves_by_the_right() {
        let (left, top, tall) = mark_behind(1200., 800., 500. / 496.);
        assert!((top * 2. + tall - 800.).abs() < 0.01);
        assert!(left > 0. && left + tall * 500. / 496. > 1100.);
    }

    #[test]
    fn a_new_mac_gets_all_of_setup_and_the_tour() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        assert!(is_first_run(dir.path()));
        assert_eq!(plan(dir.path(), 0), Plan::Full);
    }

    #[test]
    fn someone_from_before_gets_the_short_setup_once() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        std::fs::write(dir.path().join(SETTINGS_FILE), "{}").expect("settings written");
        assert!(!is_first_run(dir.path()));
        assert_eq!(plan(dir.path(), 0), Plan::Short);
        assert_eq!(plan(dir.path(), VERSION), Plan::Nothing);
    }

    #[test]
    fn without_a_repository_the_issues_are_passed_over_both_ways() {
        let steps = ["welcome", "agents", "repo", "issues", "permissions"];
        assert_eq!(step_from(&steps, 3, false), Some(4));
        assert_eq!(step_before(&steps, 4, false), Some(2));
        assert_eq!(step_from(&steps, 3, true), Some(3));
        assert_eq!(step_before(&steps, 4, true), Some(3));
        assert_eq!((step_before(&steps, 0, true), step_from(&steps, 5, true)), (None, None));
        // Someone from before with no repository open: not an empty step, nor one with nothing after.
        assert_eq!(step_from(&["issues", "permissions"], 0, false), Some(1));
        assert_eq!(step_before(&["issues", "permissions"], 1, false), None);
        assert_eq!(step_from(&["issues"], 0, false), None);
    }

    #[test]
    fn steps_are_numbered_without_a_gap() {
        let steps = ["welcome", "agents", "repo", "issues", "permissions"];
        let numbers = |repository| [1, 2, 4].map(|at| step_number(&steps, at, repository));
        assert_eq!(numbers(true), [(1, 4), (2, 4), (4, 4)]);
        assert_eq!(numbers(false), [(1, 4), (2, 4), (3, 3)]);
        assert_eq!(step_number(&steps, 3, true), (3, 4));
        assert_eq!(step_number(&["issues", "permissions"], 1, false), (1, 1));
    }

    #[test]
    fn the_short_setup_has_only_what_is_missing() {
        let lacks = Lacks { agent: false, repository: false, tracker: true, permission: true };
        assert_eq!(short_steps(lacks), ["issues", "permissions"]);
        assert_eq!(short_steps(Lacks::default()), Vec::<&str>::new());
        let everything = Lacks { agent: true, repository: true, tracker: true, permission: true };
        assert_eq!(short_steps(everything), ["agents", "repo", "issues", "permissions"]);
    }
}
