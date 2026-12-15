//! A folder sent to another Mac, as one upload: a list of everything in it, then its files' bytes one
//! after the other. The receiving Mac checks the whole list before it makes anything, then writes
//! only new files inside the upload's own folder, and makes the links last, so nothing is ever
//! written through one.

use std::collections::{HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The type an upload declares when it's a folder.
pub const MIME: &str = "inode/directory";
/// The most files, folders and links one folder may hold.
pub const MOST_ITEMS: usize = 100_000;
/// The longest list taken from another Mac, so a wrong length can't fill the memory.
const MOST_LIST: u64 = 64 * 1024 * 1024;

/// One thing in the folder, by its path from the folder itself. A folder comes before what's in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    #[serde(flatten)]
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum What {
    /// Who may read, write and run it, as `chmod` counts.
    Folder {
        mode: u32,
    },
    File {
        size: u64,
        mode: u32,
    },
    /// A symbolic link, and where it points.
    Link {
        to: String,
    },
}

/// What's in a folder, ready to send.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Listed {
    pub entries: Vec<Entry>,
    /// Its files' bytes together.
    pub size: u64,
    /// The links left out, which point outside the folder.
    pub left_out: Vec<String>,
}

/// Why a folder can't be sent.
#[derive(Debug, PartialEq, Eq)]
pub enum Unlisted {
    TooMany,
    /// This couldn't be read.
    Unreadable(PathBuf),
    /// This is neither a file, a folder nor a link, or its name isn't text.
    Strange(PathBuf),
}

/// Lists everything in `folder`, hidden files and empty folders too. Blocks.
pub fn list(folder: &Path) -> Result<Listed, Unlisted> {
    let mut listed = Listed::default();
    let mut folders = vec![(folder.to_owned(), String::new())];
    while let Some((at, under)) = folders.pop() {
        let unreadable = |_| Unlisted::Unreadable(at.clone());
        let mut inside = fs::read_dir(&at).and_then(Iterator::collect::<io::Result<Vec<_>>>).map_err(unreadable)?;
        inside.sort_by_key(fs::DirEntry::file_name);
        for item in inside {
            let real = item.path();
            let name = item.file_name().into_string().map_err(|_| Unlisted::Strange(real.clone()))?;
            let path = if under.is_empty() { name } else { format!("{under}/{name}") };
            let about = item.metadata().map_err(|_| Unlisted::Unreadable(real.clone()))?;
            let mode = about.permissions().mode() & 0o777;
            let what = if about.is_dir() {
                folders.push((real, path.clone()));
                What::Folder { mode }
            } else if about.is_file() {
                listed.size += about.len();
                What::File { size: about.len(), mode }
            } else if about.is_symlink() {
                let to = fs::read_link(&real).map_err(|_| Unlisted::Unreadable(real.clone()))?;
                match to.into_os_string().into_string() {
                    Ok(to) if stays_inside(&path, &to) => What::Link { to },
                    _ => {
                        listed.left_out.push(path);
                        continue;
                    }
                }
            } else {
                return Err(Unlisted::Strange(real));
            };
            if listed.entries.len() == MOST_ITEMS {
                return Err(Unlisted::TooMany);
            }
            listed.entries.push(Entry { path, what });
        }
    }
    Ok(listed)
}

/// What comes before the files' bytes: how long the list is, and the list.
pub fn head(entries: &[Entry]) -> Vec<u8> {
    let list = serde_json::to_vec(entries).unwrap_or_default();
    let mut head = (list.len() as u64).to_be_bytes().to_vec();
    head.extend(list);
    head
}

/// Whether the link at `path` still points inside the folder wherever the folder is. It may climb
/// first, no further than the folder itself, and then only go down: a climb after a name could
/// leave through another link.
fn stays_inside(path: &str, to: &str) -> bool {
    if to.is_empty() || to.starts_with('/') || to.contains('\0') {
        return false;
    }
    let deep = path.split('/').count() - 1;
    let mut climbed = 0;
    let mut down = false;
    for part in to.split('/') {
        match part {
            "" | "." => {}
            ".." if down || climbed == deep => return false,
            ".." => climbed += 1,
            _ => down = true,
        }
    }
    true
}

/// Whether the other Mac's list can be made as it is: every path inside the folder, each in a folder
/// listed before it, none twice, links pointing inside, and no more bytes than it declared.
fn check(entries: &[Entry], most: u64) -> Result<(), &'static str> {
    if entries.len() > MOST_ITEMS {
        return Err("too many items");
    }
    let mut folders = HashSet::new();
    let mut seen = HashSet::new();
    let mut size = 0_u64;
    for Entry { path, what } in entries {
        if path.contains('\0') || path.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return Err("a path that leaves the folder");
        }
        if path.rsplit_once('/').is_some_and(|(folder, _)| !folders.contains(folder)) {
            return Err("something in a folder that isn't listed");
        }
        if !seen.insert(path.as_str()) {
            return Err("the same path twice");
        }
        match what {
            What::Folder { .. } => {
                folders.insert(path.as_str());
            }
            What::File { size: more, .. } => {
                size = size.checked_add(*more).filter(|size| *size <= most).ok_or("more bytes than declared")?;
            }
            What::Link { to } if !stays_inside(path, to) => return Err("a link that leaves the folder"),
            What::Link { .. } => {}
        }
    }
    Ok(())
}

fn wrong(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// A folder as it arrives: made inside `root`, which is new and the upload's own.
pub struct Unpacker {
    root: PathBuf,
    /// The bytes the upload declared, the list's included.
    size: u64,
    /// The list as it arrives; taken once it's whole.
    head: Option<Vec<u8>>,
    files: VecDeque<(PathBuf, u64, u32)>,
    /// The file being written, how much of it is still to come, and its mode.
    writing: Option<(File, u64, u32)>,
    links: Vec<(PathBuf, String)>,
    /// The folders' modes, set at the end: one nobody may write in couldn't be filled.
    modes: Vec<(PathBuf, u32)>,
}

impl Unpacker {
    /// Makes `root`, which mustn't be there yet. Blocks.
    pub fn new(root: PathBuf, size: u64) -> io::Result<Self> {
        fs::create_dir(&root)?;
        Ok(Self {
            root,
            size,
            head: Some(Vec::new()),
            files: VecDeque::new(),
            writing: None,
            links: Vec::new(),
            modes: Vec::new(),
        })
    }

    /// Takes the next bytes. Blocks.
    pub fn take(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        if let Some(head) = &mut self.head {
            head.extend_from_slice(bytes);
            let Some(length) = head.first_chunk::<8>().map(|length| u64::from_be_bytes(*length)) else {
                return Ok(());
            };
            let most = self.size.checked_sub(8).ok_or_else(|| wrong("no list"))?;
            if length > MOST_LIST.min(most) {
                return Err(wrong("a list longer than the upload"));
            }
            let end = 8 + usize::try_from(length).map_err(io::Error::other)?;
            if head.len() < end {
                return Ok(());
            }
            let head = self.head.take().unwrap_or_default();
            let entries: Vec<Entry> = serde_json::from_slice(&head[8..end]).map_err(io::Error::other)?;
            check(&entries, most - length).map_err(wrong)?;
            self.make(entries)?;
            return self.take(&head[end..]);
        }
        loop {
            if self.writing.as_ref().is_none_or(|(_, left, _)| *left == 0) && !self.next_file()? {
                return if bytes.is_empty() { Ok(()) } else { Err(wrong("more bytes than listed")) };
            }
            let Some((file, left, _)) = &mut self.writing else { return Ok(()) };
            if *left == 0 {
                continue;
            }
            if bytes.is_empty() {
                return Ok(());
            }
            let now = usize::try_from(*left).unwrap_or(usize::MAX).min(bytes.len());
            file.write_all(&bytes[..now])?;
            *left -= now as u64;
            bytes = &bytes[now..];
        }
    }

    /// Makes the list's folders, and keeps its files and links for when their turn comes.
    fn make(&mut self, entries: Vec<Entry>) -> io::Result<()> {
        for Entry { path, what } in entries {
            let path = self.root.join(path);
            match what {
                What::Folder { mode } => {
                    fs::create_dir(&path)?;
                    self.modes.push((path, mode));
                }
                What::File { size, mode } => self.files.push_back((path, size, mode)),
                What::Link { to } => self.links.push((path, to)),
            }
        }
        Ok(())
    }

    /// Ends the file being written and starts the next; `false` when there's none.
    fn next_file(&mut self) -> io::Result<bool> {
        if let Some((file, _, mode)) = self.writing.take() {
            // Yours to read and write whatever it was, so it can be removed again.
            file.set_permissions(fs::Permissions::from_mode(mode & 0o777 | 0o600))?;
        }
        let Some((path, size, mode)) = self.files.pop_front() else { return Ok(false) };
        let file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        self.writing = Some((file, size, mode));
        Ok(true)
    }

    /// Makes the links once every byte has come and been checked. Blocks.
    pub fn finish(mut self) -> io::Result<()> {
        // Empty files at the end have no bytes to start them.
        self.take(&[])?;
        if self.head.is_some() || self.writing.is_some() || !self.files.is_empty() {
            return Err(wrong("fewer bytes than listed"));
        }
        for (path, to) in &self.links {
            std::os::unix::fs::symlink(to, path)?;
        }
        for (path, mode) in self.modes.iter().rev() {
            fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o777 | 0o700))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, size: u64) -> Entry {
        Entry { path: path.into(), what: What::File { size, mode: 0o644 } }
    }

    fn folder(path: &str) -> Entry {
        Entry { path: path.into(), what: What::Folder { mode: 0o755 } }
    }

    fn link(path: &str, to: &str) -> Entry {
        Entry { path: path.into(), what: What::Link { to: to.into() } }
    }

    /// Unpacks `entries` and `bytes` a few bytes at a time into `place/acme`.
    fn unpack(place: &Path, entries: &[Entry], bytes: &[u8]) -> io::Result<PathBuf> {
        let mut sent = head(entries);
        sent.extend_from_slice(bytes);
        let root = place.join("acme");
        let mut unpacker = Unpacker::new(root.clone(), sent.len() as u64)?;
        for piece in sent.chunks(7) {
            unpacker.take(piece)?;
        }
        unpacker.finish()?;
        Ok(root)
    }

    #[test]
    fn a_folder_arrives_as_it_was() {
        let place = tempfile::tempdir().expect("a folder");
        let from = place.path().join("from");
        fs::create_dir_all(from.join("Rapport é 2026/empty")).expect("folders");
        fs::create_dir_all(from.join(".git")).expect("folders");
        fs::write(from.join("Rapport é 2026/plan one.csv"), "a,b\n1,2\n").expect("a file");
        fs::write(from.join(".git/HEAD"), "ref: main").expect("a file");
        fs::write(from.join("nothing"), "").expect("a file");
        fs::write(from.join("run.sh"), "#!/bin/sh\n").expect("a file");
        fs::set_permissions(from.join("run.sh"), fs::Permissions::from_mode(0o755)).expect("made to run");
        fs::write(from.join("secret"), "x").expect("a file");
        fs::set_permissions(from.join("secret"), fs::Permissions::from_mode(0o600)).expect("kept private");
        fs::set_permissions(from.join(".git"), fs::Permissions::from_mode(0o500)).expect("kept from writing");
        std::os::unix::fs::symlink("../run.sh", from.join(".git-run")).expect("a link out");
        std::os::unix::fs::symlink("../run.sh", from.join("Rapport é 2026/run")).expect("a link in");
        std::os::unix::fs::symlink("/etc/hosts", from.join("hosts")).expect("a link out");

        let listed = list(&from).expect("listed");
        assert_eq!(listed.left_out, [".git-run", "hosts"]);
        let mut bytes = Vec::new();
        for entry in &listed.entries {
            if matches!(entry.what, What::File { .. }) {
                bytes.extend(fs::read(from.join(&entry.path)).expect("read"));
            }
        }
        assert_eq!(listed.size, bytes.len() as u64);
        let to = unpack(place.path(), &listed.entries, &bytes).expect("unpacked");
        assert_eq!(list(&to).expect("listed").entries.len(), listed.entries.len());
        assert_eq!(fs::read_to_string(to.join("Rapport é 2026/plan one.csv")).expect("there"), "a,b\n1,2\n");
        assert_eq!(fs::read(to.join("nothing")).expect("there"), b"");
        assert!(to.join("Rapport é 2026/empty").is_dir());
        assert_eq!(fs::read_link(to.join("Rapport é 2026/run")).expect("a link"), Path::new("../run.sh"));
        let mode = |path: &str| fs::metadata(to.join(path)).expect("there").permissions().mode() & 0o777;
        assert_eq!((mode("run.sh"), mode("secret"), mode(".git")), (0o755, 0o600, 0o700));
        fs::set_permissions(from.join(".git"), fs::Permissions::from_mode(0o700)).expect("removable");
    }

    #[test]
    fn hostile_lists_make_nothing() {
        let outside = "nothing is written";
        for entries in [
            vec![file("/tmp/evil", 1)],
            vec![file("../evil", 1)],
            vec![folder("a"), file("a/../../evil", 1)],
            vec![file("a//evil", 1)],
            vec![file("./evil", 1)],
            vec![file("", 1)],
            vec![file("a\0b", 1)],
            vec![file("missing/evil", 1)],
            vec![link("a", "/tmp"), file("a/evil", 1)],
            vec![link("a", "b"), file("a/evil", 1)],
            vec![link("a", "/etc/hosts")],
            vec![link("a", "..")],
            vec![folder("a"), link("a/b", "../../evil")],
            vec![folder("d"), link("d/x", "../t"), folder("t"), link("y", "d/x/../../evil")],
            vec![file("twice", 1), file("twice", 1)],
            vec![file("big", u64::MAX), file("more", 2)],
            vec![file("big", 2)],
        ] {
            let place = tempfile::tempdir().expect("a folder");
            assert!(unpack(place.path(), &entries, b"x").is_err(), "{entries:?}");
            assert_eq!(fs::read_dir(place.path()).expect("there").count(), 1, "{outside}: {entries:?}");
            assert_eq!(fs::read_dir(place.path().join("acme")).expect("there").count(), 0, "{outside}: {entries:?}");
        }
    }

    #[test]
    fn names_that_only_differ_in_case_never_write_through_a_link() {
        let place = tempfile::tempdir().expect("a folder");
        let entries = [link("Sub", "elsewhere"), folder("elsewhere"), folder("sub"), file("sub/a", 1)];
        // On a disk that tells them apart both are made; on the usual one the link is refused, last.
        let made = unpack(place.path(), &entries, b"x");
        assert!(!place.path().join("acme/elsewhere/a").exists(), "{made:?}");
    }

    #[test]
    fn nothing_there_is_overwritten() {
        let place = tempfile::tempdir().expect("a folder");
        fs::create_dir(place.path().join("acme")).expect("there already");
        assert!(unpack(place.path(), &[file("a", 1)], b"x").is_err());
    }

    #[test]
    fn a_folder_cut_short_or_with_more_is_refused() {
        for bytes in [&b"ab"[..], b"abcd"] {
            let place = tempfile::tempdir().expect("a folder");
            let mut sent = head(&[file("a", 3)]);
            sent.extend_from_slice(bytes);
            // Declared with room to spare, so only the list says how much should come.
            let mut unpacker = Unpacker::new(place.path().join("acme"), 1_000).expect("made");
            assert!(unpacker.take(&sent).and_then(|()| unpacker.finish()).is_err());
        }
        let place = tempfile::tempdir().expect("a folder");
        let mut unpacker = Unpacker::new(place.path().join("acme"), 1_000).expect("made");
        assert!(unpacker.take(&u64::MAX.to_be_bytes()).is_err(), "a length past the upload");
        assert!(unpack(&place.path().join("missing"), &[], b"").is_err());
    }

    #[test]
    fn links_stay_inside() {
        for (path, to, inside) in [
            ("a", "b", true),
            ("a", "./b/c", true),
            ("Versions/Current", "A", true),
            ("x/y/z", "../../b", true),
            ("x/y/z", "../../../b", false),
            ("a", "b/..", false),
            ("a", "", false),
            ("a", "/b", false),
        ] {
            assert_eq!(stays_inside(path, to), inside, "{path} -> {to}");
        }
    }
}
