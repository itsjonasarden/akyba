//! What another Mac's Akyba says to this one once it's linked (Machines). The other Mac speaks the
//! phone protocol, so these are the messages a phone hears, read back: only the ones a linked Mac
//! uses, each with only what it needs, and anything else passed over. The other Mac may be newer
//! or older, so every field it might leave out has a default.

use serde::Deserialize;

use super::stats::{Machine, Report};
use crate::agents::state::AgentState;

/// What the other Mac says, by its `type`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromMac {
    /// A followed pane's conversation, newest page: its turns as [`super::conversation::Turn`]
    /// writes them (`Turn::from_json` reads each back).
    Chat {
        pane: String,
        #[serde(default)]
        turns: Vec<serde_json::Value>,
    },
    /// Turns new or changed in a followed conversation: each replaces the one with its id, or
    /// comes after the rest.
    ChatUpdate {
        pane: String,
        #[serde(default)]
        turns: Vec<serde_json::Value>,
    },
    /// A picture from a conversation, asked for by its id: its kind and base64, or none.
    Image {
        pane: String,
        id: String,
        #[serde(default)]
        mime: Option<String>,
        #[serde(default)]
        data: Option<String>,
    },
    /// The token was good, or this Mac was just allowed: `mac` is the other Mac's name.
    Welcome {
        mac: String,
        #[serde(default)]
        machine: Option<Machine>,
        /// Whether it takes files and folders exactly as they are.
        #[serde(default)]
        exact: bool,
        /// Whether it can put groups in another order (`move_group`).
        #[serde(default)]
        move_group: bool,
        /// Whether it says what came of a message with an id (`delivery`).
        #[serde(default)]
        delivery: bool,
    },
    /// The other Mac is ready for a file this one declared.
    UploadReady {
        upload: String,
    },
    /// It's there, whole, at this path.
    Uploaded {
        upload: String,
        path: String,
    },
    /// It can't be taken, in words.
    UploadFailed {
        upload: String,
        message: String,
    },
    /// The person at the other Mac allowed this one: the token to keep and show every time.
    Paired {
        token: String,
    },
    /// The person at the other Mac said no.
    Refused,
    /// The token isn't known there (any more): the link has to pair again.
    Unpaired,
    /// Every repo and pane open on the other Mac, again whenever it changes.
    Panes {
        repos: Vec<Repo>,
        panes: Vec<Pane>,
        #[serde(default)]
        agents: Vec<String>,
        #[serde(default)]
        default_agent: Option<String>,
        /// Each agent's accounts there, by the agent's name, when it has more than one.
        #[serde(default)]
        accounts: std::collections::BTreeMap<String, Vec<crate::phone::protocol::AccountRow>>,
    },
    /// A pane opened here is drawn at this size; its screen follows as binary frames.
    Attached {
        pane: String,
        cols: u16,
        rows: u16,
        yours: bool,
    },
    /// A pane's terminal changed size; `yours` while it's this Mac that sized it.
    Resized {
        pane: String,
        cols: u16,
        rows: u16,
        yours: bool,
    },
    /// A pane closed, or never was.
    Closed {
        pane: String,
    },
    /// A pane this Mac asked for (`new_pane`) is open.
    Opened {
        pane: String,
    },
    /// Something couldn't be done, in words to show.
    Failed {
        message: String,
    },
    /// What came of a message this Mac sent with an id, as the agent there wrote it down
    /// (`delivery::State::name`).
    Delivery {
        id: String,
        pane: String,
        state: String,
    },
    Stats(Report),
    /// A pane's changed files, uncommitted.
    Changes {
        pane: String,
        files: Vec<ChangedFile>,
        #[serde(default)]
        truncated: bool,
    },
    /// One changed file's diff.
    Diff {
        pane: String,
        path: String,
        hunks: Vec<Hunk>,
        #[serde(default)]
        binary: bool,
        #[serde(default)]
        truncated: bool,
    },
    /// A repo's open pull requests, or why there are none to show.
    PullRequests {
        repo: String,
        #[serde(default)]
        items: Vec<PullRequest>,
        #[serde(default)]
        error: Option<String>,
    },
    /// Every automation with its newest runs, as that Mac keeps them: read one by one, since a
    /// newer Mac may keep a schedule this one can't read.
    AutomationBook {
        book: serde_json::Value,
        #[serde(default)]
        described: std::collections::HashMap<String, String>,
        #[serde(default)]
        open: std::collections::HashMap<String, String>,
    },
    /// The assistants there, again whenever one changes.
    Assistants {
        #[serde(default)]
        items: Vec<serde_json::Value>,
    },
    /// A page of one of its assistants' threads, oldest first, and whether older messages remain.
    AssistantThread {
        assistant: String,
        #[serde(default)]
        messages: Vec<serde_json::Value>,
        #[serde(default)]
        more: bool,
    },
    /// A message new or changed in a followed thread: it replaces the one with its id.
    AssistantMessage {
        assistant: String,
        message: serde_json::Value,
    },
    /// What one of its assistants learned.
    AssistantLearned {
        assistant: String,
        #[serde(default)]
        rules: Vec<serde_json::Value>,
        #[serde(default)]
        memory: Vec<serde_json::Value>,
    },
    /// Something one of its assistants tells the person at once.
    AssistantNews {
        assistant: String,
        title: String,
        #[serde(default)]
        body: String,
    },
    /// Its assistants' settings, and the servers they could be given.
    AssistantBook {
        #[serde(default)]
        items: Vec<serde_json::Value>,
        #[serde(default)]
        servers: Vec<serde_json::Value>,
    },
    /// A part of an assistant this Mac asked for.
    AssistantPart(crate::assistants::bundle::Part),
    /// An assistant this Mac sent is there.
    AssistantArrived {
        transfer: String,
    },
    /// An assistant this Mac sent wasn't taken, and why.
    AssistantRefused {
        transfer: String,
        #[serde(default)]
        message: String,
    },
    /// A repo's attempts there, grouped by task, each with what it changed.
    Attempts {
        repo: String,
        #[serde(default)]
        groups: Vec<crate::agents::best_of::Attempts>,
    },
    /// The simulators booted there, and whether it can touch them.
    Simulators {
        #[serde(default)]
        simulators: Vec<crate::phone::simulators::Simulator>,
        #[serde(default)]
        control: bool,
    },
    /// Each account's plan there and how much of each limit is used.
    Usage {
        #[serde(default)]
        plans: Vec<crate::agents::usage::Plan>,
    },
    /// A repo's issues from its tracker there, assigned to you there.
    Tickets {
        repo: String,
        #[serde(default)]
        tracker: Option<String>,
        #[serde(default)]
        tickets: Vec<TicketRow>,
        #[serde(default)]
        loading: bool,
        #[serde(default)]
        error: Option<String>,
    },
    /// A folder of a root, listed.
    Files {
        root: String,
        dir: String,
        entries: Vec<super::repo_files::Entry>,
        #[serde(default)]
        truncated: bool,
    },
    /// A file's text, to edit, and its version.
    FileText {
        root: String,
        path: String,
        text: String,
        version: String,
    },
    /// Saved, at this version; `text` when the formatter changed it.
    FileWritten {
        root: String,
        path: String,
        version: String,
        #[serde(default)]
        text: Option<String>,
    },
    /// Paths that changed under a watched root.
    FilesChanged {
        root: String,
        paths: Vec<String>,
    },
    /// A root's git state, as a Changes list reads it.
    GitState {
        root: String,
        #[serde(flatten)]
        state: super::repo_files::GitState,
    },
    /// Anything a linked Mac doesn't use (pushes, conversations, simulators…).
    #[serde(other)]
    Other,
}

/// A repo on the other Mac.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Repo {
    /// Its folder there, which names it in messages.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub groups: Vec<Group>,
}

/// A linked Mac's assistants, as it last said. Each thing is read on its own: one a newer Mac has
/// in a shape this one doesn't know is left out, not the whole list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AssistantsThere {
    /// None until it answers: an older Akyba, which has no assistants, never does.
    pub rows: Option<Vec<crate::assistants::service::Row>>,
    /// The threads asked for, by assistant, oldest message first, and whether older ones remain.
    pub threads: std::collections::HashMap<String, (Vec<crate::assistants::thread::Message>, bool)>,
    pub learned: std::collections::HashMap<
        String,
        (Vec<crate::assistants::learning::Rule>, Vec<crate::assistants::learning::Fact>),
    >,
    pub book: Vec<super::protocol::KeptAssistant>,
    pub servers: Vec<crate::assistants::catalogue::Server>,
}

fn each<T: for<'de> Deserialize<'de>>(values: &[serde_json::Value]) -> Vec<T> {
    values.iter().filter_map(|value| serde_json::from_value(value.clone()).ok()).collect()
}

impl AssistantsThere {
    /// Takes in what the Mac said; whether it was about its assistants.
    pub fn hear(&mut self, message: &FromMac) -> bool {
        match message {
            FromMac::Assistants { items } => self.rows = Some(each(items)),
            FromMac::AssistantThread { assistant, messages, more } => {
                let page = messages.iter().filter_map(crate::assistants::thread::Message::from_json);
                self.join(assistant, page.collect(), Some(*more));
            }
            FromMac::AssistantMessage { assistant, message } => {
                let message = crate::assistants::thread::Message::from_json(message);
                self.join(assistant, message.into_iter().collect(), None);
            }
            FromMac::AssistantLearned { assistant, rules, memory } => {
                self.learned.insert(assistant.clone(), (each(rules), each(memory)));
            }
            FromMac::AssistantBook { items, servers } => (self.book, self.servers) = (each(items), each(servers)),
            _ => return false,
        }
        true
    }

    /// Puts messages in a thread by their ids. `more` is a page's word on what's older, which
    /// counts only from the page that reaches furthest back.
    fn join(&mut self, assistant: &str, messages: Vec<crate::assistants::thread::Message>, more: Option<bool>) {
        let (thread, older) = self.threads.entry(assistant.to_owned()).or_default();
        let reaches_back = match (messages.first(), thread.first()) {
            (Some(new), Some(known)) => new.id <= known.id,
            _ => true,
        };
        if let Some(more) = more.filter(|_| reaches_back) {
            *older = more;
        }
        for message in messages {
            match thread.binary_search_by_key(&message.id, |known| known.id) {
                Ok(index) => thread[index] = message,
                Err(index) => thread.insert(index, message),
            }
        }
    }
}

/// A linked Mac's automations as this Mac can read them: those it can edit in a book, and those
/// whose schedule it can't read (a newer Mac's) by their id, name, folder and the Mac's words for
/// the schedule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutomationsThere {
    pub book: crate::agents::routines::Book,
    pub unreadable: Vec<Unreadable>,
    /// The pane each one's last run still has open there, by its id.
    pub open: std::collections::HashMap<String, String>,
}

/// An automation whose schedule this Mac can't read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub on: bool,
    pub described: String,
}

/// Reads a linked Mac's book, each automation on its own.
#[must_use]
pub fn automations<S: std::hash::BuildHasher, T: std::hash::BuildHasher>(
    book: &serde_json::Value,
    described: &std::collections::HashMap<String, String, S>,
    open: std::collections::HashMap<String, String, T>,
) -> AutomationsThere {
    let mut there = AutomationsThere { open: open.into_iter().collect(), ..Default::default() };
    there.book.runs = book.get("runs").cloned().and_then(|runs| serde_json::from_value(runs).ok()).unwrap_or_default();
    let routines = book.get("routines").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
    for routine in routines {
        if let Ok(read) = serde_json::from_value::<crate::agents::routines::Routine>(routine.clone()) {
            there.book.routines.push(read);
        } else {
            let text = |key: &str| routine.get(key).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
            let id = text("id");
            there.unreadable.push(Unreadable {
                described: described.get(&id).cloned().unwrap_or_default(),
                name: text("name"),
                folder: text("folder"),
                on: routine.get("on").and_then(serde_json::Value::as_bool).unwrap_or(true),
                id,
            });
        }
    }
    there
}

/// An open pull request of one of its repos, as it lists them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub draft: bool,
    /// `passing`, `failing`, `pending` or `none`.
    #[serde(default)]
    pub checks: String,
    #[serde(default)]
    pub updated: Option<i64>,
    /// The pane there already working on it.
    #[serde(default)]
    pub pane: Option<String>,
    #[serde(default)]
    pub url: String,
    /// Its description; a Mac from before descriptions sends none.
    #[serde(default)]
    pub body: String,
}

impl PullRequest {
    /// As this Mac's own list has one; its checks as a state, since that's all it says of them.
    #[must_use]
    pub fn open(&self) -> crate::git::open_pull_requests::OpenPullRequest {
        let mut checks = crate::git::pull_request::Checks::default();
        match self.checks.as_str() {
            "passing" => checks.passed = 1,
            "pending" => checks.running.push(String::new()),
            "failing" => checks.failed.push(crate::git::pull_request::Check { name: String::new(), url: None }),
            _ => {}
        }
        crate::git::open_pull_requests::OpenPullRequest {
            number: self.number,
            title: self.title.clone(),
            url: self.url.clone(),
            author: self.author.clone(),
            branch: self.branch.clone(),
            draft: self.draft,
            checks,
            updated: self.updated,
            body: self.body.clone(),
        }
    }
}

/// An issue as a linked Mac lists it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TicketRow {
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub status_color: Option<String>,
    /// `to_do`, `doing` or `done`, for trackers without colours.
    #[serde(default)]
    pub stage: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub tracker: String,
    /// The pane there already working on it.
    #[serde(default)]
    pub pane: Option<String>,
}

impl TicketRow {
    /// As this Mac's own tracker gives one; what the list doesn't carry (groups, tags, dates) is empty.
    #[must_use]
    pub fn ticket(&self) -> crate::tracker::Ticket {
        use crate::tracker::Stage;
        crate::tracker::Ticket {
            id: self.key.clone(),
            key: self.key.clone(),
            title: self.title.clone(),
            status: self.status.clone(),
            status_color: self.status_color.clone(),
            source: self.tracker.clone(),
            stage: match self.stage.as_deref() {
                Some("to_do") => Some(Stage::ToDo),
                Some("doing") => Some(Stage::Doing),
                Some("done") => Some(Stage::Done),
                _ => None,
            },
            url: self.url.clone(),
            group: None,
            list: None,
            priority: None,
            tags: Vec::new(),
            due: None,
        }
    }
}

/// One of a repo's groups of panes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
}

/// A pane on the other Mac.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Pane {
    pub id: String,
    /// The id of its repo.
    pub repo: String,
    pub name: String,
    state: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub waiting: Option<Waiting>,
    #[serde(default)]
    pub group: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub context: Option<u8>,
}

impl Pane {
    /// Its agent's state, as this Mac's own panes have it; a state it doesn't know is a shell.
    pub fn state(&self) -> AgentState {
        match self.state.as_str() {
            "idle" => AgentState::Idle,
            "working" => AgentState::Working,
            "needs_you" => AgentState::NeedsYou,
            "your_turn" => AgentState::YourTurn,
            "error" => AgentState::Error,
            _ => AgentState::Shell,
        }
    }
}

/// What a pane's agent waits for.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Waiting {
    /// `permission`, `question`, `done` or `failed`.
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub choices: Vec<Choice>,
}

impl Waiting {
    /// What it waits for, as this Mac keeps it: the Mac's words read back into their kind.
    #[must_use]
    pub fn read(&self) -> crate::agents::waiting::Waiting {
        use crate::agents::waiting::Waiting as Kept;
        match self.kind.as_str() {
            "permission" => match self.text.split_once(": ") {
                Some((tool, detail)) => Kept::Permission { tool: tool.to_owned(), detail: detail.to_owned() },
                None => Kept::Permission { tool: self.text.clone(), detail: String::new() },
            },
            "done" => Kept::Done(Some(self.text.clone()).filter(|text| !text.is_empty())),
            "failed" => Kept::Failed(self.text.clone()),
            _ => Kept::Question(self.text.clone()),
        }
    }
}

/// An answer the agent offers, picked with `choose` and its key.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

/// The panes that newly ask for the person between two lists: needing them, failed, or done. A
/// pane new in the list doesn't count (the link just came up, or it just opened).
pub fn calling(before: &[Pane], after: &[Pane]) -> Vec<(String, AgentState)> {
    let calls = |state: AgentState| matches!(state, AgentState::NeedsYou | AgentState::Error | AgentState::YourTurn);
    after
        .iter()
        .filter_map(|pane| {
            let was = before.iter().find(|old| old.id == pane.id)?.state();
            let now = pane.state();
            (now != was && calls(now)).then(|| (pane.id.clone(), now))
        })
        .collect()
}

/// A changed file on the other Mac.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ChangedFile {
    pub path: String,
    /// `added`, `modified`, `deleted`, `renamed` or `untracked`.
    pub state: String,
    #[serde(default)]
    pub added: u32,
    #[serde(default)]
    pub removed: u32,
    #[serde(default)]
    pub binary: bool,
}

/// A stretch of a diff under its `@@` header.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

/// One line of a hunk: `context`, `added` or `removed`, with its numbers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DiffLine {
    pub kind: String,
    #[serde(default)]
    pub old: Option<u32>,
    #[serde(default)]
    pub new: Option<u32>,
    pub text: String,
}

/// Reads one text message; None for one that isn't JSON or has no `type` this Mac knows.
pub fn read(text: &str) -> Option<FromMac> {
    serde_json::from_str(text).ok()
}

/// How long to wait before linking again after the `attempt`th failure in a row: soon at first,
/// then every half minute, so a Mac that's asleep or away isn't asked again and again.
pub fn retry_after(attempt: u32) -> std::time::Duration {
    std::time::Duration::from_secs(match attempt {
        0 => 1,
        1 => 2,
        2 => 5,
        3 => 10,
        _ => 30,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_pane_waits_for_back() {
        use crate::agents::waiting::Waiting as Kept;
        let sent = |kept: &Kept| {
            let wire = crate::phone::protocol::Waiting::of(kept);
            Waiting { kind: wire.kind.to_owned(), text: wire.text, choices: Vec::new() }.read()
        };
        for kept in [
            Kept::Permission { tool: "Bash".into(), detail: "npm test".into() },
            Kept::Question("Which branch?".into()),
            Kept::Done(Some("All green.".into())),
            Kept::Done(None),
            Kept::Failed("Out of credit".into()),
        ] {
            assert_eq!(sent(&kept), kept);
        }
    }

    #[test]
    fn keeps_a_linked_macs_assistants_and_their_threads_in_order() {
        let mut there = AssistantsThere::default();
        let mut hear = |json: &str| {
            let message = serde_json::from_str::<FromMac>(json).expect("reads");
            assert!(there.hear(&message));
            there.clone()
        };
        let told = hear(
            r#"{"type":"assistants","items":[{"id":"asst-1","name":"Spool","persona":"","agent":"codex","on":true,"working":false,"unread":1,"waiting":0},{"id":"asst-2","agent":"newcomer"}]}"#,
        );
        assert_eq!(told.rows.map(|rows| rows.len()), Some(1), "one it can't read doesn't hide the other");
        hear(
            r#"{"type":"assistant_thread","assistant":"asst-1","messages":[{"id":5,"at":1,"from":"you","text":"five"},{"id":6,"at":1,"from":"assistant","text":"six","card":{"kind":"approval","action":1,"server":"mail","tool":"send_reply","arguments":{},"read_only":false}}],"more":true}"#,
        );
        hear(
            r#"{"type":"assistant_thread","assistant":"asst-1","messages":[{"id":1,"at":1,"from":"you","text":"one"}],"more":false}"#,
        );
        // The newest page again, after the link came back: what's older is known already.
        hear(
            r#"{"type":"assistant_thread","assistant":"asst-1","messages":[{"id":6,"at":1,"from":"assistant","text":"six"}],"more":true}"#,
        );
        let told = hear(
            r#"{"type":"assistant_message","assistant":"asst-1","message":{"id":6,"at":1,"from":"assistant","text":"six","state":"allowed"}}"#,
        );
        let (thread, more) = &told.threads["asst-1"];
        assert_eq!(thread.iter().map(|message| message.id).collect::<Vec<_>>(), [1, 5, 6]);
        assert_eq!(thread[2].state, Some(crate::assistants::thread::CardState::Allowed));
        assert!(!more);
        assert!(!AssistantsThere::default().hear(&FromMac::Refused));
    }

    #[test]
    fn keeps_automations_it_cant_read_apart() {
        let book = serde_json::json!({
            "routines": [
                {"id": "r1", "name": "Nightly", "folder": "/code/acme-api", "prompt": "Test", "schedule": {"kind": "daily", "at": "02:00"}},
                {"id": "r2", "name": "Moon", "folder": "/code/acme-api", "prompt": "Test", "schedule": {"phase": "full"}, "on": false}
            ],
            "runs": []
        });
        let described = std::collections::HashMap::from([("r2".to_owned(), "At every full moon".to_owned())]);
        let there = automations(&book, &described, std::collections::HashMap::new());
        assert_eq!(there.book.routines.len(), 1);
        assert_eq!(there.unreadable[0].described, "At every full moon");
        assert!(!there.unreadable[0].on);
    }
    use crate::phone::protocol::{self, Details, ToPhone};

    #[test]
    fn reads_what_the_other_mac_sends() {
        let panes = ToPhone::Panes {
            repos: vec![protocol::Repo {
                id: "/code/acme-api".into(),
                name: "acme-api".into(),
                tracker: None,
                groups: vec![protocol::GroupRow { id: "/code/acme-api/.akyba-group-1".into(), name: "Billing".into() }],
                pull_requests: true,
            }],
            panes: vec![protocol::Pane {
                id: "1-2".into(),
                repo: "/code/acme-api".into(),
                name: "ABC-210".into(),
                state: protocol::state_name(AgentState::NeedsYou),
                agent: Some("claude"),
                waiting: Some(protocol::Waiting {
                    kind: "permission",
                    text: "Bash: pnpm db:migrate".into(),
                    choices: vec![protocol::Choice { key: "1".into(), label: "Yes".into() }],
                }),
                details: Details::default(),
                servers: Vec::new(),
                model: Some("Opus 5.5".into()),
                context: Some(10),
                group: Some("/code/acme-api/.akyba-group-1".into()),
                account: None,
            }],
            agents: vec!["claude", "codex"],
            default_agent: "claude",
            accounts: std::collections::BTreeMap::from([(
                "claude",
                vec![
                    protocol::AccountRow { id: "main".into(), name: "Personal".into(), default: false },
                    protocol::AccountRow { id: "work".into(), name: "Work".into(), default: true },
                ],
            )]),
        };
        let json = serde_json::to_string(&panes).expect("serialises");
        let Some(FromMac::Panes { repos, panes, agents, default_agent, accounts }) = read(&json) else {
            panic!("reads the panes")
        };
        assert_eq!(repos[0].groups[0].name, "Billing");
        assert_eq!(panes[0].state(), AgentState::NeedsYou);
        assert_eq!(panes[0].waiting.as_ref().map(|waiting| waiting.choices[0].label.as_str()), Some("Yes"));
        assert_eq!(panes[0].group.as_deref(), Some("/code/acme-api/.akyba-group-1"));
        assert_eq!(agents, ["claude", "codex"]);
        assert_eq!(default_agent.as_deref(), Some("claude"));
        assert_eq!(
            accounts["claude"].iter().find(|account| account.default).map(|account| account.name.as_str()),
            Some("Work")
        );

        let welcome = serde_json::to_string(&ToPhone::Welcome {
            mac: "Studio".into(),
            machine: None,
            exact: false,
            move_group: true,
            pong: true,
            chats: true,
            delivery: true,
        })
        .expect("json");
        assert_eq!(
            read(&welcome),
            Some(FromMac::Welcome {
                mac: "Studio".into(),
                machine: None,
                exact: false,
                move_group: true,
                delivery: true
            })
        );
        let delivery =
            serde_json::to_string(&ToPhone::Delivery { id: "m1".into(), pane: "1-2".into(), state: "queued" })
                .expect("json");
        assert_eq!(
            read(&delivery),
            Some(FromMac::Delivery { id: "m1".into(), pane: "1-2".into(), state: "queued".into() })
        );
        let report = Report::new(super::super::stats::Stats { cpu: Some(23), ..Default::default() });
        let stats = serde_json::to_string(&ToPhone::Stats(report.clone())).expect("serialises");
        assert_eq!(read(&stats), Some(FromMac::Stats(report)));
        // A followed conversation's turns now come to this Mac too, for conversation mode.
        assert_eq!(
            read(r#"{"type":"chat_update","pane":"1-2","turns":[]}"#),
            Some(FromMac::ChatUpdate { pane: "1-2".into(), turns: Vec::new() })
        );
        let changes = r#"{"type":"changes","pane":"1-2","scope":"uncommitted","branch":"b","files":[{"path":"src/a.ts","state":"modified","added":12,"removed":3}],"truncated":false}"#;
        let Some(FromMac::Changes { files, .. }) = read(changes) else { panic!("reads changes") };
        assert_eq!((files[0].path.as_str(), files[0].added, files[0].binary), ("src/a.ts", 12, false));
        let diff = r#"{"type":"diff","pane":"1-2","path":"src/a.ts","scope":"uncommitted","hunks":[{"header":"@@ -1 +1 @@","lines":[{"kind":"added","old":null,"new":1,"text":"x"}]}],"binary":false,"truncated":false}"#;
        let Some(FromMac::Diff { hunks, .. }) = read(diff) else { panic!("reads a diff") };
        assert_eq!(hunks[0].lines[0].new, Some(1));
        assert_eq!(read("not json"), None);
    }

    #[test]
    fn calls_only_on_a_change_to_a_calling_state() {
        let pane = |id: &str, state: &str| Pane {
            id: id.into(),
            repo: "/r".into(),
            name: id.into(),
            state: state.into(),
            agent: None,
            waiting: None,
            group: None,
            model: None,
            context: None,
        };
        let before = [pane("a", "working"), pane("b", "needs_you"), pane("c", "working")];
        let after = [pane("a", "needs_you"), pane("b", "needs_you"), pane("c", "working"), pane("d", "your_turn")];
        assert_eq!(calling(&before, &after), [("a".to_owned(), AgentState::NeedsYou)]);
        assert_eq!(calling(&[], &after), []);
    }

    #[test]
    fn waits_longer_after_each_failure() {
        assert!(retry_after(0) < retry_after(1));
        assert_eq!(retry_after(9), retry_after(40));
    }
}
