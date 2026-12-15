//! An install or a login setup runs for someone, and when it has worked or failed. The command's end
//! says nothing by itself: a login lands in the keychain a moment later, and the look at the Mac that
//! was under way as it ended began before it did. So only looks that started after the end count.

/// What a job is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    Install,
    LogIn,
}

/// How many looks begun after the command ended have to find nothing before it failed.
const MISSES: u8 = 2;

/// Where a job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Running,
    /// The command ended: `seen` is the newest look that has been counted, or had begun by then.
    Ended {
        seen: u64,
        misses: u8,
    },
    Failed,
}

/// What's known at one moment. Looks are numbered from 1 in the order they start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    /// The command has ended.
    pub ended: bool,
    /// The newest look that has started.
    pub started: u64,
    /// The look the answer is from.
    pub answered: u64,
    /// What the job is for was there: the agent installed, or logged in.
    pub there: bool,
}

/// One job. It's over, and can be dropped, once [`Job::look`] says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Job {
    doing: Doing,
    phase: Phase,
}

impl Job {
    #[must_use]
    pub fn new(doing: Doing) -> Self {
        Self { doing, phase: Phase::Running }
    }

    /// One whose command couldn't even start.
    #[must_use]
    pub fn failed_to_start(doing: Doing) -> Self {
        Self { doing, phase: Phase::Failed }
    }

    #[must_use]
    pub fn doing(&self) -> Doing {
        self.doing
    }

    #[must_use]
    pub fn failed(&self) -> bool {
        self.phase == Phase::Failed
    }

    /// The command ended and it isn't known yet whether it worked.
    #[must_use]
    pub fn settling(&self) -> bool {
        matches!(self.phase, Phase::Ended { .. })
    }

    /// Takes in what's known now; true when what the job was for is there, so the job is over. That's
    /// so for a failed one too: it may have landed late, or been done elsewhere.
    pub fn look(&mut self, now: Look) -> bool {
        // An installer puts the program in place before it's done: it's left to finish.
        let may_end = self.doing == Doing::LogIn || now.ended || self.failed();
        if now.there && may_end {
            return true;
        }
        match &mut self.phase {
            Phase::Running if now.ended => self.phase = Phase::Ended { seen: now.started, misses: 0 },
            Phase::Ended { seen, misses } if now.answered > *seen => {
                *seen = now.answered;
                *misses += 1;
                if *misses >= MISSES {
                    self.phase = Phase::Failed;
                }
            }
            _ => {}
        }
        false
    }
}

/// What a terminal's shell runs to show `command` as if typed, then run it: the shell ends with it,
/// so its end is known however long the shell took to start.
#[must_use]
pub fn shown_and_run(command: &str) -> String {
    format!("{}; {command}", shown(command))
}

/// The same, shown and not run: what a spike's terminal does.
#[must_use]
pub fn only_shown(command: &str) -> String {
    format!("{}; cat", shown(command))
}

fn shown(command: &str) -> String {
    format!("printf '%s\\n' '$ {}'", command.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `looks` (ended, started, answered, there) through a job: whether each ended it.
    fn run(job: &mut Job, looks: &[(bool, u64, u64, bool)]) -> Vec<bool> {
        looks
            .iter()
            .map(|&(ended, started, answered, there)| job.look(Look { ended, started, answered, there }))
            .collect()
    }

    #[test]
    fn a_login_the_next_look_finds_worked() {
        let mut job = Job::new(Doing::LogIn);
        assert_eq!(run(&mut job, &[(false, 1, 1, false), (true, 2, 1, false)]), [false, false]);
        assert!(job.settling() && !job.failed());
        assert_eq!(run(&mut job, &[(true, 3, 3, true)]), [true]);
    }

    #[test]
    fn a_look_under_way_as_the_command_ended_decides_nothing() {
        let mut job = Job::new(Doing::LogIn);
        // Look 4 had begun when the command ended. Its no, however late or often read, isn't one.
        run(&mut job, &[(true, 4, 3, false), (true, 4, 4, false), (true, 5, 4, false), (true, 6, 4, false)]);
        assert!(job.settling());
        // One begun after it can be too early still: the keychain takes a moment.
        run(&mut job, &[(true, 6, 5, false), (true, 6, 5, false)]);
        assert!(job.settling());
        assert_eq!(run(&mut job, &[(true, 7, 6, true)]), [true]);
    }

    #[test]
    fn a_login_that_was_cancelled_failed_after_two_looks() {
        let mut job = Job::new(Doing::LogIn);
        run(&mut job, &[(true, 1, 1, false), (true, 2, 2, false)]);
        assert!(!job.failed());
        run(&mut job, &[(true, 3, 3, false)]);
        assert!(job.failed() && !job.settling());
    }

    #[test]
    fn found_after_it_failed_it_worked_after_all() {
        for doing in [Doing::LogIn, Doing::Install] {
            let mut job = Job::failed_to_start(doing);
            assert_eq!(run(&mut job, &[(true, 9, 9, false), (true, 10, 10, true)]), [false, true]);
        }
    }

    #[test]
    fn a_slow_shell_fails_nothing() {
        let mut job = Job::new(Doing::LogIn);
        for look in 1..500 {
            assert!(!job.look(Look { ended: false, started: look, answered: look, there: false }));
        }
        assert!(!job.failed() && !job.settling());
    }

    #[test]
    fn an_install_is_left_to_finish() {
        let mut job = Job::new(Doing::Install);
        assert_eq!(run(&mut job, &[(false, 3, 3, true), (true, 4, 3, true)]), [false, true]);
        let mut login = Job::new(Doing::LogIn);
        assert_eq!(run(&mut login, &[(false, 3, 3, true)]), [true], "a login that landed is done");
    }

    #[test]
    fn the_command_shows_then_runs() {
        assert_eq!(shown_and_run("codex login"), "printf '%s\\n' '$ codex login'; codex login");
        assert_eq!(shown_and_run("echo 'a'"), "printf '%s\\n' '$ echo '\\''a'\\'''; echo 'a'");
        let output = std::process::Command::new("/bin/sh").args(["-c", &shown_and_run("echo 'a'")]).output();
        assert_eq!(output.expect("a shell").stdout, b"$ echo 'a'\na\n");
        assert!(only_shown("codex login").ends_with("; cat"));
    }
}
