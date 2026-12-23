//! Files and folders dropped or pasted on a linked Mac's pane: sent to that Mac as a phone's uploads
//! are, and their paths there pasted once all of them have arrived and been checked. Until then
//! nothing is pasted, and what arrived is removed when the rest doesn't. One drop at a time for each
//! pane, in the order they were made. What needs no link is in `akyba_core::machines::transfer`.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use akyba_core::machines::transfer::{self, Handed, Item, Pace, Reader, There};
use akyba_core::phone::protocol::{self, FromPhone};
use akyba_core::phone::remote::FromMac;
use akyba_core::phone::upload::Insert;
use gpui_kit::{App, AppContext as _, AsyncApp, Task};

use crate::machines;

/// How long something is on its way before the pane says so: most files are there sooner.
const A_MOMENT: Duration = Duration::from_millis(400);

/// What's on its way to one pane, and what its strip says.
#[derive(Default)]
pub struct Transfer {
    /// Names this drop's uploads: each is `<job>-<number>`.
    job: String,
    /// Where the other Mac's answers about them go; none once the link dropped.
    answers: Option<async_channel::Sender<FromMac>>,
    /// The uploads the other Mac was told of, to take back when they don't all arrive.
    declared: Vec<String>,
    /// Dropping it stops the sending.
    under_way: Option<Task<()>>,
    /// Dropped meanwhile; sent after.
    waiting: VecDeque<Vec<Handed>>,
    pub shown: Option<Shown>,
}

/// What a pane's strip says about its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// On its way: what, and how much of it is there, in percent.
    Sending { what: String, percent: u64 },
    /// Why it wasn't sent.
    Failed(String),
    /// Sent, with something to know about it.
    Note(String),
}

impl Transfer {
    pub fn is_under_way(&self) -> bool {
        self.under_way.is_some()
    }

    /// Passes on what the other Mac said about one of this drop's uploads.
    pub fn hear(&self, upload: &str, message: &FromMac) {
        let about = upload.strip_prefix(&self.job).is_some_and(|rest| rest.starts_with('-'));
        if about && let Some(answers) = &self.answers {
            let _ = answers.try_send(message.clone());
        }
    }

    /// The link dropped: what's on its way can't arrive.
    pub fn link_dropped(&mut self) {
        self.answers = None;
    }
}

/// Why a drop ended without its paths being pasted: in words, or with nothing to say because its
/// pane has gone.
type Ended = Option<String>;

/// Sends what was dropped or pasted on a pane, after what's already on its way there.
pub fn send(key: u64, pane: &str, handed: Vec<Handed>, cx: &mut App) {
    if handed.is_empty() {
        return;
    }
    let busy = machines::with(key, cx, |machine, _| {
        let transfer = machine.transfers.entry(pane.to_owned()).or_default();
        if transfer.is_under_way() {
            transfer.waiting.push_back(handed.clone());
            return true;
        }
        false
    });
    if busy == Some(false) {
        start(key, pane, handed, cx);
    }
}

fn start(key: u64, pane: &str, handed: Vec<Handed>, cx: &mut App) {
    let Some(job) = akyba_core::phone::pairing::random_hex(8) else { return };
    let (answers, heard) = async_channel::unbounded();
    let (id, name) = (pane.to_owned(), job.clone());
    let task = cx.spawn(async move |cx| {
        let what = transfer::what(&handed);
        let mut sending = Sending {
            key,
            pane: &id,
            job: &name,
            heard,
            waits: VecDeque::new(),
            pace: Pace::default(),
            waiting_bytes: 0,
            arrived: HashMap::new(),
            ready: 0,
            dropped: String::new(),
            there: 0,
            total: 1,
        };
        let ended = sending.carry(&handed, &what, cx).await;
        cx.update(|cx| end(key, &id, &name, ended, cx));
    });
    machines::with(key, cx, |machine, _| {
        let transfer = machine.transfers.entry(pane.to_owned()).or_default();
        transfer.job = job;
        transfer.answers = Some(answers);
        transfer.declared.clear();
        transfer.shown = None;
        transfer.under_way = Some(task);
    });
    cx.refresh_windows();
}

/// A drop ended by itself: what it leaves to say, and the next one.
fn end(key: u64, pane: &str, job: &str, ended: Result<Option<String>, Ended>, cx: &mut App) {
    if ended.is_err() {
        take_back(key, pane, cx);
    }
    let next = machines::with(key, cx, |machine, _| {
        let transfer = machine.transfers.get_mut(pane).filter(|transfer| transfer.job == job)?;
        transfer.shown = match ended {
            Ok(note) => note.map(Shown::Note),
            Err(why) => why.map(Shown::Failed),
        };
        // This is that task, at its end: let go rather than stopped.
        if let Some(task) = transfer.under_way.take() {
            task.detach();
        }
        transfer.waiting.pop_front()
    });
    if let Some(next) = next.flatten() {
        start(key, pane, next, cx);
    }
    machines::open_panes(key, cx);
    cx.refresh_windows();
}

/// Stops what's on its way to a pane, and puts away what its strip says.
pub fn stop(key: u64, pane: &str, cx: &mut App) {
    let stopped = machines::with(key, cx, |machine, _| {
        let transfer = machine.transfers.get_mut(pane)?;
        transfer.shown = None;
        transfer.under_way.take()
    });
    if stopped.flatten().is_some() {
        take_back(key, pane, cx);
        let next = machines::with(key, cx, |machine, _| machine.transfers.get_mut(pane)?.waiting.pop_front());
        if let Some(next) = next.flatten() {
            start(key, pane, next, cx);
        }
    }
    machines::open_panes(key, cx);
    cx.refresh_windows();
}

/// The other Mac's panes as it lists them now: what was on its way to one that has closed stops.
pub fn panes_changed(key: u64, cx: &mut App) {
    let gone = machines::with(key, cx, |machine, _| {
        let closed = |pane: &String| !machine.panes.iter().any(|open| open.id == *pane);
        machine.transfers.keys().filter(|pane| closed(pane)).cloned().collect::<Vec<_>>()
    });
    for pane in gone.unwrap_or_default() {
        take_back(key, &pane, cx);
        // Its task goes with it, and stops.
        machines::with(key, cx, |machine, _| machine.transfers.remove(&pane));
    }
}

/// Has the other Mac remove what arrived, at once or as soon as it's linked again.
fn take_back(key: u64, pane: &str, cx: &mut App) {
    let declared = machines::with(key, cx, |machine, _| {
        machine.transfers.get_mut(pane).map(|transfer| std::mem::take(&mut transfer.declared)).unwrap_or_default()
    });
    machines::take_back(key, declared.unwrap_or_default(), cx);
}

/// One drop on its way.
struct Sending<'a> {
    key: u64,
    pane: &'a str,
    job: &'a str,
    heard: async_channel::Receiver<FromMac>,
    /// The pieces the other Mac hasn't answered for yet: how big, and when each went.
    waits: VecDeque<(usize, Instant)>,
    waiting_bytes: usize,
    pace: Pace,
    /// The paths over there, by upload.
    arrived: HashMap<String, String>,
    ready: usize,
    /// What to say when the link drops.
    dropped: String,
    /// How much the other Mac has, of how much.
    there: u64,
    total: u64,
}

impl Sending<'_> {
    /// Sends everything and pastes the paths. A note is something to say though all went well.
    async fn carry(&mut self, handed: &[Handed], what: &str, cx: &mut AsyncApp) -> Result<Option<String>, Ended> {
        let there = cx.update(|cx| self.other_mac(cx)).ok_or(None)?;
        let name = there.name.clone();
        // Told after a moment, however long looking at a folder takes.
        let (key, pane, job) = (self.key, self.pane.to_owned(), self.job.to_owned());
        let words = format!("{what} to {name}");
        cx.spawn(async move |cx| {
            cx.background_executor().timer(A_MOMENT).await;
            cx.update(|cx| {
                machines::with(key, cx, |machine, _| {
                    if let Some(transfer) = machine.transfers.get_mut(&pane)
                        && transfer.job == job
                        && transfer.is_under_way()
                    {
                        transfer.shown = Some(Shown::Sending { what: words, percent: 0 });
                    }
                });
                cx.refresh_windows();
            });
        })
        .detach();

        self.dropped = format!("The link to {name} dropped while sending {what}. Nothing was pasted.");
        let (looked, to) = (handed.to_vec(), there.clone());
        let items = cx.background_spawn(async move { transfer::prepare(&looked, &to) }).await.map_err(Some)?;
        let note = transfer::left_out(&items);
        self.total = items.iter().map(|item| item.size).sum::<u64>().max(1);
        // Every one is checked over there before the first byte goes.
        for (index, item) in items.iter().enumerate() {
            if !cx.update(|cx| self.declare(index, item, there.exact, cx)) {
                return Err(Some(self.dropped.clone()));
            }
        }
        let count = items.len();
        while self.ready < count {
            self.listen(&there, cx).await?;
        }
        for (index, item) in items.into_iter().enumerate() {
            let upload = self.upload(index);
            let mut reader = Reader::new(item);
            loop {
                let (back, piece) = cx
                    .background_spawn(async move {
                        let piece = reader.next_piece();
                        (reader, piece)
                    })
                    .await;
                reader = back;
                let Some(piece) = piece.map_err(Some)? else { break };
                while !self.pace.allows(self.waiting_bytes) {
                    self.listen(&there, cx).await?;
                }
                if !cx.update(|cx| self.piece(&upload, &piece, cx)) {
                    return Err(Some(self.dropped.clone()));
                }
            }
            let done = FromPhone::UploadDone { upload, sha256: reader.finish() };
            if !cx.update(|cx| machines::say(self.key, &done, cx)) {
                return Err(Some(self.dropped.clone()));
            }
        }
        while self.arrived.len() < count {
            self.listen(&there, cx).await?;
        }
        let paths: Vec<String> = (0..count).filter_map(|index| self.arrived.remove(&self.upload(index))).collect();
        let agent = cx
            .update(|cx| {
                machines::get(self.key, cx)?
                    .panes
                    .iter()
                    .find(|pane| pane.id == self.pane)
                    .map(|pane| pane.agent.is_some())
            })
            .ok_or_else(|| Some(self.dropped.clone()))?;
        // All there: from the first paste on, the program over there may be reading them.
        cx.update(|cx| {
            machines::with(self.key, cx, |machine, _| {
                if let Some(transfer) = machine.transfers.get_mut(self.pane) {
                    transfer.declared.clear();
                }
            })
        });
        for (text, settles) in transfer::pastes(&paths, agent) {
            let paste =
                FromPhone::Paste { pane: self.pane.to_owned(), text, submit: false, uploads: Vec::new(), id: None };
            if !cx.update(|cx| machines::say(self.key, &paste, cx)) {
                return Err(Some(self.dropped.clone()));
            }
            cx.background_executor().timer(settles).await;
        }
        Ok(note)
    }

    /// The other Mac, while it's linked.
    fn other_mac(&self, cx: &App) -> Option<There> {
        let machine = machines::get(self.key, cx)?;
        let free = machine.stats.as_ref().and_then(|stats| stats.stats.disk).map(|disk| disk.free);
        Some(There { name: machine.saved.name.clone(), exact: machine.exact, free })
    }

    fn upload(&self, index: usize) -> String {
        format!("{}-{index}", self.job)
    }

    /// Tells the other Mac what's coming.
    fn declare(&self, index: usize, item: &Item, exact: bool, cx: &mut App) -> bool {
        let upload = self.upload(index);
        machines::with(self.key, cx, |machine, _| {
            if let Some(transfer) = machine.transfers.get_mut(self.pane) {
                transfer.declared.push(upload.clone());
            }
        });
        let declared = FromPhone::Upload {
            pane: self.pane.to_owned(),
            upload,
            name: item.name.clone(),
            mime: item.mime.to_owned(),
            size: item.size,
            // Kept there until all have arrived; the paths are pasted from here.
            insert: Some(Insert::None),
            exact,
        };
        machines::say(self.key, &declared, cx)
    }

    /// Sends a piece, and after it an upload for no pane: its refusal comes once the other Mac has
    /// read everything before it. Every Akyba that takes uploads answers that way, so how far it is
    /// needs no message of its own.
    fn piece(&mut self, upload: &str, piece: &[u8], cx: &App) -> bool {
        let mark = FromPhone::Upload {
            pane: String::new(),
            upload: format!("{}-mark", self.job),
            name: String::new(),
            mime: String::new(),
            size: 0,
            insert: None,
            exact: false,
        };
        self.waits.push_back((piece.len(), Instant::now()));
        self.waiting_bytes += piece.len();
        machines::say_bytes(self.key, protocol::frame(&format!("up:{upload}"), piece), cx)
            && machines::say(self.key, &mark, cx)
    }

    /// Waits for the other Mac's next answer. It ends with why the drop can't go on.
    async fn listen(&mut self, there: &There, cx: &mut AsyncApp) -> Result<(), Ended> {
        match self.heard.recv().await.map_err(|_| Some(self.dropped.clone()))? {
            FromMac::UploadReady { .. } => self.ready += 1,
            FromMac::Uploaded { upload, path } => {
                self.arrived.insert(upload, path);
            }
            FromMac::UploadFailed { upload, .. } if upload.ends_with("-mark") => {
                if let Some((size, went)) = self.waits.pop_front() {
                    self.pace.answered(went.elapsed());
                    self.waiting_bytes -= size;
                    self.there += size as u64;
                    cx.update(|cx| self.show(cx));
                }
            }
            FromMac::UploadFailed { message, .. } => {
                // Before 0.6.3 only a phone's pictures and videos were taken.
                let old = message.starts_with("Only photos and videos");
                let why = if old { format!("Update Akyba on {} to send files.", there.name) } else { message };
                return Err(Some(why));
            }
            _ => {}
        }
        Ok(())
    }

    /// The strip's percentage, once it shows.
    fn show(&self, cx: &mut App) {
        let now = (self.there * 100 / self.total).min(100);
        let moved = machines::with(self.key, cx, |machine, _| {
            match machine.transfers.get_mut(self.pane).and_then(|transfer| transfer.shown.as_mut()) {
                Some(Shown::Sending { percent, .. }) if *percent != now => {
                    *percent = now;
                    true
                }
                _ => false,
            }
        });
        if moved == Some(true) {
            cx.refresh_windows();
        }
    }
}
