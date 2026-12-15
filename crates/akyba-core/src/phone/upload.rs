//! Files a phone sends to a pane: checked, written under their own name into a folder of their own
//! in Akyba's cache (`~/Library/Caches/Akyba/uploads/<pane>/`), out of the project, and handed to
//! the agent by pasting their absolute paths: a photo's, which Claude Code and Codex both attach as
//! an image, and any other file's, as text the agent reads.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// The largest photo a phone may send.
pub const MOST_IMAGE: u64 = 30 * 1024 * 1024;
/// The largest video.
pub const MOST_VIDEO: u64 = 500 * 1024 * 1024;
/// The largest of any other file (a PDF, a spreadsheet, an archive).
pub const MOST_FILE: u64 = 100 * 1024 * 1024;
/// The most a linked Mac sends at once, files and folders together.
pub const MOST_EXACT: u64 = 1_000_000_000;
/// What an upload leaves free on the disk it goes to.
const LEAVE_FREE: u64 = 500_000_000;
/// Uploads older than this are removed when a new one starts.
pub const KEEP_SECONDS: u64 = 7 * 24 * 60 * 60;
/// Where uploads went in a worktree before they moved to Akyba's cache: removed when found.
pub const OLD_FOLDER: &str = ".akyba/uploads";

/// What an upload is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A photo an agent can attach.
    Image,
    Video,
    /// Anything else, which the agent reads from its path.
    File,
    /// A folder with everything in it (`folder`), from a linked Mac.
    Folder,
}

/// What the Mac does with an upload once it's there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Insert {
    /// Pastes the absolute path, which the agent attaches (a photo, or a video's frames).
    Attach,
    /// Pastes its absolute path, as text.
    Path,
    /// Leaves it in the folder until a message names it (`paste`'s `uploads`).
    None,
}

/// Why an upload was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    TooBig(Kind),
    /// More than a linked Mac may send at once.
    TooMuch,
    /// The disk here hasn't the room.
    NoRoom,
    Damaged,
}

impl Refused {
    pub fn message(self) -> &'static str {
        match self {
            Refused::TooBig(Kind::Video) => "That's too big to send: videos up to 500 MB.",
            Refused::TooBig(_) => "That's too big to send: files up to 100 MB.",
            Refused::TooMuch => "That's too big to send: up to 1 GB at once.",
            Refused::NoRoom => "There's no room for it on that Mac's disk.",
            Refused::Damaged => "That didn't arrive whole. Try again.",
        }
    }
}

/// Photo types an agent attaches (HEIC, HEIF, AVIF and TIFF once made a JPEG); other pictures, an
/// SVG say, are files it reads.
const ATTACHABLE: [&str; 9] = [
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/heic",
    "image/heif",
    "image/avif",
    "image/tiff",
    "image/jpg",
];

/// What a declared upload is, if it may come: anything up to its kind's size. A picture too big to
/// attach goes as a file, which the agent can still open.
pub fn check(mime: &str, size: u64) -> Result<Kind, Refused> {
    let mime = mime.trim().to_ascii_lowercase();
    let kind = if ATTACHABLE.contains(&mime.as_str()) && size <= MOST_IMAGE {
        Kind::Image
    } else if mime.starts_with("video/") {
        Kind::Video
    } else {
        Kind::File
    };
    let most = match kind {
        Kind::Image => MOST_IMAGE,
        Kind::Video => MOST_VIDEO,
        Kind::File | Kind::Folder => MOST_FILE,
    };
    if size == 0 || size > most {
        return Err(Refused::TooBig(kind));
    }
    Ok(kind)
}

/// What an upload sent as it is (`Upload::exact`) is, if it may come: a file of any type, an empty
/// one too, or a folder.
pub fn check_exact(mime: &str, size: u64) -> Result<Kind, Refused> {
    if size > MOST_EXACT {
        return Err(Refused::TooMuch);
    }
    Ok(if mime == super::folder::MIME { Kind::Folder } else { Kind::File })
}

/// Whether `size` bytes fit on a disk with `free` left, and leave it some.
pub fn fits(size: u64, free: u64) -> bool {
    size.saturating_add(LEAVE_FREE) <= free
}

/// What's done by default: photos attached, other files' paths pasted.
pub fn default_insert(kind: Kind) -> Insert {
    if kind == Kind::Image { Insert::Attach } else { Insert::Path }
}

/// A phone's file name kept as it was, only made safe for a path: its last part, without control
/// characters, `:` or a leading dot, at most 120 characters with its extension kept.
pub fn real_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|character| if character.is_control() || character == ':' { '-' } else { character })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches(['.', ' ']).trim_end_matches(['.', ' ']);
    let characters: Vec<char> = trimmed.chars().collect();
    let short: String = if characters.len() > 120 {
        let extension = trimmed
            .rsplit_once('.')
            .map(|(_, extension)| extension.chars().count() + 1)
            .filter(|length| *length <= 16)
            .unwrap_or(0);
        characters[..120 - extension].iter().chain(&characters[characters.len() - extension..]).collect()
    } else {
        trimmed.to_owned()
    };
    if short.is_empty() { "upload".to_owned() } else { short }
}

/// The name of a file or folder sent as it is, kept whole: only what can't be in one path's name, or
/// would press a key when the path is pasted, is replaced.
pub fn exact_name(name: &str) -> String {
    let last = name.rsplit('/').next().unwrap_or_default();
    let kept: String = last.chars().map(|character| if character.is_control() { '-' } else { character }).collect();
    if matches!(kept.as_str(), "" | "." | "..") { "upload".to_owned() } else { kept }
}

/// A phone's file name made safe (`real_name`), with the extension its type has when it came
/// without one: a picture or a file named only "image" still opens as what it is, and an agent
/// attaches a photo by its extension.
pub fn named(name: &str, mime: &str) -> String {
    let safe = real_name(name);
    if safe.rsplit_once('.').is_some_and(|(stem, extension)| !stem.is_empty() && !extension.is_empty()) {
        return safe;
    }
    let extension = match mime.trim().to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/heic" => "heic",
        "image/heif" => "heif",
        "image/avif" => "avif",
        "image/tiff" => "tiff",
        "application/pdf" => "pdf",
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "text/plain" => "txt",
        _ => return safe,
    };
    format!("{safe}.{extension}")
}

/// The folder a pane's uploads share in the cache, so they go when the pane closes: its id, made
/// safe for a path.
pub fn pane_folder(pane: &str) -> String {
    clean_name(pane)
}

/// The folder an upload gets of its own, so it keeps its name: when it came (`yyyymmdd-hhmmss`,
/// the Mac's clock) and the upload's id.
pub fn folder_name(unix: u64, upload: &str) -> String {
    file_name(unix, upload)
}

/// A phone's file name made safe for a path: its last part, letters, digits, `.`, `-` and `_`
/// only, no leading dot, at most 80 characters.
pub fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String =
        last.chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') { character } else { '-' }
            })
            .collect();
    let trimmed = cleaned.trim_start_matches(['.', '-']);
    let short: String = trimmed.chars().rev().take(80).collect::<Vec<_>>().into_iter().rev().collect();
    if short.is_empty() || short.chars().all(|character| character == '.') { "upload".to_owned() } else { short }
}

/// The upload's file name: when it came (`yyyymmdd-hhmmss`, the Mac's clock) and its clean name.
pub fn file_name(unix: u64, name: &str) -> String {
    let days = unix / 86_400;
    let seconds = unix % 86_400;
    let (year, month, day) = civil(days);
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}-{}", clean_name(name))
}

/// The UTC calendar date `days` after 1970-01-01 (Howard Hinnant's days-to-civil).
fn civil(days: u64) -> (u64, u64, u64) {
    let shifted = days + 719_468;
    let era = shifted / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// Whether a photo has to become a JPEG first: Codex attaches PNG, JPEG, GIF and WebP only.
pub fn needs_jpeg(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["heic", "heif", "avif", "tif", "tiff"].iter().any(|extension| lower.rsplit('.').next() == Some(extension))
}

/// A path as pasted: quoted when it holds a space or a quote, as a dropped file is, so both agents
/// read it as one path.
pub fn pasted_path(path: &str) -> String {
    if path.chars().any(|character| character.is_whitespace() || matches!(character, '\'' | '"' | '\\')) {
        format!("'{}'", path.replace('\'', "'\\''"))
    } else {
        path.to_owned()
    }
}

/// What's pasted into the pane for an upload, one paste each: an agent attaches a pasted path
/// only when it's the whole paste. `attach` are absolute paths to images (the photo, or a video's
/// frames); `path` is the upload's own absolute path.
pub fn pastes(kind: Kind, insert: Insert, path: &str, attach: &[String]) -> Vec<String> {
    let mut pastes = Vec::new();
    match (kind, insert) {
        (_, Insert::None) => {}
        (Kind::File | Kind::Folder, _) => pastes.push(format!("{} ", pasted_path(path))),
        (Kind::Image, Insert::Attach) => pastes.extend(attach.iter().map(|path| pasted_path(path))),
        (Kind::Image, Insert::Path) => pastes.push(pasted_path(path)),
        (Kind::Video, _) => {
            pastes.push(format!("{} ", pasted_path(path)));
            pastes.extend(attach.iter().map(|path| pasted_path(path)));
        }
    }
    pastes
}

/// An upload as it arrives: what's been written, and its checksum so far.
pub struct Progress {
    size: u64,
    written: u64,
    hash: Sha256,
}

impl Progress {
    pub fn new(size: u64) -> Self {
        Self { size, written: 0, hash: Sha256::new() }
    }

    /// Takes the next chunk, refused when it goes past the declared size.
    pub fn take(&mut self, chunk: &[u8]) -> Result<(), Refused> {
        let written = self.written + chunk.len() as u64;
        if written > self.size {
            return Err(Refused::Damaged);
        }
        self.written = written;
        self.hash.update(chunk);
        Ok(())
    }

    /// Whether everything arrived and matches the phone's checksum (hex; any case).
    pub fn finish(self, sha256: &str) -> Result<(), Refused> {
        let mut hex = String::with_capacity(64);
        for byte in self.hash.finalize() {
            let _ = write!(hex, "{byte:02x}");
        }
        if self.written == self.size && hex.eq_ignore_ascii_case(sha256.trim()) {
            Ok(())
        } else {
            Err(Refused::Damaged)
        }
    }
}

/// When to take a video's `count` frames, evenly through `duration` seconds.
pub fn frame_times(duration: f64, count: usize) -> Vec<f64> {
    if !duration.is_finite() || duration <= 0.0 || count == 0 {
        return Vec::new();
    }
    #[allow(clippy::cast_precision_loss, reason = "a handful of frames")]
    (0..count).map(|index| duration * (index as f64 + 0.5) / count as f64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anything_within_its_size_comes() {
        assert_eq!(check("image/heic", 1_000), Ok(Kind::Image));
        assert_eq!(check("video/mp4", 200 * 1024 * 1024), Ok(Kind::Video));
        assert_eq!(check("image/png", 31 * 1024 * 1024), Ok(Kind::File));
        assert_eq!(check("image/svg+xml", 10), Ok(Kind::File));
        assert_eq!(check("video/mp4", 0), Err(Refused::TooBig(Kind::Video)));
        assert_eq!(check("application/zip", 10), Ok(Kind::File));
        assert_eq!(check("application/pdf", 101 * 1024 * 1024), Err(Refused::TooBig(Kind::File)));
        assert_eq!(Refused::TooBig(Kind::File).message(), "That's too big to send: files up to 100 MB.");
        assert_eq!((default_insert(Kind::Image), default_insert(Kind::Video)), (Insert::Attach, Insert::Path));
    }

    #[test]
    fn a_linked_macs_things_come_as_they_are() {
        assert_eq!(check_exact("application/octet-stream", 0), Ok(Kind::File));
        assert_eq!(check_exact(crate::phone::folder::MIME, 10), Ok(Kind::Folder));
        assert_eq!(check_exact("image/heic", MOST_EXACT), Ok(Kind::File), "never changed on the way");
        assert_eq!(check_exact("video/mp4", MOST_EXACT + 1), Err(Refused::TooMuch));
        assert!(fits(1_000, 600_000_000) && !fits(200_000_000, 600_000_000) && !fits(u64::MAX, 1));
        assert_eq!(exact_name(".env"), ".env");
        assert_eq!(exact_name("Účty: říjen .numbers"), "Účty: říjen .numbers");
        assert_eq!(exact_name("a\rb\n.csv"), "a-b-.csv");
        assert_eq!(exact_name("../../.ssh/config"), "config");
        assert_eq!(exact_name("/tmp/.."), "upload");
        let path = "/c/u1/Notes.pages";
        assert_eq!(pastes(Kind::Folder, Insert::Path, path, &[]), [format!("{path} ")]);
    }

    #[test]
    fn names_are_made_safe() {
        assert_eq!(clean_name("IMG_0042.HEIC"), "IMG_0042.HEIC");
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name("..\\x\\Screen Shot 1.png"), "Screen-Shot-1.png");
        assert_eq!(clean_name(".."), "upload");
        assert_eq!(clean_name(".env"), "env");
        assert_eq!(clean_name("a; rm -rf ~.jpg"), "a--rm--rf--.jpg");
        assert_eq!(file_name(1_765_533_600, "IMG_1.jpg"), "20251212-100000-IMG_1.jpg");
        assert_eq!(folder_name(1_765_533_600, "u1"), "20251212-100000-u1");
    }

    #[test]
    fn real_names_are_kept() {
        assert_eq!(real_name("Quarterly report (final).pdf"), "Quarterly report (final).pdf");
        assert_eq!(real_name("Résumé.docx"), "Résumé.docx");
        assert_eq!(real_name("../../etc/passwd"), "passwd");
        assert_eq!(real_name(".env"), "env");
        assert_eq!(real_name(".."), "upload");
        assert_eq!(real_name("a:b\nc.csv"), "a-b-c.csv");
        let long = format!("{}.xlsx", "a".repeat(200));
        assert_eq!(real_name(&long), format!("{}.xlsx", "a".repeat(115)));
    }

    #[test]
    fn a_name_without_an_extension_gets_its_types() {
        assert_eq!(named("image", "image/png"), "image.png");
        assert_eq!(named("Screenshot", "IMAGE/JPEG"), "Screenshot.jpg");
        assert_eq!(named("IMG_1.HEIC", "image/heic"), "IMG_1.HEIC");
        assert_eq!(named("Report.pdf", "image/png"), "Report.pdf", "its own extension is kept");
        assert_eq!(named("notes", "application/x-unknown"), "notes");
        assert_eq!(named(".png", "image/png"), "png.png");
    }

    #[test]
    fn a_panes_uploads_share_a_folder_named_for_it() {
        assert_eq!(pane_folder("4294967297-2"), "4294967297-2");
        assert_eq!(pane_folder("../x"), "x");
    }

    #[test]
    fn pastes_are_one_path_each() {
        assert_eq!(pasted_path("/code/acme web/a.jpg"), "'/code/acme web/a.jpg'");
        assert_eq!(pasted_path("/code/it's/a.jpg"), "'/code/it'\\''s/a.jpg'");
        let cache = "/Users/sam/Library/Caches/Akyba/uploads/1-2/u1";
        let photo = [format!("{cache}/p.jpg")];
        assert_eq!(pastes(Kind::Image, Insert::Attach, &photo[0], &photo), [photo[0].clone()]);
        assert_eq!(pastes(Kind::Image, Insert::Path, &photo[0], &photo), [photo[0].clone()]);
        assert_eq!(pastes(Kind::Image, Insert::None, &photo[0], &photo), Vec::<String>::new());
        let frames = ["/f/1.jpg".to_owned(), "/f/2.jpg".to_owned()];
        assert_eq!(
            pastes(Kind::Video, Insert::Path, &format!("{cache}/v.mp4"), &frames),
            [format!("{cache}/v.mp4 "), "/f/1.jpg".to_owned(), "/f/2.jpg".to_owned()]
        );
        assert!(needs_jpeg("IMG_1.HEIC") && !needs_jpeg("IMG_1.jpg"));
        assert_eq!(
            pastes(Kind::File, Insert::Path, &format!("{cache}/Q3 plan.pdf"), &[]),
            [format!("'{cache}/Q3 plan.pdf' ")]
        );
    }

    #[test]
    fn an_upload_is_whole_only_with_its_size_and_checksum() {
        let mut progress = Progress::new(5);
        progress.take(b"he").expect("within the size");
        progress.take(b"llo").expect("within the size");
        assert_eq!(progress.finish("2CF24DBA5FB0A30E26E83B2AC5B9E29E1B161E5C1FA7425E73043362938B9824"), Ok(()));
        let mut short = Progress::new(6);
        short.take(b"hello").expect("within the size");
        assert_eq!(
            short.finish("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"),
            Err(Refused::Damaged)
        );
        assert_eq!(Progress::new(2).take(b"abc"), Err(Refused::Damaged));
    }

    #[test]
    fn frames_spread_through_the_video() {
        assert_eq!(frame_times(8.0, 4), [1.0, 3.0, 5.0, 7.0]);
        assert_eq!(frame_times(0.0, 4), Vec::<f64>::new());
    }
}
