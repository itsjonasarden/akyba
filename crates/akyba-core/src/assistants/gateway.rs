//! What becomes of each call a run makes, without the network. Every call is put to these rules
//! outside the model, whichever way its agent asks: Claude Code and Antigravity call their servers
//! themselves and ask first ([`decide`]); Codex calls through Akyba's MCP server, where its servers'
//! tools are offered as `<server>__<tool>` with their own descriptions and schemas ([`route`]).
//! Akyba's own tools (`akyba__…`) are there for all three. A call is made when its tool is allowed,
//! held when it asks, and refused when it's off or of a server the assistant wasn't given.

use serde_json::{Value, json};

use super::engine::RunKind;
use super::jobs;
use super::learning::{Proposal, Said};
use super::policy::{Leaves, Policy};
use super::reminders::Wanted;
use super::servers::{self, Found};

/// Between a server's name and its tool's.
pub const SEPARATOR: &str = "__";

/// Akyba's own tools' server name.
pub const OWN: &str = "akyba";

/// Who is calling: the run Akyba started, and what it may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunContext {
    pub assistant: String,
    pub kind: RunKind,
    /// The person's message the run answers; only then can it learn.
    pub said: Option<Said>,
}

/// A tool's name as a run sees it.
#[must_use]
pub fn tool_name(server: &str, tool: &str) -> String {
    format!("{server}{SEPARATOR}{tool}")
}

/// What sets and stops the assistant's jobs.
fn job_tools() -> [Value; 2] {
    [
        json!({
            "name": tool_name(OWN, "set_job"),
            "description": "Set up something you do on your own from now on, or change one of your jobs, as the person just asked: \"every weekday at nine tell me what's on my list\", \"tell me when someone waits on my review\", \"quiet after ten\", \"make it eight\", \"pause that\". One call for each job. Akyba keeps the time and starts you then. When they leave something out, pick what's sensible and say what you picked; they can undo it. To change one, give its id and only what changes.",
            "inputSchema": {"type": "object", "properties": {
                "id": {"type": "string", "description": "The job to change, from your list. Leave it out for a new one."},
                "what": {"type": "string", "description": "What you do, in a few of the person's own words and their language, without when: what's on my ClickUp list. It's all you're told when its time comes, so keep every wish and condition of theirs in it: my issues, only if one is late. Add nothing they didn't say, no topics, sections or extras: a summary of the week stays a summary of the week. When its condition isn't met you'll say nothing."},
                "when": {"type": "string", "enum": ["at_times", "as_it_comes", "digest", "quiet"], "description": "at_times: at its days and hours you look things up and tell them. as_it_comes: tell them of something when it happens; give watch, or needs when its server is off. digest: at its days and hours, one message of what came in from what you watch and could wait. quiet: hours you say nothing in, from at until until."},
                "days": {"type": "array", "items": {"type": "string", "enum": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]}, "description": "Every day when left out."},
                "at": {"type": "string", "description": "09:00, on the person's clock: its time, the first of the day with every_hours, or when quiet begins."},
                "every_hours": {"type": "integer", "description": "Again every this many hours from at."},
                "until": {"type": "string", "description": "17:00: the last of the day with every_hours, or when quiet ends."},
                "urgent_comes_through": {"type": "boolean", "description": "For quiet: what can't wait still comes."},
                "needs": {"type": "string", "description": "The server it can't do without, as list_jobs names it, also when it's off: ClickUp. Only the person can switch one on; Akyba asks them."},
                "watch": {"type": "array", "description": "For as_it_comes: the read tools of one server that list what's new, which Akyba calls itself, with no model, comparing what comes back: every minute for a chat, every two for mail and every five for anything else. One look, or several when one doesn't cover every part of what the person asked: for direct messages and mentions, a look for each unless one query finds both. Ask for messages whole where a tool can answer shortened or whole (a response_format of detailed, not concise).", "items": {"type": "object", "properties": {
                    "tool": {"type": "string", "description": "Its full name, as you see it."},
                    "arguments": {"type": "object", "description": "Its arguments. {since}, {since_iso} and {me} are filled in each time: since the last look, and the person's address. Where the tool takes a time to list from (after, oldest, since), give it {since} or {since_iso}, so each look brings only what's new."},
                    "label": {"type": "string", "description": "What it's called where its news shows: Slack."}
                }, "required": ["tool", "arguments"]}},
                "watching": {"type": "string", "description": "For as_it_comes: what the looks cover together, in plain words the person reads: Slack: direct messages to you and mentions of you. Check first that it covers every part of what they asked."},
                "paused": {"type": "boolean", "description": "true pauses the job, false has it go on."},
                "pause_until": {"type": "string", "description": "Pause it until then, when it goes on by itself: 2026-12-28 for the start of that day, or 2026-12-28 09:00."},
                "quote": {"type": "string", "description": "The person's words that ask for it, exactly."}
            }, "required": ["quote"]},
        }),
        json!({
            "name": tool_name(OWN, "stop_job"),
            "description": "Stop one of your jobs for good, as the person just asked. Quote their words exactly.",
            "inputSchema": {"type": "object", "properties": {
                "id": {"type": "string", "description": "Its id, from the list."},
                "quote": {"type": "string"}
            }, "required": ["id", "quote"]},
        }),
    ]
}

/// What runs a command on the person's Mac, by their rules ([`super::commands`]).
fn command_tool() -> Value {
    json!({
        "name": tool_name(OWN, super::commands::TOOL),
        "description": "Run a command on the person's Mac, as them, in the folder they chose: one program and its words, as you'd type it (docker system df). What they allowed runs at once and you get its output; anything else waits for their yes, so don't retry it; what they never allow is refused. No ; && | $( ) backticks or redirects, and nothing is expanded: quote * ~ and the like. Say in your answer, in words, what you ran and what came of it.",
        "inputSchema": {"type": "object", "properties": {
            "command": {"type": "string", "description": "The command, exactly."}
        }, "required": ["command"]},
        "annotations": {"readOnlyHint": false, "destructiveHint": true},
    })
}

/// What lets a command run without asking, or never, as the person's message asks.
fn allow_command_tool() -> Value {
    json!({
        "name": tool_name(OWN, "allow_command"),
        "description": "Let a command run from now on without asking, or never, as the person just asked in their message (\"you may run docker system df\", \"never run docker volume prune\"). The command must be written out in their message, exactly; a * in it stands for any value in one word. Quote their words exactly.",
        "inputSchema": {"type": "object", "properties": {
            "command": {"type": "string", "description": "The command as they wrote it."},
            "never": {"type": "boolean", "description": "true: it's never run, even after a yes."},
            "quote": {"type": "string", "description": "The person's words that ask for it, exactly."}
        }, "required": ["command", "quote"]},
    })
}

fn own_tools(context: &RunContext) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": tool_name(OWN, "post"),
            "description": "Post a message to the person in your conversation now, before your answer. Use it to say something while you keep working.",
            "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]},
            "annotations": {"readOnlyHint": false},
        }),
        json!({
            "name": tool_name(OWN, "draft"),
            "description": "Write a reply for the person to send: the tool that would send it and its exact arguments. Nothing is sent until they press Send.",
            "inputSchema": {"type": "object", "properties": {
                "tool": {"type": "string", "description": "The sending tool's full name, as you see it."},
                "arguments": {"type": "object", "description": "Its arguments, exactly as the call would take them."},
                "to": {"type": "string", "description": "Who it goes to, in words."},
                "text": {"type": "string", "description": "What it says, for the person to read."}
            }, "required": ["tool", "arguments", "to", "text"]},
        }),
        json!({
            "name": tool_name(OWN, "list_reminders"),
            "description": "List the reminders that wait to come, with their ids and times.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true},
        }),
        command_tool(),
        json!({
            "name": tool_name(OWN, "list_jobs"),
            "description": "List your jobs, everything you do on your own, with their ids and what came of the last runs of each (told them, had nothing to say, didn't work), and the servers a job can need: on, off, or not signed in. Look here before you say whether you checked something.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": {"readOnlyHint": true},
        }),
    ];
    if context.said.is_some() {
        tools.extend(job_tools());
        tools.push(json!({
            "name": tool_name(OWN, "set_reminder"),
            "description": "Message the person later, once, or with the same words again and again, as they just asked (\"message me in one minute with a poem\", \"remind me to stretch every hour\"). What you look up or do at set times is a job (akyba__set_job). Akyba keeps the time and brings it to the second, so never wait yourself. Write the whole message now in text; only when it needs what's new at that time, set needs_a_turn and say in text what to do then. Give one of after_seconds, at, every_minutes, or days with at.",
            "inputSchema": {"type": "object", "properties": {
                "name": {"type": "string", "description": "What it's called in the person's list, 60 characters at most: A poem, Stand up and stretch. It never gives the message away."},
                "text": {"type": "string", "description": "The message exactly as they'll read it, or with needs_a_turn, what you're to do then."},
                "needs_a_turn": {"type": "boolean", "description": "You're started at that time to do what text says, with your tools."},
                "after_seconds": {"type": "integer", "description": "How long after the person's message."},
                "at": {"type": "string", "description": "2026-12-21 09:30, or 09:30 for the next time that comes, on the person's clock."},
                "every_minutes": {"type": "integer", "description": "Repeat this often: 5 or more, 30 or more with needs_a_turn. The first comes after as long, or at at."},
                "days": {"type": "array", "items": {"type": "string", "enum": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"]}, "description": "Repeat on these days, at the time of day in at."},
                "quote": {"type": "string", "description": "The person's words that ask for it, exactly."}
            }, "required": ["name", "text", "quote"]},
        }));
        tools.push(json!({
            "name": tool_name(OWN, "cancel_reminder"),
            "description": "Cancel a reminder the person just asked you to. Quote their words exactly.",
            "inputSchema": {"type": "object", "properties": {
                "id": {"type": "string", "description": "Its id, from the list."},
                "quote": {"type": "string"}
            }, "required": ["id", "quote"]},
        }));
        tools.push(json!({
            "name": tool_name(OWN, "set_level"),
            "description": "Show more or less of your character, as the person just asked (\"be less dramatic\", \"you can joke more\"). Anything else about how you write (\"be shorter\", \"write less formally\") is a rule of kind style: use akyba__propose_rule.",
            "inputSchema": {"type": "object", "properties": {
                "level": {"type": "string", "enum": ["subtle", "balanced", "expressive"]},
                "quote": {"type": "string", "description": "The person's words that ask for it, exactly."}
            }, "required": ["level", "quote"]},
        }));
        tools.push(json!({
            "name": tool_name(OWN, "propose_rule"),
            "description": "Propose a rule the person just asked for, about what to tell them or how to write. Quote their words exactly. Hours in which they don't want to be disturbed are never a rule, in whatever language they say it: that's akyba__set_job with when quiet.",
            "inputSchema": {"type": "object", "properties": {
                "text": {"type": "string"},
                "kind": {"type": "string", "enum": ["mute", "always_urgent", "digest_only", "style"]},
                "scope": {"type": "string", "description": "A source's name, when it's about one source."},
                "quote": {"type": "string", "description": "The person's words that ask for it, exactly."},
                "quiet_hours": {"type": "boolean", "description": "Whether it says in which hours not to disturb them."},
                "replaces": {"type": "string", "description": "The id of a rule this one changes."}
            }, "required": ["text", "kind", "quiet_hours", "quote"]},
        }));
        tools.push(allow_command_tool());
        tools.push(json!({
            "name": tool_name(OWN, "remember"),
            "description": "Remember a fact the person just told you. Quote their words exactly.",
            "inputSchema": {"type": "object", "properties": {
                "text": {"type": "string"},
                "quote": {"type": "string"}
            }, "required": ["text", "quote"]},
        }));
    }
    tools
}

/// The `tools/list` answer for a run: Akyba's own tools, and those of `servers` that aren't off.
/// `servers` is empty for an agent that uses its servers itself.
#[must_use]
pub fn listing(servers: &[Found], leaves: &Leaves, context: &RunContext) -> Value {
    if !context.kind.is_turn() {
        return json!({"tools": []});
    }
    let mut tools = own_tools(context);
    for server in servers {
        for tool in server.tools.iter().filter(|tool| leaves.leave(&server.key, &tool.name, Some(tool)) != Policy::Off)
        {
            let mut annotations = serde_json::Map::new();
            if let Some(read_only) = tool.read_only {
                annotations.insert("readOnlyHint".into(), read_only.into());
            }
            tools.push(json!({
                "name": tool_name(&server.key, &tool.name),
                "description": tool.description,
                "inputSchema": tool.input_schema,
                "annotations": annotations,
            }));
        }
    }
    json!({"tools": tools})
}

/// The tools a Claude Code turn isn't told of, as it names them: every tool of a server that isn't
/// given, and each that's off.
#[must_use]
pub fn hidden(servers: &[Found], leaves: &Leaves) -> Vec<String> {
    let mut hidden = Vec::new();
    for server in servers {
        if !leaves.given.contains(&server.key) {
            hidden.push(format!("mcp__{}__*", server.key));
            continue;
        }
        let off = server.tools.iter().filter(|tool| leaves.leave(&server.key, &tool.name, None) == Policy::Off);
        hidden.extend(off.map(|tool| format!("mcp__{}__{}", server.key, servers::claude_key(&tool.name))));
    }
    hidden
}

/// [`hidden`] for Antigravity, which keeps what a server says of its tools in a file each: those of a
/// server that's off, and of a tool that's off.
#[must_use]
pub fn hidden_files(servers: &[Found], leaves: &Leaves) -> Vec<String> {
    let mut hidden = Vec::new();
    for server in servers {
        if leaves.given.contains(&server.key) {
            let off = server.tools.iter().filter(|tool| leaves.leave(&server.key, &tool.name, None) == Policy::Off);
            hidden.extend(off.map(|tool| format!("{}/{}.json", server.agent_name, tool.name)));
        } else {
            hidden.push(format!("{}/*", server.agent_name));
        }
    }
    hidden
}

/// One of Akyba's own tools, called.
#[derive(Debug, Clone, PartialEq)]
pub enum Own {
    Post { text: String },
    Draft { server: String, tool: String, arguments: Value, to: String, text: String },
    Remember { text: String, quote: String },
    ProposeRule(Proposal),
    SetReminder(Wanted),
    ListReminders,
    CancelReminder { id: String, quote: String },
    SetJob(Box<jobs::Wanted>),
    ListJobs,
    StopJob { id: String, quote: String },
    SetLevel { level: String, quote: String },
    RunCommand { command: String },
    AllowCommand { command: String, never: bool, quote: String },
}

/// What becomes of one call.
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Own(Own),
    /// The call may be made.
    Allow {
        server: String,
        tool: String,
        arguments: Value,
    },
    /// Keep it for the person.
    Hold {
        server: String,
        tool: String,
        arguments: Value,
        read_only: bool,
    },
    /// Answer the model with why not.
    Refuse(String),
}

fn string(arguments: &Value, name: &str) -> String {
    arguments.get(name).and_then(Value::as_str).unwrap_or_default().trim().to_owned()
}

/// What becomes of a call to `tool` of `server`, one of an agent's own servers. A tool its server
/// didn't list as the run began is held, whatever it says of itself.
#[must_use]
pub fn decide(server: &Found, tool: &str, arguments: Value, leaves: &Leaves) -> Route {
    let listed = server.tools.iter().find(|known| known.name == tool);
    let (key, tool) = (server.key.clone(), tool.to_owned());
    match leaves.leave(&key, &tool, listed) {
        Policy::Allow => Route::Allow { server: key, tool, arguments },
        Policy::Ask => {
            let read_only = listed.is_some_and(|tool| leaves.reads(&key, tool));
            Route::Hold { server: key, tool, arguments, read_only }
        }
        Policy::Off if leaves.given.contains(&key) => Route::Refuse(format!("{tool} is turned off for you.")),
        Policy::Off => Route::Refuse(format!("{} is turned off for you.", server.name)),
    }
}

/// Where a call to Akyba's MCP server named `name` goes.
#[must_use]
pub fn route(name: &str, arguments: Value, servers: &[Found], leaves: &Leaves, context: &RunContext) -> Route {
    if !context.kind.is_turn() {
        return Route::Refuse("This run has no tools.".to_owned());
    }
    if let Some(tool) = name.strip_prefix(OWN).and_then(|rest| rest.strip_prefix(SEPARATOR)) {
        return own(tool, arguments, servers, leaves, context);
    }
    match servers::of_words(servers, name) {
        Some((server, tool)) => decide(server, &tool, arguments, leaves),
        None => Route::Refuse(format!("There's no tool {name} for you.")),
    }
}

fn own(tool: &str, arguments: Value, servers: &[Found], leaves: &Leaves, context: &RunContext) -> Route {
    match tool {
        "post" => match string(&arguments, "text") {
            text if text.is_empty() => Route::Refuse("Say something to post.".to_owned()),
            text => Route::Own(Own::Post { text }),
        },
        "draft" => {
            let target = string(&arguments, "tool");
            match servers::of_words(servers, &target) {
                Some((server, sending)) if leaves.leave(&server.key, &sending, None) != Policy::Off => {
                    Route::Own(Own::Draft {
                        server: server.key.clone(),
                        tool: sending,
                        arguments: arguments.get("arguments").cloned().unwrap_or_else(|| json!({})),
                        to: string(&arguments, "to"),
                        text: string(&arguments, "text"),
                    })
                }
                _ => Route::Refuse(format!("You can't send with {target}. Name the sending tool as you see it.")),
            }
        }
        "remember" if context.said.is_some() => {
            Route::Own(Own::Remember { text: string(&arguments, "text"), quote: string(&arguments, "quote") })
        }
        "propose_rule" if context.said.is_some() => match serde_json::from_value::<Proposal>(arguments) {
            Ok(proposal) => Route::Own(Own::ProposeRule(proposal)),
            Err(_) => Route::Refuse("A rule needs its text, kind and the person's quote.".to_owned()),
        },
        "list_reminders" => Route::Own(Own::ListReminders),
        "set_reminder" if context.said.is_some() => match serde_json::from_value::<Wanted>(arguments) {
            Ok(wanted) => Route::Own(Own::SetReminder(wanted)),
            Err(error) => Route::Refuse(format!("That isn't a reminder: {error}.")),
        },
        "cancel_reminder" if context.said.is_some() => {
            Route::Own(Own::CancelReminder { id: string(&arguments, "id"), quote: string(&arguments, "quote") })
        }
        "list_jobs" => Route::Own(Own::ListJobs),
        "set_job" if context.said.is_some() => match serde_json::from_value::<jobs::Wanted>(arguments) {
            Ok(wanted) => Route::Own(Own::SetJob(Box::new(wanted))),
            Err(error) => Route::Refuse(format!("That isn't a job: {error}.")),
        },
        "stop_job" if context.said.is_some() => {
            Route::Own(Own::StopJob { id: string(&arguments, "id"), quote: string(&arguments, "quote") })
        }
        "set_level" if context.said.is_some() => {
            Route::Own(Own::SetLevel { level: string(&arguments, "level"), quote: string(&arguments, "quote") })
        }
        super::commands::TOOL => match string(&arguments, "command") {
            command if command.is_empty() => Route::Refuse("Give the command to run.".to_owned()),
            command => Route::Own(Own::RunCommand { command }),
        },
        "allow_command" if context.said.is_some() => Route::Own(Own::AllowCommand {
            command: string(&arguments, "command"),
            never: arguments.get("never").and_then(Value::as_bool).unwrap_or(false),
            quote: string(&arguments, "quote"),
        }),
        "allow_command" => Route::Refuse(
            "What runs without asking changes only in answer to the person's own message. Don't retry.".to_owned(),
        ),
        "set_job" | "stop_job" => Route::Refuse(
            "Jobs are set, changed and stopped only in answer to the person's own message. Don't retry.".to_owned(),
        ),
        "set_reminder" | "cancel_reminder" => Route::Refuse(
            "Reminders are set and cancelled only in answer to the person's own message. Don't retry.".to_owned(),
        ),
        "remember" | "propose_rule" | "set_level" => {
            Route::Refuse("Nothing is learned in a run the person didn't start. Don't retry.".to_owned())
        }
        _ => Route::Refuse(format!("There's no tool {OWN}{SEPARATOR}{tool}.")),
    }
}

/// A tool's answer in words.
#[must_use]
pub fn said(text: &str, error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": error})
}

/// What the model is told of a held call.
#[must_use]
pub fn held(action: u64) -> String {
    format!("Held for the person's approval as action {action}. Don't retry it; say in one line what you held.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::policy::{Known, Tool, ToolPolicy, choose, meet};
    use crate::assistants::servers::{Origin, State};

    fn servers() -> Vec<Found> {
        let tool = |name: &str, annotations: Value| {
            Tool::from_listing(&json!({"name": name, "annotations": annotations})).expect("tool")
        };
        let server = |key: &str, tools| Found {
            key: key.into(),
            name: key.into(),
            agent_name: key.into(),
            prefix: String::new(),
            origin: Origin::Setup,
            state: State::Ready,
            address: None,
            tools,
        };
        vec![
            server(
                "mail",
                vec![
                    tool("list_messages", json!({"readOnlyHint": true})),
                    tool("send_reply", json!({})),
                    tool("delete_thread", json!({"destructiveHint": true})),
                ],
            ),
            server("chat", vec![tool("read_channel", json!({"readOnlyHint": true}))]),
        ]
    }

    /// What the assistant given `mail` may do, with `delete_thread` off.
    struct Rules {
        given: Vec<String>,
        chosen: Vec<ToolPolicy>,
        known: Known,
    }

    fn rules() -> Rules {
        let mut rules = Rules { given: vec!["mail".into()], chosen: Vec::new(), known: Known::new() };
        meet(&mut rules.known, &rules.given, &servers());
        choose(&mut rules.chosen, "mail", "delete_thread", Policy::Off, 1);
        rules
    }

    impl Rules {
        fn leaves(&self) -> Leaves<'_> {
            Leaves { given: &self.given, chosen: &self.chosen, known: &self.known }
        }
    }

    fn context(kind: RunKind, said: bool) -> RunContext {
        RunContext {
            assistant: "asst-1".into(),
            kind,
            said: said.then(|| Said {
                message: 3,
                text: "stop telling me about the newsletter".into(),
                what_it_does: false,
            }),
        }
    }

    fn names(listing: &Value) -> Vec<String> {
        let tools = listing["tools"].as_array().into_iter().flatten();
        tools.filter_map(|tool| tool["name"].as_str().map(str::to_owned)).collect()
    }

    #[test]
    fn a_run_is_offered_what_isnt_off_and_learning_only_when_the_person_started_it() {
        let rules = rules();
        let list = |kind, said| names(&listing(&servers(), &rules.leaves(), &context(kind, said)));
        assert_eq!(
            list(RunKind::Chat, true),
            [
                "akyba__post",
                "akyba__draft",
                "akyba__list_reminders",
                "akyba__run_command",
                "akyba__list_jobs",
                "akyba__set_job",
                "akyba__stop_job",
                "akyba__set_reminder",
                "akyba__cancel_reminder",
                "akyba__set_level",
                "akyba__propose_rule",
                "akyba__allow_command",
                "akyba__remember",
                "mail__list_messages",
                "mail__send_reply"
            ],
            "neither the tool that's off nor the server it wasn't given"
        );
        let digest = list(RunKind::Digest, false);
        assert!(!digest.iter().any(|name| name == "akyba__remember" || name == "akyba__propose_rule"), "{digest:?}");
        // A run nobody's message started may ask to run a command, never let more run without asking.
        assert!(digest.iter().any(|name| name == "akyba__run_command"), "{digest:?}");
        assert!(!digest.iter().any(|name| name == "akyba__allow_command"), "{digest:?}");
        assert!(list(RunKind::Triage, false).is_empty(), "triage has no tools");
        assert_eq!(hidden(&servers(), &rules.leaves()), ["mcp__mail__delete_thread", "mcp__chat__*"]);
        assert_eq!(hidden_files(&servers(), &rules.leaves()), ["mail/delete_thread.json", "chat/*"]);
    }

    #[test]
    fn a_jobs_words_are_the_persons_with_nothing_added() {
        let listed = job_tools()[0].to_string();
        assert!(listed.contains("Add nothing they didn't say, no topics, sections or extras"), "{listed}");
    }

    #[test]
    fn each_call_is_made_held_or_refused_by_its_leave() {
        let mut rules = rules();
        let chat = context(RunKind::Chat, true);
        let to = |name: &str, rules: &Rules| {
            route(name, json!({"to": "sam@example.com"}), &servers(), &rules.leaves(), &chat)
        };
        assert!(matches!(to("mail__list_messages", &rules), Route::Allow { .. }));
        assert_eq!(
            to("mail__send_reply", &rules),
            Route::Hold {
                server: "mail".into(),
                tool: "send_reply".into(),
                arguments: json!({"to": "sam@example.com"}),
                read_only: false
            }
        );
        for name in ["mail__delete_thread", "chat__read_channel", "calendar__list", "Bash"] {
            assert!(matches!(to(name, &rules), Route::Refuse(_)), "{name}: off, or never given");
        }
        choose(&mut rules.chosen, "mail", "send_reply", Policy::Allow, 2);
        assert!(matches!(to("mail__send_reply", &rules), Route::Allow { .. }));
        // One the server added since the run began isn't in its list, so what it says isn't known.
        let mail = &servers()[0];
        assert!(matches!(decide(mail, "peek", json!({}), &rules.leaves()), Route::Hold { read_only: false, .. }));
        let digest = context(RunKind::Digest, false);
        let remember = route("akyba__remember", json!({"text": "x", "quote": "x"}), &[], &rules.leaves(), &digest);
        assert!(matches!(remember, Route::Refuse(_)));
    }

    #[test]
    fn a_draft_names_a_tool_that_could_send_it() {
        let (rules, chat) = (rules(), context(RunKind::Chat, false));
        // As Claude Code names its tools.
        let draft = json!({"tool": "mcp__mail__send_reply", "arguments": {"to": "sam@example.com", "body": "On it."}, "to": "Sam", "text": "On it."});
        let Route::Own(Own::Draft { server, tool, arguments, .. }) =
            route("akyba__draft", draft, &servers(), &rules.leaves(), &chat)
        else {
            panic!("a draft");
        };
        assert_eq!((server.as_str(), tool.as_str(), &arguments["body"]), ("mail", "send_reply", &json!("On it.")));
        for off in ["mail__delete_thread", "chat__read_channel"] {
            let draft = json!({"tool": off, "arguments": {}, "to": "", "text": ""});
            let route = route("akyba__draft", draft, &servers(), &rules.leaves(), &chat);
            assert!(matches!(route, Route::Refuse(_)), "{off}");
        }
    }
}
