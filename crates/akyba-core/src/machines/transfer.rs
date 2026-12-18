//! Files and folders dropped or pasted on a linked Mac's pane, on their way there: what may go, read
//! piece by piece as they're sent, how much may be on its way at once so typing stays quick, and
//! what's pasted once they're there. They go as a phone's uploads do (`phone::upload`).

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sha2::{Digest as _, Sha256};

use crate::phone::folder::{self, Unlisted};
use crate::phone::stats::bytes;
use crate::phone::upload;

/// How much is read and sent at a time.
pub const PIECE: usize = 64 * 1024;
/// How long an agent takes to attach a pasted picture, before anything more is pasted.
const PICTURE_SETTLES: Duration = Duration::from_millis(1200);
/// How long any other paste takes to land.
const PASTE_SETTLES: Duration = Duration::from_millis(200);

/// Something dropped or pasted on a terminal whose program runs on another Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Handed {
    /// A file or folder on this Mac.
    Path(PathBuf),
    /// A picture copied to the clipboard, which no file holds.
    Picture { name: String, bytes: Arc<Vec<u8>> },
}

/// The Mac they go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct There {
    pub name: String,
    /// Whether its Akyba takes things exactly as they are (`Upload::exact`), folders with them.
    pub exact: bool,
    /// What its disk has free, when it said.
    pub free: Option<u64>,
}

/// One thing ready to send.
#[derive(Debug)]
pub struct Item {
    pub name: String,
    pub mime: &'static str,
    /// The bytes to send.
    pub size: u64,
    /// The links in it left out, which point outside it.
    pub left_out: usize,
    parts: VecDeque<Part>,
}

#[derive(Debug)]
enum Part {
    Bytes(Arc<Vec<u8>>),
    File(PathBuf, u64),
}

/// What's sent, in a few words: its name, or how many things.
pub fn what(handed: &[Handed]) -> String {
    match handed {
        [one] => name_of(one),
        several => format!("{} items", several.len()),
    }
}

fn name_of(handed: &Handed) -> String {
    match handed {
        Handed::Path(path) => {
            path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
        }
        Handed::Picture { name, .. } => name.clone(),
    }
}

/// Looks at everything before any of it is sent: all of it can go to `there`, or the sentence that
/// says why not. Blocks: a folder is listed.
pub fn prepare(handed: &[Handed], there: &There) -> Result<Vec<Item>, String> {
    let items = handed.iter().map(|one| item(one, there)).collect::<Result<Vec<_>, _>>()?;
    let size: u64 = items.iter().map(|item| item.size).sum();
    if there.exact && size > upload::MOST_EXACT {
        let most = bytes(upload::MOST_EXACT);
        let subject = if let [one] = handed { format!("{} is", name_of(one)) } else { "These are".to_owned() };
        return Err(format!("{subject} {}. Up to {most} can be sent at once.", bytes(size)));
    }
    if let Some(free) = there.free.filter(|free| !upload::fits(size, *free)) {
        return Err(format!(
            "There's no room for {} ({}) on {}, which has {} free.",
            what(handed),
            bytes(size),
            there.name,
            bytes(free)
        ));
    }
    Ok(items)
}

fn item(handed: &Handed, there: &There) -> Result<Item, String> {
    let name = name_of(handed);
    let unreadable = |name: &str| format!("{name} can't be read, so nothing was sent.");
    let (size, part) = match handed {
        Handed::Picture { bytes, .. } => (bytes.len() as u64, Part::Bytes(Arc::clone(bytes))),
        Handed::Path(path) => {
            let about = std::fs::metadata(path).map_err(|_| unreadable(&name))?;
            if about.is_dir() {
                return folder_item(name, path, there);
            }
            if !about.is_file() {
                return Err(format!("{name} isn't a file or a folder, so it can't be sent."));
            }
            // Found out now rather than half way.
            File::open(path).map_err(|_| unreadable(&name))?;
            (about.len(), Part::File(path.clone(), about.len()))
        }
    };
    if !there.exact && size == 0 {
        return Err(format!("Update Akyba on {} to send an empty file.", there.name));
    }
    if !there.exact && size > upload::MOST_FILE {
        return Err(format!("{name} is {}. Update Akyba on {} to send files this big.", bytes(size), there.name));
    }
    // Never called a picture or a video: those are changed on their way in for a phone.
    Ok(Item { name, mime: "application/octet-stream", size, left_out: 0, parts: VecDeque::from([part]) })
}

fn folder_item(name: String, path: &Path, there: &There) -> Result<Item, String> {
    if !there.exact {
        return Err(format!("Update Akyba on {} to send folders.", there.name));
    }
    let inside = |item: &Path| item.strip_prefix(path).unwrap_or(item).display().to_string();
    let listed = folder::list(path).map_err(|why| match why {
        Unlisted::TooMany => format!("{name} holds more than 100,000 items. Send a zip of it instead."),
        Unlisted::Unreadable(item) if item == path => format!("{name} can't be read, so nothing was sent."),
        Unlisted::Unreadable(item) => format!("{} in {name} can't be read, so nothing was sent.", inside(&item)),
        Unlisted::Strange(item) => format!("{} in {name} can't be sent, so nothing was.", inside(&item)),
    })?;
    let head = folder::head(&listed.entries);
    let size = listed.size + head.len() as u64;
    let mut parts = VecDeque::from([Part::Bytes(Arc::new(head))]);
    parts.extend(listed.entries.into_iter().filter_map(|entry| match entry.what {
        folder::What::File { size, .. } => Some(Part::File(path.join(entry.path), size)),
        _ => None,
    }));
    Ok(Item { name, mime: folder::MIME, size, left_out: listed.left_out.len(), parts })
}

/// Says that links were left out, when some were.
pub fn left_out(items: &[Item]) -> Option<String> {
    let count: usize = items.iter().map(|item| item.left_out).sum();
    let from = match items {
        [one] => one.name.clone(),
        _ => "their folder".to_owned(),
    };
    match count {
        0 => None,
        1 => Some(format!("Sent without 1 link, which points outside {from}.")),
        count => Some(format!("Sent without {count} links, which point outside {from}.")),
    }
}

/// An item's bytes, read as they're sent.
pub struct Reader {
    parts: VecDeque<Part>,
    /// The file being read, what's still to come of it, and its name.
    open: Option<(File, u64, String)>,
    hash: Sha256,
}

impl Reader {
    pub fn new(item: Item) -> Self {
        Self { parts: item.parts, open: None, hash: Sha256::new() }
    }

    /// The next piece, put together from as many small files as fit; none at the end. A file that
    /// changed since it was looked at ends it, in words. Blocks.
    pub fn next_piece(&mut self) -> Result<Option<Vec<u8>>, String> {
        let mut piece = Vec::with_capacity(PIECE);
        while piece.len() < PIECE {
            if let Some((file, left, name)) = &mut self.open {
                let changed = |_| format!("{name} changed while it was being sent. Nothing was pasted.");
                let space = (PIECE - piece.len()) as u64;
                // One more byte than there was, at the end, finds a file that grew.
                let asked = if *left == 0 { 1 } else { space.min(*left) };
                let read = file.take(asked).read_to_end(&mut piece).map_err(|error| changed(error.to_string()))?;
                if (*left == 0) != (read == 0) {
                    return Err(changed(String::new()));
                }
                *left -= read as u64;
                if read == 0 {
                    self.open = None;
                }
                continue;
            }
            match self.parts.pop_front() {
                None => break,
                Some(Part::Bytes(bytes)) if bytes.len() <= PIECE - piece.len() => piece.extend_from_slice(&bytes),
                Some(Part::Bytes(bytes)) => {
                    let now = PIECE - piece.len();
                    piece.extend_from_slice(&bytes[..now]);
                    self.parts.push_front(Part::Bytes(Arc::new(bytes[now..].to_vec())));
                }
                Some(Part::File(path, size)) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let file =
                        File::open(&path).map_err(|_| format!("{name} can't be read any more. Nothing was pasted."))?;
                    self.open = Some((file, size, name));
                }
            }
        }
        self.hash.update(&piece);
        Ok(Some(piece).filter(|piece| !piece.is_empty()))
    }

    /// The checksum of everything read, in hex.
    pub fn finish(self) -> String {
        let mut hex = String::with_capacity(64);
        for byte in self.hash.finalize() {
            let _ = write!(hex, "{byte:02x}");
        }
        hex
    }
}

/// How much may be on its way at once. The panes and the files share one link, and what's typed
/// waits behind what was sent before it: so as much as keeps the link busy, and less as soon as the
/// other Mac answers later than it can.
#[derive(Debug)]
pub struct Pace {
    most: usize,
    quickest: Duration,
}

/// How much later than its quickest an answer may come: less than a person notices while typing.
const LATE: Duration = Duration::from_millis(60);

impl Default for Pace {
    fn default() -> Self {
        Self { most: 2 * PIECE, quickest: Duration::MAX }
    }
}

impl Pace {
    /// Whether another piece may go with `on_its_way` bytes unanswered.
    pub fn allows(&self, on_its_way: usize) -> bool {
        on_its_way < self.most
    }

    /// An answer came, `after` the piece it's for was sent.
    pub fn answered(&mut self, after: Duration) {
        self.quickest = self.quickest.min(after);
        self.most = if after <= self.quickest + LATE {
            (self.most + PIECE).min(64 * PIECE)
        } else {
            (self.most - PIECE).max(PIECE)
        };
    }
}

/// Paths as Terminal.app types dropped files: each with the shell's special characters escaped, a
/// space between, and one after, ready to keep typing.
pub fn typed<P: AsRef<Path>>(paths: &[P]) -> String {
    let mut text = String::new();
    for path in paths {
        for c in path.as_ref().to_string_lossy().chars() {
            if !(c.is_alphanumeric() || "/._-+,:@%=~".contains(c)) {
                text.push('\\');
            }
            text.push(c);
        }
        text.push(' ');
    }
    text
}

/// What's pasted once everything is there, and how long to wait after each. An agent attaches a
/// picture only when its path is the whole paste, so it gets one for each; a shell gets one line.
pub fn pastes(paths: &[String], agent: bool) -> Vec<(String, Duration)> {
    if !agent {
        return vec![(typed(paths), PASTE_SETTLES)];
    }
    let picture = |path: &str| {
        let extension = path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
        ["png", "jpg", "jpeg", "gif", "webp"].contains(&extension.as_str())
    };
    paths.iter().map(|path| (typed(&[path]), if picture(path) { PICTURE_SETTLES } else { PASTE_SETTLES })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn studio(exact: bool) -> There {
        There { name: "Studio".into(), exact, free: None }
    }

    fn read(item: Item) -> (Vec<u8>, String) {
        let mut reader = Reader::new(item);
        let mut all = Vec::new();
        while let Some(piece) = reader.next_piece().expect("read") {
            assert!(piece.len() <= PIECE);
            all.extend(piece);
        }
        (all, reader.finish())
    }

    #[test]
    fn files_go_byte_for_byte_under_their_names() {
        let place = tempfile::tempdir().expect("a folder");
        let big: Vec<u8> = (0..PIECE * 2 + 17).map(|at| u8::try_from(at % 251).expect("small")).collect();
        let path = place.path().join("Tabulka é.xlsx");
        std::fs::write(&path, &big).expect("a file");
        let picture = Handed::Picture { name: "pasted.png".into(), bytes: Arc::new(big.clone()) };
        let mut items = prepare(&[Handed::Path(path), picture], &studio(false)).expect("they can go");
        assert_eq!((items[0].name.as_str(), items[1].name.as_str()), ("Tabulka é.xlsx", "pasted.png"));
        for item in items.drain(..) {
            let size = item.size;
            let (sent, hash) = read(item);
            assert_eq!((sent.len() as u64, &sent), (size, &big));
            let mut arrived = upload::Progress::new(size);
            arrived.take(&sent).expect("within the size");
            assert_eq!(arrived.finish(&hash), Ok(()));
        }
    }

    #[test]
    fn a_folder_is_packed_as_the_other_mac_unpacks_it() {
        let place = tempfile::tempdir().expect("a folder");
        let from = place.path().join("Notes.pages");
        std::fs::create_dir_all(from.join("a/empty")).expect("folders");
        std::fs::write(from.join("a/one"), vec![7; PIECE + 5]).expect("a file");
        std::fs::write(from.join("a/two"), "2").expect("a file");
        std::os::unix::fs::symlink("/etc/hosts", from.join("hosts")).expect("a link");
        let items = prepare(&[Handed::Path(from.clone())], &studio(true)).expect("it can go");
        assert_eq!(left_out(&items).as_deref(), Some("Sent without 1 link, which points outside Notes.pages."));
        let item = items.into_iter().next().expect("one");
        assert_eq!(item.mime, folder::MIME);
        let mut unpacker = folder::Unpacker::new(place.path().join("there"), item.size).expect("made");
        unpacker.take(&read(item).0).expect("taken");
        unpacker.finish().expect("whole");
        let listed = folder::list(&place.path().join("there")).expect("listed");
        let mut sent = folder::list(&from).expect("listed");
        sent.left_out.clear();
        assert_eq!(listed, sent);
    }

    #[test]
    fn says_why_something_cant_go_before_sending() {
        let place = tempfile::tempdir().expect("a folder");
        let (folder, empty, big) =
            (place.path().join("acme"), place.path().join("empty"), place.path().join("big.zip"));
        std::fs::create_dir(&folder).expect("a folder");
        std::fs::write(&empty, "").expect("a file");
        File::create(&big).and_then(|file| file.set_len(1_400_000_000)).expect("a file");
        let why = |path: &Path, there: &There| prepare(&[Handed::Path(path.to_owned())], there).expect_err("it can't");
        assert_eq!(why(&folder, &studio(false)), "Update Akyba on Studio to send folders.");
        assert_eq!(why(&empty, &studio(false)), "Update Akyba on Studio to send an empty file.");
        assert_eq!(why(&big, &studio(false)), "big.zip is 1.4 GB. Update Akyba on Studio to send files this big.");
        assert_eq!(why(&big, &studio(true)), "big.zip is 1.4 GB. Up to 1 GB can be sent at once.");
        let both = [Handed::Path(big.clone()), Handed::Path(empty.clone())];
        let many = prepare(&both, &studio(true)).expect_err("too much together");
        assert_eq!(many, "These are 1.4 GB. Up to 1 GB can be sent at once.");
        assert_eq!(why(&place.path().join("gone"), &studio(true)), "gone can't be read, so nothing was sent.");
        let full = There { free: Some(1_000_000), ..studio(true) };
        assert_eq!(why(&empty, &full), "There's no room for empty (0 B) on Studio, which has 1 MB free.");
        assert!(prepare(&[Handed::Path(folder), Handed::Path(empty)], &studio(true)).is_ok());
    }

    #[test]
    fn a_file_that_changes_on_its_way_stops_it() {
        let place = tempfile::tempdir().expect("a folder");
        let path = place.path().join("log.txt");
        for now in ["four five", "fo"] {
            std::fs::write(&path, "four").expect("a file");
            let item = prepare(&[Handed::Path(path.clone())], &studio(true)).expect("it can go").remove(0);
            std::fs::write(&path, now).expect("changed");
            assert_eq!(
                Reader::new(item).next_piece(),
                Err("log.txt changed while it was being sent. Nothing was pasted.".to_owned())
            );
        }
    }

    #[test]
    fn little_is_on_its_way_while_the_link_is_slow() {
        let mut pace = Pace::default();
        for _ in 0..100 {
            pace.answered(Duration::from_millis(5));
        }
        assert!(pace.allows(63 * PIECE) && !pace.allows(64 * PIECE), "a quick link is kept busy");
        for _ in 0..100 {
            pace.answered(Duration::from_millis(400));
        }
        assert!(pace.allows(0) && !pace.allows(PIECE), "a full one gets a piece at a time");
    }

    #[test]
    fn an_agent_gets_a_paste_for_each_and_a_shell_one_line() {
        let paths = ["/u/1/Shot é 1.png".to_owned(), "/u/2/plan.xlsx".to_owned()];
        let texts = |agent| pastes(&paths, agent).into_iter().map(|(text, _)| text).collect::<Vec<_>>();
        assert_eq!(texts(true), ["/u/1/Shot\\ é\\ 1.png ", "/u/2/plan.xlsx "]);
        assert_eq!(texts(false), ["/u/1/Shot\\ é\\ 1.png /u/2/plan.xlsx "]);
        assert!(pastes(&paths, true)[0].1 > pastes(&paths, true)[1].1, "a picture takes a moment to attach");
    }
}
