//! A shell running in a pseudo-terminal, with one thread reading its output (and handing it to the
//! terminal's parser right there), one writing input, and one waiting for it to exit.

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::thread;

use akyba_core::machines::shell_env::shell_env;
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

const READ_CHUNK: usize = 64 * 1024;

/// A program's output and its end, as they arrive from another Mac (see `crate::remote`).
pub enum PtyEvent {
    Output(Vec<u8>),
    Exited(Option<u32>),
}

/// What a pty's threads hand the program's output and its end to: the terminal's parser, on the
/// reading thread itself, so the main thread never parses. While it parses, the reader doesn't
/// read, the pty's buffer fills and the program pauses: flow control without bookkeeping.
pub trait Sink: Send + Sync + 'static {
    /// Output as it's read; false when nobody listens any more, and reading stops.
    fn output(&self, bytes: &[u8]) -> bool;
    /// The program ended, with its exit code when it's known.
    fn exited(&self, code: Option<u32>);
}

pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    /// The shell's process id: everything the terminal runs is under it.
    shell: Option<u32>,
}

impl Pty {
    /// Starts the user's login shell in `cwd`, to type in or, with a `script`, to run that and end.
    /// `extra_env` is added to the app's own environment. What's sent to `input` is typed in; the
    /// output and the end go to `sink`.
    pub fn spawn(
        cwd: &Path,
        cols: u16,
        rows: u16,
        extra_env: &[(&str, &str)],
        script: Option<&str>,
        input: mpsc::Receiver<Vec<u8>>,
        sink: Arc<dyn Sink>,
    ) -> anyhow::Result<Self> {
        let pair = native_pty_system().openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })?;
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".to_owned());
        let mut command = CommandBuilder::new(&shell);
        command.arg("-l");
        if let Some(script) = script {
            // Interactive too, so it reads the startup files a typed command would have had.
            command.args(["-i", "-c", script]);
        }
        command.cwd(cwd);
        command.env_clear();
        for (key, value) in shell_env(std::env::vars(), extra_env) {
            command.env(key, value);
        }
        // Apps started from the Dock get no locale; without one, shells treat text as ASCII and
        // show typed characters like `ě` or emoji as `<0001fa90>`. Terminal.app sets it the same way.
        if std::env::var_os("LANG").is_none() && !extra_env.iter().any(|(key, _)| *key == "LANG") {
            command.env("LANG", "en_US.UTF-8");
        }
        let mut child = pair.slave.spawn_command(command)?;
        drop(pair.slave);
        let killer = child.clone_killer();
        let shell = child.process_id();

        let mut reader = pair.master.try_clone_reader()?;
        let output = Arc::clone(&sink);
        thread::Builder::new().name("pty-read".into()).spawn(move || {
            // One buffer for the life of the pty, parsed where it was read: no copy per read.
            let mut buffer = vec![0; READ_CHUNK];
            while let Ok(read) = reader.read(&mut buffer) {
                if read == 0 || !output.output(&buffer[..read]) {
                    break;
                }
            }
        })?;
        thread::Builder::new().name("pty-wait".into()).spawn(move || {
            let code = child.wait().ok().map(|status| status.exit_code());
            sink.exited(code);
        })?;

        let mut writer = pair.master.take_writer()?;
        thread::Builder::new().name("pty-write".into()).spawn(move || {
            for bytes in input {
                if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                    break;
                }
            }
        })?;

        Ok(Self { master: pair.master, killer, shell })
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        let _ = self.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
    }

    /// The process group in the foreground of this terminal: the shell, or what it runs.
    pub fn foreground_pid(&self) -> Option<i32> {
        self.master.process_group_leader()
    }

    /// Whether what's typed now doesn't show, as while a password is asked for: lines are read whole,
    /// and not echoed. A program that draws its own input reads key by key, which isn't that.
    pub fn hides_typing(&self) -> bool {
        use nix::sys::termios::LocalFlags;
        self.master.get_termios().is_some_and(|settings| {
            settings.local_flags.contains(LocalFlags::ICANON) && !settings.local_flags.contains(LocalFlags::ECHO)
        })
    }

    pub fn shell_pid(&self) -> Option<u32> {
        self.shell
    }

    pub fn kill(&mut self) {
        let _ = self.killer.kill();
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.kill();
    }
}
