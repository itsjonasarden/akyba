//! Runs one headless turn: writes the files it needs, starts the agent with its environment in the
//! assistant's work folder, reads its stream until it ends or its time is up, and reads the result
//! the same way for every agent. Blocks: the app calls it off the main thread.

use std::io::Read as _;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use super::engine::{Invocation, RunResult, parse};
use crate::agents::Agent;

/// What a pane's agent leaves in the environment of what Akyba starts from it (a build run in one of
/// its own panes): an assistant's agent must not take itself for that session, nor load its plugin.
const LEFT_BEHIND: [&str; 12] = [
    "AKYBA_SOCKET",
    "AKYBA_PANE_ID",
    "AKYBA_PORT",
    "AKYBA_MCP",
    "CLAUDECODE",
    "CLAUDE_CODE_PLUGIN_DIRS",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS",
];

/// Writes the files a run needs before it starts.
///
/// # Errors
/// Which couldn't be written, in words.
pub(super) fn write_files(invocation: &Invocation) -> Result<(), String> {
    for (path, text) in &invocation.files {
        super::home::write_atomic(path, text.as_bytes())
            .map_err(|error| format!("Couldn't write {}: {error}", path.display()))?;
    }
    Ok(())
}

/// The command for `invocation` with the login `PATH`, its output read by Akyba.
pub(super) fn command(invocation: &Invocation, path_env: &str) -> Command {
    let mut command = Command::new(&invocation.program);
    for name in LEFT_BEHIND {
        command.env_remove(name);
    }
    command
        .args(&invocation.args)
        .envs(invocation.env.iter().map(|(name, value)| (name, value)))
        .env("PATH", path_env)
        .current_dir(&invocation.cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // A group of its own, so stopping it stops what it started too.
        .process_group(0);
    command
}

/// Runs `invocation` of `agent` with the login `PATH`, stopping it after `timeout`.
#[must_use]
pub fn run(agent: Agent, invocation: &Invocation, path_env: &str, timeout: Duration) -> RunResult {
    if let Err(why) = write_files(invocation) {
        return failed(why);
    }
    let spawned = command(invocation, path_env).stdin(Stdio::null()).spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => return failed(format!("{} didn't start: {error}", agent.name())),
    };
    let (Some(mut stdout), Some(mut stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return failed("No output to read.".to_owned());
    };
    let (sender, received) = mpsc::channel();
    std::thread::spawn(move || {
        let mut output = String::new();
        let _ = stdout.read_to_string(&mut output);
        let _ = sender.send(output);
    });
    // Read alongside, so a chatty stderr never fills its pipe and stalls the agent.
    let (errors, said) = mpsc::channel();
    std::thread::spawn(move || {
        let mut output = String::new();
        let _ = stderr.read_to_string(&mut output);
        let _ = errors.send(output);
    });
    let Ok(output) = received.recv_timeout(timeout) else {
        stop(&mut child);
        return failed(format!(
            "{} took longer than {} minutes and was stopped.",
            agent.name(),
            timeout.as_secs() / 60
        ));
    };
    let status = child.wait();
    let mut result = parse(agent, &output);
    if result.error.is_some() && !status.is_ok_and(|status| status.success()) {
        // Not for long: something the agent left behind may hold its stderr open.
        let said = said.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
        let last = said.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or_default().trim();
        if !last.is_empty() && result.text.is_empty() {
            result.error = Some(last.chars().take(300).collect());
        }
    }
    result
}

/// Stops an agent and everything it started (its MCP servers, a shell).
pub(super) fn stop(child: &mut Child) {
    let _ = Command::new("/bin/kill").args(["-KILL", "--", &format!("-{}", child.id())]).output();
    let _ = child.kill();
    let _ = child.wait();
}

fn failed(why: String) -> RunResult {
    RunResult { error: Some(why), ..RunResult::default() }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::assistants::engine::{Request, RunKind, invocation};
    use std::path::Path;

    /// A stand-in for an agent's CLI: prints `stream` and writes the arguments it got to
    /// `args.txt` beside itself, so a test sees exactly what Akyba ran.
    pub(crate) fn fake_agent(dir: &Path, agent: Agent, stream: &str) {
        let program = dir.join(agent.program());
        let output = dir.join(format!("{}.out", agent.program()));
        std::fs::write(&output, stream).expect("the stream");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{dir}/{name}-args.txt'\nenv > '{dir}/{name}-env.txt'\ncat '{out}'\n",
            dir = dir.display(),
            name = agent.program(),
            out = output.display()
        );
        std::fs::write(&program, script).expect("the script");
        std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
    }

    #[test]
    fn every_agent_runs_in_its_work_folder_and_reads_back_the_same_way() {
        let streams = [
            (Agent::Claude, include_str!("../../tests/fixtures/assistants/claude-triage.jsonl")),
            (Agent::Codex, include_str!("../../tests/fixtures/assistants/codex-triage.jsonl")),
            (Agent::Antigravity, include_str!("../../tests/fixtures/assistants/antigravity-triage.jsonl")),
        ];
        for (agent, stream) in streams {
            let dir = tempfile::tempdir().expect("a temp dir");
            let (bin, work) = (dir.path().join("bin"), dir.path().join("work"));
            std::fs::create_dir_all(&bin).and_then(|()| std::fs::create_dir_all(&work)).expect("folders");
            fake_agent(&bin, agent, stream);
            let schema = crate::assistants::frame::triage_schema();
            let request = Request {
                agent,
                model: None,
                kind: RunKind::Triage,
                prompt: "Sort these.",
                frame: "You are Spool.",
                schema: Some(&schema),
                session: None,
                new_session: None,
                work: &work,
                account: None,
                gateway: None,
                hidden: &[],
            };
            let path = format!("{}:/usr/bin:/bin", bin.display());
            let result = run(agent, &invocation(&request), &path, Duration::from_secs(20));
            assert_eq!(result.error, None, "{}", agent.name());
            assert!(result.json.is_some(), "{}", agent.name());
            assert_eq!(std::fs::read_to_string(work.join("AGENTS.md")).expect("the frame"), "You are Spool.");
            let args = std::fs::read_to_string(bin.join(format!("{}-args.txt", agent.program()))).expect("args");
            assert!(args.lines().any(|line| line.contains("Sort these.")), "{args}");
        }
    }

    #[test]
    fn a_missing_or_hanging_agent_fails_in_words() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let request = Request {
            agent: Agent::Codex,
            model: None,
            kind: RunKind::Chat,
            prompt: "hi",
            frame: "",
            schema: None,
            session: None,
            new_session: None,
            work: dir.path(),
            account: None,
            gateway: None,
            hidden: &[],
        };
        let missing = run(Agent::Codex, &invocation(&request), "/nowhere", Duration::from_secs(5));
        assert!(missing.error.is_some_and(|error| error.contains("didn't start")));
        let program = dir.path().join("codex");
        // It starts something of its own, which must not outlive it.
        let left = dir.path().join("left-behind");
        std::fs::write(&program, format!("#!/bin/sh\n(sleep 2; touch '{}') &\nsleep 30\n", left.display()))
            .expect("script");
        std::fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("executable");
        let path = format!("{}:/usr/bin:/bin", dir.path().display());
        let hung = run(Agent::Codex, &invocation(&request), &path, Duration::from_millis(300));
        assert!(hung.error.is_some_and(|error| error.contains("stopped")));
        std::thread::sleep(Duration::from_millis(2500));
        assert!(!left.exists(), "what it started is stopped with it");
    }
}
