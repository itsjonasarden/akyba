//! The node itself, through libtailscale's C interface. Every call into it is `unsafe` only because
//! it's foreign: each passes a handle libtailscale gave us and strings that live across the call.

use std::ffi::{CStr, CString, c_char, c_int};
use std::io;
use std::os::fd::FromRawFd as _;
use std::os::unix::net::UnixStream;
use std::path::Path;

use super::State;

#[expect(unsafe_code, reason = "libtailscale's C interface, linked by build.rs")]
unsafe extern "C" {
    fn tailscale_new() -> c_int;
    fn tailscale_set_dir(sd: c_int, dir: *const c_char) -> c_int;
    fn tailscale_set_hostname(sd: c_int, name: *const c_char) -> c_int;
    fn tailscale_set_logfd(sd: c_int, fd: c_int) -> c_int;
    fn tailscale_start(sd: c_int) -> c_int;
    fn tailscale_close(sd: c_int) -> c_int;
    fn tailscale_status_json(sd: c_int, out: *mut *mut c_char) -> c_int;
    fn tailscale_listen(sd: c_int, network: *const c_char, addr: *const c_char, out: *mut c_int) -> c_int;
    fn tailscale_accept(listener: c_int, out: *mut c_int) -> c_int;
    fn tailscale_dial(sd: c_int, network: *const c_char, addr: *const c_char, out: *mut c_int) -> c_int;
    fn tailscale_errmsg(sd: c_int, buf: *mut c_char, len: usize) -> c_int;
    fn free(pointer: *mut std::ffi::c_void);
}

/// Akyba's node. It runs until dropped.
pub struct Node {
    handle: c_int,
}

// libtailscale's handles are numbers it looks up under its own lock; any thread may use them.
#[expect(unsafe_code, reason = "a libtailscale handle is a plain number, safe on any thread")]
unsafe impl Send for Node {}
#[expect(unsafe_code, reason = "a libtailscale handle is a plain number, safe on any thread")]
unsafe impl Sync for Node {}

fn text(value: &str) -> io::Result<CString> {
    CString::new(value).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a nul in a Tailscale setting"))
}

impl Node {
    /// Starts the node with its keys in `state`, as `host_name` on the tailnet. It returns at once;
    /// [`Node::state`] says when it needs a login and when it runs.
    pub fn start(state: &Path, host_name: &str) -> io::Result<Self> {
        std::fs::create_dir_all(state)?;
        let dir = text(&state.to_string_lossy())?;
        let name = text(host_name)?;
        // Its log passes through here on the way to its file, so no sign-in link is ever in it.
        let log = super::private_log(state)?;
        let (from_node, to_log) = io::pipe()?;
        std::thread::Builder::new()
            .name("akyba-tailscale-log".into())
            .spawn(move || super::copy_log(from_node, log))?;
        #[expect(unsafe_code, reason = "libtailscale's C interface; the strings outlive the calls")]
        let handle = unsafe {
            let handle = tailscale_new();
            tailscale_set_dir(handle, dir.as_ptr());
            tailscale_set_hostname(handle, name.as_ptr());
            // libtailscale takes the pipe and writes its log there, not on Akyba's stderr.
            tailscale_set_logfd(handle, std::os::fd::IntoRawFd::into_raw_fd(to_log));
            handle
        };
        let node = Self { handle };
        #[expect(unsafe_code, reason = "libtailscale's C interface, with the handle it gave")]
        if unsafe { tailscale_start(handle) } != 0 {
            return Err(node.error());
        }
        Ok(node)
    }

    pub fn state(&self) -> State {
        let mut out: *mut c_char = std::ptr::null_mut();
        #[expect(unsafe_code, reason = "libtailscale's C interface; it hands back a string we free")]
        let json = unsafe {
            if tailscale_status_json(self.handle, &raw mut out) != 0 || out.is_null() {
                return State::Starting;
            }
            let json = CStr::from_ptr(out).to_string_lossy().into_owned();
            free(out.cast());
            json
        };
        State::from_status(&json)
    }

    /// Listens on `port` on the node's addresses: only phones on the person's tailnet reach it.
    pub fn listen(&self, port: u16) -> io::Result<Listener> {
        let network = text("tcp")?;
        let address = text(&format!(":{port}"))?;
        let mut listener: c_int = -1;
        #[expect(unsafe_code, reason = "libtailscale's C interface; the strings outlive the call")]
        if unsafe { tailscale_listen(self.handle, network.as_ptr(), address.as_ptr(), &raw mut listener) } != 0 {
            return Err(self.error());
        }
        Ok(Listener { handle: listener })
    }

    /// Connects to `host:port` on the person's tailnet (another Mac's Akyba, for Machines). Only
    /// this node's tailnet is reached, never one the Mac itself is on.
    pub fn dial(&self, host: &str, port: u16) -> io::Result<UnixStream> {
        let network = text("tcp")?;
        let address = text(&format!("{host}:{port}"))?;
        let mut connection: c_int = -1;
        #[expect(unsafe_code, reason = "libtailscale's C interface; the strings outlive the call")]
        if unsafe { tailscale_dial(self.handle, network.as_ptr(), address.as_ptr(), &raw mut connection) } != 0
            || connection < 0
        {
            return Err(self.error());
        }
        // As with accept: libtailscale's end of a socket pair, ours to read, write and close.
        #[expect(unsafe_code, reason = "the descriptor is new and owned by nothing else")]
        Ok(unsafe { UnixStream::from_raw_fd(connection) })
    }

    fn error(&self) -> io::Error {
        let mut buffer = [0 as c_char; 512];
        #[expect(unsafe_code, reason = "libtailscale writes a nul-terminated message into the buffer")]
        let message = unsafe {
            tailscale_errmsg(self.handle, buffer.as_mut_ptr(), buffer.len());
            CStr::from_ptr(buffer.as_ptr()).to_string_lossy().into_owned()
        };
        io::Error::other(if message.is_empty() { "Tailscale failed".to_owned() } else { message })
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        #[expect(unsafe_code, reason = "libtailscale's C interface, with the handle it gave")]
        unsafe {
            tailscale_close(self.handle);
        }
    }
}

/// Connections from the tailnet to one port.
pub struct Listener {
    handle: c_int,
}

#[expect(unsafe_code, reason = "a libtailscale listener is a socket, safe on any thread")]
unsafe impl Send for Listener {}

impl Listener {
    /// Waits for the next connection: a socket whose other end libtailscale joins to the tailnet.
    pub fn accept(&self) -> io::Result<UnixStream> {
        let mut connection: c_int = -1;
        #[expect(unsafe_code, reason = "libtailscale's C interface, with the listener it gave")]
        if unsafe { tailscale_accept(self.handle, &raw mut connection) } != 0 || connection < 0 {
            return Err(io::Error::other("the Tailscale listener closed"));
        }
        // libtailscale hands over its end of a socket pair; it's ours to read, write and close.
        #[expect(unsafe_code, reason = "the descriptor is new and owned by nothing else")]
        Ok(unsafe { UnixStream::from_raw_fd(connection) })
    }
}
