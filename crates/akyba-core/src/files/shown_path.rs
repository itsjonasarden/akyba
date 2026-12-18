//! A folder's path as a line of words shows it: home as `~`, `.` and `..` worked out, and a
//! path too long for its line cut in its middle, where it says least, so its start and its last
//! folders both stay.

use std::path::{Component, Path, PathBuf};

/// `path` for one line of at most `most` characters: `~` for `home`, `..` gone, and when
/// still too long, its middle cut to "…".
pub fn shown(path: &Path, home: Option<&Path>, most: usize) -> String {
    let path = tidied(path);
    let text = match home.map(tidied).and_then(|home| path.strip_prefix(&home).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    };
    middle(&text, most)
}

/// The path with `.` dropped and each `..` taking the folder before it, without asking the disk.
fn tidied(path: &Path) -> PathBuf {
    let mut tidy = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !tidy.pop() {
                    tidy.push("..");
                }
            }
            other => tidy.push(other),
        }
    }
    tidy
}

/// `text` at most `most` characters, its middle given up for "…": a little more of the end kept
/// than of the start, as the last folders say most.
fn middle(text: &str, most: usize) -> String {
    let characters: Vec<char> = text.chars().collect();
    if characters.len() <= most || most < 3 {
        return text.to_owned();
    }
    let keep = most - 1;
    let start = keep * 2 / 5;
    let end = keep - start;
    characters[..start].iter().chain(['…'].iter()).chain(&characters[characters.len() - end..]).collect()
}

/// Which folder a path is, whatever its spelling: a link, `..` or other capitals.
fn folder_of(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata(path).ok().map(|folder| (folder.dev(), folder.ino()))
}

/// Whether two paths are one folder: spelled the same, or the same once they're followed.
#[must_use]
pub fn same_folder(one: &Path, other: &Path) -> bool {
    one == other || folder_of(one).is_some_and(|one| folder_of(other) == Some(one))
}

/// The paths with each folder once, by its first spelling: a project opened as `/tmp/acme-web` and
/// `/private/tmp/x/../acme-web` is one.
#[must_use]
pub fn distinct(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut kept: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !kept.iter().any(|known| same_folder(known, &path)) {
            kept.push(path);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_a_tilde() {
        let home = Path::new("/Users/sam");
        assert_eq!(shown(Path::new("/Users/sam/code/acme-web"), Some(home), 60), "~/code/acme-web");
        assert_eq!(shown(Path::new("/Users/sam"), Some(home), 60), "~");
        assert_eq!(shown(Path::new("/opt/acme-web"), Some(home), 60), "/opt/acme-web");
    }

    #[test]
    fn one_folder_spelled_two_ways_is_listed_once() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        let (web, api) = (dir.path().join("acme-web"), dir.path().join("acme-api"));
        for folder in [&web, &api] {
            std::fs::create_dir_all(folder).expect("made");
        }
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&web, &link).expect("linked");
        let around = api.join("../acme-web");
        assert!(same_folder(&web, &around) && same_folder(&link, &web) && !same_folder(&web, &api));
        assert_eq!(distinct(vec![around.clone(), web, link, api.clone()]), [around, api]);
        let gone = PathBuf::from("/nowhere/acme-web");
        assert_eq!(distinct(vec![gone.clone(), gone.clone()]), [gone]);
    }

    #[test]
    fn dots_are_worked_out() {
        assert_eq!(shown(Path::new("/tmp/a/../b/./acme-web"), None, 60), "/tmp/b/acme-web");
    }

    #[test]
    fn a_long_path_loses_its_middle() {
        let long = Path::new("/private/tmp/scratchpad/somewhere/deep/inside/a/build/folder/demo/acme-web");
        let line = shown(long, None, 40);
        assert_eq!(line.chars().count(), 40);
        assert!(line.starts_with("/private/tmp/") && line.ends_with("demo/acme-web") && line.contains('…'), "{line}");
    }
}
