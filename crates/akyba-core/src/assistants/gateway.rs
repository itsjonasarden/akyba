//! The gateway's decisions, without the network: which tools a run is offered, and what becomes of
//! each call it makes. Upstream tools are offered as `<server>__<tool>` with their own
//! descriptions and schemas, beside Akyba's own (`akyba__…`). A call is forwarded when its tool is
//! allowed, held when it asks, and refused when it's off, unknown, or of a server the assistant
//! wasn't given. The app makes the forwarded calls and logs every one.

use serde_json::{Value, json};

use super::engine::RunKind;
use super::learning::{Proposal, Said};
use super::policy::{Policy, Tool, ToolPolicy, policy};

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

/// A tool's name as a run sees it. Server names never hold the separator (the catalogue makes
/// sure), so the first one splits it back.
#[must_use]
pub fn tool_name(server: &str, tool: &str) -> String {
    format!("{server}{SEPARATOR}{tool}")
}

/// A run's tool name back as its server and tool.
#[must_use]
pub fn split_name(name: &str) -> Option<(&str, &str)> {
    name.split_once(SEPARATOR).filter(|(server, tool)| !server.is_empty() && !tool.is_empty())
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
                "tool": {"type": "string", "description": "The sending tool's full name, as you see it (server__tool)."},
                "arguments": {"type": "object", "description": "Its arguments, exactly as the call would take them."},
                "to": {"type": "string", "description": "Who it goes to, in words."},
                "text": {"type": "string", "description": "What it says, for the person to read."}
            }, "required": ["tool", "arguments", "to", "text"]},
        }),
    ];
    if context.said.is_some() {
        tools.push(json!({
            "name": tool_name(OWN, "propose_rule"),
            "description": "Propose a rule the person just asked for, about what to tell them or how to write. Quote their words exactly.",
            "inputSchema": {"type": "object", "properties": {
                "text": {"type": "string"},
                "kind": {"type": "string", "enum": ["mute", "always_urgent", "digest_only", "style"]},
                "scope": {"type": "string", "description": "A source's name, when it's about one source."},
                "quote": {"type": "string", "description": "The person's words that ask for it, exactly."},
                "replaces": {"type": "string", "description": "The id of a rule this one changes."}
            }, "required": ["text", "kind", "quote"]},
        }));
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

/// The `tools/list` answer for a run: Akyba's own tools and every upstream tool not off.
#[must_use]
pub fn listing(servers: &[(String, Vec<Tool>)], chosen: &[ToolPolicy], context: &RunContext) -> Value {
    if !context.kind.is_turn() {
        return json!({"tools": []});
    }
    let mut tools = own_tools(context);
    for (server, listed) in servers {
        for tool in listed.iter().filter(|tool| policy(chosen, server, tool) != Policy::Off) {
            let mut annotations = serde_json::Map::new();
            if let Some(read_only) = tool.read_only {
                annotations.insert("readOnlyHint".into(), read_only.into());
            }
            tools.push(json!({
                "name": tool_name(server, &tool.name),
                "description": tool.description,
                "inputSchema": tool.input_schema,
                "annotations": annotations,
            }));
        }
    }
    json!({"tools": tools})
}

/// One of Akyba's own tools, called.
#[derive(Debug, Clone, PartialEq)]
pub enum Own {
    Post { text: String },
    Draft { server: String, tool: String, arguments: Value, to: String, text: String },
    Remember { text: String, quote: String },
    ProposeRule(Proposal),
}

/// What becomes of one call.
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Own(Own),
    /// Make the call and hand back its answer.
    Forward {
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

/// Where a call named `name` goes.
#[must_use]
pub fn route(
    name: &str,
    arguments: Value,
    servers: &[(String, Vec<Tool>)],
    chosen: &[ToolPolicy],
    context: &RunContext,
) -> Route {
    if !context.kind.is_turn() {
        return Route::Refuse("This run has no tools.".to_owned());
    }
    let Some((server, tool)) = split_name(name) else { return Route::Refuse(format!("There's no tool {name}.")) };
    if server == OWN {
        return own(tool, arguments, servers, chosen, context);
    }
    let Some(found) = find(servers, server, tool) else {
        return Route::Refuse(format!("There's no tool {name} for you."));
    };
    match policy(chosen, server, found) {
        Policy::Allow => Route::Forward { server: server.to_owned(), tool: tool.to_owned(), arguments },
        Policy::Ask => Route::Hold {
            server: server.to_owned(),
            tool: tool.to_owned(),
            arguments,
            read_only: found.read_only == Some(true),
        },
        Policy::Off => Route::Refuse(format!("{name} is turned off for you.")),
    }
}

fn find<'a>(servers: &'a [(String, Vec<Tool>)], server: &str, tool: &str) -> Option<&'a Tool> {
    servers.iter().find(|(name, _)| name == server)?.1.iter().find(|known| known.name == tool)
}

fn own(
    tool: &str,
    arguments: Value,
    servers: &[(String, Vec<Tool>)],
    chosen: &[ToolPolicy],
    context: &RunContext,
) -> Route {
    match tool {
        "post" => match string(&arguments, "text") {
            text if text.is_empty() => Route::Refuse("Say something to post.".to_owned()),
            text => Route::Own(Own::Post { text }),
        },
        "draft" => {
            let target = string(&arguments, "tool");
            let Some((server, sending)) = split_name(&target) else {
                return Route::Refuse("Name the tool that would send it, as server__tool.".to_owned());
            };
            match find(servers, server, sending) {
                Some(found) if policy(chosen, server, found) != Policy::Off => Route::Own(Own::Draft {
                    server: server.to_owned(),
                    tool: sending.to_owned(),
                    arguments: arguments.get("arguments").cloned().unwrap_or_else(|| json!({})),
                    to: string(&arguments, "to"),
                    text: string(&arguments, "text"),
                }),
                _ => Route::Refuse(format!("You can't send with {target}.")),
            }
        }
        "remember" if context.said.is_some() => {
            Route::Own(Own::Remember { text: string(&arguments, "text"), quote: string(&arguments, "quote") })
        }
        "propose_rule" if context.said.is_some() => match serde_json::from_value::<Proposal>(arguments) {
            Ok(proposal) => Route::Own(Own::ProposeRule(proposal)),
            Err(_) => Route::Refuse("A rule needs its text, kind and the person's quote.".to_owned()),
        },
        "remember" | "propose_rule" => {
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
pub fn held(action: u64) -> Value {
    said(
        &format!("Held for the person's approval as action {action}. Don't retry it; say in one line what you held."),
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::policy::{SetBy, ToolPolicy};

    fn servers() -> Vec<(String, Vec<Tool>)> {
        let tool = |name: &str, annotations: Value| {
            Tool::from_listing(&json!({"name": name, "annotations": annotations})).expect("tool")
        };
        vec![(
            "mail".to_owned(),
            vec![
                tool("list_messages", json!({"readOnlyHint": true})),
                tool("send_reply", json!({})),
                tool("delete_thread", json!({"destructiveHint": true})),
            ],
        )]
    }

    fn context(kind: RunKind, said: bool) -> RunContext {
        RunContext {
            assistant: "asst-1".into(),
            kind,
            said: said.then(|| Said { message: 3, text: "stop telling me about the newsletter".into() }),
        }
    }

    fn names(listing: &Value) -> Vec<String> {
        listing["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
            .collect()
    }

    #[test]
    fn a_run_is_offered_what_isnt_off_and_learning_only_when_the_person_started_it() {
        let chat = names(&listing(&servers(), &[], &context(RunKind::Chat, true)));
        assert_eq!(
            chat,
            [
                "akyba__post",
                "akyba__draft",
                "akyba__propose_rule",
                "akyba__remember",
                "mail__list_messages",
                "mail__send_reply"
            ]
        );
        let digest = names(&listing(&servers(), &[], &context(RunKind::Digest, false)));
        assert!(!digest.iter().any(|name| name == "akyba__remember" || name == "akyba__propose_rule"), "{digest:?}");
        assert!(names(&listing(&servers(), &[], &context(RunKind::Triage, false))).is_empty(), "triage has no tools");
    }

    #[test]
    fn each_call_is_forwarded_held_or_refused_by_its_policy() {
        let chat = context(RunKind::Chat, true);
        let arguments = json!({"to": "sam@example.com"});
        assert!(matches!(route("mail__list_messages", json!({}), &servers(), &[], &chat), Route::Forward { .. }));
        assert_eq!(
            route("mail__send_reply", arguments.clone(), &servers(), &[], &chat),
            Route::Hold {
                server: "mail".into(),
                tool: "send_reply".into(),
                arguments: arguments.clone(),
                read_only: false
            }
        );
        assert!(
            matches!(route("mail__delete_thread", json!({}), &servers(), &[], &chat), Route::Refuse(_)),
            "off isn't callable by name"
        );
        assert!(
            matches!(route("chat__post_message", json!({}), &servers(), &[], &chat), Route::Refuse(_)),
            "a server it wasn't given"
        );
        assert!(matches!(route("Bash", json!({}), &servers(), &[], &chat), Route::Refuse(_)));
        let allowed = [ToolPolicy {
            server: "mail".into(),
            tool: "send_reply".into(),
            policy: Policy::Allow,
            set_by: SetBy::You,
            at: 0,
        }];
        assert!(matches!(route("mail__send_reply", arguments, &servers(), &allowed, &chat), Route::Forward { .. }));
        let digest = context(RunKind::Digest, false);
        assert!(matches!(
            route("akyba__remember", json!({"text": "x", "quote": "x"}), &servers(), &[], &digest),
            Route::Refuse(_)
        ));
    }

    #[test]
    fn a_draft_names_a_tool_that_could_send_it() {
        let chat = context(RunKind::Chat, false);
        let draft = json!({"tool": "mail__send_reply", "arguments": {"to": "sam@example.com", "body": "On it."}, "to": "Sam", "text": "On it."});
        let Route::Own(Own::Draft { server, tool, arguments, .. }) =
            route("akyba__draft", draft, &servers(), &[], &chat)
        else {
            panic!("a draft");
        };
        assert_eq!((server.as_str(), tool.as_str(), &arguments["body"]), ("mail", "send_reply", &json!("On it.")));
        let off = json!({"tool": "mail__delete_thread", "arguments": {}, "to": "", "text": ""});
        assert!(matches!(route("akyba__draft", off, &servers(), &[], &chat), Route::Refuse(_)));
    }
}
