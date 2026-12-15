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
