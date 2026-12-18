//! A file from a phone, or a file or folder from a linked Mac, into a pane: written in chunks off the main thread, under its own name, into
//! a folder of its own in Akyba's cache (`~/Library/Caches/Akyba/uploads/<pane>/`), never the
//! project, checked whole, made a JPEG when Codex couldn't attach it, and its absolute path pasted
//! into the pane, at once or with the message that names it (`Waiting`). A partial file is removed
//! however the upload stops; a pane's uploads go when it closes, and any after a week.

use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use akyba_core::phone::folder::Unpacker;
use akyba_core::phone::protocol::ToPhone;
use akyba_core::phone::upload::{self, Insert, Kind, Progress, Refused};
use akyba_phone::{ClientId, Server};
use gpui_kit::{App, AppContext as _, Task};

/// An upload that arrived and waits for the message that names it: what to paste for it, and its
/// folder, removed when it's taken off the message.
pub struct Waiting {
    pub pane: String,
    pub pastes: Vec<String>,
    /// Whether its pastes are pictures the agent attaches, which takes it a moment.
    pub pictures: bool,
    pub folder: PathBuf,
}

/// Arrived uploads waiting for their message, by upload id. Kept past a phone's reconnect: the
/// phone still shows them as chips.
pub type Waitings = Rc<RefCell<HashMap<String, Waiting>>>;

/// What a phone sends for an upload after declaring it.
pub enum Piece {
    Chunk(Vec<u8>),
    Done(String),
}

/// An upload under way; dropping it stops it and removes the partial file.
pub struct Upload {
    pieces: async_channel::Sender<Piece>,
    _task: Task<()>,
}

impl Upload {
    /// Passes the next piece on; `false` once the upload has stopped.
    pub fn give(&self, piece: Piece) -> bool {
        self.pieces.try_send(piece).is_ok()
    }
}

/// What a declared upload is for.
pub struct Declared {
    pub pane: String,
    pub upload: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub insert: Option<Insert>,
    /// From a linked Mac: kept as it is, name and bytes, and a folder when it says so.
    pub exact: bool,
}

/// A file or folder being written, removed when dropped unless kept.
struct Partial {
    path: PathBuf,
    folder: bool,
    keep: bool,
}

/// An upload's bytes on their way to the disk. It goes to the thread that writes and back, so
/// stopping half way removes what's there only once the write under way has ended.
struct Arriving {
    to: Writing,
    progress: Progress,
    partial: Partial,
}

enum Writing {
    File(std::fs::File),
    Folder(Unpacker),
}

impl Arriving {
    /// Writes the next bytes. Blocks.
    fn take(&mut self, bytes: &[u8]) -> Result<(), Refused> {
        self.progress.take(bytes)?;
        match &mut self.to {
            Writing::File(file) => file.write_all(bytes),
            Writing::Folder(folder) => folder.take(bytes),
        }
        .map_err(|_| Refused::Damaged)
    }

    /// Checks that everything came, and ends the file or folder. Blocks.
    fn finish(self, sha256: &str) -> Result<Partial, Refused> {
        self.progress.finish(sha256)?;
        if let Writing::Folder(folder) = self.to {
            folder.finish().map_err(|_| Refused::Damaged)?;
        }
        Ok(self.partial)
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        if self.folder {
            // It can hold a lot: removed off the main thread, wherever it was dropped.
            let path = self.path.clone();
            std::thread::spawn(move || {
                let _ = std::fs::remove_dir_all(&path);
                path.parent().map(std::fs::remove_dir)
            });
            return;
        }
        let _ = std::fs::remove_file(&self.path);
        // The upload's own folder goes too when nothing else is in it.
        if let Some(folder) = self.path.parent() {
            let _ = std::fs::remove_dir(folder);
        }
    }
}

fn send(server: &Server, client: ClientId, message: &ToPhone) {
    if let Ok(json) = serde_json::to_string(message) {
        server.send_text(client, json);
    }
}

/// Starts an upload: checks it, makes its file, says it's ready, then writes what comes.
pub fn start(server: Rc<Server>, client: ClientId, declared: Declared, waitings: Waitings, cx: &mut App) -> Upload {
    let (pieces, received) = async_channel::unbounded::<Piece>();
    let task = cx.spawn(async move |cx| {
        let upload = declared.upload.clone();
        let fail = |message: &str| {
            send(&server, client, &ToPhone::UploadFailed { upload: upload.clone(), message: message.to_owned() });
        };
        let checked = if declared.exact { upload::check_exact } else { upload::check };
        let kind = match checked(&declared.mime, declared.size) {
            Ok(kind) => kind,
            Err(refused) => return fail(refused.message()),
        };
        // The name keeps its extension, or gets its type's: an agent goes by it.
        let name = if declared.exact {
            upload::exact_name(&declared.name)
        } else {
            upload::named(&declared.name, &declared.mime)
        };
        let (pane, id, size) = (declared.pane.clone(), upload.clone(), declared.size);
        let room = cx.background_spawn(async move {
            akyba_core::phone::stats::free_space().is_none_or(|free| upload::fits(size, free))
        });
        if declared.exact && !room.await {
            return fail(Refused::NoRoom.message());
        }
        let made = cx.background_spawn(async move { prepare(&pane, &id, &name, kind, size) }).await;
        let Ok(arriving) = made else { return fail("The Mac couldn't make a place for it.") };
        send(&server, client, &ToPhone::UploadReady { upload: upload.clone() });
        let mut writing = Some(arriving);
        let sha256 = loop {
            match received.recv().await {
                Ok(Piece::Chunk(bytes)) => {
                    let mut arriving = writing.take().expect("the file is back after each chunk");
                    let written = cx.background_spawn(async move { arriving.take(&bytes).map(|()| arriving) }).await;
                    match written {
                        Ok(arriving) => writing = Some(arriving),
                        Err(refused) => return fail(refused.message()),
                    }
                }
                Ok(Piece::Done(sha256)) => break sha256,
                Err(_) => return,
            }
        };
        let arriving = writing.take().expect("the file is back after each chunk");
        let mut partial = match cx.background_spawn(async move { arriving.finish(&sha256) }).await {
            Ok(partial) => partial,
            Err(refused) => return fail(refused.message()),
        };
        let original = partial.path.clone();
        let path = crate::editor::lsp::login_path();
        let (ready, frames) = cx.background_spawn(async move { finished(kind, &original, &path) }).await;
        partial.keep = true;
        if ready != partial.path {
            partial.keep = false;
        }
        let path = ready.to_string_lossy().into_owned();
        let insert = declared.insert.unwrap_or_else(|| upload::default_insert(kind));
        let attach: Vec<String> = match kind {
            Kind::Image => vec![ready.to_string_lossy().into_owned()],
            Kind::Video => frames.iter().map(|frame| frame.to_string_lossy().into_owned()).collect(),
            Kind::File | Kind::Folder => Vec::new(),
        };
        if insert == Insert::None {
            // Kept for the message: what it would paste, as the phone would have it by default.
            let pastes = upload::pastes(kind, upload::default_insert(kind), &path, &attach);
            let folder = ready.parent().map(Path::to_path_buf).unwrap_or_default();
            let pictures = !attach.is_empty();
            waitings
                .borrow_mut()
                .insert(upload.clone(), Waiting { pane: declared.pane.clone(), pastes, pictures, folder });
        }
        let pastes = upload::pastes(kind, insert, &path, &attach);
        let mut landed = 0;
        for (index, text) in pastes.iter().enumerate() {
            if index > 0 {
                cx.background_executor().timer(Duration::from_millis(150)).await;
            }
            if cx.update(|cx| crate::phone::paste_into(&declared.pane, text, cx)) {
                landed += 1;
            }
        }
        let attached = if insert == Insert::Attach || kind == Kind::Video { attach.len().min(landed) } else { 0 };
        drop(partial);
        send(&server, client, &ToPhone::Uploaded { upload, path, attached });
    });
    Upload { pieces, _task: task }
}

/// Where uploads live: Akyba's own cache folder, out of every project. None without a home.
fn root() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Caches/Akyba/uploads"))
}

/// Makes the pane's uploads folder (old uploads cleared), the upload's own folder in it, and its
/// file or folder under its name. Blocks.
fn prepare(pane: &str, upload: &str, name: &str, kind: Kind, size: u64) -> std::io::Result<Arriving> {
    let root = root().ok_or_else(|| std::io::Error::other("no home folder"))?;
    std::fs::create_dir_all(&root)?;
    clear_old(&root);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_secs());
    let folder = root.join(upload::pane_folder(pane)).join(upload::folder_name(now, upload));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(name);
    let to = if kind == Kind::Folder {
        Writing::Folder(Unpacker::new(path.clone(), size)?)
    } else {
        Writing::File(std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?)
    };
    let partial = Partial { path, folder: kind == Kind::Folder, keep: false };
    Ok(Arriving { to, progress: Progress::new(size), partial })
}

/// Removes uploads older than a week, in every pane's folder, and a pane's folder left empty.
/// Blocks.
fn clear_old(root: &Path) {
    let Ok(panes) = std::fs::read_dir(root) else { return };
    for pane in panes.flatten() {
        let folder = pane.path();
        if !folder.is_dir() {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries.flatten() {
            let old = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .ok()
                .and_then(|modified| modified.elapsed().ok())
                .is_some_and(|age| age.as_secs() > upload::KEEP_SECONDS);
            if old {
                let path = entry.path();
                let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
            }
        }
        // Only removed when nothing's left in it.
        let _ = std::fs::remove_dir(&folder);
    }
}

/// Removes a closed pane's uploads. Blocks.
pub fn remove_pane(pane: &str) {
    if let Some(root) = root() {
        let _ = std::fs::remove_dir_all(root.join(upload::pane_folder(pane)));
    }
}

/// Removes the uploads folder an earlier Akyba made in a worktree (`.akyba/uploads`), and
/// `.akyba` when that leaves it empty; a `.akyba` with a recipe in it stays. Blocks.
pub fn remove_old_folder(worktree: &Path) {
    let old = worktree.join(upload::OLD_FOLDER);
    if old.is_dir()
        && std::fs::remove_dir_all(&old).is_ok()
        && let Some(akyba) = old.parent()
    {
        let _ = std::fs::remove_dir(akyba);
    }
}

/// How many stills a video gives the agent, which can't look inside a video.
const VIDEO_FRAMES: usize = 4;

/// The file to hand over, and the stills to attach for a video: a photo Codex couldn't attach made
/// a JPEG beside it (the original then removed), a video's frames taken with ffmpeg when the login
/// shell has it (none without). Blocks.
fn finished(kind: Kind, path: &Path, login_path: &str) -> (PathBuf, Vec<PathBuf>) {
    match kind {
        Kind::Video => (path.to_owned(), video_frames(path, login_path)),
        Kind::Image => (jpeg(path), Vec::new()),
        Kind::File | Kind::Folder => (path.to_owned(), Vec::new()),
    }
}

/// Removes an upload taken off its message. Blocks.
pub fn remove(folder: &Path) {
    // Only ever an upload's own folder in the cache: never what a stray path names.
    if root().is_some_and(|root| folder.parent().and_then(Path::parent) == Some(root.as_path())) {
        let _ = std::fs::remove_dir_all(folder);
    }
}

/// A video's stills, evenly through it, as JPEGs at most 1280 wide in `<name>-frames/`; none when
/// ffmpeg isn't installed or can't read it. Blocks.
fn video_frames(video: &Path, login_path: &str) -> Vec<PathBuf> {
    let probed = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(video)
        .env("PATH", login_path)
        .output();
    let Some(duration) = probed
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8_lossy(&output.stdout).trim().parse::<f64>().ok())
    else {
        return Vec::new();
    };
    let stem = video.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let folder = video.with_file_name(format!("{stem}-frames"));
    if std::fs::create_dir_all(&folder).is_err() {
        return Vec::new();
    }
    let mut frames = Vec::new();
    for (index, at) in upload::frame_times(duration, VIDEO_FRAMES).into_iter().enumerate() {
        let frame = folder.join(format!("{}.jpg", index + 1));
        let made = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-nostdin", "-y", "-ss", &format!("{at:.2}"), "-i"])
            .arg(video)
            .args(["-frames:v", "1", "-vf", "scale='min(1280,iw)':-2", "-q:v", "4"])
            .arg(&frame)
            .env("PATH", login_path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if made && frame.exists() {
            frames.push(frame);
        }
    }
    if frames.is_empty() {
        let _ = std::fs::remove_dir(&folder);
    }
    frames
}

/// A photo Codex couldn't attach, as a JPEG beside it; else the photo. Blocks.
fn jpeg(path: &Path) -> PathBuf {
    if !upload::needs_jpeg(&path.to_string_lossy()) {
        return path.to_owned();
    }
    let jpeg = path.with_extension("jpg");
    let made = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg"])
        .arg(path)
        .arg("--out")
        .arg(&jpeg)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if made { jpeg } else { path.to_owned() }
}
