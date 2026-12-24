//! Which review is in front for which repository. A window's repo tabs each keep their own: the
//! agents' grid, or that repo's review, open or put aside where it was. Switching tabs shows the
//! tab's own; a linked Mac's repo shows its grid, never one of this Mac's reviews.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::model::Subject;

/// Each repo's review, kept while its tab shows something else.
#[derive(Debug)]
pub struct Fronts<T> {
    reviews: BTreeMap<PathBuf, Kept<T>>,
}

#[derive(Debug)]
struct Kept<T> {
    review: T,
    /// In front of the repo's grid whenever the repo's tab shows.
    open: bool,
}

impl<T> Default for Fronts<T> {
    fn default() -> Self {
        Self { reviews: BTreeMap::new() }
    }
}

impl<T> Fronts<T> {
    /// The repo tab among `projects` that `subject`'s review belongs to: the repo it's of, else the
    /// one its checkout sits in (the innermost, when one repo holds another). None for a branch of
    /// no repo the window has open.
    #[must_use]
    pub fn owner<'a>(projects: impl IntoIterator<Item = &'a Path>, subject: &Subject) -> Option<PathBuf> {
        let projects: Vec<&Path> = projects.into_iter().collect();
        if let Some(repo) = projects.iter().find(|project| **project == subject.repo) {
            return Some((*repo).to_owned());
        }
        projects
            .into_iter()
            .filter(|project| subject.checkout.starts_with(project))
            .max_by_key(|project| project.components().count())
            .map(Path::to_owned)
    }

    /// Gives `repo` the review `review`, in front, in place of the one it had (which is handed back).
    pub fn put(&mut self, repo: PathBuf, review: T) -> Option<T> {
        self.reviews.insert(repo, Kept { review, open: true }).map(|kept| kept.review)
    }

    /// `repo`'s review, in front or put aside.
    #[must_use]
    pub fn get(&self, repo: &Path) -> Option<&T> {
        self.reviews.get(repo).map(|kept| &kept.review)
    }

    pub fn get_mut(&mut self, repo: &Path) -> Option<&mut T> {
        self.reviews.get_mut(repo).map(|kept| &mut kept.review)
    }

    /// Brings `repo`'s review back in front; whether it has one.
    pub fn show(&mut self, repo: &Path) -> bool {
        self.reviews.get_mut(repo).map(|kept| kept.open = true).is_some()
    }

    /// Puts `repo`'s review aside for its grid, where it was; whether it was in front.
    pub fn hide(&mut self, repo: &Path) -> bool {
        self.reviews.get_mut(repo).is_some_and(|kept| std::mem::replace(&mut kept.open, false))
    }

    /// The review in front while `shown` is the repo tab showing: None for a linked Mac's repo.
    #[must_use]
    pub fn in_front(&self, shown: Option<&Path>) -> Option<&T> {
        self.reviews.get(shown?).filter(|kept| kept.open).map(|kept| &kept.review)
    }

    /// Forgets `repo`'s review, as its tab closes.
    pub fn remove(&mut self, repo: &Path) -> Option<T> {
        self.reviews.remove(repo).map(|kept| kept.review)
    }

    /// Every repo's review, in front or aside.
    pub fn all(&self) -> impl Iterator<Item = (&Path, &T)> {
        self.reviews.iter().map(|(repo, kept)| (repo.as_path(), &kept.review))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject(repo: &str, checkout: &str) -> Subject {
        Subject {
            repo: PathBuf::from(repo),
            checkout: PathBuf::from(checkout),
            branch: "fix-login-redirect".to_owned(),
            base: "main".to_owned(),
            pull_request: None,
        }
    }

    /// Two repo tabs: a review opened in one stays that tab's, aside or in front, and shows only
    /// there; a linked Mac's repo shows none.
    #[test]
    fn each_repo_tab_keeps_its_own_review() {
        let (web, api) = (Path::new("/code/acme-web"), Path::new("/code/acme-api"));
        let mut fronts = Fronts::default();
        assert_eq!(fronts.in_front(Some(web)), None);
        assert_eq!(fronts.put(web.to_owned(), "web review"), None);

        assert_eq!(fronts.in_front(Some(web)), Some(&"web review"));
        assert_eq!(fronts.in_front(Some(api)), None, "another tab shows its own grid");
        assert_eq!(fronts.in_front(None), None, "a linked Mac's repo shows its grid");

        assert!(fronts.hide(web));
        assert!(!fronts.hide(web), "already aside");
        assert_eq!(fronts.in_front(Some(web)), None);
        assert_eq!(fronts.get(web), Some(&"web review"), "aside, where it was");
        assert!(!fronts.show(api), "no review there to bring back");
        assert!(fronts.show(web));
        assert_eq!(fronts.in_front(Some(web)), Some(&"web review"));

        fronts.put(api.to_owned(), "api review");
        assert!(fronts.hide(api));
        assert_eq!(fronts.in_front(Some(web)), Some(&"web review"), "hiding one leaves the other");
        assert_eq!(fronts.put(web.to_owned(), "another branch"), Some("web review"));
        assert_eq!(fronts.remove(web), Some("another branch"));
        assert_eq!(fronts.in_front(Some(web)), None);
    }

    /// A pull request's worktree lives outside the repo yet is its; a checkout inside a repo is that
    /// repo's, the innermost when repos nest; one of no open repo has no tab.
    #[test]
    fn a_review_belongs_to_its_repo_tab() {
        let projects =
            [Path::new("/code/acme-web"), Path::new("/code/acme-web/tools/acme-cli"), Path::new("/code/acme-api")];
        let owner = |repo, checkout| Fronts::<()>::owner(projects, &subject(repo, checkout));
        assert_eq!(owner("/code/acme-api", "/tmp/worktrees/pr-42"), Some(PathBuf::from("/code/acme-api")));
        assert_eq!(
            owner("/elsewhere/acme-web", "/code/acme-web/.worktrees/fix-login"),
            Some(PathBuf::from("/code/acme-web"))
        );
        assert_eq!(
            owner("/elsewhere/acme-cli", "/code/acme-web/tools/acme-cli"),
            Some(PathBuf::from("/code/acme-web/tools/acme-cli"))
        );
        assert_eq!(owner("/code/acme-shop", "/code/acme-shop"), None);
    }
}
