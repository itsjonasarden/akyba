//! Conversation mode: a pane with an agent shows the agent's conversation, formatted from its own
//! record (`phone::conversation`), instead of its terminal. The terminal still runs underneath;
//! this is what decides which of the two a pane shows, how the turns are grouped for showing, and
//! what the pane asks of you while the agent waits.

use serde::{Deserialize, Serialize};

use crate::phone::conversation::Turn;
use crate::phone::protocol;

/// How panes with an agent show it: one setting for every pane and every agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaneView {
    /// The agent's own terminal, as it draws it. Everyone who used Akyba before has this.
    #[default]
    Terminal,
    /// The conversation, formatted, with a message box under it.
    Conversation,
}

impl PaneView {
    pub const ALL: [Self; 2] = [Self::Terminal, Self::Conversation];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal",
            Self::Conversation => "Conversation",
        }
    }

    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Self::Terminal => Self::Conversation,
            Self::Conversation => Self::Terminal,
        }
    }

    /// What a pane shows: the setting, or the other one for a pane switched by hand (its ⋯, ⌥⌘T).
    /// A pane without an agent always shows its terminal: a shell has no conversation.
    #[must_use]
    pub fn shown(self, switched: bool, agent: bool) -> Self {
        match (agent, switched) {
            (false, _) => Self::Terminal,
            (true, false) => self,
            (true, true) => self.other(),
        }
    }
}

/// What a run of turns is shown as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    /// What you said, on its own.
    You,
    /// The agent's answer, on its own.
    Agent,
    /// The agent's steps in a row, one quiet line each.
    Steps,
}

/// A run of turns shown together: which turns, by their place in the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub kind: GroupKind,
    pub turns: std::ops::Range<usize>,
}

/// Steps in a row become one group; each message stands alone, and an answer with no words (a
/// turn that only called tools) isn't shown. As the phone groups them.
#[must_use]
pub fn groups(turns: &[Turn]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (at, turn) in turns.iter().enumerate() {
        let kind = match turn.who {
            "tool" => GroupKind::Steps,
            "you" => GroupKind::You,
            _ if turn.text.trim().is_empty() => continue,
            _ => GroupKind::Agent,
        };
        match groups.last_mut() {
            Some(last) if kind == GroupKind::Steps && last.kind == GroupKind::Steps && last.turns.end == at => {
                last.turns.end = at + 1;
            }
            _ => groups.push(Group { kind, turns: at..at + 1 }),
        }
    }
    groups
}

/// How many of a run's steps show before the rest fold behind "N earlier steps".
pub const SHOWN_STEPS: usize = 5;

/// How many of a run of `count` steps are folded away: none once it's opened.
#[must_use]
pub fn folded_steps(count: usize, open: bool) -> usize {
    if open { 0 } else { count.saturating_sub(SHOWN_STEPS) }
}

/// The icon a step's tool gets, the same on the phone.
#[must_use]
pub fn step_icon(tool: &str) -> &'static str {
    match tool.to_ascii_lowercase().as_str() {
        "read" | "view" | "notebookread" => "file-text",
        "edit" | "multiedit" | "apply_patch" | "notebookedit" => "pencil",
        "write" | "create" => "file-plus",
        "bash" | "exec" | "shell" | "exec_command" | "local_shell" => "square-terminal",
        "grep" | "glob" | "search" | "ls" => "search",
        "webfetch" | "websearch" | "web_search" => "globe",
        "task" | "agent" => "bot",
        "todowrite" | "update_plan" => "list-checks",
        _ => "wrench",
    }
}

/// What a pane in conversation mode asks of you, under the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// Nothing: the message box is all.
    Nothing,
    /// A permission: the agent's answers in its words, or Yes and No when none could be read.
    Permission { text: String, choices: Vec<protocol::Choice> },
    /// A question with its answers, or answered in the message box when it has none.
    Question { text: String, choices: Vec<protocol::Choice> },
    /// The turn failed: what went wrong, and a way to try again.
    Failed(String),
    /// It waits on a screen nothing here can read (a login page, a menu of its own): that screen
    /// shows in place, live, in the conversation.
    Terminal,
}

/// What to ask, from what the pane waits for as phones see it (`protocol::Waiting::for_pane`),
/// whether the agent needs you, and whether its turn failed.
#[must_use]
pub fn ask(waiting: Option<protocol::Waiting>, needs_you: bool, failed: bool) -> Ask {
    match waiting {
        Some(waiting) if waiting.kind == "permission" => {
            Ask::Permission { text: waiting.text, choices: waiting.choices }
        }
        Some(waiting) if waiting.kind == "question" => Ask::Question { text: waiting.text, choices: waiting.choices },
        Some(waiting) if failed && waiting.kind == "failed" => Ask::Failed(waiting.text),
        _ if failed => Ask::Failed(String::new()),
        _ if needs_you => Ask::Terminal,
        _ => Ask::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(who: &'static str, text: &str) -> Turn {
        Turn {
            id: format!("{who}-{text}"),
            who,
            text: text.to_owned(),
            at: None,
            images: Vec::new(),
            call: None,
            agent: None,
        }
    }

    #[test]
    fn steps_in_a_row_are_one_group() {
        let turns = [
            turn("you", "Fix the login test"),
            turn("tool", "Read src/login.ts"),
            turn("tool", "Edit src/login.ts"),
            turn("agent", ""),
            turn("tool", "Bash pnpm test"),
            turn("agent", "Fixed it."),
        ];
        let kinds: Vec<(GroupKind, std::ops::Range<usize>)> =
            groups(&turns).into_iter().map(|group| (group.kind, group.turns)).collect();
        assert_eq!(
            kinds,
            [(GroupKind::You, 0..1), (GroupKind::Steps, 1..3), (GroupKind::Steps, 4..5), (GroupKind::Agent, 5..6)]
        );
    }

    #[test]
    fn long_runs_fold_until_opened() {
        assert_eq!(folded_steps(3, false), 0);
        assert_eq!(folded_steps(8, false), 3);
        assert_eq!(folded_steps(8, true), 0);
    }

    #[test]
    fn a_switched_pane_shows_the_other_view_and_a_shell_its_terminal() {
        assert_eq!(PaneView::Conversation.shown(false, true), PaneView::Conversation);
        assert_eq!(PaneView::Conversation.shown(true, true), PaneView::Terminal);
        assert_eq!(PaneView::Terminal.shown(true, true), PaneView::Conversation);
        assert_eq!(PaneView::Conversation.shown(false, false), PaneView::Terminal);
    }

    #[test]
    fn settings_from_before_keep_the_terminal() {
        assert_eq!(PaneView::default(), PaneView::Terminal);
        assert_eq!(serde_json::from_str::<PaneView>("\"conversation\"").ok(), Some(PaneView::Conversation));
    }

    #[test]
    fn what_a_waiting_pane_asks() {
        let choice = protocol::Choice { key: "1".into(), label: "Yes".into() };
        let permission =
            protocol::Waiting { kind: "permission", text: "Bash: pnpm test".into(), choices: vec![choice.clone()] };
        assert_eq!(
            ask(Some(permission), true, false),
            Ask::Permission { text: "Bash: pnpm test".into(), choices: vec![choice] }
        );
        let done = protocol::Waiting { kind: "done", text: "Fixed it.".into(), choices: Vec::new() };
        assert_eq!(ask(Some(done.clone()), false, false), Ask::Nothing);
        // Needing you with nothing that can be answered here: the terminal shows what.
        assert_eq!(ask(Some(done), true, false), Ask::Terminal);
        assert_eq!(ask(None, false, true), Ask::Failed(String::new()));
    }
}
