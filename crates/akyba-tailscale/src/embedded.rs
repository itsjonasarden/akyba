//! The node itself, through libtailscale's C interface. Every call into it is `unsafe` only because
//! it's foreign: each passes a handle libtailscale gave us and strings that live across the call.

use std::ffi::{CStr, CString, c_char, c_int};
use std::io;
use std::os::fd::{AsRawFd as _, FromRawFd as _};
use std::os::unix::net::UnixStream;
use std::path::Path;

use super::State;

#[expect(unsafe_code, reason = "libtailscale's C interface, linked by build.rs")]
unsafe extern "C" {
    /// Akyba's own addition (scripts/libtailscale/akyba.go).
    #[link_name = "AkybaKeepLogsHere"]
    fn keep_logs_here();
    fn tailscale_new() -> c_int;
    fn tailscale_set_dir(sd: c_int, dir: *const c_char) -> c_int;
    fn tailscale_set_hostname(sd: c_int, name: *const c_char) -> c_int;
    fn tailscale_set_control_url(sd: c_int, url: *const c_char) -> c_int;
    fn tailscale_set_logfd(sd: c_int, fd: c_int) -> c_int;
    fn tailscale_start(sd: c_int) -> c_int;
    fn tailscale_close(sd: c_int) -> c_int;
    fn tailscale_status_json(sd: c_int, out: *mut *mut c_char) -> c_int;
    fn tailscale_listen(sd: c_int, network: *const c_char, addr: *const c_char, out: *mut c_int) -> c_int;
    fn tailscale_accept(listener: c_int, out: *mut c_int) -> c_int;
    fn tailscale_dial(sd: c_int, network: *const c_char, addr: *const c_char, out: *mut c_int) -> c_int;
    fn tailscale_loopback(
        sd: c_int,
        addr: *mut c_char,
        addr_len: usize,
        proxy_password: *mut c_char,
        local_password: *mut c_char,
    ) -> c_int;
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
            // First: nothing is sent to Tailscale's log server, or said on Akyba's error output.
            keep_logs_here();
            let handle = tailscale_new();
            tailscale_set_dir(handle, dir.as_ptr());
            tailscale_set_hostname(handle, name.as_ptr());
            // libtailscale takes the pipe and writes its log there, not on Akyba's stderr.
            tailscale_set_logfd(handle, std::os::fd::IntoRawFd::into_raw_fd(to_log));
            handle
        };
        let node = Self { handle };
        #[cfg(debug_assertions)]
        node.use_test_control()?;
        #[expect(unsafe_code, reason = "libtailscale's C interface, with the handle it gave")]
        if unsafe { tailscale_start(handle) } != 0 {
            return Err(node.error());
        }
        Ok(node)
    }

    /// A test's own stand-in for Tailscale's servers (`AKYBA_TAILNET_CONTROL=http://127.0.0.1:9000`),
    /// so a test never signs in anywhere. Not in a released Akyba.
    #[cfg(debug_assertions)]
    fn use_test_control(&self) -> io::Result<()> {
        let Ok(url) = std::env::var("AKYBA_TAILNET_CONTROL") else { return Ok(()) };
        let url = text(&url)?;
        #[expect(unsafe_code, reason = "libtailscale's C interface; the string outlives the call")]
        unsafe {
            tailscale_set_control_url(self.handle, url.as_ptr());
        }
        Ok(())
    }

    pub fn state(&self) -> State {
        self.status().map_or(State::Starting, |json| State::from_status(&json))
    }

    /// Where the person's other Macs that may run Akyba are, on now (`own_macs`).
    pub fn own_macs(&self) -> Vec<String> {
        self.status().map(|json| super::own_macs(&json)).unwrap_or_default()
    }

    /// Tells Tailscale this device is signed out, so it leaves the person's account. libtailscale has
    /// no call for it, only the local API it serves on loopback behind a password it makes: that's
    /// opened for this one request, and closes with the node, which the caller does next.
    pub fn log_out(&self) -> io::Result<()> {
        let (mut address, mut proxy, mut password) = ([0 as c_char; 64], [0 as c_char; 33], [0 as c_char; 33]);
        #[expect(unsafe_code, reason = "libtailscale's C interface; it fills buffers of the sizes it asks for")]
        let opened = unsafe {
            tailscale_loopback(
                self.handle,
                address.as_mut_ptr(),
                address.len(),
                proxy.as_mut_ptr(),
                password.as_mut_ptr(),
            )
        };
        if opened != 0 {
            return Err(self.error());
        }
        let read = |buffer: &[c_char]| {
            #[expect(unsafe_code, reason = "libtailscale ends each with a nul, and they started as nuls")]
            unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned()
        };
        super::local_api::log_out(&read(&address), &read(&password))
    }

    /// Closes the node now, whoever still holds it: what they ask of it then fails.
    pub fn close(&self) {
        #[expect(unsafe_code, reason = "libtailscale's C interface; a handle closed twice is only unknown")]
        unsafe {
            tailscale_close(self.handle);
        }
    }

    fn status(&self) -> Option<String> {
        let mut out: *mut c_char = std::ptr::null_mut();
        #[expect(unsafe_code, reason = "libtailscale's C interface; it hands back a string we free")]
        unsafe {
            if tailscale_status_json(self.handle, &raw mut out) != 0 || out.is_null() {
                return None;
            }
            let json = CStr::from_ptr(out).to_string_lossy().into_owned();
            free(out.cast());
            Some(json)
        }
    }

    /// Listens on `port` on the node's addresses: only phones on the person's tailnet reach it.
    pub fn listen(&self, port: u16) -> io::Result<Listener> {
        let network = text("tcp")?;
        let address = text(&format!(":{port}"))?;
        let mut listener: c_int = -1;
        #[expect(unsafe_code, reason = "libtailscale's C interface; the strings outlive the call")]
        if unsafe { tailscale_listen(self.handle, network.as_ptr(), address.as_ptr(), &raw mut listener) } != 0
            || listener < 0
        {
            return Err(self.error());
        }
        // libtailscale's listener is its end of a socket pair, ours to close: until it is, a Go
        // thread waits on the other end and the port stays served.
        #[expect(unsafe_code, reason = "the descriptor is new and owned by nothing else")]
        Ok(Listener { socket: unsafe { UnixStream::from_raw_fd(listener) } })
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
        self.close();
    }
}

/// Connections from the tailnet to one port, until it's dropped or closed.
pub struct Listener {
    socket: UnixStream,
}

/// Stops a listener from another thread, while its own thread waits for a connection.
pub struct Closer {
    socket: UnixStream,
}

impl Closer {
    /// Ends the listener: its waiting accept fails, and libtailscale stops serving the port and
    /// lets its thread go. The descriptor itself closes with the listener, so its number can't be
    /// reused under the waiting accept.
    pub fn close(&self) {
        let _ = self.socket.shutdown(std::net::Shutdown::Both);
    }
}

impl Listener {
    /// What stops this listener from elsewhere.
    pub fn closer(&self) -> io::Result<Closer> {
        Ok(Closer { socket: self.socket.try_clone()? })
    }

    /// Waits for the next connection: a socket whose other end libtailscale joins to the tailnet.
    pub fn accept(&self) -> io::Result<UnixStream> {
        let mut connection: c_int = -1;
        #[expect(unsafe_code, reason = "libtailscale's C interface, with the listener it gave")]
        if unsafe { tailscale_accept(self.socket.as_raw_fd(), &raw mut connection) } != 0 || connection < 0 {
            return Err(io::Error::other("the Tailscale listener closed"));
        }
        // libtailscale hands over its end of a socket pair; it's ours to read, write and close.
        #[expect(unsafe_code, reason = "the descriptor is new and owned by nothing else")]
        Ok(unsafe { UnixStream::from_raw_fd(connection) })
    }
}
