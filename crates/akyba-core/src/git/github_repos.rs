//! Choosing a repository to clone from GitHub: the person's own repositories as `gh` lists them,
//! what's typed over them (part of a name, or an owner/repository or a link of any repository), how
//! far a clone is, and what to say when there's nothing to choose from. Asking `gh` is the app's.

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// What `gh` is asked for, a page at a time: every repository of theirs, of their organisations and
/// the ones they collaborate on, the most recently pushed first.
pub const ENDPOINT: &str =
    "user/repos?affiliation=owner,organization_member,collaborator&sort=pushed&direction=desc&per_page=100";
/// How many a page holds: a shorter one is the last.
pub const PAGE: usize = 100;
/// How many pages are read: past these, a repository is found by typing its name in full.
pub const PAGES: usize = 10;

/// A repository as the list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub owner: String,
    pub name: String,
    pub private: bool,
}

impl Repo {
    /// `acme/acme-web`, as `gh` takes it.
    #[must_use]
    pub fn full(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }
}

/// One page of the list, in its order; `None` when it isn't one.
#[must_use]
pub fn parse_page(json: &str) -> Option<Vec<Repo>> {
    #[derive(Deserialize)]
    struct Row {
        full_name: String,
        #[serde(default)]
        private: bool,
    }
    let rows: Vec<Row> = serde_json::from_str(json).ok()?;
    Some(
        rows.into_iter()
            .filter_map(|row| {
                let (owner, name) = row.full_name.split_once('/')?;
                Some(Repo { owner: owner.to_owned(), name: name.to_owned(), private: row.private })
            })
            .collect(),
    )
}

/// The repository what's typed names in full, as `owner/repository`: typed so, or any GitHub link to
/// it or to a page in it.
#[must_use]
pub fn named(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let link = ["https://", "http://", "ssh://", "git://"].iter().find_map(|scheme| typed.strip_prefix(scheme));
    let bare = link.unwrap_or(typed);
    let bare = bare.strip_prefix("git@").unwrap_or(bare);
    let bare = bare.strip_prefix("www.").unwrap_or(bare);
    let at_github = bare.strip_prefix("github.com/").or_else(|| bare.strip_prefix("github.com:"));
    // A link elsewhere isn't a repository on GitHub.
    let path = match (at_github, link) {
        (Some(path), _) => path,
        (None, Some(_)) => return None,
        (None, None) => typed,
    };
    let path = path.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    let mut parts = path.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    // Only a link has more after the repository (a file, a pull request).
    if at_github.is_none() && parts.next().is_some() {
        return None;
    }
    let plain = |word: &str, marks: &str| {
        !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || marks.contains(c))
    };
    let owner_ok = plain(owner, "-_") && !owner.starts_with('-');
    let name_ok = plain(name, "-_.") && !name.starts_with('-') && name != "." && name != "..";
    (owner_ok && name_ok).then(|| format!("{owner}/{name}"))
}

/// The repositories what's typed finds, in the list's order, those whose own name starts with it
/// first: every word typed is in `owner/name`, whatever its case. A link finds what it names.
#[must_use]
pub fn matching<'a>(repos: &'a [Repo], typed: &str) -> Vec<&'a Repo> {
    let typed = named(typed).unwrap_or_else(|| typed.trim().to_owned()).to_lowercase();
    let words: Vec<&str> = typed.split_whitespace().collect();
    let mut found: Vec<&Repo> = repos
        .iter()
        .filter(|repo| {
            let full = repo.full().to_lowercase();
            words.iter().all(|word| full.contains(word))
        })
        .collect();
    if !typed.is_empty() {
        found.sort_by_key(|repo| !repo.name.to_lowercase().starts_with(&typed));
    }
    found
}

/// Where `gh` stands on this Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Gh {
    /// Not asked yet.
    #[default]
    Unknown,
    Missing,
    SignedOut,
    Ready,
}

/// Why GitHub couldn't be asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    Offline,
    /// GitHub no longer takes `gh`'s sign-in.
    SignedOut,
    /// What `gh` said.
    Said(String),
}

/// What went wrong, from what `gh` or the `git` it ran wrote.
#[must_use]
pub fn trouble(stderr: &str) -> Trouble {
    const OFFLINE: [&str; 7] = [
        "error connecting to",
        "could not resolve host",
        "no such host",
        "network is unreachable",
        "dial tcp",
        "i/o timeout",
        "couldn't connect to server",
    ];
    let lower = stderr.to_lowercase();
    if OFFLINE.iter().any(|sign| lower.contains(sign)) {
        return Trouble::Offline;
    }
    if lower.contains("http 401") || lower.contains("bad credentials") || lower.contains("gh auth login") {
        return Trouble::SignedOut;
    }
    // The line that says it, not git's "Cloning into…" before it or its advice after.
    let lines = || stderr.split(['\n', '\r']).map(str::trim).filter(|line| !line.is_empty());
    let said = lines()
        .find(|line| ["fatal:", "error:", "gh:", "graphql:"].iter().any(|start| line.to_lowercase().starts_with(start)))
        .or_else(|| lines().find(|line| !line.starts_with("Cloning into")))
        .unwrap_or_default();
    let said = ["fatal: ", "error: ", "gh: ", "graphql: "]
        .iter()
        .find(|start| said.get(..start.len()).is_some_and(|begins| begins.eq_ignore_ascii_case(start)))
        .map_or(said, |start| &said[start.len()..]);
    Trouble::Said(said.trim_end_matches('.').to_owned())
}

impl Trouble {
    /// In a line, for a list that couldn't be read.
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Self::Offline => "GitHub can't be reached. Are you online?".to_owned(),
            Self::SignedOut => "GitHub no longer takes gh's sign-in.".to_owned(),
            Self::Said(said) if said.is_empty() => "GitHub didn't answer.".to_owned(),
            Self::Said(said) => format!("GitHub didn't answer: {said}."),
        }
    }

    /// In a line, for a repository that didn't clone.
    #[must_use]
    pub fn clone_words(&self) -> String {
        match self {
            Self::Offline => "It didn't clone: GitHub can't be reached.".to_owned(),
            Self::SignedOut => "It didn't clone: GitHub no longer takes gh's sign-in.".to_owned(),
            Self::Said(said) if said.is_empty() => "It didn't clone.".to_owned(),
            Self::Said(said) => format!("It didn't clone: {said}."),
        }
    }
}

/// The person's repositories, as far as they've been read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Listing {
    #[default]
    Unasked,
    /// What's here so far; `more` pages are still being read.
    Read {
        repos: Vec<Repo>,
        more: bool,
    },
    Failed(Trouble),
}

/// What choosing a repository shows.
#[derive(Debug, PartialEq, Eq)]
pub enum Shows<'a> {
    /// Nothing is known yet.
    Waiting,
    /// `gh` is here and not signed in.
    SignIn,
    Choose {
        /// The repositories to pick from.
        repos: Vec<&'a Repo>,
        /// One named in full that isn't among theirs, to clone exactly that.
        exact: Option<String>,
        /// What to say when there are none, or they couldn't be read.
        words: Option<String>,
        /// Reading them failed: they can be asked for again.
        again: bool,
    },
}

/// What to show, from where `gh` stands, the repositories read and what's typed. A repository named
/// in full can be cloned whatever became of the list.
#[must_use]
pub fn shows<'a>(gh: Gh, listing: &'a Listing, typed: &str) -> Shows<'a> {
    match gh {
        Gh::Unknown | Gh::Missing => return Shows::Waiting,
        Gh::SignedOut => return Shows::SignIn,
        Gh::Ready => {}
    }
    let exact = named(typed);
    match listing {
        Listing::Failed(Trouble::SignedOut) => Shows::SignIn,
        Listing::Failed(trouble) => {
            Shows::Choose { repos: Vec::new(), exact, words: Some(trouble.words()), again: true }
        }
        Listing::Unasked => Shows::Choose { repos: Vec::new(), exact, words: Some(READING.to_owned()), again: false },
        Listing::Read { repos, more } => {
            let found = matching(repos, typed);
            let exact = exact.filter(|exact| !repos.iter().any(|repo| repo.full().eq_ignore_ascii_case(exact)));
            let words = if !found.is_empty() || exact.is_some() {
                None
            } else if *more {
                Some(READING.to_owned())
            } else if repos.is_empty() {
                Some("You have no repositories on GitHub yet. Type owner/repository to clone another's.".to_owned())
            } else {
                Some("None of yours matches. Type owner/repository to clone another's.".to_owned())
            };
            Shows::Choose { repos: found, exact, words, again: false }
        }
    }
}

/// The one-time code `gh auth login` has printed, from what its terminal shows: two groups of four
/// capitals or digits ("First copy your one-time code: ABCD-1234", "One-time code (ABCD-1234) copied
/// to clipboard"). The newest, when it was run again.
#[must_use]
pub fn one_time_code(screen: &str) -> Option<String> {
    let is_code = |word: &str| {
        word.len() == 9
            && word.bytes().enumerate().all(|(at, byte)| match at {
                4 => byte == b'-',
                _ => byte.is_ascii_uppercase() || byte.is_ascii_digit(),
            })
    };
    screen.lines().rev().find_map(|line| {
        let at = line.to_lowercase().find("one-time code")?;
        let words = line.get(at..)?.split(|letter: char| letter.is_whitespace() || "():.,".contains(letter));
        words.into_iter().find(|word| is_code(word)).map(str::to_owned)
    })
}

const READING: &str = "Reading your repositories…";

/// Where repositories are cloned to: `~/Developer`, the folder macOS gives an icon of its own.
#[must_use]
pub fn home_for_clones(home: &Path) -> PathBuf {
    home.join("Developer")
}

/// Where `full` (`acme/acme-web`) goes.
#[must_use]
pub fn folder_for(home: &Path, full: &str) -> PathBuf {
    home_for_clones(home).join(full.rsplit('/').next().unwrap_or(full))
}

/// How far a clone is, 0–100, from a line of `git clone --progress`: receiving takes most of it,
/// working out what changed and writing the files the rest. It never goes back.
#[must_use]
pub fn progress(line: &str) -> Option<u8> {
    let part = |name: &str| {
        let rest = line.trim_start_matches("remote: ").strip_prefix(name)?.trim_start_matches(':').trim_start();
        rest.split_once('%')?.0.trim().parse::<u32>().ok().map(|percent| percent.min(100))
    };
    let done = part("Receiving objects")
        .map(|percent| percent * 85 / 100)
        .or_else(|| part("Resolving deltas").map(|percent| 85 + percent / 10))
        .or_else(|| part("Updating files").map(|percent| 95 + percent * 4 / 100))?;
    u8::try_from(done).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo(full: &str) -> Repo {
        let (owner, name) = full.split_once('/').expect("owner/name");
        Repo { owner: owner.to_owned(), name: name.to_owned(), private: false }
    }

    fn theirs() -> Vec<Repo> {
        ["acme/acme-api", "acme/acme-web", "sam/notes", "acme-labs/web-kit"].map(repo).to_vec()
    }

    fn names(found: &[&Repo]) -> Vec<String> {
        found.iter().map(|repo| repo.full()).collect()
    }

    #[test]
    fn reads_a_page_in_its_order() {
        let page = r#"[{"full_name":"acme/acme-web","private":true},{"full_name":"sam/notes","private":false}]"#;
        let repos = parse_page(page).expect("a page");
        assert_eq!(repos.iter().map(Repo::full).collect::<Vec<_>>(), ["acme/acme-web", "sam/notes"]);
        assert!(repos[0].private && !repos[1].private);
        assert_eq!(parse_page("[]"), Some(Vec::new()));
        assert_eq!(parse_page(r#"{"message":"Bad credentials"}"#), None);
    }

    #[test]
    fn knows_a_repository_named_in_full() {
        for typed in [
            "acme/acme-web",
            " acme/acme-web/ ",
            "https://github.com/acme/acme-web",
            "https://github.com/acme/acme-web.git",
            "https://www.github.com/acme/acme-web?tab=readme#top",
            "github.com/acme/acme-web/pull/12",
            "git@github.com:acme/acme-web.git",
            "ssh://git@github.com/acme/acme-web.git",
        ] {
            assert_eq!(named(typed).as_deref(), Some("acme/acme-web"), "{typed}");
        }
        for typed in [
            "",
            "acme",
            "acme/",
            "/acme-web",
            "acme/web/app",
            "acme/..",
            "--upload-pack=x/y",
            "acme web/app",
            "https://example.com/acme/acme-web",
        ] {
            assert_eq!(named(typed), None, "{typed}");
        }
    }

    #[test]
    fn finds_by_any_part_names_that_start_so_first() {
        let repos = theirs();
        assert_eq!(names(&matching(&repos, "")).len(), 4);
        assert_eq!(names(&matching(&repos, "WEB")), ["acme-labs/web-kit", "acme/acme-web"]);
        assert_eq!(names(&matching(&repos, "acme api")), ["acme/acme-api"]);
        assert_eq!(names(&matching(&repos, "https://github.com/sam/notes")), ["sam/notes"]);
        assert!(names(&matching(&repos, "billing")).is_empty() && names(&matching(&repos, "acme/notes")).is_empty());
    }

    #[test]
    fn reads_the_code_gh_prints() {
        let code = |screen: &str| one_time_code(screen);
        let said = "$ gh auth login\n\n! First copy your one-time code: 1A2B-3C4D\nOpen this URL to continue in your web browser: https://github.com/login/device";
        assert_eq!(code(said).as_deref(), Some("1A2B-3C4D"));
        assert_eq!(code("! One-time code (WXYZ-0001) copied to clipboard").as_deref(), Some("WXYZ-0001"));
        let again = "! First copy your one-time code: AAAA-1111\n! First copy your one-time code: BBBB-2222";
        assert_eq!(code(again).as_deref(), Some("BBBB-2222"));
        assert_eq!(code("! First copy your one-time code:"), None, "not all there yet");
        assert_eq!(code("Cloning ABCD-1234"), None);
    }

    #[test]
    fn says_what_went_wrong() {
        assert_eq!(trouble("error connecting to api.github.com\ncheck your internet connection"), Trouble::Offline);
        assert_eq!(trouble("gh: Bad credentials (HTTP 401)"), Trouble::SignedOut);
        assert_eq!(
            trouble("Cloning into '/x/acme-web'...\nERROR: Repository not found.\nfatal: Could not read from remote repository.\n\nPlease make sure").clone_words(),
            "It didn't clone: Repository not found."
        );
        assert_eq!(
            trouble("GraphQL: Could not resolve to a Repository with the name 'acme/none'. (repository)").clone_words(),
            "It didn't clone: Could not resolve to a Repository with the name 'acme/none'. (repository)."
        );
        assert_eq!(trouble("").words(), "GitHub didn't answer.");
    }

    #[test]
    fn shows_each_state() {
        let read = |repos: Vec<Repo>, more| Listing::Read { repos, more };
        let all = read(theirs(), false);
        assert_eq!(shows(Gh::Unknown, &all, ""), Shows::Waiting);
        assert_eq!(shows(Gh::SignedOut, &Listing::Unasked, ""), Shows::SignIn);
        assert_eq!(shows(Gh::Ready, &Listing::Failed(Trouble::SignedOut), ""), Shows::SignIn);
        let said = |listing: &Listing, typed: &str| match shows(Gh::Ready, listing, typed) {
            Shows::Choose { repos, exact, words, again } => (repos.len(), exact, words, again),
            other => panic!("{other:?}"),
        };
        assert_eq!(said(&Listing::Unasked, ""), (0, None, Some("Reading your repositories…".to_owned()), false));
        assert_eq!(said(&all, ""), (4, None, None, false));
        assert_eq!(said(&all, "ACME/acme-web"), (1, None, None, false), "already in the list");
        assert_eq!(said(&all, "zed/fonts"), (0, Some("zed/fonts".to_owned()), None, false), "exactly that");
        let (found, _, words, _) = said(&all, "billing");
        assert!(found == 0 && words.is_some_and(|words| words.starts_with("None of yours")));
        assert!(said(&read(theirs(), true), "billing").2.is_some_and(|words| words.starts_with("Reading")));
        assert!(said(&read(Vec::new(), false), "").2.is_some_and(|words| words.starts_with("You have no")));
        let offline = said(&Listing::Failed(Trouble::Offline), "zed/fonts");
        assert!(offline.1.is_some() && offline.2.is_some() && offline.3);
    }

    #[test]
    fn says_where_it_goes_and_how_far_it_is() {
        let home = Path::new("/Users/sam");
        assert_eq!(folder_for(home, "acme/acme-web"), Path::new("/Users/sam/Developer/acme-web"));
        assert_eq!(progress("Receiving objects:  40% (400/1000), 1.2 MiB | 2 MiB/s"), Some(34));
        assert_eq!(progress("Resolving deltas: 100% (20/20), done."), Some(95));
        assert_eq!(progress("Updating files:  50% (1/2)"), Some(97));
        assert_eq!(progress("remote: Counting objects: 100% (5/5), done."), None);
        assert_eq!(progress("Cloning into 'acme-web'..."), None);
    }
}
