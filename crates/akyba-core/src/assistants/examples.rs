//! What a person could ask of an assistant, to click when they don't know where to begin: in the box of a new
//! one, and in a conversation nothing was said in yet. They go by what its agent is signed in to, so each
//! can be done as it stands. No model writes them.

use super::servers::{Found, State};

/// How many are offered, always as many: their room is kept while they're read.
pub const COUNT: usize = 3;

/// What kind of thing a server is for: words its name or its tools have, and what one could ask then. The
/// first of each kind comes before any second.
const KINDS: [(&[&str], [&str; 2]); 5] = [
    (
        &["task", "issue", "ticket", "tracker"],
        ["Every weekday at 9, tell me what's on my list today", "Tell me when something is assigned to me"],
    ),
    (
        &["mail", "inbox"],
        ["Tell me when someone waits for my answer", "At 16:00 on weekdays, the mail I haven't answered"],
    ),
    (&["calendar", "meeting"], ["Every weekday at 8, tell me today's meetings", "Tell me when a meeting moves"]),
    (
        &["pull_request", "pullrequest", "merge_request", "review"],
        ["Tell me when someone waits on my review", "Every weekday at 10, the reviews that still wait"],
    ),
    (
        &["channel", "chat", "message"],
        ["Tell me when I'm asked something directly", "At 17:00 on weekdays, what was decided today"],
    ),
];

/// What needs no server.
const ALWAYS: [&str; COUNT] = [
    "Remind me at 17:00 to write down what I did",
    "Every Monday at 9, ask me what matters this week",
    "Remind me to stretch every hour until 18:00",
];

/// What could be asked with `servers`, those its agent has.
#[must_use]
pub fn of(servers: &[Found]) -> Vec<&'static str> {
    let is = |server: &Found, words: &[&str]| {
        let tools = server.tools.iter().map(|tool| tool.name.as_str());
        std::iter::once(server.name.as_str()).chain(tools).any(|name| {
            let name = name.to_lowercase();
            words.iter().any(|word| name.contains(word))
        })
    };
    let ready: Vec<&Found> = servers.iter().filter(|server| server.state == State::Ready).collect();
    let kinds: Vec<&[&'static str; 2]> = KINDS
        .iter()
        .filter(|(words, _)| ready.iter().any(|server| is(server, words)))
        .map(|(_, examples)| examples)
        .collect();
    // The last is always one that needs nothing.
    let mut examples: Vec<&str> = kinds.iter().map(|two| two[0]).chain(kinds.iter().map(|two| two[1])).collect();
    examples.truncate(COUNT - 1);
    let rest = COUNT - examples.len();
    examples.extend(ALWAYS.iter().take(rest));
    examples
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assistants::policy::Tool;
    use crate::assistants::servers::Origin;

    fn server(name: &str, tools: &[&str], state: State) -> Found {
        Found {
            key: name.to_lowercase(),
            name: name.into(),
            agent_name: name.into(),
            origin: Origin::Setup,
            address: None,
            state,
            prefix: String::new(),
            tools: tools.iter().filter_map(|tool| Tool::from_listing(&serde_json::json!({"name": tool}))).collect(),
        }
    }

    #[test]
    fn they_go_by_what_the_agent_is_signed_in_to() {
        assert_eq!(of(&[]), ALWAYS);
        let tracker = server("Tracker", &["list_tasks"], State::Ready);
        let post = server("Post", &["search_mail"], State::Ready);
        assert_eq!(
            of(&[tracker.clone(), post.clone()]),
            [
                "Every weekday at 9, tell me what's on my list today",
                "Tell me when someone waits for my answer",
                ALWAYS[0],
            ]
        );
        let two = of(std::slice::from_ref(&tracker));
        assert_eq!((two.len(), two[1], two[2]), (COUNT, "Tell me when something is assigned to me", ALWAYS[0]));
        assert_eq!(of(&[server("Tracker", &["list_tasks"], State::SignIn)]), ALWAYS, "not one it can't use");
        let every =
            [tracker, post, server("Days", &["list_calendar"], State::Ready), server("Chat", &[], State::Ready)];
        assert_eq!((of(&every).len(), of(&every)[2]), (COUNT, ALWAYS[0]));
    }
}
