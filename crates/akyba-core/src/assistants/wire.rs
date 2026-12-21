//! An agent's CLI that's talked with rather than run once: a program that reads and writes a JSON
//! message a line. Claude Code's control messages, Codex's app server and Antigravity's ACP are all
//! this underneath ([`super::talk`]). Dropping it stops the program and everything it started.

use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::engine::Invocation;
use super::runner;

/// Why no message came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    Ended,
    TimedOut,
}

/// Asks a run to stop, from any thread.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    /// How soon one that waits notices.
    pub(super) const NOTICED: Duration = Duration::from_millis(100);

    pub fn ask(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    #[must_use]
    pub fn is_asked(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// The program, its input and what it has written.
pub struct Wire {
    child: Child,
    stdin: ChildStdin,
    messages: Receiver<Value>,
    /// The last thing it said that wasn't a message: why it ended, when it did.
    said: Arc<Mutex<String>>,
    /// Asked, it counts as ended.
    pub stop: Stop,
}

impl Wire {
    /// Starts `invocation` with its input open.
    ///
    /// # Errors
    /// When it can't be started, in words.
    pub fn start(invocation: &Invocation, path_env: &str) -> Result<Self, String> {
        runner::write_files(invocation)?;
        let mut child = runner::command(invocation, path_env)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|error| runner::didnt_start(&invocation.program, path_env, &error))?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            runner::stop(&mut child);
            return Err(format!("{} can't be talked to.", invocation.program));
        };
        let said = Arc::new(Mutex::new(String::new()));
        let (sender, messages) = channel();
        let heard = said.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                match serde_json::from_str::<Value>(&line) {
                    Ok(message) if message.is_object() => {
                        if sender.send(message).is_err() {
                            break;
                        }
                    }
                    _ => note(&heard, &line),
                }
            }
        });
        let heard = said.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                note(&heard, &line);
            }
        });
        Ok(Self { child, stdin, messages, said, stop: Stop::default() })
    }

    /// Sends a message.
    ///
    /// # Errors
    /// When the program has stopped reading.
    pub fn send(&mut self, message: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{message}").and_then(|()| self.stdin.flush()).map_err(|_| self.why())
    }

    /// The next message.
    ///
    /// # Errors
    /// When it has ended, or nothing came by `until`.
    pub fn next(&mut self, until: Instant) -> Result<Value, Stopped> {
        loop {
            if self.stop.is_asked() {
                return Err(Stopped::Ended);
            }
            let left = until.saturating_duration_since(Instant::now());
            match self.messages.recv_timeout(left.min(Stop::NOTICED)) {
                Ok(message) => return Ok(message),
                Err(RecvTimeoutError::Disconnected) => return Err(Stopped::Ended),
                Err(RecvTimeoutError::Timeout) if left <= Stop::NOTICED => return Err(Stopped::TimedOut),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    /// Whether it still runs.
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Why it stopped, in its own last words. Waits a moment for them.
    pub fn why(&mut self) -> String {
        let deadline = Instant::now() + std::time::Duration::from_millis(500);
        loop {
            let said = self.said.lock().map(|said| said.clone()).unwrap_or_default();
            if !said.is_empty() {
                return said;
            }
            if Instant::now() >= deadline {
                return "The agent stopped.".to_owned();
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

fn note(said: &Mutex<String>, line: &str) {
    let line = line.trim();
    if !line.is_empty()
        && let Ok(mut said) = said.lock()
    {
        *said = line.chars().take(300).collect();
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        runner::stop(&mut self.child);
    }
}
