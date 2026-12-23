//! A terminal whose program runs on another Mac (Machines). The screen is kept here by the same
//! engine; what the program prints arrives over the link, and what's typed and the size go back.
//! The app carries both across: this only says what goes where.

use crate::pty::PtyEvent;
use crate::terminal::GridSize;

/// What a remote terminal asks of the Mac its program runs on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToRemote {
    /// Typed or pasted bytes, for the program.
    Input(Vec<u8>),
    /// The terminal here took a new size; the program should draw for it.
    Resize(GridSize),
    /// The terminal here is gone; its program goes on over there.
    Detach,
}

/// The app's end of a remote terminal: output to feed in, requests to send over the link.
pub struct RemoteEnds {
    /// The program's output as it arrives, and `Exited` when its pane closes over there.
    pub output: async_channel::Sender<PtyEvent>,
    pub requests: async_channel::Receiver<ToRemote>,
}

/// The terminal's end: where it sends what it asks.
pub struct Remote {
    requests: async_channel::Sender<ToRemote>,
}

impl Remote {
    pub(crate) fn new() -> (Self, async_channel::Receiver<PtyEvent>, RemoteEnds) {
        let (output, received) = async_channel::unbounded();
        let (requests, asked) = async_channel::unbounded();
        (Self { requests }, received, RemoteEnds { output, requests: asked })
    }

    /// Where requests go, for the thread that parses: it answers the program's questions too.
    pub(crate) fn requests(&self) -> async_channel::Sender<ToRemote> {
        self.requests.clone()
    }

    pub(crate) fn ask(&self, request: ToRemote) {
        let _ = self.requests.try_send(request);
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.ask(ToRemote::Detach);
    }
}
