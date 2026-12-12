//! A file a phone opens from the conversation: a step's path, a path in code, a link. Only what
//! the pane may show: inside its worktree, or a path its conversation names; canonicalised, so
//! neither `..` nor a symlink reaches past that.

use std::path::{Component, Path, PathBuf};

/// The biggest file sent, in bytes.
pub const MOST_BYTES: u64 = 20 * 1024 * 1024;
/// The biggest file read in ranges (a video), and the most one range holds.
pub const MOST_RANGED: u64 = 2 * 1024 * 1024 * 1024;
pub const MOST_RANGE: u64 = 4 * 1024 * 1024;

/// Why a file isn't sent, as the phone is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    NotFound,
    NotAllowed,
    TooBig,
    /// A range starting past the file's end.
    OutOfRange,
}

impl Refused {
    pub fn code(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::NotAllowed => "not_allowed",
            Self::TooBig => "too_big",
            Self::OutOfRange => "out_of_range",
        }
    }
}

/// The file `requested` names for a pane working in `worktree`: a relative path is the worktree's,
/// an absolute one counts inside the worktree or when `mentioned` (the conversation names it).
/// The real path, after links, with its size.
pub fn resolve(worktree: &Path, requested: &str, mentioned: impl Fn(&str) -> bool) -> Result<(PathBuf, u64), Refused> {
    resolve_up_to(worktree, requested, mentioned, MOST_BYTES)
}

/// [`resolve`] for a file read in ranges, which may be as big as [`MOST_RANGED`].
pub fn resolve_ranged(
    worktree: &Path,
    requested: &str,
    mentioned: impl Fn(&str) -> bool,
) -> Result<(PathBuf, u64), Refused> {
    resolve_up_to(worktree, requested, mentioned, MOST_RANGED)
}

/// Where a range of a `total`-byte file starts and how long it is: `length` (or the most a range
/// holds) cut at the end of the file and at [`MOST_RANGE`].
pub fn range(total: u64, offset: u64, length: Option<u64>) -> Result<(u64, u64), Refused> {
    if offset > total {
        return Err(Refused::OutOfRange);
    }
    let length = length.unwrap_or(MOST_RANGE).min(MOST_RANGE).min(total - offset);
    Ok((offset, length))
}

fn resolve_up_to(
    worktree: &Path,
    requested: &str,
    mentioned: impl Fn(&str) -> bool,
    most: u64,
) -> Result<(PathBuf, u64), Refused> {
    let requested = requested.trim();
    let asked = Path::new(requested);
    if requested.is_empty() || asked.components().any(|part| matches!(part, Component::ParentDir)) {
        return Err(Refused::NotAllowed);
    }
    let root = worktree.canonicalize().map_err(|_| Refused::NotFound)?;
    let full = if asked.is_absolute() { asked.to_path_buf() } else { root.join(asked) };
    let real = full.canonicalize().map_err(|_| Refused::NotFound)?;
    let allowed = real.starts_with(&root) || (asked.is_absolute() && mentioned(requested));
    if !allowed {
        return Err(Refused::NotAllowed);
    }
    let meta = std::fs::metadata(&real).map_err(|_| Refused::NotFound)?;
    if !meta.is_file() {
        return Err(Refused::NotFound);
    }
    if meta.len() > most {
        return Err(Refused::TooBig);
    }
    Ok((real, meta.len()))
}

/// A file's bytes as sent: base64.
pub fn encoded(bytes: &[u8]) -> String {
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, bytes)
}

/// What kind of file it is, by its extension; text when its bytes are UTF-8, else bytes.
pub fn mime(path: &Path, bytes: &[u8]) -> &'static str {
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_lowercase();
    let known = match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "json" => "application/json",
        "md" | "markdown" => "text/markdown",
        "html" | "htm" => "text/html",
        "css" => "text/css",
        "csv" => "text/csv",
        _ => "",
    };
    if !known.is_empty() {
        known
    } else if std::str::from_utf8(bytes).is_ok() {
        "text/plain"
    } else {
        "application/octet-stream"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_what_the_pane_may_show_and_nothing_else() {
        let place = tempfile::tempdir().expect("a folder");
        let worktree = place.path().join("acme-web");
        let outside = place.path().join("elsewhere");
        std::fs::create_dir_all(worktree.join("src")).expect("folders");
        std::fs::create_dir_all(&outside).expect("folders");
        std::fs::write(worktree.join("src/badge.tsx"), "export const Badge = 1;").expect("a file");
        std::fs::write(outside.join("secret.txt"), "no").expect("a file");
        std::fs::write(outside.join("notes.md"), "# notes").expect("a file");
        std::os::unix::fs::symlink(outside.join("secret.txt"), worktree.join("src/link.txt")).expect("a link");
        let none = |_: &str| false;

        let (real, size) = resolve(&worktree, "src/badge.tsx", none).expect("relative");
        assert_eq!(size, 23);
        assert!(real.ends_with("acme-web/src/badge.tsx"));
        let absolute = worktree.join("src/badge.tsx");
        assert!(resolve(&worktree, absolute.to_str().expect("utf-8"), none).is_ok(), "absolute inside");

        assert_eq!(resolve(&worktree, "../elsewhere/secret.txt", none), Err(Refused::NotAllowed));
        assert_eq!(resolve(&worktree, "src/link.txt", none), Err(Refused::NotAllowed), "a link out");
        let notes = outside.join("notes.md");
        let notes = notes.to_str().expect("utf-8");
        assert_eq!(resolve(&worktree, notes, none), Err(Refused::NotAllowed));
        assert!(resolve(&worktree, notes, |path| path == notes).is_ok(), "named in the conversation");
        assert_eq!(resolve(&worktree, "src/missing.ts", none), Err(Refused::NotFound));
        assert_eq!(resolve(&worktree, "src", none), Err(Refused::NotFound), "a folder isn't a file");
    }

    #[test]
    fn ranges_stay_inside_the_file_and_the_most_a_range_holds() {
        assert_eq!(range(10, 0, Some(4)), Ok((0, 4)));
        assert_eq!(range(10, 8, Some(4)), Ok((8, 2)));
        assert_eq!(range(10, 10, None), Ok((10, 0)));
        assert_eq!(range(10, 11, None), Err(Refused::OutOfRange));
        assert_eq!(range(100 * 1024 * 1024, 0, None), Ok((0, MOST_RANGE)));
        assert_eq!(range(100 * 1024 * 1024, 0, Some(MOST_RANGE * 5)), Ok((0, MOST_RANGE)));
    }

    #[test]
    fn says_what_kind_of_file() {
        assert_eq!(mime(Path::new("a.PNG"), &[0x89]), "image/png");
        assert_eq!(mime(Path::new("src/badge.tsx"), b"export"), "text/plain");
        assert_eq!(mime(Path::new("blob.bin"), &[0xff, 0xfe, 0x00]), "application/octet-stream");
    }
}
