//! Which checkout a pane's agent really works in. A pane's folder is its shell's, and an agent that
//! makes a git worktree and works there never changes it. What says so is the agent's own session,
//! which all three write down as they go: the files it writes, its commits, and the folders its
//! commands run in ([`Trail`]). [`place`] decides from that, and only between the worktrees of the
//! pane's own repository.
//!
//! A look isn't work: reading a file, listing a folder or asking git for its status moves nothing.
//! One piece of work elsewhere doesn't either (a file copied over), two in a row do, and a commit is
//! enough alone, so an agent going back and forth between two folders doesn't flicker. A command left
//! to run where the session already stands says little, and counts only when it's git's own work.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::io::{Read as _, Seek as _};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::agents::Agent;
use crate::git;
use crate::phone::conversation::{antigravity_argument, codex_command, exec_cell_calls};

/// How much of a long session is read the first time, from its end: what the agent did lately.
const FIRST_READ: u64 = 16 * 1024 * 1024;
/// How many steps are kept.
const KEPT: usize = 200;
/// A subagent that wrote nothing for this long is done with its worktree.
const HELPER_WORKS_WITHIN: Duration = Duration::from_mins(30);

/// Something the agent did that says where it works.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// Wrote a file there, or ran something there.
    Worked(PathBuf),
    /// Committed there.
    Committed(PathBuf),
    /// Its session's own folder went from one to the other.
    Moved(PathBuf, PathBuf),
    /// Made a worktree there.
    Made(PathBuf),
    /// Removed the worktree there.
    Removed(PathBuf),
}

/// Where a pane's work is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The top of the checkout, or the pane's folder when it's in no repository.
    pub checkout: PathBuf,
    /// The main checkout of its repository; none outside one.
    pub repo: Option<PathBuf>,
    /// Other worktrees its subagents work in now.
    pub helpers: Vec<PathBuf>,
}

/// The worktrees of each repository, listed once for all the panes looked at together: `git
/// worktree list` says the same from every worktree of a repository.
#[derive(Default)]
pub struct Worktrees(HashMap<PathBuf, Vec<PathBuf>>);

impl Worktrees {
    /// The worktrees still there of the repository `own` is in (`repo`, when it's known).
    fn of(&mut self, own: &Path, repo: Option<&Path>) -> Vec<PathBuf> {
        self.0
            .entry(repo.unwrap_or(own).to_owned())
            .or_insert_with(|| {
                git::worktrees::list(own)
                    .into_iter()
                    .filter(|worktree| !worktree.missing && worktree.path.is_dir())
                    .map(|worktree| worktree.path)
                    .collect()
            })
            .clone()
    }
}

/// Where work in a pane in `folder` happens: the checkout its agent's `trail` leads to, else the
/// folder's own. Runs git: off the main thread.
#[must_use]
pub fn place(folder: &Path, trail: Option<&mut Trail>) -> Place {
    place_among(folder, trail, &mut Worktrees::default())
}

/// [`place`], with the worktrees listed so far by other panes' looks.
#[must_use]
pub fn place_among(folder: &Path, trail: Option<&mut Trail>, worktrees: &mut Worktrees) -> Place {
    let Some(own) = git::toplevel(folder) else {
        return Place { checkout: folder.to_owned(), repo: None, helpers: Vec::new() };
    };
    let repo = git::main_worktree(&own);
    let Some(trail) = trail.filter(|trail| !trail.is_empty()) else {
        return Place { checkout: own, repo, helpers: Vec::new() };
    };
    let worktrees = worktrees.of(&own, repo.as_deref());
    let checkout = trail.checkout(&own, &worktrees);
    let mut helpers: Vec<PathBuf> =
        trail.helpers.values_mut().map(|helper| helper.checkout(&own, &worktrees)).collect();
    helpers.sort();
    helpers.dedup();
    helpers.retain(|helper| *helper != own && *helper != checkout);
    Place { checkout, repo, helpers }
}

/// What an agent's session says about where it works, read from its file as it grows.
pub struct Trail {
    agent: Agent,
    /// The session's own folder, where a command runs that names no other.
    folder: PathBuf,
    /// Which file was read (its inode), and how far: to the end of its last whole line.
    read: Option<(u64, u64)>,
    steps: VecDeque<Step>,
    /// Every worktree there was so far, so work in one that's gone isn't taken for work elsewhere.
    known: BTreeSet<PathBuf>,
    /// Claude Code's subagents, each with a session file of its own.
    helpers: HashMap<PathBuf, Trail>,
    /// This is a subagent's own session, whose lines are all marked as one's.
    helper: bool,
}

impl Trail {
    /// The trail of an `agent` started in `folder`.
    #[must_use]
    pub fn new(agent: Agent, folder: &Path) -> Self {
        Self {
            agent,
            folder: real(folder),
            read: None,
            steps: VecDeque::new(),
            known: BTreeSet::new(),
            helpers: HashMap::new(),
            helper: false,
        }
    }

    fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.helpers.values().all(Self::is_empty)
    }

    /// Reads what the session's file gained since the last read, and its subagents' files; whether
    /// that says anything new about where they work. Blocks.
    pub fn read(&mut self, file: &Path) -> bool {
        let mut news = self.read_own(file).unwrap_or(false);
        if self.agent == Agent::Claude && !self.helper {
            news |= self.read_helpers(&file.with_extension("").join("subagents"));
        }
        news
    }

    fn read_own(&mut self, path: &Path) -> std::io::Result<bool> {
        use std::os::unix::fs::MetadataExt as _;
        let mut file = std::fs::File::open(path)?;
        let meta = file.metadata()?;
        let from = match self.read {
            Some((inode, read)) if inode == meta.ino() && read == meta.len() => return Ok(false),
            Some((inode, read)) if inode == meta.ino() && read < meta.len() => read,
            _ => {
                self.steps.clear();
                // A line cut by starting in its middle isn't JSON, and is passed over.
                meta.len().saturating_sub(FIRST_READ)
            }
        };
        file.seek(std::io::SeekFrom::Start(from))?;
        let mut added = Vec::new();
        file.read_to_end(&mut added)?;
        // A line still being written waits for the next read.
        let whole = added.iter().rposition(|byte| *byte == b'\n').map_or(0, |last| last + 1);
        self.read = Some((meta.ino(), from + whole as u64));
        Ok(self.add(&String::from_utf8_lossy(&added[..whole])))
    }

    fn read_helpers(&mut self, folder: &Path) -> bool {
        let mut news = false;
        let mut working = Vec::new();
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let recent = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|at| at.elapsed().map_or(true, |ago| ago < HELPER_WORKS_WITHIN));
            if !recent || path.extension().is_none_or(|extension| extension != "jsonl") {
                continue;
            }
            let folder = &self.folder;
            let helper = self
                .helpers
                .entry(path.clone())
                .or_insert_with(|| Self { helper: true, ..Self::new(Agent::Claude, folder) });
            news |= helper.read_own(&path).unwrap_or(false);
            working.push(path);
        }
        let before = self.helpers.len();
        self.helpers.retain(|path, _| working.contains(path));
        news || self.helpers.len() != before
    }

    /// Reads lines of the session; whether they say anything new.
    fn add(&mut self, lines: &str) -> bool {
        let mut steps = Vec::new();
        for line in lines.lines() {
            // A subagent works elsewhere on its own account: the agent itself hasn't moved.
            if !self.helper && line.contains("\"isSidechain\":true") {
                continue;
            }
            let Ok(entry) = serde_json::from_str::<Value>(line) else { continue };
            match self.agent {
                Agent::Claude => self.claude(&entry, &mut steps),
                Agent::Codex => self.codex(&entry, &mut steps),
                Agent::Antigravity => self.antigravity(&entry, &mut steps),
            }
        }
        let news = !steps.is_empty();
        self.steps.extend(steps);
        let extra = self.steps.len().saturating_sub(KEPT);
        self.steps.drain(..extra);
        news
    }

    /// The session's folder, as a line of it says.
    fn stands_in(&mut self, folder: Option<&str>, steps: &mut Vec<Step>) {
        let Some(folder) = folder.filter(|folder| !folder.is_empty()).map(|folder| real(Path::new(folder))) else {
            return;
        };
        if folder != self.folder {
            let before = std::mem::replace(&mut self.folder, folder.clone());
            steps.push(Step::Moved(before, folder));
        }
    }

    /// Claude Code: its file tools' paths, its `Bash` commands, and the folder on every line.
    fn claude(&mut self, entry: &Value, steps: &mut Vec<Step>) {
        self.stands_in(entry.get("cwd").and_then(Value::as_str), steps);
        if entry.get("type").and_then(Value::as_str) != Some("assistant") {
            return;
        }
        let parts = entry.pointer("/message/content").and_then(Value::as_array);
        for part in parts.into_iter().flatten() {
            let field = |key: &str| part.get("input").and_then(|input| input.get(key)).and_then(Value::as_str);
            match part.get("name").and_then(Value::as_str) {
                Some("Bash") => self.command(field("command").unwrap_or_default(), None, steps),
                Some(name) if crate::agents::prompts::WRITERS.contains(&name) => {
                    self.wrote(field("file_path").or_else(|| field("notebook_path")), None, steps);
                }
                _ => {}
            }
        }
    }

    /// Codex: its patches' paths, its commands with their `workdir`, and the folder of each turn.
    fn codex(&mut self, entry: &Value, steps: &mut Vec<Step>) {
        let Some(payload) = entry.get("payload") else { return };
        let field = |key: &str| payload.get(key).and_then(Value::as_str);
        match (entry.get("type").and_then(Value::as_str), field("type")) {
            (Some("session_meta" | "turn_context"), _) => self.stands_in(field("cwd"), steps),
            (Some("response_item"), Some("function_call")) => {
                let arguments: Value =
                    field("arguments").and_then(|text| serde_json::from_str(text).ok()).unwrap_or(Value::Null);
                self.codex_call(&arguments, steps);
            }
            (Some("response_item"), Some("local_shell_call")) => {
                self.codex_call(payload.get("action").unwrap_or(&Value::Null), steps);
            }
            (Some("response_item"), Some("custom_tool_call")) => {
                let input = field("input").unwrap_or_default();
                if field("name") == Some("apply_patch") {
                    self.wrote(patched(input), None, steps);
                } else if field("name") == Some("exec") {
                    for call in exec_cell_calls(input) {
                        let workdir = call.workdir.as_deref();
                        self.wrote(call.patch.as_deref().and_then(patched), workdir, steps);
                        self.command(call.command.as_deref().unwrap_or_default(), workdir, steps);
                    }
                }
            }
            _ => {}
        }
    }

    fn codex_call(&mut self, arguments: &Value, steps: &mut Vec<Step>) {
        let text = |key: &str| arguments.get(key).and_then(Value::as_str);
        let workdir = text("workdir").or_else(|| text("working_directory"));
        self.wrote(text("input").and_then(patched), workdir, steps);
        let command = arguments
            .get("command")
            .and_then(codex_command)
            .or_else(|| text("command").or_else(|| text("cmd")).map(str::to_owned));
        self.command(&command.unwrap_or_default(), workdir, steps);
    }

    /// Antigravity: its file tools' paths, and its commands with their `Cwd` when they give one.
    fn antigravity(&mut self, entry: &Value, steps: &mut Vec<Step>) {
        for call in entry.get("tool_calls").and_then(Value::as_array).into_iter().flatten() {
            let arguments = call.get("args").unwrap_or(&Value::Null);
            let argument = |name: &str| antigravity_argument(arguments, name);
            let name = call.get("name").and_then(Value::as_str).unwrap_or_default();
            if name == "run_command" {
                self.command(&argument("CommandLine").unwrap_or_default(), argument("Cwd").as_deref(), steps);
            } else if ["write", "replace", "edit"].iter().any(|writes| name.contains(writes)) {
                let path = argument("Path").or_else(|| argument("TargetFile"));
                self.wrote(path.as_deref(), None, steps);
            }
        }
    }

    /// A file written, its path from `workdir`, else the session's folder.
    fn wrote(&self, path: Option<&str>, workdir: Option<&str>, steps: &mut Vec<Step>) {
        let folder = workdir.map_or_else(|| self.folder.clone(), |workdir| self.folder.join(workdir));
        if let Some(path) = path.and_then(|path| resolve(path, Some(&folder))) {
            steps.push(Step::Worked(real(&path)));
        }
    }

    /// A command run in `workdir`, else the session's folder.
    fn command(&self, script: &str, workdir: Option<&str>, steps: &mut Vec<Step>) {
        if let Some(patch) = script.contains("*** Begin Patch").then(|| patched(script)).flatten() {
            return self.wrote(Some(patch), workdir, steps);
        }
        let folder = workdir.map_or_else(|| self.folder.clone(), |workdir| real(&self.folder.join(workdir)));
        let chosen = folder != self.folder;
        Shell { folder: Some(folder), chosen, variables: HashMap::new() }.run(script, steps);
    }

    /// The checkout the trail leads to, from the pane's `own`, among the repository's `worktrees`
    /// that are there now. One that's gone leads back to the pane's own.
    fn checkout(&mut self, own: &Path, worktrees: &[PathBuf]) -> PathBuf {
        self.known.extend(worktrees.iter().cloned());
        self.known.insert(own.to_owned());
        for step in &self.steps {
            if let Step::Made(path) | Step::Removed(path) = step {
                self.known.insert(path.clone());
            }
        }
        // The innermost first: agents keep worktrees inside the main checkout too.
        let mut places: Vec<(PathBuf, &PathBuf)> = self.known.iter().map(|path| (real(path), path)).collect();
        places.sort_by_key(|(real, _)| std::cmp::Reverse(real.components().count()));
        let place_of =
            |path: &Path| places.iter().find(|(real, _)| path.starts_with(real)).map(|(_, place)| place.as_path());

        let mut current = own;
        let mut once: Option<&Path> = None;
        for step in &self.steps {
            let (there, enough) = match step {
                Step::Worked(path) | Step::Made(path) => (place_of(path), false),
                Step::Committed(path) => (place_of(path), true),
                // Another folder of the same checkout isn't a move.
                Step::Moved(from, to) if place_of(from) == place_of(to) => continue,
                Step::Moved(_, to) => (place_of(to), true),
                Step::Removed(path) => {
                    if place_of(path) == Some(current) {
                        current = own;
                    }
                    once = None;
                    continue;
                }
            };
            // Outside the repository: a scratch folder, another project.
            let Some(there) = there else { continue };
            if there == current {
                once = None;
            } else if enough || once == Some(there) {
                (current, once) = (there, None);
            } else {
                once = Some(there);
            }
        }
        if worktrees.iter().any(|worktree| worktree == current) { current.to_owned() } else { own.to_owned() }
    }
}

/// The first file a Codex patch touches.
fn patched(patch: &str) -> Option<&str> {
    patch.lines().find_map(|line| {
        ["*** Update File: ", "*** Add File: ", "*** Delete File: "]
            .iter()
            .find_map(|marker| line.trim_start().strip_prefix(marker))
            .map(str::trim)
    })
}

/// `path` from `folder`, with `~` and `..` worked out; none when the shell would have to say (a
/// variable, a command's output) or the folder isn't known.
fn resolve(path: &str, folder: Option<&Path>) -> Option<PathBuf> {
    if path.is_empty() || path.contains(['$', '`']) {
        return None;
    }
    let path = match path.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            PathBuf::from(std::env::var_os("HOME")?).join(rest.trim_start_matches('/'))
        }
        _ if path.starts_with('/') => PathBuf::from(path),
        _ => folder?.join(path),
    };
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                plain.pop();
            }
            Component::CurDir => {}
            other => plain.push(other),
        }
    }
    Some(plain)
}

/// `path` as git gives it, without links (`/tmp` is `/private/tmp`), also when its last part isn't
/// there yet or any more.
fn real(path: &Path) -> PathBuf {
    for parent in path.ancestors() {
        if let Ok(found) = parent.canonicalize() {
            return match path.strip_prefix(parent) {
                Ok(rest) if !rest.as_os_str().is_empty() => found.join(rest),
                _ => found,
            };
        }
    }
    path.to_owned()
}

/// Programs that only look, or whose work isn't in the folder they run in.
const LOOKS: &[&str] = &[
    "[", "alias", "awk", "basename", "cat", "cmp", "column", "comm", "curl", "cut", "date", "df", "diff", "dirname",
    "du", "echo", "egrep", "env", "eval", "exit", "export", "false", "fd", "file", "find", "for", "grep", "head", "jq",
    "kill", "less", "ls", "lsof", "man", "more", "nl", "open", "pgrep", "pkill", "printf", "ps", "pwd", "readlink",
    "realpath", "return", "rg", "set", "shasum", "sleep", "sort", "source", "stat", "tail", "test", "tr", "tree",
    "true", "type", "uname", "uniq", "unset", "wait", "wc", "which", "whoami", "xargs", "xxd", "yq",
];

/// Git's own commands that only look.
const GIT_LOOKS: &[&str] = &[
    "blame",
    "branch",
    "cat-file",
    "clone",
    "config",
    "describe",
    "diff",
    "fetch",
    "grep",
    "help",
    "init",
    "log",
    "ls-files",
    "ls-remote",
    "ls-tree",
    "merge-base",
    "reflog",
    "remote",
    "rev-list",
    "rev-parse",
    "shortlog",
    "show",
    "show-ref",
    "status",
    "symbolic-ref",
    "tag",
    "version",
    "worktree",
];

/// Programs that write the last path they're given.
const FILE_WRITERS: &[&str] =
    &["chmod", "cp", "install", "ln", "mkdir", "mv", "rm", "rmdir", "rsync", "tee", "touch", "trash"];

/// How build tools are told to work in another folder.
const FOLDER_FLAGS: &[&str] =
    &["-C", "--cwd", "--dir", "--directory", "--manifest-path", "--prefix", "--project-directory"];

/// A shell as a script goes through it: where it stands, as far as the script's own words say.
#[derive(Clone)]
struct Shell {
    folder: Option<PathBuf>,
    /// The script chose the folder, rather than being left in the session's.
    chosen: bool,
    variables: HashMap<String, String>,
}

impl Shell {
    fn run(mut self, script: &str, steps: &mut Vec<Step>) {
        let mut around = Vec::new();
        let mut words: Vec<String> = Vec::new();
        for piece in pieces(script) {
            match piece {
                Piece::Word(word) => words.push(self.filled(&word)),
                Piece::Into(file) => {
                    let file = self.filled(&file);
                    if !file.starts_with("/dev/")
                        && let Some(file) = resolve(&file, self.folder.as_deref())
                    {
                        steps.push(Step::Worked(real(&file)));
                    }
                }
                Piece::End => self.one(&std::mem::take(&mut words), steps),
                Piece::Open => {
                    self.one(&std::mem::take(&mut words), steps);
                    around.push(self.clone());
                }
                Piece::Close => {
                    self.one(&std::mem::take(&mut words), steps);
                    if let Some(outer) = around.pop() {
                        self = outer;
                    }
                }
            }
        }
        self.one(&words, steps);
    }

    /// `word` with the variables the script set itself.
    fn filled(&self, word: &str) -> String {
        if !word.contains('$') {
            return word.to_owned();
        }
        let mut names: Vec<&String> = self.variables.keys().collect();
        // `$WORKTREE` before `$WORK`.
        names.sort_by_key(|name| std::cmp::Reverse(name.len()));
        names.into_iter().fold(word.to_owned(), |word, name| {
            let value = &self.variables[name];
            word.replace(&format!("${{{name}}}"), value).replace(&format!("${name}"), value)
        })
    }

    /// One command of the script.
    fn one(&mut self, words: &[String], steps: &mut Vec<Step>) {
        let mut words = words;
        while let Some((first, rest)) = words.split_first() {
            if let Some((name, value)) = assignment(first) {
                if rest.is_empty() {
                    self.variables.insert(name.to_owned(), value.to_owned());
                }
            } else if !["!", "command", "do", "else", "if", "nice", "nohup", "sudo", "then", "time", "while", "{", "}"]
                .contains(&first.as_str())
            {
                break;
            }
            words = rest;
        }
        let Some((program, arguments)) = words.split_first() else { return };
        let program = program.rsplit('/').next().unwrap_or(program);
        let last_named = || arguments.iter().rev().find(|word| !word.starts_with('-'));
        match program {
            "cd" | "pushd" => {
                let to = arguments.iter().find(|word| !word.starts_with('-')).map_or("~", String::as_str);
                self.folder = resolve(to, self.folder.as_deref()).map(|folder| real(&folder));
                self.chosen = true;
            }
            "git" => self.git(arguments, steps),
            "gh" => {
                let changes = ["checkout", "create", "merge"];
                if arguments.iter().take(2).any(|word| changes.contains(&word.as_str())) {
                    self.worked_here(steps);
                }
            }
            "bash" | "sh" | "zsh" if arguments.first().is_some_and(|flag| is_script_flag(flag)) => {
                if let Some(script) = arguments.get(1) {
                    self.clone().run(script, steps);
                }
            }
            "perl" | "sed" if !arguments.iter().any(|word| word.starts_with("-i") || word.starts_with("-pi")) => {}
            _ if LOOKS.contains(&program) => {}
            _ if FILE_WRITERS.contains(&program) || matches!(program, "perl" | "sed") => {
                if let Some(path) = last_named().and_then(|path| resolve(path, self.folder.as_deref())) {
                    steps.push(Step::Worked(real(&path)));
                }
            }
            _ => self.program(arguments, steps),
        }
    }

    /// Any other program: a build, the tests, a script. It works in the folder it's told, else the
    /// one the script went to, else what it's given a path to.
    fn program(&self, arguments: &[String], steps: &mut Vec<Step>) {
        let told = arguments.iter().enumerate().find_map(|(index, word)| {
            let (flag, value) = word.split_once('=').map_or((word.as_str(), None), |(flag, value)| (flag, Some(value)));
            FOLDER_FLAGS.contains(&flag).then(|| value.or_else(|| arguments.get(index + 1).map(String::as_str)))?
        });
        let given = || {
            arguments
                .iter()
                .rev()
                .find(|word| ["/", "~/", "../"].iter().any(|start| word.starts_with(start)) && !word.contains(' '))
                .map(String::as_str)
        };
        match told.or_else(|| if self.chosen { None } else { given() }) {
            Some(path) => steps.extend(resolve(path, self.folder.as_deref()).map(|path| Step::Worked(real(&path)))),
            None => self.worked_here(steps),
        }
    }

    fn worked_here(&self, steps: &mut Vec<Step>) {
        if let (true, Some(folder)) = (self.chosen, &self.folder) {
            steps.push(Step::Worked(folder.clone()));
        }
    }

    /// A git command: `-C` says where, and what it does whether that's work.
    fn git(&self, arguments: &[String], steps: &mut Vec<Step>) {
        let mut folder = self.folder.clone();
        let mut chosen = self.chosen;
        let mut rest = arguments.iter();
        let mut what = None;
        while let Some(word) = rest.next() {
            match word.as_str() {
                "-C" => {
                    let to = rest.next().map(String::as_str).unwrap_or_default();
                    folder = resolve(to, folder.as_deref()).map(|folder| real(&folder));
                    chosen = true;
                }
                "-c" => {
                    rest.next();
                }
                flag if flag.starts_with('-') => {}
                name => {
                    what = Some(name);
                    break;
                }
            }
        }
        let rest: Vec<&str> = rest.map(String::as_str).collect();
        let Some(what) = what else { return };
        if what == "worktree" {
            return worktree_steps(&rest, folder.as_deref(), steps);
        }
        let Some(folder) = folder else { return };
        match what {
            "commit" => steps.push(Step::Committed(folder)),
            // A branch is pushed from any of its repository's worktrees.
            "push" if !chosen => {}
            what if GIT_LOOKS.contains(&what) => {}
            _ => steps.push(Step::Worked(folder)),
        }
    }
}

/// `git worktree add|remove|move …`.
fn worktree_steps(words: &[&str], folder: Option<&Path>, steps: &mut Vec<Step>) {
    let Some((what, words)) = words.split_first() else { return };
    let mut named = Vec::new();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match *word {
            "-b" | "-B" | "--reason" => {
                words.next();
            }
            flag if flag.starts_with('-') => {}
            path => named.push(path),
        }
    }
    let mut named = named.into_iter().map(|path| resolve(path, folder).map(|path| real(&path)));
    let mut next = || named.next().flatten();
    match *what {
        "add" => steps.extend(next().map(Step::Made)),
        "remove" => steps.extend(next().map(Step::Removed)),
        "move" => {
            steps.extend(next().map(Step::Removed));
            steps.extend(next().map(Step::Made));
        }
        _ => {}
    }
}

/// `-c`, `-lc`: a shell given its script as the next word.
fn is_script_flag(word: &str) -> bool {
    word.strip_prefix('-').is_some_and(|flags| flags.ends_with('c') && flags.chars().all(|c| c.is_ascii_lowercase()))
}

/// `NAME=value`, as a word that sets a variable.
fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let plain = !name.is_empty()
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    plain.then_some((name, value))
}

/// A piece of a shell script.
#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Word(String),
    /// A file output goes into (`> file`).
    Into(String),
    /// The end of a command: `;`, `&&`, `|`, a new line.
    End,
    /// A subshell's brackets, whose folder is its own.
    Open,
    Close,
}

/// A script's words and what's between them, its quotes read: as much of the shell's grammar as
/// telling where each command runs takes. What the shell would work out itself (`$(…)`) stays as
/// written.
fn pieces(script: &str) -> Vec<Piece> {
    let script = without_heredocs(script);
    let mut chars = script.chars().peekable();
    let mut found = Vec::new();
    let mut word: Option<String> = None;
    let mut into = false;
    let finish = |word: &mut Option<String>, into: &mut bool, found: &mut Vec<Piece>| {
        if let Some(word) = word.take() {
            found.push(if std::mem::take(into) { Piece::Into(word) } else { Piece::Word(word) });
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('\n') | None => {}
                Some(next) => word.get_or_insert_default().push(next),
            },
            '\'' => word.get_or_insert_default().extend(chars.by_ref().take_while(|c| *c != '\'')),
            '"' => {
                let word = word.get_or_insert_default();
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        '\\' => word.extend(chars.next()),
                        c => word.push(c),
                    }
                }
            }
            '$' | '<' if chars.peek() == Some(&'(') => {
                let word = word.get_or_insert_default();
                word.push('$');
                let mut depth = 0;
                for c in chars.by_ref() {
                    word.push(c);
                    depth += match c {
                        '(' => 1,
                        ')' => -1,
                        _ => 0,
                    };
                    if depth == 0 {
                        break;
                    }
                }
            }
            '>' => {
                // The number before it (`2>`) is a stream, not a word.
                word.take_if(|word| word.chars().all(|c| c.is_ascii_digit()));
                finish(&mut word, &mut into, &mut found);
                chars.next_if_eq(&'>');
                if chars.next_if_eq(&'&').is_some() {
                    while chars.next_if(|c| c.is_ascii_digit() || *c == '-').is_some() {}
                } else {
                    into = true;
                }
            }
            '&' if chars.peek() == Some(&'>') => {}
            '#' if word.is_none() => while chars.next_if(|c| *c != '\n').is_some() {},
            ';' | '&' | '|' | '\n' | '(' | ')' => {
                finish(&mut word, &mut into, &mut found);
                into = false;
                found.push(match c {
                    '(' => Piece::Open,
                    ')' => Piece::Close,
                    _ => Piece::End,
                });
            }
            c if c.is_whitespace() => finish(&mut word, &mut into, &mut found),
            c => word.get_or_insert_default().push(c),
        }
    }
    finish(&mut word, &mut into, &mut found);
    found
}

/// The script without what its heredocs hold (a file's text, a commit's message), which would read
/// as commands.
fn without_heredocs(script: &str) -> String {
    let mut kept = String::new();
    let mut lines = script.lines();
    while let Some(line) = lines.next() {
        let start = line.find("<<").filter(|at| !line[at + 2..].starts_with('<'));
        let Some(at) = start else {
            kept.push_str(line);
            kept.push('\n');
            continue;
        };
        let after = line[at + 2..].trim_start_matches('-').trim_start();
        let quoted = after.trim_start_matches(['\'', '"', '\\']);
        let end: String = quoted.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        kept.push_str(&line[..at]);
        kept.push_str(quoted[end.len()..].trim_start_matches(['\'', '"']));
        kept.push('\n');
        if !end.is_empty() {
            for held in lines.by_ref() {
                if held.trim() == end {
                    break;
                }
            }
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up checkouts of one repository, which needn't be on this Mac.
    const MAIN: &str = "/code/acme-web";
    const FIRST: &str = "/code/acme-web-abc-123";
    const SECOND: &str = "/code/acme-web-abc-124";
    const INSIDE: &str = "/code/acme-web/.claude/worktrees/abc-125";

    fn everywhere() -> Vec<PathBuf> {
        [MAIN, FIRST, SECOND, INSIDE].map(PathBuf::from).to_vec()
    }

    fn trail(agent: Agent, lines: &[String]) -> Trail {
        let mut trail = Trail::new(agent, Path::new(MAIN));
        trail.add(&lines.join("\n"));
        trail
    }

    /// Where a trail from the main checkout leads.
    fn leads(agent: Agent, lines: &[String]) -> String {
        trail(agent, lines).checkout(Path::new(MAIN), &everywhere()).display().to_string()
    }

    fn claude(name: &str, input: &Value) -> String {
        claude_in(MAIN, name, input)
    }

    fn claude_in(cwd: &str, name: &str, input: &Value) -> String {
        let content = serde_json::json!([{ "type": "tool_use", "id": "t", "name": name, "input": input }]);
        serde_json::json!({ "type": "assistant", "cwd": cwd, "message": { "content": content } }).to_string()
    }

    fn bash(command: &str) -> String {
        claude("Bash", &serde_json::json!({ "command": command }))
    }

    fn edit(path: &str) -> String {
        claude("Edit", &serde_json::json!({ "file_path": path, "old_string": "a", "new_string": "b" }))
    }

    fn codex(kind: &str, payload: &Value) -> String {
        serde_json::json!({ "type": kind, "payload": payload }).to_string()
    }

    fn codex_shell(command: &str, workdir: &str) -> String {
        let arguments = serde_json::json!({ "cmd": command, "workdir": workdir }).to_string();
        codex(
            "response_item",
            &serde_json::json!({ "type": "function_call", "name": "exec_command", "arguments": arguments }),
        )
    }

    fn codex_tool(name: &str, input: &str) -> String {
        codex("response_item", &serde_json::json!({ "type": "custom_tool_call", "name": name, "input": input }))
    }

    /// An Antigravity call, each argument written as JSON inside a string, as it does.
    fn antigravity(name: &str, arguments: &[(&str, &str)]) -> String {
        let arguments: serde_json::Map<String, Value> = arguments
            .iter()
            .map(|(name, value)| ((*name).to_owned(), Value::from(Value::from(*value).to_string())))
            .collect();
        let calls = serde_json::json!([{ "name": name, "args": arguments }]);
        serde_json::json!({ "type": "PLANNER_RESPONSE", "tool_calls": calls }).to_string()
    }

    #[test]
    fn work_in_a_worktree_the_agent_made_leads_there_for_every_agent() {
        let file = format!("{FIRST}/src/cart.ts");
        assert_eq!(
            leads(
                Agent::Claude,
                &[bash("git worktree add ../acme-web-abc-123 -b abc-123 origin/main"), edit(&file), edit(&file)]
            ),
            FIRST
        );
        let patch = format!("*** Begin Patch\n*** Update File: {file}\n@@\n-a\n+b\n*** End Patch");
        assert_eq!(
            leads(
                Agent::Codex,
                &[
                    codex("turn_context", &serde_json::json!({ "cwd": MAIN, "model": "gpt-6.2-sol" })),
                    codex_tool("apply_patch", &patch),
                    codex_shell("pnpm test", FIRST),
                ]
            ),
            FIRST
        );
        let cell = format!("text(await tools.exec_command({{cmd:\"pnpm test\",workdir:\"{FIRST}\"}}));\n");
        assert_eq!(leads(Agent::Codex, &[codex_tool("exec", &cell), codex_tool("exec", &cell)]), FIRST);
        assert_eq!(
            leads(
                Agent::Antigravity,
                &[
                    antigravity("write_file", &[("Path", &file), ("Content", "hi")]),
                    antigravity("run_command", &[("CommandLine", &format!("cd {FIRST} && pnpm test"))]),
                ]
            ),
            FIRST
        );
        assert_eq!(
            leads(
                Agent::Antigravity,
                &[antigravity("run_command", &[("CommandLine", "git commit -m x"), ("Cwd", FIRST)])]
            ),
            FIRST,
            "a commit is enough alone"
        );
    }

    #[test]
    fn a_look_or_one_file_elsewhere_moves_nothing() {
        for lines in [
            // Reading, however much.
            vec![claude("Read", &serde_json::json!({ "file_path": format!("{FIRST}/README.md") })); 4],
            vec![bash(&format!("cd {FIRST} && git status --short && git log -3 | head")); 4],
            vec![bash(&format!("git -C {FIRST} diff main... 2>/dev/null; cat {FIRST}/package.json")); 4],
            vec![codex_shell("rg -n total src", FIRST); 4],
            // One file copied over, then work at home.
            vec![
                bash(&format!("cp .env {FIRST}/.env")),
                edit(&format!("{MAIN}/src/a.ts")),
                edit(&format!("{FIRST}/b")),
            ],
            // A scratch folder, and another project.
            vec![edit("/scratch/notes.md"), edit("/scratch/notes.md"), bash("cd /code/acme-api && git commit -am x")],
        ] {
            let agent = if lines[0].contains("payload") { Agent::Codex } else { Agent::Claude };
            assert_eq!(leads(agent, &lines), MAIN, "{lines:?}");
        }
    }

    #[test]
    fn back_and_forth_doesnt_flicker_and_going_back_does_lead_back() {
        let (first, main) = (edit(&format!("{FIRST}/src/a.ts")), edit(&format!("{MAIN}/notes.md")));
        let mut lines = vec![first.clone(), first.clone()];
        for _ in 0..5 {
            lines.extend([main.clone(), first.clone()]);
            assert_eq!(leads(Agent::Claude, &lines), FIRST);
        }
        // Commands left in the session's own folder say nothing about where the work is.
        lines.extend([bash("node scripts/check.mjs"), bash("pnpm build"), bash("pnpm build")]);
        assert_eq!(leads(Agent::Claude, &lines), FIRST);
        lines.push(bash("git add -A && git commit -m 'chore: notes'"));
        assert_eq!(leads(Agent::Claude, &lines), MAIN);
    }

    #[test]
    fn the_sessions_own_folder_moves_it_at_once() {
        let into = [claude_in(FIRST, "Read", &serde_json::json!({ "file_path": "src/a.ts" }))];
        assert_eq!(leads(Agent::Claude, &into), FIRST);
        let turn = [codex("turn_context", &serde_json::json!({ "cwd": SECOND }))];
        assert_eq!(leads(Agent::Codex, &turn), SECOND);
        // Another folder of the checkout it's in isn't a move.
        let work = edit(&format!("{FIRST}/src/a.ts"));
        let inside = claude_in("/code/acme-web/docs", "Read", &serde_json::json!({ "file_path": "a.md" }));
        assert_eq!(leads(Agent::Claude, &[work.clone(), work, inside]), FIRST);
    }

    #[test]
    fn a_worktree_inside_the_main_checkout_is_its_own() {
        let file = format!("{INSIDE}/src/a.ts");
        assert_eq!(leads(Agent::Claude, &[edit(&file), edit(&file)]), INSIDE);
    }

    #[test]
    fn a_removed_worktree_leads_back_to_the_panes_own_folder() {
        let work = |folder: &str| vec![edit(&format!("{folder}/a.ts")), edit(&format!("{folder}/b.ts"))];
        // Not to the one it worked in before that.
        let mut lines = [work(FIRST), work(SECOND)].concat();
        lines.push(bash(&format!("git worktree remove --force {SECOND}")));
        assert_eq!(leads(Agent::Claude, &lines), MAIN);
        // Removed by someone else: git no longer lists it, but it was known.
        let mut trail = trail(Agent::Claude, &[work(FIRST), work(SECOND)].concat());
        assert_eq!(trail.checkout(Path::new(MAIN), &everywhere()), Path::new(SECOND));
        assert_eq!(trail.checkout(Path::new(MAIN), &[MAIN.into(), FIRST.into()]), Path::new(MAIN));
    }

    #[test]
    fn a_subagents_work_doesnt_move_the_agent() {
        let own = |line: &str| line.replacen('{', "{\"isSidechain\":true,", 1);
        let file = edit(&format!("{FIRST}/src/a.ts"));
        assert_eq!(leads(Agent::Claude, &[own(&file), own(&file), own(&file)]), MAIN);
    }

    #[test]
    fn reads_where_each_command_of_a_script_runs() {
        let worked = |path: &str| Step::Worked(path.into());
        let committed = |path: &str| Step::Committed(path.into());
        for (script, steps) in [
            ("pnpm test", vec![]),
            (
                "cd ../acme-web-abc-123 && pnpm install && git commit -m \"feat: cart; cd /nowhere\"",
                vec![worked(FIRST), committed(FIRST)],
            ),
            ("(cd ../acme-web-abc-123 && pnpm test); pnpm build", vec![worked(FIRST)]),
            ("git -C /code/acme-web-abc-123 -c user.name=Sam commit -qm x", vec![committed(FIRST)]),
            ("WT=/code/acme-web-abc-123; cd \"$WT/src\" && make", vec![worked("/code/acme-web-abc-123/src")]),
            ("cd \"$SOMEWHERE\" && make && git commit -m x", vec![]),
            (
                "cat > ../acme-web-abc-123/a.md <<'EOF'\ncd /code/acme-web-abc-124 && make\nEOF\ncargo test 2>&1 | tail",
                vec![worked("/code/acme-web-abc-123/a.md")],
            ),
            ("pnpm --dir /code/acme-web-abc-123 test > /dev/null", vec![worked(FIRST)]),
            ("bash scripts/build.sh /code/acme-web-abc-123 'cd /x && make'", vec![worked(FIRST)]),
            ("bash -lc 'cd /code/acme-web-abc-123 && make'", vec![worked(FIRST)]),
            ("sed -n 1,5p ../acme-web-abc-123/a.ts", vec![]),
            ("sed -i '' s/a/b/ ../acme-web-abc-123/a.ts", vec![worked("/code/acme-web-abc-123/a.ts")]),
            ("git worktree add -b abc-123 ../acme-web-abc-123 main", vec![Step::Made(FIRST.into())]),
            ("git worktree list && git push origin abc-123", vec![]),
        ] {
            assert_eq!(Vec::from(trail(Agent::Claude, &[bash(script)]).steps), steps, "{script}");
        }
    }

    fn git(folder: &Path, arguments: &[&str]) {
        let done = crate::git::command(folder)
            .args(["-c", "user.name=Sam", "-c", "user.email=sam@example.com", "-c", "commit.gpgsign=false"])
            .args(arguments)
            .output()
            .expect("git runs");
        assert!(done.status.success(), "{arguments:?}: {}", String::from_utf8_lossy(&done.stderr));
    }

    #[test]
    fn follows_a_session_file_through_a_real_repositorys_worktrees() {
        let dir = tempfile::tempdir().expect("temp dir");
        // Through a link, as macOS's own temp folders are.
        let home = real(dir.path());
        let (main, tree) = (home.join("acme-web"), home.join("acme-web-abc-123"));
        std::fs::create_dir_all(main.join("docs")).expect("a folder");
        git(&main, &["init", "-q", "-b", "main"]);
        git(&main, &["commit", "-q", "--allow-empty", "-m", "start"]);
        git(&main, &["worktree", "add", "-q", "-b", "abc-123", "../acme-web-abc-123"]);
        git(&main, &["worktree", "add", "-q", "-b", "abc-124", "../acme-web-abc-124"]);

        let session = home.join("session.jsonl");
        let line =
            |path: &Path| edit(&path.join("a.ts").display().to_string()).replace(MAIN, &main.display().to_string());
        let mut text = format!("{}\n{}", line(&tree), line(&tree));
        std::fs::write(&session, &text).expect("write");
        let mut trail = Trail::new(Agent::Claude, &main.join("docs"));
        assert!(trail.read(&session));
        assert_eq!(
            place(&main.join("docs"), Some(&mut trail)).checkout,
            main,
            "the second line is still being written"
        );
        text.push('\n');
        std::fs::write(&session, &text).expect("write");
        assert!(trail.read(&session));
        assert!(!trail.read(&session), "nothing new");
        let found = place(&main.join("docs"), Some(&mut trail));
        assert_eq!((found.checkout, found.repo), (tree.clone(), Some(main.clone())));
        // Panes looked at together list the repository's worktrees once, from any of them.
        let mut listed = Worktrees::default();
        assert_eq!(place_among(&main.join("docs"), Some(&mut trail), &mut listed).checkout, tree);
        assert_eq!(place_among(&tree, Some(&mut trail), &mut listed).checkout, tree);
        assert_eq!(listed.0.len(), 1, "one list for the repository and its worktree");

        // A subagent in a worktree of its own: named beside the agent's, for Clean up to leave alone.
        let helpers = home.join("session/subagents");
        std::fs::create_dir_all(&helpers).expect("a folder");
        let own = line(&home.join("acme-web-abc-124")).replacen('{', "{\"isSidechain\":true,", 1);
        std::fs::write(helpers.join("agent-a1.jsonl"), format!("{own}\n{own}\n")).expect("write");
        assert!(trail.read(&session));
        let found = place(&main, Some(&mut trail));
        assert_eq!((found.checkout, found.helpers), (tree.clone(), vec![home.join("acme-web-abc-124")]));

        // Its folder deleted by hand: git still lists it.
        std::fs::remove_dir_all(&tree).expect("removed");
        assert_eq!(place(&main, Some(&mut trail)).checkout, main);
        assert_eq!(place(&home, None), Place { checkout: home.clone(), repo: None, helpers: Vec::new() });
    }
}
