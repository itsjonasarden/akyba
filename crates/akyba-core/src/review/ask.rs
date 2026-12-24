//! Asking a second agent about a branch: a review that looks for what breaks (findings), or a guide
//! that reads the branch in order (chapters). The same for Claude Code, Codex and Antigravity: each
//! runs headless, once, in a worktree of its own at the branch as it is now, may read but not change
//! anything, and answers in a JSON schema. It's started the way an assistant's triage is
//! (`assistants::engine`): `claude -p` with `--json-schema`, `codex exec --json` with `--output-schema`,
//! `agy` in print mode with `--json-schema`, and its stream read back by the same parser.
//!
//! What keeps each one to reading: Claude Code is in plan mode with only its reading tools; Codex
//! runs in its read-only sandbox; Antigravity is in plan mode, its commands and servers denied, and
//! a hook in the worktree refuses every tool but its reading ones. Claude Code and Codex keep no
//! session of the run; Antigravity has no way not to, so its run is in its history (`docs/agents.md`).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::{Value, json};

use super::model::Subject;
use crate::agents::Agent;
use crate::assistants::engine::{self, Invocation};
use crate::assistants::wire::Stop;

/// What the second agent is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Purpose {
    /// What breaks: findings with a severity and how each fails.
    Findings,
    /// A guide through the branch: what changed, the path through the code, chapters of files.
    Guide,
}

impl Purpose {
    fn name(self) -> &'static str {
        match self {
            Self::Findings => "findings",
            Self::Guide => "guide",
        }
    }
}

/// How long a review may take before it's stopped: reading a large branch takes a while.
const TIME: Duration = Duration::from_mins(15);

/// How much of the patch the prompt carries: beyond it, the agent reads the files themselves.
const PATCH_LIMIT: usize = 120_000;

/// The message the run starts with. `range` says in words what's being reviewed ("the whole
/// branch, uncommitted changes included"), `patch` is its diff, and `dismissed` the headlines of
/// findings the person already set aside, so they aren't found again.
#[must_use]
pub fn prompt(purpose: Purpose, subject: &Subject, range: &str, patch: &str, dismissed: &[String]) -> String {
    let mut prompt = format!(
        "You are reviewing the branch {branch}, which goes into {base}, in the folder you are in: its files are \
         as the branch has them now. What to look at: {range}. Read whatever code you need. Don't change \
         any file, and don't run anything that would.\n\n",
        branch = subject.branch,
        base = subject.base,
    );
    match purpose {
        Purpose::Findings => {
            prompt.push_str(
                "Find the bugs this change brings: code that does the wrong thing for some input, a case it \
                 forgets, a crash, lost data, a security hole, a race. Not style, naming or taste, and nothing \
                 the change didn't touch. For each: the file (its path from the folder you're in), the line on \
                 the new side, a severity (high: people lose work or data or are blocked; medium: something \
                 visibly wrong; low: an edge case), a confidence (proven: you can say the input and what \
                 happens; worth_checking: it looks wrong but you couldn't show it), a one-line headline, and \
                 the scenario: what input, what happens. When you find nothing, answer an empty list.\n",
            );
            if !dismissed.is_empty() {
                prompt.push_str("\nThese were already looked at and set aside; don't report them again:\n");
                for headline in dismissed {
                    prompt.push_str("- ");
                    prompt.push_str(headline);
                    prompt.push('\n');
                }
            }
        }
        Purpose::Guide => prompt.push_str(
            "Write a guide for someone about to read this change: a title, one or two sentences on what \
             changed and why, the path through the code before and after as a few short steps (each a \
             code-ish label such as a route, a function or a state, and a few words; mark the step where \
             it went wrong before, and the steps after that work as they did before), and chapters in the order to read them, each a title, one sentence \
             on what that part does, and its files from the diff (paths from the folder you're in), the \
             most important first. Every changed file belongs to one chapter. Leave out tests and \
             generated files.\n",
        ),
    }
    prompt.push_str("\nThe diff:\n");
    prompt.push_str(&fit(patch, PATCH_LIMIT));
    prompt
}

/// `patch` cut to about `limit` bytes, so a large branch's prompt stays within what an agent takes
/// on its command line and reads well: whole when it fits; otherwise every file listed with what it
/// changed, generated and lock files left out, and each other file's part given an even share of
/// the room (a small file whole, a large one cut where a line ends, with a note to read the rest in
/// the folder).
#[must_use]
pub fn fit(patch: &str, limit: usize) -> String {
    if patch.len() <= limit {
        return patch.to_owned();
    }
    let sections = sections(patch);
    let mut out = format!(
        "[The diff is too large to give whole: {} files. Each file's part follows, cut short where it's long; \
         read the rest of a file in the folder.]\n",
        sections.len()
    );
    // Every file named, as long as the list itself leaves room for the diff.
    let list_room = limit / 4;
    let mut listed = 0;
    for section in &sections {
        let line = format!("- {} (+{} -{})\n", section.path, section.added, section.removed);
        if out.len() + line.len() > list_room {
            break;
        }
        out.push_str(&line);
        listed += 1;
    }
    if listed < sections.len() {
        let _ = writeln!(out, "- and {} more files", sections.len() - listed);
    }
    let read: Vec<&Section> =
        sections.iter().filter(|section| super::files::kind(&section.path).counted() || section.is_test()).collect();
    let left_out = sections.len() - read.len();
    if left_out > 0 {
        let _ = writeln!(out, "[{left_out} generated and lock files aren't shown.]");
    }
    // An even share each, what a small file doesn't use going to the larger ones after it.
    // Room for each cut file's note is kept aside first.
    let mut room = limit.saturating_sub(out.len() + read.len() * NOTE_ROOM);
    let mut by_size: Vec<&Section> = read.clone();
    by_size.sort_by_key(|section| section.text.len());
    let mut shares = std::collections::HashMap::new();
    for (at, section) in by_size.iter().enumerate() {
        let share = room / (by_size.len() - at);
        let given = section.text.len().min(share);
        room -= given;
        shares.insert(section.path.as_str(), given);
    }
    for section in read {
        out.push_str(&cut(&section.text, shares.get(section.path.as_str()).copied().unwrap_or(0)));
    }
    out
}

/// The most a cut file's note takes ("[1234 more lines of this file; …]").
const NOTE_ROOM: usize = 64;

/// One file's part of a patch.
struct Section {
    path: String,
    text: String,
    added: usize,
    removed: usize,
}

impl Section {
    fn is_test(&self) -> bool {
        super::files::kind(&self.path) == super::model::FileKind::Test
    }
}

/// The patch's files, each with its part, in its order.
fn sections(diff: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for line in diff.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let path = rest.trim_end().rsplit_once(" b/").map_or(rest.trim_end(), |(_, path)| path).to_owned();
            sections.push(Section { path, text: String::new(), added: 0, removed: 0 });
        }
        let Some(section) = sections.last_mut() else { continue };
        if line.starts_with('+') && !line.starts_with("+++") {
            section.added += 1;
        } else if line.starts_with('-') && !line.starts_with("---") {
            section.removed += 1;
        }
        section.text.push_str(line);
    }
    sections
}

/// A file's part cut to `room` bytes at the end of a line, with how much is left out; its header
/// always stays, so the agent knows the file is there.
fn cut(text: &str, room: usize) -> String {
    if text.len() <= room {
        return text.to_owned();
    }
    let header = text.find("\n@@").map_or(text.len(), |at| at + 1);
    let mut end = room.max(header).min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let end = text[..end].rfind('\n').map_or(header, |at| (at + 1).max(header));
    let left = text[end..].lines().count();
    format!("{}[{left} more lines of this file; read it in the folder.]\n", &text[..end])
}

/// The JSON schema of the answer, strict enough for Codex's `--output-schema` (every property
/// required, nothing else allowed).
#[must_use]
pub fn schema(purpose: Purpose) -> Value {
    let text = json!({"type": "string"});
    match purpose {
        Purpose::Findings => json!({
            "type": "object",
            "properties": {"findings": {"type": "array", "items": {
                "type": "object",
                "properties": {
                    "path": text,
                    "line": {"type": "integer"},
                    "severity": {"type": "string", "enum": ["high", "medium", "low"]},
                    "confidence": {"type": "string", "enum": ["proven", "worth_checking"]},
                    "headline": text,
                    "scenario": text,
                },
                "required": ["path", "line", "severity", "confidence", "headline", "scenario"],
                "additionalProperties": false,
            }}},
            "required": ["findings"],
            "additionalProperties": false,
        }),
        Purpose::Guide => {
            let steps = json!({"type": "array", "items": {
                "type": "object",
                "properties": {"label": text, "words": text, "wrong": {"type": "boolean"}, "same": {"type": "boolean"}},
                "required": ["label", "words", "wrong", "same"],
                "additionalProperties": false,
            }});
            json!({
                "type": "object",
                "properties": {
                    "title": text,
                    "summary": text,
                    "before": steps,
                    "after": steps,
                    "chapters": {"type": "array", "items": {
                        "type": "object",
                        "properties": {"title": text, "about": text, "files": {"type": "array", "items": text}},
                        "required": ["title", "about", "files"],
                        "additionalProperties": false,
                    }},
                },
                "required": ["title", "summary", "before", "after", "chapters"],
                "additionalProperties": false,
            })
        }
    }
}

/// Claude Code's tools that only read.
const CLAUDE_READS: &str = "Read,Grep,Glob";

/// Codex's ways to do things that a review has no use for. Its shell stays: it reads files with it,
/// and the read-only sandbox stops anything it runs from writing.
const CODEX_OFF: [&str; 8] =
    ["apps", "plugins", "browser_use", "computer_use", "image_generation", "multi_agent", "goals", "view_image"];

/// Antigravity's tools that only read, the ones its hook lets through, and `finish`, which hands
/// over the answer.
const ANTIGRAVITY_READS: [&str; 8] = [
    "view_file",
    "view_file_outline",
    "view_code_item",
    "list_dir",
    "grep_search",
    "find_by_name",
    "codebase_search",
    "finish",
];

/// Where Antigravity reads hooks from in the folder it runs in.
const ANTIGRAVITY_HOOKS: &str = ".agents/hooks.json";

/// What the hook says when it refuses a tool.
const REFUSED: &str = "A review only reads.";

/// The hook Antigravity runs before each tool: its reading tools go through, everything else is
/// refused, a tool it doesn't know included. Antigravity runs a tool whose hook breaks, so this uses
/// only what macOS always has, and refuses whatever it can't read.
fn antigravity_hook() -> String {
    let reads = ANTIGRAVITY_READS.join("|");
    let command = format!(
        "name=$(/usr/bin/plutil -extract toolCall.name raw -o - - 2>/dev/null)\n\
         case \"$name\" in\n  {reads}) printf '%s' '{{}}' ;;\n  \
         *) printf '%s' '{{\"decision\":\"deny\",\"reason\":\"{REFUSED}\"}}' ;;\nesac\nexit 0"
    );
    let hook = json!({"matcher": "*", "hooks": [{"type": "command", "command": command, "timeout": 20}]});
    json!({"akyba-review": {"PreToolUse": [hook]}}).to_string()
}

/// The command a review runs in `worktree`, with the files to write before it starts (Codex's
/// schema, Antigravity's hook). `schema_file` is where Codex's schema goes: outside the worktree, so
/// the agent doesn't take it for part of the branch.
#[must_use]
pub fn invocation(agent: Agent, purpose: Purpose, worktree: &Path, prompt: &str, schema_file: &Path) -> Invocation {
    let schema = schema(purpose).to_string();
    let mut run = Invocation {
        program: agent.program().to_owned(),
        args: Vec::new(),
        env: Vec::new(),
        cwd: worktree.to_owned(),
        files: Vec::new(),
    };
    let args = |run: &mut Invocation, args: &[&str]| run.args.extend(args.iter().map(|arg| (*arg).to_owned()));
    match agent {
        Agent::Claude => {
            args(&mut run, &["-p", "--output-format", "stream-json", "--verbose", "--disable-slash-commands"]);
            // Reading tools only, in plan mode, and none of the person's settings, hooks or servers.
            args(&mut run, &["--permission-mode", "plan", "--tools", CLAUDE_READS, "--permission-prompts", "none"]);
            args(&mut run, &["--setting-sources", "", "--strict-mcp-config", "--no-session-persistence"]);
            args(&mut run, &["--json-schema", &schema, "--", prompt]);
            // The person's memory is for their own sessions; the repository's instructions still count.
            run.env.push(("CLAUDE_CODE_DISABLE_AUTO_MEMORY".to_owned(), "1".to_owned()));
        }
        Agent::Codex => {
            run.files.push((schema_file.to_owned(), schema));
            let folder = worktree.to_string_lossy();
            args(&mut run, &["exec", "--json", "--ephemeral", "--ignore-user-config", "--no-subagents"]);
            args(&mut run, &["-s", "read-only", "-C", &folder]);
            for feature in CODEX_OFF {
                args(&mut run, &["--disable", feature]);
            }
            args(&mut run, &["-c", r#"web_search="disabled""#, "-c", r#"approval_policy="never""#]);
            args(&mut run, &["--output-schema", &schema_file.to_string_lossy(), "--", prompt]);
        }
        Agent::Antigravity => {
            run.files.push((worktree.join(ANTIGRAVITY_HOOKS), antigravity_hook()));
            args(&mut run, &["--output-format", "stream-json", "--no-server", "--disable-slash-commands", "--sandbox"]);
            let deny = json!({"permissions": {"deny": ["mcp(*)", "command(*)"]}}).to_string();
            args(&mut run, &["--mode", "plan", "--settings", &deny, "--json-schema", &schema]);
            // `-p` takes the prompt as its value, so it comes last, with it.
            run.args.push(format!("--print={prompt}"));
        }
    }
    run
}

/// [`invocation`] as a command ready to start, once its files are written.
#[must_use]
pub fn command(agent: Agent, purpose: Purpose, worktree: &Path, prompt: &str, schema_file: &Path) -> Command {
    let run = invocation(agent, purpose, worktree, prompt, schema_file);
    let mut command = Command::new(&run.program);
    command.args(&run.args).envs(run.env.iter().map(|(name, value)| (name, value))).current_dir(&run.cwd);
    command
}

/// The command as a person would type it, each word quoted for the shell where it needs to be, to
/// show what a review will run.
#[must_use]
pub fn command_line(run: &Invocation) -> String {
    let quote = |word: &str| {
        if !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=,:@".contains(c)) {
            word.to_owned()
        } else {
            format!("'{}'", word.replace('\'', r"'\''"))
        }
    };
    let env = run.env.iter().map(|(name, value)| format!("{name}={}", quote(value)));
    let words = std::iter::once(quote(&run.program)).chain(run.args.iter().map(|arg| quote(arg)));
    env.chain(words).collect::<Vec<_>>().join(" ")
}

/// The answer out of an agent's whole stream: the JSON its schema asked for when it gave it, else
/// the text of its last message, which the parsers read leniently.
///
/// # Errors
/// Why the run failed, in the agent's words.
pub fn answer(agent: Agent, stream: &str) -> Result<String, String> {
    answer_of(engine::parse(agent, stream))
}

fn answer_of(result: engine::RunResult) -> Result<String, String> {
    if let Some(error) = result.error {
        return Err(error);
    }
    Ok(result.json.map_or(result.text, |json| json.to_string()))
}

/// Runs a review of `purpose` on `agent` in `worktree` with the login `path_env`, and an account's
/// folder (`CLAUDE_CONFIG_DIR` and its path) when it isn't the main login. Blocks for as long as the
/// review takes: the app calls it off the main thread.
///
/// # Errors
/// Why it failed, in words for the person.
pub fn run(
    agent: Agent,
    purpose: Purpose,
    worktree: &Path,
    prompt: &str,
    path_env: &str,
    account: Option<(&str, &Path)>,
) -> Result<String, String> {
    run_until(agent, purpose, worktree, prompt, path_env, account, &Stop::default())
}

/// [`run`], stopped early when `stop` is asked: the person stopped it.
///
/// # Errors
/// Why it failed, in words for the person.
pub fn run_until(
    agent: Agent,
    purpose: Purpose,
    worktree: &Path,
    prompt: &str,
    path_env: &str,
    account: Option<(&str, &Path)>,
    stop: &Stop,
) -> Result<String, String> {
    let scratch = std::env::temp_dir().join(format!(
        "{}-review-ask-{}",
        crate::channel::Channel::current().slug(),
        engine::new_session_id()
    ));
    let mut run =
        invocation(agent, purpose, worktree, prompt, &scratch.join(format!("{}-schema.json", purpose.name())));
    if let Some((variable, folder)) = account {
        run.env.push((variable.to_owned(), folder.to_string_lossy().into_owned()));
    }
    let result = crate::assistants::runner::run_until(agent, &run, path_env, TIME, stop);
    let _ = std::fs::remove_dir_all(&scratch);
    answer_of(result)
}

/// The agent that reviews by default: one of another kind than the `author`, which sees what the
/// author's kind is blind to, when one is installed; else the author's own kind in a fresh run.
#[must_use]
pub fn default_reviewer(author: Agent, installed: &[Agent]) -> Option<Agent> {
    Agent::ALL
        .into_iter()
        .find(|agent| *agent != author && installed.contains(agent))
        .or_else(|| installed.contains(&author).then_some(author))
}

/// A worktree for reviews of `branch`, detached at what the branch has now: when `checkout` is on
/// it, its files as they are, uncommitted and new ones included; otherwise the branch's last commit.
/// It's kept under the temporary folder and moved to the new state on the next review, so a review
/// starts without checking everything out again. Blocks.
///
/// # Errors
/// What git said, in words.
pub fn worktree(checkout: &Path, branch: &str) -> Result<PathBuf, String> {
    let root = std::env::temp_dir().join(format!("{}-review", crate::channel::Channel::current().slug()));
    worktree_in(&root, checkout, branch)
}

fn worktree_in(root: &Path, checkout: &Path, branch: &str) -> Result<PathBuf, String> {
    let current = git(checkout, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_default();
    let commit = if current == branch {
        crate::grid::snapshot::take(checkout, &format!("review-ask/{branch}"))?.commit
    } else {
        git(checkout, &["rev-parse", "--verify", "--quiet", &format!("{branch}^{{commit}}")])
            .ok_or_else(|| format!("There's no branch {branch}."))?
    };
    let repo = crate::git::main_worktree(checkout).unwrap_or_else(|| checkout.to_owned());
    let folder = root.join(folder_name(&repo, branch));
    if folder.join(".git").exists() && git(&folder, &["rev-parse", "--git-dir"]).is_some() {
        git_or_say(&folder, &["checkout", "--quiet", "--detach", "--force", &commit])?;
        // What the last review left (Antigravity's hook) goes; what git ignores stays, for speed.
        git_or_say(&folder, &["clean", "-ffdq"])?;
        return Ok(folder);
    }
    // A folder the temporary cleaner half took, or git's note of one: both go before it's made again.
    let _ = std::fs::remove_dir_all(&folder);
    let _ = git(&repo, &["worktree", "prune"]);
    std::fs::create_dir_all(root).map_err(|error| format!("Couldn't make {}: {error}", root.display()))?;
    git_or_say(&repo, &["worktree", "add", "--quiet", "--detach", &folder.to_string_lossy(), &commit])?;
    Ok(folder)
}

/// A folder name for one repository's branch: readable, and apart from another repository's branch
/// of the same name.
fn folder_name(repo: &Path, branch: &str) -> String {
    use sha2::Digest as _;
    let digest = sha2::Sha256::digest(repo.to_string_lossy().as_bytes());
    let key = super::findings::hex(&digest[..4]);
    let name = repo.file_name().map_or_else(|| "repo".into(), |name| name.to_string_lossy().into_owned());
    format!("{}-{}-{key}", crate::git::branch_for(&name), crate::git::branch_for(branch))
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let output = crate::git::command(dir).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn git_or_say(dir: &Path, args: &[&str]) -> Result<(), String> {
    let output = crate::git::command(dir).args(args).output().map_err(|error| format!("git could not run: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).lines().next().unwrap_or("git failed").trim().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn subject() -> Subject {
        Subject {
            repo: PathBuf::from("/code/acme-web"),
            checkout: PathBuf::from("/code/acme-web"),
            branch: "abc-123".to_owned(),
            base: "main".to_owned(),
            pull_request: None,
        }
    }

    #[test]
    fn the_prompt_carries_the_diff_and_what_was_set_aside() {
        let dismissed = ["An empty cart divides by zero".to_owned()];
        let patch = "+++ b/src/cart.ts\n+return sum / items.length;\n";
        let findings = prompt(Purpose::Findings, &subject(), "the whole branch", patch, &dismissed);
        assert!(findings.contains("abc-123") && findings.contains("main") && findings.contains("the whole branch"));
        assert!(findings.contains("- An empty cart divides by zero") && findings.ends_with(patch), "{findings}");
        // A guide has nothing to set aside.
        assert!(!prompt(Purpose::Guide, &subject(), "the whole branch", patch, &dismissed).contains("set aside"));
    }

    /// A made-up file's part of a patch: `lines` added lines.
    fn file_patch(path: &str, lines: usize) -> String {
        let mut part = format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1,0 +1,{lines} @@\n");
        for at in 0..lines {
            let _ = writeln!(part, "+const line{at} = 'é {at}';");
        }
        part
    }

    #[test]
    fn a_huge_branch_fits_the_prompt_with_every_file_named() {
        let small = file_patch("src/cart.ts", 3);
        assert_eq!(fit(&small, PATCH_LIMIT), small, "a patch that fits is given whole");
        // 186 files and 19,000 lines, one of them a large generated file and one very large.
        let mut whole = String::new();
        let mut paths = Vec::new();
        for at in 0..184 {
            let path = format!("packages/storefront/src/components/checkout-experience/step-{at:03}/index.ts");
            whole.push_str(&file_patch(&path, 60));
            paths.push(path);
        }
        whole.push_str(&file_patch("src/huge.ts", 7000));
        whole.push_str(&file_patch("pnpm-lock.yaml", 900));
        whole.insert_str(0, &small);
        assert!(whole.len() > 4 * PATCH_LIMIT);
        let fitted = prompt(Purpose::Guide, &subject(), "the whole branch", &whole, &[]);
        assert!(fitted.len() < PATCH_LIMIT + 3000, "{} bytes", fitted.len());
        assert!(fitted.contains("too large to give whole: 187 files"));
        assert!(fitted.contains("[1 generated and lock files aren't shown.]"));
        assert!(!fitted.contains("+++ b/pnpm-lock.yaml"), "the lock file's lines are left out");
        assert!(fitted.contains(&small), "a small file is whole");
        // Every file keeps its header, and the long one says how much is cut.
        for path in paths.iter().chain([&"src/huge.ts".to_owned()]) {
            assert!(fitted.contains(&format!("+++ b/{path}\n")), "{path}");
        }
        assert!(fitted.contains("more lines of this file; read it in the folder.]"));
        assert!(fitted.contains("- src/huge.ts (+7000 -0)"));
    }

    fn after<'a>(run: &'a Invocation, flag: &str) -> &'a str {
        run.args.iter().position(|arg| arg == flag).map(|at| run.args[at + 1].as_str()).unwrap_or_default()
    }

    #[test]
    fn every_agent_only_reads_and_keeps_no_session_where_it_can() {
        let worktree = Path::new("/tmp/akyba-review/acme-web-abc-123-1a2b3c4d");
        let schema_file = Path::new("/tmp/akyba-review-ask-1/findings-schema.json");
        for agent in Agent::ALL {
            let run = invocation(agent, Purpose::Findings, worktree, "--looks like a flag", schema_file);
            let words = run.args.join(" ");
            assert_eq!(run.cwd, worktree, "{}", agent.name());
            assert!(!words.contains("dangerously") && !words.contains("bypass"), "{words}");
            assert!(!words.contains("resume") && !words.contains("--session-id"), "{words}");
            // The prompt is never read as a flag.
            let last = run.args.last().expect("a prompt");
            assert!(last.ends_with("--looks like a flag"), "{last}");
            match agent {
                Agent::Claude => {
                    assert_eq!((after(&run, "--permission-mode"), after(&run, "--tools")), ("plan", "Read,Grep,Glob"));
                    assert_eq!(after(&run, "--setting-sources"), "");
                    assert!(words.contains("--no-session-persistence") && words.contains("--strict-mcp-config"));
                    assert_eq!(
                        serde_json::from_str::<Value>(after(&run, "--json-schema")).ok(),
                        Some(schema(Purpose::Findings))
                    );
                    assert_eq!(run.args[run.args.len() - 2], "--");
                }
                Agent::Codex => {
                    assert_eq!((after(&run, "-s"), after(&run, "-C")), ("read-only", worktree.to_str().expect("text")));
                    assert!(words.contains("--ephemeral") && words.contains("--ignore-user-config"), "{words}");
                    assert!(words.contains(r#"web_search="disabled""#) && words.contains("--disable apps"));
                    assert_eq!(after(&run, "--output-schema"), schema_file.to_str().expect("text"));
                    let (path, text) = &run.files[0];
                    assert_eq!(
                        (path.as_path(), serde_json::from_str::<Value>(text).ok()),
                        (schema_file, Some(schema(Purpose::Findings)))
                    );
                    assert_eq!(run.args[run.args.len() - 2], "--");
                }
                Agent::Antigravity => {
                    assert_eq!(after(&run, "--mode"), "plan");
                    assert!(words.contains(r#""deny":["mcp(*)","command(*)"]"#) && words.contains("--sandbox"));
                    assert!(words.contains("--json-schema") && last.starts_with("--print="), "{words}");
                    assert!(run.files.iter().any(|(path, _)| path == &worktree.join(ANTIGRAVITY_HOOKS)));
                }
            }
        }
    }

    /// Asks Antigravity's review hook, as Antigravity would, whether it may use `tool`.
    fn hook_lets(tool: &str) -> bool {
        let hooks: Value = serde_json::from_str(&antigravity_hook()).expect("JSON");
        let hook = &hooks["akyba-review"]["PreToolUse"][0];
        assert_eq!(hook["matcher"], "*");
        let mut child = Command::new("/bin/sh")
            .args(["-c", hook["hooks"][0]["command"].as_str().expect("a command")])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("runs");
        let asked = json!({"toolCall": {"name": tool, "args": {"AbsolutePath": "/tmp/x"}}});
        let _ = std::io::Write::write_all(&mut child.stdin.take().expect("piped"), asked.to_string().as_bytes());
        let answer = child.wait_with_output().expect("ends");
        assert!(answer.status.success(), "a hook that fails is one that lets through");
        match serde_json::from_slice::<Value>(&answer.stdout).expect("JSON") {
            answer if answer == json!({}) => true,
            answer => {
                assert_eq!((answer["decision"].as_str(), answer["reason"].as_str()), (Some("deny"), Some(REFUSED)));
                false
            }
        }
    }

    #[test]
    fn antigravitys_hook_lets_it_read_and_nothing_else() {
        for tool in ["view_file", "grep_search", "list_dir", "finish"] {
            assert!(hook_lets(tool), "{tool}");
        }
        for tool in
            ["write_to_file", "replace_file_content", "run_command", "call_mcp_tool", "search_web", "teleport", ""]
        {
            assert!(!hook_lets(tool), "{tool}");
        }
    }

    #[test]
    fn a_review_runs_on_every_agent_and_hands_back_its_answer() {
        let streams = [
            (Agent::Claude, include_str!("../../tests/fixtures/review/claude-findings.jsonl")),
            (Agent::Codex, include_str!("../../tests/fixtures/review/codex-findings.jsonl")),
            (Agent::Antigravity, include_str!("../../tests/fixtures/review/antigravity-findings.jsonl")),
        ];
        for (agent, stream) in streams {
            let dir = tempfile::tempdir().expect("a temp dir");
            let (bin, worktree, account) =
                (dir.path().join("bin"), dir.path().join("worktree"), dir.path().join("account"));
            std::fs::create_dir_all(&bin).and_then(|()| std::fs::create_dir_all(&worktree)).expect("folders");
            crate::assistants::runner::tests::fake_agent(&bin, agent, stream);
            let path = format!("{}:/usr/bin:/bin", bin.display());
            let account = Some(("CLAUDE_CONFIG_DIR", account.as_path()));
            let answer = run(agent, Purpose::Findings, &worktree, "Review this.", &path, account).expect("an answer");
            let answer: Value = serde_json::from_str(&answer).expect("JSON");
            assert_eq!(answer["findings"][0]["path"], "src/cart.ts", "{}", agent.name());
            let read = |name: &str| {
                std::fs::read_to_string(bin.join(format!("{}-{name}.txt", agent.program()))).expect("written")
            };
            assert!(read("args").lines().any(|line| line.ends_with("Review this.")), "{}", agent.name());
            assert!(read("env").contains("CLAUDE_CONFIG_DIR="), "{}", agent.name());
            assert_eq!(worktree.join(ANTIGRAVITY_HOOKS).exists(), agent == Agent::Antigravity);
        }
        let failed = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"Credit balance is too low"}"#;
        assert_eq!(answer(Agent::Claude, failed), Err("Credit balance is too low".to_owned()));
        for agent in Agent::ALL {
            assert!(answer(agent, "").is_err(), "{}", agent.name());
        }
    }

    #[test]
    fn the_default_reviewer_is_another_kind_when_there_is_one() {
        use Agent::{Antigravity, Claude, Codex};
        assert_eq!(default_reviewer(Claude, &[Claude, Codex, Antigravity]), Some(Codex));
        assert_eq!(default_reviewer(Codex, &[Claude, Codex]), Some(Claude));
        assert_eq!(default_reviewer(Antigravity, &[Antigravity, Codex]), Some(Codex));
        assert_eq!(default_reviewer(Claude, &[Claude]), Some(Claude));
        assert_eq!(default_reviewer(Codex, &[]), None);
    }

    fn git_in(dir: &Path, args: &[&str]) -> String {
        let output = crate::git::command(dir).args(args).output().expect("git runs");
        assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    #[test]
    fn the_worktree_holds_the_branch_as_it_is_and_follows_it() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let (repo, root) = (dir.path().join("acme-web"), dir.path().join("reviews"));
        std::fs::create_dir_all(&repo).expect("folder");
        git_in(&repo, &["init", "-q", "-b", "main"]);
        git_in(&repo, &["config", "user.email", "test@example.com"]);
        git_in(&repo, &["config", "user.name", "Test"]);
        std::fs::write(repo.join("cart.ts"), "v1\n").expect("write");
        git_in(&repo, &["add", "."]);
        git_in(&repo, &["commit", "-q", "-m", "start"]);
        git_in(&repo, &["checkout", "-q", "-b", "abc-123"]);
        // Uncommitted and new files are part of what's reviewed.
        std::fs::write(repo.join("cart.ts"), "v2\n").expect("write");
        std::fs::write(repo.join("new.ts"), "new\n").expect("write");
        let folder = worktree_in(&root, &repo, "abc-123").expect("a worktree");
        assert!(folder.starts_with(&root));
        let read = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap_or_default();
        assert_eq!((read("cart.ts").as_str(), read("new.ts").as_str()), ("v2\n", "new\n"));
        assert_eq!(git_in(&repo, &["status", "--porcelain"]), "M cart.ts\n?? new.ts", "the checkout is left alone");
        // The next review moves the same worktree, and what the last one left is gone.
        std::fs::write(folder.join("left.txt"), "left").expect("write");
        std::fs::write(repo.join("cart.ts"), "v3\n").expect("write");
        assert_eq!(worktree_in(&root, &repo, "abc-123").expect("again"), folder);
        assert_eq!(read("cart.ts"), "v3\n");
        assert!(!folder.join("left.txt").exists());
        // A branch that isn't checked out is reviewed at its last commit.
        git_in(&repo, &["stash", "-u", "-q"]);
        git_in(&repo, &["checkout", "-q", "main"]);
        worktree_in(&root, &repo, "abc-123").expect("from main");
        assert_eq!((read("cart.ts").as_str(), folder.join("new.ts").exists()), ("v1\n", false));
        assert!(worktree_in(&root, &repo, "no-such-branch").is_err());
    }
}
