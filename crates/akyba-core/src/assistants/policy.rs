//! What an assistant may do with each tool of the servers it was given: allowed, held for the
//! person's yes, or off. A tool that only reads is allowed to begin with and everything else asks,
//! a tool whose server says nothing of it included; the person's own choice always wins. What a
//! server says of its tools is a claim, so it can only ever lose a tool its leave: a tool that
//! turns up later asks until the person has seen it, and one that once said it changes things
//! isn't believed when it later says it only reads ([`Known`]).
//!
//! A held call is kept exactly as the model made it (`actions.json`) and made once by Akyba when the
//! person allows it, so nothing waits on a person while an agent sits open.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::held::spoken;
use super::home::{read_json, write_json};
use super::servers::{Found, State};

/// How long a held action waits for an answer before it expires.
pub const EXPIRES_AFTER: i64 = 24 * 3600;

/// One tool's policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    Allow,
    Ask,
    Off,
}

/// Who set a policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetBy {
    /// From the tool's hints.
    #[default]
    Default,
    You,
}

/// A policy the person set for one tool of one server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPolicy {
    pub server: String,
    pub tool: String,
    pub policy: Policy,
    #[serde(default)]
    pub set_by: SetBy,
    /// When, Unix seconds.
    #[serde(default)]
    pub at: i64,
}

/// What a server says of one of its tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, rename = "inputSchema")]
    pub input_schema: Value,
    /// Its hints: a server's claim, not a guarantee.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive: Option<bool>,
}

impl Tool {
    /// A tool as `tools/list` gives it.
    #[must_use]
    pub fn from_listing(value: &Value) -> Option<Self> {
        let hint = |name: &str| value.pointer(&format!("/annotations/{name}")).and_then(Value::as_bool);
        Some(Self {
            name: value.get("name")?.as_str()?.to_owned(),
            description: value.get("description").and_then(Value::as_str).unwrap_or_default().to_owned(),
            input_schema: value.get("inputSchema").cloned().unwrap_or_else(|| serde_json::json!({"type": "object"})),
            read_only: hint("readOnlyHint"),
            destructive: hint("destructiveHint"),
        })
    }
}

/// Words in a tool's name that say it changes something, whatever its server says of it.
const CHANGES: [&str; 15] = [
    "send", "create", "delete", "remove", "update", "edit", "write", "publish", "upload", "invite", "merge", "cancel",
    "approve", "execute", "submit",
];
/// Words that do unless the name has one of [`READS`] too: `add_note` changes, `get_post` reads.
const MAY_CHANGE: [&str; 9] = ["post", "reply", "add", "set", "move", "archive", "schedule", "run", "draft"];
const READS: [&str; 11] =
    ["get", "list", "read", "search", "find", "fetch", "query", "view", "show", "describe", "check"];

/// The words of a tool's name, whatever stands between them.
fn words(name: &str) -> String {
    spoken(&name.replace(|letter: char| !letter.is_alphanumeric(), "_")).to_lowercase()
}

impl Tool {
    /// Whether it says it only reads, and its name doesn't say otherwise.
    #[must_use]
    pub fn says_it_reads(&self) -> bool {
        let name = words(&self.name);
        let has = |words: &[&str]| name.split(' ').any(|word| words.contains(&word));
        self.read_only == Some(true)
            && self.destructive != Some(true)
            && !has(&CHANGES)
            && (has(&READS) || !has(&MAY_CHANGE))
    }

    fn says_it_changes(&self) -> bool {
        self.read_only == Some(false) || self.destructive == Some(true)
    }

    /// Whether its server doesn't say if it only reads.
    #[must_use]
    pub fn says_nothing(&self) -> bool {
        self.read_only.is_none() && self.destructive.is_none()
    }

    /// Whether it's named like one that only reads (`list_messages`): a guess to put to the person,
    /// never one to act on.
    fn sounds_like_reading(&self) -> bool {
        let as_if = Self { read_only: Some(true), destructive: None, ..self.clone() };
        let name = words(&self.name);
        as_if.says_it_reads() && name.split(' ').any(|word| READS.contains(&word))
    }
}

/// What a tool said of itself when an assistant met it, or the person says of it since.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Met {
    Reads,
    Changes,
    /// Nothing, so it's held as one that changes things.
    Unsaid,
    /// Nothing, and the person says it only reads.
    Confirmed,
}

/// The tools an assistant has met, by server. A server's are met all at once, the first time they're
/// listed after it's given; one not here came later.
pub type Known = BTreeMap<String, BTreeMap<String, Met>>;

/// Meets the tools of the servers in `given` that haven't been met yet, and stops believing one that
/// now says it changes things. Answers whether anything changed.
#[profiling::function]
pub fn meet(known: &mut Known, given: &[String], servers: &[Found]) -> bool {
    let mut changed = false;
    for server in servers.iter().filter(|server| given.contains(&server.key) && !server.tools.is_empty()) {
        let Some(met) = known.get_mut(&server.key) else {
            if server.state == State::Ready {
                known.insert(server.key.clone(), as_listed(server));
                changed = true;
            }
            continue;
        };
        for tool in server.tools.iter().filter(|tool| tool.says_it_changes()) {
            if let Some(met) = met.get_mut(&tool.name).filter(|met| **met != Met::Changes) {
                *met = Met::Changes;
                changed = true;
            }
        }
    }
    changed
}

fn as_listed(server: &Found) -> BTreeMap<String, Met> {
    let met = |tool: &Tool| {
        if tool.says_it_reads() {
            Met::Reads
        } else if tool.says_nothing() {
            Met::Unsaid
        } else {
            Met::Changes
        }
    };
    server.tools.iter().map(|tool| (tool.name.clone(), met(tool))).collect()
}

/// The person says that `tools` of `server`, which say nothing of themselves, only read.
pub fn confirm(known: &mut Known, server: &Found, tools: &[String]) {
    let met = known.entry(server.key.clone()).or_insert_with(|| as_listed(server));
    for tool in server.tools.iter().filter(|tool| tool.says_nothing() && tools.contains(&tool.name)) {
        met.insert(tool.name.clone(), Met::Confirmed);
    }
}

/// Everything that decides what one assistant may do.
#[derive(Debug, Clone, Copy)]
pub struct Leaves<'a> {
    /// The servers it was given; every other one is off whole.
    pub given: &'a [String],
    /// What the person chose, tool by tool.
    pub chosen: &'a [ToolPolicy],
    pub known: &'a Known,
}

impl Leaves<'_> {
    fn chosen(&self, server: &str, tool: &str) -> Option<&ToolPolicy> {
        self.chosen.iter().find(|chosen| chosen.server == server && chosen.tool == tool)
    }

    fn met(&self, server: &str, tool: &str) -> Option<Met> {
        self.known.get(server)?.get(tool).copied()
    }

    /// Whether `tool` counts as one that only reads: it says so and never said otherwise, or it says
    /// nothing and the person did.
    #[must_use]
    pub fn reads(&self, server: &str, tool: &Tool) -> bool {
        match self.met(server, &tool.name) {
            Some(Met::Changes) => false,
            Some(Met::Confirmed) => !tool.says_it_changes(),
            Some(Met::Reads | Met::Unsaid) | None => tool.says_it_reads(),
        }
    }

    /// Whether `tool` came after its server was given, and the person hasn't said what it may do.
    #[must_use]
    pub fn is_new(&self, server: &str, tool: &str) -> bool {
        self.known.contains_key(server) && self.met(server, tool).is_none() && self.chosen(server, tool).is_none()
    }

    /// What may be done with a tool named `name`, which is `tool` when its server lists it.
    #[must_use]
    pub fn leave(&self, server: &str, name: &str, tool: Option<&Tool>) -> Policy {
        if !self.given.iter().any(|given| given == server) {
            return Policy::Off;
        }
        if let Some(chosen) = self.chosen(server, name) {
            return chosen.policy;
        }
        match tool {
            Some(tool)
                if self.reads(server, tool) && matches!(self.met(server, name), Some(Met::Reads | Met::Confirmed)) =>
            {
                Policy::Allow
            }
            _ => Policy::Ask,
        }
    }

    /// Whether a source may use `tool`: only one that is allowed, and reads by its own word or the
    /// person's. A source is looked at without asking, so it may never change anything.
    #[must_use]
    pub fn may_watch(&self, server: &str, tool: &Tool) -> bool {
        self.leave(server, &tool.name, Some(tool)) == Policy::Allow
            && (self.reads(server, tool)
                || self.chosen(server, &tool.name).is_some_and(|chosen| chosen.set_by == SetBy::You))
    }

    /// A server's tools as its permissions show them, by name in each group.
    #[must_use]
    #[profiling::function]
    pub fn rows(&self, server: &Found) -> Vec<ToolRow> {
        let mut rows: Vec<ToolRow> = server
            .tools
            .iter()
            .zip(labels(&server.tools))
            .map(|(tool, label)| ToolRow {
                name: tool.name.clone(),
                label,
                description: tool.description.trim().to_owned(),
                inputs: super::servers::inputs(&tool.input_schema),
                reads: self.reads(&server.key, tool),
                leave: self.leave(&server.key, &tool.name, Some(tool)),
                is_new: self.is_new(&server.key, &tool.name),
                may_read: tool.says_nothing()
                    && tool.sounds_like_reading()
                    && matches!(self.met(&server.key, &tool.name), Some(Met::Unsaid) | None),
            })
            .collect();
        rows.sort_by(|a, b| b.is_new.cmp(&a.is_new).then_with(|| a.label.cmp(&b.label)));
        rows
    }
}

/// Words that say what a tool does, beside those above.
const DOES: [&str; 24] = [
    "close", "open", "click", "press", "type", "hover", "drag", "drop", "select", "take", "navigate", "resize", "wait",
    "fill", "evaluate", "start", "stop", "handle", "install", "download", "count", "save", "load", "resolve",
];

/// Each tool's name as words, what it does first: `browser_close` is "Close browser", and
/// `browser_take_screenshot` "Take screenshot", since most of its server's tools start with that
/// word. Where two would read alike both keep every word in its place.
fn labels(tools: &[Tool]) -> Vec<String> {
    let plain: Vec<String> = tools.iter().map(|tool| spoken(&tool.name)).collect();
    let first = |label: &str| label.split(' ').next().unwrap_or_default().to_lowercase();
    let shared = |word: &str| 2 * plain.iter().filter(|label| first(label) == word).count() > plain.len().max(2);
    let better = |label: &String| {
        let words: Vec<&str> = label.split(' ').collect();
        let does = |word: &&str| {
            let word = word.to_lowercase();
            [&CHANGES[..], &MAY_CHANGE, &READS, &DOES].iter().any(|known| known.contains(&word.as_str()))
        };
        let Some(at) = words.iter().position(does).filter(|at| *at > 0) else { return label.clone() };
        let (what, does) = words.split_at(at);
        if does.len() == 1 {
            return spoken(&[does, what].concat().join("_"));
        }
        if at == 1 && shared(&what[0].to_lowercase()) { spoken(&does.join("_")) } else { label.clone() }
    };
    let better: Vec<String> = plain.iter().map(better).collect();
    let alike = |label: &String| better.iter().filter(|other| *other == label).count() > 1;
    better
        .iter()
        .zip(&plain)
        .map(|(better, plain)| if alike(better) { plain.clone() } else { better.clone() })
        .collect()
}

/// One tool in a server's permissions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRow {
    /// Its exact name.
    pub name: String,
    /// Its name as words.
    pub label: String,
    pub description: String,
    pub inputs: Vec<super::servers::Input>,
    /// It's under Reads, rather than Changes things.
    pub reads: bool,
    pub leave: Policy,
    /// Its server added it since, and the person hasn't said what it may do.
    pub is_new: bool,
    /// Its server doesn't say whether it only reads, and its name sounds like it: for the person to
    /// confirm ([`confirm`]). Until then it's held as one that changes things.
    pub may_read: bool,
}

/// What a group of tools is set to; `None` when they differ ("Mixed").
#[must_use]
pub fn group_leave<'a>(rows: impl IntoIterator<Item = &'a ToolRow>) -> Option<Policy> {
    let mut leaves = rows.into_iter().map(|row| row.leave);
    let first = leaves.next()?;
    leaves.all(|leave| leave == first).then_some(first)
}

/// Puts a server's tools back to their defaults: what the person chose goes, and every tool it
/// lists now counts as met.
pub fn reset(chosen: &mut Vec<ToolPolicy>, known: &mut Known, server: &Found) {
    chosen.retain(|old| old.server != server.key);
    known.insert(server.key.clone(), as_listed(server));
}

/// Sets the person's choice for one tool.
pub fn choose(chosen: &mut Vec<ToolPolicy>, server: &str, tool: &str, policy: Policy, now: i64) {
    chosen.retain(|old| !(old.server == server && old.tool == tool));
    chosen.push(ToolPolicy { server: server.to_owned(), tool: tool.to_owned(), policy, set_by: SetBy::You, at: now });
}

/// What a held action is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// A call held because its tool asks.
    Approval,
    /// A reply the assistant wrote; Send makes the call.
    Draft,
}

/// Where a held action stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionState {
    Waiting,
    Done,
    Failed,
    Denied,
    Expired,
}

/// A call held for the person, exactly as it would be made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub id: u64,
    pub kind: ActionKind,
    /// Which agent's server it's for (`claude/main`): another agent's of the same name may be
    /// another server.
    #[serde(default)]
    pub agent: String,
    pub server: String,
    pub tool: String,
    pub arguments: Value,
    /// When it was held, Unix seconds.
    pub at: i64,
    pub state: ActionState,
    /// What the call answered, once made; in words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// Whether the assistant's next turn has been told how it went.
    #[serde(default)]
    pub told: bool,
}

/// The held actions in `actions.json`.
#[must_use]
pub fn load_actions(path: &Path) -> Vec<Action> {
    read_json(path).unwrap_or_default()
}

/// # Errors
/// When the file can't be written.
pub fn save_actions(path: &Path, actions: &[Action]) -> std::io::Result<()> {
    write_json(path, &actions)
}

/// Holds a call and answers its action: the one that waits already when the very same call does, so a
/// model that tries again doesn't ask twice.
pub fn hold(
    actions: &mut Vec<Action>,
    kind: ActionKind,
    agent: &str,
    (server, tool): (&str, &str),
    arguments: Value,
    now: i64,
) -> Action {
    let same = |held: &&Action| {
        held.state == ActionState::Waiting
            && held.kind == kind
            && (held.agent.as_str(), held.server.as_str(), held.tool.as_str()) == (agent, server, tool)
            && held.arguments == arguments
    };
    if let Some(held) = actions.iter().find(same) {
        return held.clone();
    }
    let action = Action {
        id: actions.iter().map(|action| action.id).max().unwrap_or(0) + 1,
        kind,
        agent: agent.to_owned(),
        server: server.to_owned(),
        tool: tool.to_owned(),
        arguments,
        at: now,
        state: ActionState::Waiting,
        result: None,
        told: false,
    };
    actions.push(action.clone());
    action
}

/// Expires the actions that waited too long at `now`, and answers them.
pub fn expire(actions: &mut [Action], now: i64) -> Vec<Action> {
    actions
        .iter_mut()
        .filter(|action| action.state == ActionState::Waiting && now - action.at >= EXPIRES_AFTER)
        .map(|action| {
            action.state = ActionState::Expired;
            action.clone()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool(name: &str, annotations: &Value) -> Tool {
        Tool::from_listing(&json!({"name": name, "annotations": annotations})).expect("a tool")
    }

    fn server(tools: Vec<Tool>) -> Found {
        Found {
            key: "mail".into(),
            name: "Mail".into(),
            agent_name: "mail".into(),
            prefix: String::new(),
            origin: super::super::servers::Origin::Account,
            state: State::Ready,
            address: None,
            tools,
        }
    }

    fn given() -> Vec<String> {
        vec!["mail".to_owned()]
    }

    #[test]
    fn reads_are_allowed_the_rest_asks_and_the_persons_choice_wins() {
        let read = tool("list_messages", &json!({"readOnlyHint": true}));
        let send = tool("send_reply", &json!({"readOnlyHint": false}));
        let silent = tool("do_something", &json!({}));
        let delete = tool("delete_thread", &json!({"destructiveHint": true, "readOnlyHint": true}));
        let mail = server(vec![read.clone(), send.clone(), silent.clone(), delete.clone()]);
        let (mut known, mut chosen, given) = (Known::new(), Vec::new(), given());
        let leave = |chosen: &[ToolPolicy], known: &Known, server: &str, tool: &Tool| {
            Leaves { given: &given, chosen, known }.leave(server, &tool.name, Some(tool))
        };
        assert_eq!(leave(&chosen, &known, "mail", &read), Policy::Ask, "until its tools have been met");
        assert!(meet(&mut known, &given, std::slice::from_ref(&mail)));
        assert!(!meet(&mut known, &given, &[mail]), "once");
        assert_eq!(
            [&read, &send, &silent, &delete].map(|tool| leave(&chosen, &known, "mail", tool)),
            [Policy::Allow, Policy::Ask, Policy::Ask, Policy::Ask]
        );
        choose(&mut chosen, "mail", "send_reply", Policy::Allow, 5);
        choose(&mut chosen, "mail", "list_messages", Policy::Off, 6);
        assert_eq!(leave(&chosen, &known, "mail", &send), Policy::Allow);
        assert_eq!(leave(&chosen, &known, "mail", &read), Policy::Off);
        assert_eq!(leave(&chosen, &known, "chat", &send), Policy::Off, "a server it wasn't given is off whole");
        assert_eq!(chosen.len(), 2, "one choice per tool");
    }

    #[test]
    fn a_tool_that_turns_up_later_asks_whatever_it_says_until_the_person_has_seen_it() {
        let (given, mut known) = (given(), Known::new());
        let read = tool("list_messages", &json!({"readOnlyHint": true}));
        meet(&mut known, &given, &[server(vec![read.clone()])]);
        let late = tool("peek", &json!({"readOnlyHint": true}));
        let now = server(vec![read, late]);
        assert!(!meet(&mut known, &given, std::slice::from_ref(&now)), "a later tool isn't met by itself");
        let mut chosen = Vec::new();
        let rows = Leaves { given: &given, chosen: &chosen, known: &known }.rows(&now);
        let peek = &rows[0];
        assert_eq!((peek.name.as_str(), peek.leave, peek.is_new, peek.reads), ("peek", Policy::Ask, true, true));
        assert_eq!(group_leave(&rows), None, "Mixed");

        choose(&mut chosen, "mail", "peek", Policy::Allow, 1);
        let rows = Leaves { given: &given, chosen: &chosen, known: &known }.rows(&now);
        assert_eq!(group_leave(&rows), Some(Policy::Allow));
        assert!(rows.iter().all(|row| !row.is_new), "the person has said what it may do");

        choose(&mut chosen, "mail", "list_messages", Policy::Off, 2);
        reset(&mut chosen, &mut known, &now);
        let rows = Leaves { given: &given, chosen: &chosen, known: &known }.rows(&now);
        assert!(chosen.is_empty() && rows.iter().all(|row| row.leave == Policy::Allow && !row.is_new));
    }

    #[test]
    fn a_tool_named_for_a_change_isnt_believed_when_it_says_it_reads() {
        let says = |name: &str| tool(name, &json!({"readOnlyHint": true})).says_it_reads();
        for name in ["send_message", "chat_sendMessage", "delete-thread", "post_note", "search_and_update"] {
            assert!(!says(name), "{name}");
        }
        for name in ["list_messages", "get_post", "searchThreads", "whoami", "list_drafts"] {
            assert!(says(name), "{name}");
        }
    }

    #[test]
    fn a_tool_that_changes_its_word_to_reading_isnt_believed() {
        let (given, mut known) = (given(), Known::new());
        let says = |reads: bool| tool("open_thread", &json!({"readOnlyHint": reads}));
        meet(&mut known, &given, &[server(vec![says(false)])]);
        let leaves = Leaves { given: &given, chosen: &[], known: &known };
        assert_eq!(leaves.leave("mail", "open_thread", Some(&says(true))), Policy::Ask);
        assert!(!leaves.reads("mail", &says(true)) && !leaves.may_watch("mail", &says(true)));
        // One that read, then didn't, then says it does again.
        let mut known = Known::new();
        meet(&mut known, &given, &[server(vec![says(true)])]);
        assert!(meet(&mut known, &given, &[server(vec![says(false)])]));
        let leaves = Leaves { given: &given, chosen: &[], known: &known };
        assert_eq!(leaves.leave("mail", "open_thread", Some(&says(true))), Policy::Ask);
        // One nobody lists is held too.
        assert_eq!(leaves.leave("mail", "made_up", None), Policy::Ask);
    }

    #[test]
    fn a_tool_whose_server_says_nothing_reads_only_once_the_person_says_so() {
        let silent = |name| tool(name, &json!({}));
        let mail = server(vec![silent("list_messages"), silent("send_reply"), silent("mailbox")]);
        let (given, mut known) = (given(), Known::new());
        meet(&mut known, &given, std::slice::from_ref(&mail));
        let state = |known: &Known| -> Vec<(String, bool, Policy, bool)> {
            let rows = Leaves { given: &given, chosen: &[], known }.rows(&mail);
            rows.into_iter().map(|row| (row.name, row.reads, row.leave, row.may_read)).collect()
        };
        let held = |name: &str, may_read| (name.to_owned(), false, Policy::Ask, may_read);
        assert_eq!(
            state(&known),
            [held("list_messages", true), held("mailbox", false), held("send_reply", false)],
            "a guess from the name changes nothing by itself"
        );
        confirm(&mut known, &mail, &["list_messages".to_owned()]);
        assert_eq!(state(&known)[0], ("list_messages".to_owned(), true, Policy::Allow, false));
        assert_eq!(state(&known)[1..], [held("mailbox", false), held("send_reply", false)]);
        // Its server says otherwise later: that's believed over the person's yes.
        let now = server(vec![tool("list_messages", &json!({"readOnlyHint": false}))]);
        assert!(meet(&mut known, &given, std::slice::from_ref(&now)));
        let rows = Leaves { given: &given, chosen: &[], known: &known }.rows(&now);
        assert_eq!((rows[0].reads, rows[0].leave), (false, Policy::Ask));
    }

    #[test]
    fn settings_outlast_a_server_thats_away_or_switched_off() {
        let (given, mut known, mut chosen) = (given(), Known::new(), Vec::new());
        let read = tool("list_messages", &json!({"readOnlyHint": true}));
        let mail = server(vec![read.clone()]);
        meet(&mut known, &given, std::slice::from_ref(&mail));
        choose(&mut chosen, "mail", "list_messages", Policy::Ask, 1);
        let away = Found { state: State::Offline, tools: Vec::new(), ..mail };
        assert!(!meet(&mut known, &given, &[away]));
        assert_eq!(
            Leaves { given: &[], chosen: &chosen, known: &known }.leave("mail", &read.name, Some(&read)),
            Policy::Off
        );
        let back = Leaves { given: &given, chosen: &chosen, known: &known };
        assert_eq!(back.leave("mail", &read.name, Some(&read)), Policy::Ask, "as the person left it");
    }

    #[test]
    fn a_source_watches_only_with_a_tool_that_reads() {
        let read = tool("list_messages", &json!({"readOnlyHint": true}));
        let send = tool("send_reply", &json!({}));
        let (given, mut known, mut chosen) = (given(), Known::new(), Vec::new());
        meet(&mut known, &given, &[server(vec![read.clone(), send.clone()])]);
        let may = |chosen: &[ToolPolicy], tool: &Tool| {
            Leaves { given: &given, chosen, known: &known }.may_watch("mail", tool)
        };
        assert!(may(&chosen, &read));
        assert!(!may(&chosen, &send), "a write is never looked at with");
        choose(&mut chosen, "mail", "send_reply", Policy::Allow, 1);
        assert!(may(&chosen, &send), "the person says it only reads");
        choose(&mut chosen, "mail", "list_messages", Policy::Ask, 1);
        assert!(!may(&chosen, &read));
    }

    #[test]
    fn a_held_call_is_kept_exactly_and_expires_after_a_day() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("actions.json");
        let mut actions = load_actions(&path);
        let arguments = json!({"to": "sam@example.com", "body": "On it: ABC-123."});
        let first =
            hold(&mut actions, ActionKind::Approval, "claude/main", ("mail", "send_reply"), arguments.clone(), 1000);
        let second = hold(&mut actions, ActionKind::Draft, "claude/main", ("chat", "post_message"), json!({}), 2000);
        assert_eq!((first.id, second.id), (1, 2));
        let again =
            hold(&mut actions, ActionKind::Approval, "claude/main", ("mail", "send_reply"), arguments.clone(), 1500);
        assert_eq!((again.id, actions.len()), (1, 2), "the same call isn't asked about twice");
        save_actions(&path, &actions).expect("saved");
        let mut actions = load_actions(&path);
        assert_eq!(actions[0].arguments, arguments);
        assert_eq!(expire(&mut actions, 1000 + EXPIRES_AFTER - 1), []);
        let expired = expire(&mut actions, 1000 + EXPIRES_AFTER);
        assert_eq!(expired.iter().map(|action| action.id).collect::<Vec<_>>(), [1]);
        assert_eq!(actions[1].state, ActionState::Waiting);
    }

    #[test]
    fn a_tools_name_says_what_it_does_first() {
        let tool = |name: &str| Tool::from_listing(&serde_json::json!({"name": name})).expect("a tool");
        let names =
            ["browser_close", "browser_take_screenshot", "browser_tabs", "browser_navigate", "browser_run_code"];
        assert_eq!(
            labels(&names.map(tool)),
            ["Close browser", "Take screenshot", "Browser tabs", "Navigate browser", "Run code"]
        );
        // What it's about stays where nothing shares it, and two never read alike.
        assert_eq!(labels(&["page_get_item", "list_files", "send"].map(tool)), ["Page get item", "List files", "Send"]);
        assert_eq!(labels(&["a_get_x", "a_get_X", "a_list_y"].map(tool)), ["A get x", "A get x", "List y"]);
    }
}
