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

impl Ask {
    /// Whether the agent's keys answer it, so a message isn't typed into it: a permission, or a
    /// question with answers to pick. The phone's rule too (`protocol::Waiting::asks`).
    #[must_use]
    pub fn takes_keys(&self) -> bool {
        match self {
            Self::Permission { .. } => true,
            Self::Question { choices, .. } => !choices.is_empty(),
            Self::Nothing | Self::Failed(_) | Self::Terminal => false,
        }
    }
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

/// What a pane asks of you, from everything known about it: what its hooks said it waits for, whether
/// it needs you or its turn failed, and its `screen`. While it doesn't need you, a picker the agent
/// draws on its own (/model, /resume, a selection list) is still a question, answered from its words;
/// a numbered list in an answer, without the selector's cursor, never is. The screens of each agent
/// and how each shows are listed in docs/agent-screens.md, with a test each below.
#[must_use]
pub fn ask_for(
    waiting: Option<&crate::agents::waiting::Waiting>,
    needs_you: bool,
    failed: bool,
    screen: &[String],
) -> Ask {
    if needs_you || failed {
        return ask(protocol::Waiting::for_pane(waiting, screen), needs_you, failed);
    }
    crate::agents::choices::selector(screen).map_or(Ask::Nothing, |(text, choices)| Ask::Question {
        text,
        choices: choices.into_iter().map(|choice| protocol::Choice { key: choice.key, label: choice.label }).collect(),
    })
}

/// What a linked Mac's pane asks of you, from what that Mac says it waits for (it reads its own
/// screen, pickers included) and its state.
#[must_use]
pub fn ask_there(waiting: Option<&crate::phone::remote::Waiting>, needs_you: bool, failed: bool) -> Ask {
    let waiting = waiting.map(|waiting| protocol::Waiting {
        kind: match waiting.kind.as_str() {
            "permission" => "permission",
            "question" => "question",
            "failed" => "failed",
            _ => "done",
        },
        text: waiting.text.clone(),
        choices: waiting
            .choices
            .iter()
            .map(|choice| protocol::Choice { key: choice.key.clone(), label: choice.label.clone() })
            .collect(),
    });
    match waiting {
        // A picker it draws while waiting for a message is answered the same way.
        Some(waiting) if !needs_you && !failed && waiting.kind == "question" && !waiting.choices.is_empty() => {
            Ask::Question { text: waiting.text, choices: waiting.choices }
        }
        waiting => ask(waiting, needs_you, failed),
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
    fn a_message_is_not_typed_into_what_keys_answer() {
        let choice = protocol::Choice { key: "1".into(), label: "Yes".into() };
        assert!(Ask::Permission { text: "Bash: ls".into(), choices: Vec::new() }.takes_keys());
        assert!(Ask::Question { text: "Which?".into(), choices: vec![choice] }.takes_keys());
        assert!(!Ask::Question { text: "Which?".into(), choices: Vec::new() }.takes_keys(), "answered in words");
        assert!(!Ask::Nothing.takes_keys());
        assert!(!Ask::Failed(String::new()).takes_keys());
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

    /// The screens of docs/agent-screens.md, as the agents draw them, one test each.
    mod screens {
        use super::super::{Ask, ask_for};
        use crate::agents::waiting::Waiting;

        fn lines(screen: &str) -> Vec<String> {
            screen.lines().map(str::to_owned).collect()
        }

        fn labels(ask: &Ask) -> Vec<String> {
            match ask {
                Ask::Permission { choices, .. } | Ask::Question { choices, .. } => {
                    choices.iter().map(|choice| choice.label.clone()).collect()
                }
                _ => Vec::new(),
            }
        }

        fn permission() -> Waiting {
            Waiting::Permission { tool: "Bash".into(), detail: "pnpm test".into() }
        }

        #[test]
        fn claude_permission_is_its_three_answers() {
            let screen = "⏺ Bash(pnpm test)\n╭──────────╮\n│ Bash command │\n│   pnpm test │\n│ Do you want to proceed? │\n│ ❯ 1. Yes │\n│   2. Yes, and don't ask again for pnpm test:* commands in /code/acme-web │\n│   3. No, and tell Claude what to do differently (esc) │\n╰──────────╯";
            let ask = ask_for(Some(&permission()), true, false, &lines(screen));
            assert!(matches!(ask, Ask::Permission { .. }));
            assert_eq!(labels(&ask).len(), 3);
        }

        #[test]
        fn codex_approval_is_its_three_answers() {
            let screen = "Would you like to run the following command?\n\n  $ pnpm test\n\n› 1. Yes, proceed (y)\n  2. Yes, and don't ask again for this command (a)\n  3. No, and tell Codex what to do differently (esc)\n\n  Press enter to confirm or esc to cancel";
            let ask = ask_for(Some(&permission()), true, false, &lines(screen));
            assert_eq!(
                labels(&ask),
                [
                    "Yes, proceed",
                    "Yes, and don't ask again for this command",
                    "No, and tell Codex what to do differently"
                ]
            );
        }

        #[test]
        fn a_boxed_numbered_approval_from_any_agent_is_read_the_same() {
            let screen =
                "│ Allow this command? │\n│ ❯ 1. Allow once │\n│   2. Allow for this conversation │\n│   3. Deny │";
            let ask = ask_for(Some(&permission()), true, false, &lines(screen));
            assert_eq!(labels(&ask).len(), 3);
        }

        #[test]
        fn trusting_a_folder_is_a_question_for_claude_and_codex() {
            let claude = "Do you trust the files in this folder?\n\n/code/acme-web\n\n❯ 1. Yes, proceed\n  2. No, exit\n\nEnter to confirm · Esc to exit";
            let codex = "You are in /code/acme-web\n\nDo you trust the contents of this directory?\n\n› 1. Yes, continue\n  2. No, quit\n\n  Press enter to continue";
            for screen in [claude, codex] {
                assert_eq!(labels(&ask_for(None, true, false, &lines(screen))).len(), 2, "{screen}");
            }
            let unnumbered = "Do you trust the files in this folder?\n\n❯ Yes, proceed\n  No, exit\n\nEnter to confirm · Esc to exit";
            assert_eq!(labels(&ask_for(None, true, false, &lines(unnumbered))), ["Yes, proceed", "No, exit"]);
        }

        #[test]
        fn a_model_picker_is_a_question_while_the_agent_waits_for_a_message() {
            let screen = " Select model\n\n ❯ 1. Default (recommended)   Opus 5.5\n   2. Sonnet 5.5\n   3. Haiku 5.5\n\n Enter to confirm · Esc to exit";
            assert_eq!(labels(&ask_for(None, false, false, &lines(screen))).len(), 3);
        }

        #[test]
        fn a_session_picker_without_numbers_is_a_question() {
            let screen = "Resume a session\n\n❯ Fix the login test · 2 minutes ago\n  Make the badge match · yesterday\n\n↑↓ to move · Enter to select · Esc to exit";
            assert_eq!(labels(&ask_for(None, false, false, &lines(screen))).len(), 2);
        }

        #[test]
        fn a_login_method_picker_is_a_question_and_its_code_page_shows_in_place() {
            let methods =
                "Select login method:\n\n ❯ 1. Account with subscription\n   2. Console account · API usage billing\n";
            assert_eq!(labels(&ask_for(None, true, false, &lines(methods))).len(), 2);
            let code = "Browser didn't open? Use the url below to sign in:\n\nhttps://example.com/oauth/authorize?code=ABC-123\n\nPaste code here if prompted >";
            assert_eq!(ask_for(None, true, false, &lines(code)), Ask::Terminal);
        }

        #[test]
        fn codex_sign_in_and_update_offers_are_questions() {
            let sign_in = "Welcome to Codex\n\n› 1. Sign in with ChatGPT\n  2. Provide your own API key\n\n  Press enter to continue";
            let update = "Update available! 0.80.0 -> 0.81.0\n\n› 1. Update now\n  2. Skip\n  3. Skip until next version\n\n  Press enter to continue";
            assert_eq!(labels(&ask_for(None, true, false, &lines(sign_in))).len(), 2);
            assert_eq!(labels(&ask_for(None, true, false, &lines(update))).len(), 3);
        }

        #[test]
        fn a_limit_offer_is_a_question() {
            let screen = "5-hour limit reached · resets 3pm\n\nWhat do you want to do?\n\n❯ 1. Stop and wait for limit to reset\n  2. Switch to extra usage\n";
            let ask = ask_for(None, true, false, &lines(screen));
            assert!(matches!(&ask, Ask::Question { text, .. } if text == "What do you want to do?"));
        }

        #[test]
        fn plan_mode_and_auto_accept_are_not_asked() {
            let screen = "> \n  ⏸ plan mode on (shift+tab to cycle)";
            assert_eq!(ask_for(None, false, false, &lines(screen)), Ask::Nothing);
            let accepting = "> \n  ⏵⏵ accept edits on (shift+tab to cycle)";
            assert_eq!(ask_for(None, false, false, &lines(accepting)), Ask::Nothing);
        }

        #[test]
        fn a_numbered_list_in_an_answer_is_never_a_question() {
            let screen = "⏺ Two ways to fix it:\n  1. Trim the email\n  2. Reject spaces\n\n> ";
            assert_eq!(ask_for(None, false, false, &lines(screen)), Ask::Nothing);
        }

        #[test]
        fn a_failed_turn_says_why() {
            let failed = Waiting::Failed("API Error: 529 overloaded".into());
            assert_eq!(ask_for(Some(&failed), false, true, &[]), Ask::Failed("API Error: 529 overloaded".into()));
        }

        #[test]
        fn a_linked_macs_picker_and_permission_read_the_same() {
            use crate::phone::remote;
            let choice = |key: &str, label: &str| remote::Choice { key: key.into(), label: label.into() };
            let picker = remote::Waiting {
                kind: "question".into(),
                text: String::new(),
                choices: vec![choice("1", "Opus 5.5"), choice("2", "Sonnet 5.5")],
            };
            assert_eq!(labels(&super::super::ask_there(Some(&picker), false, false)), ["Opus 5.5", "Sonnet 5.5"]);
            let done = remote::Waiting { kind: "done".into(), text: "Fixed.".into(), choices: Vec::new() };
            assert_eq!(super::super::ask_there(Some(&done), false, false), Ask::Nothing);
            assert_eq!(super::super::ask_there(None, true, false), Ask::Terminal);
        }

        #[test]
        fn an_unknown_full_screen_menu_shows_in_place() {
            let screen = "┌ Settings ───────────────┐\n│ Theme        dark       │\n│ Notifications  on       │\n└ space to toggle ────────┘";
            assert_eq!(ask_for(None, true, false, &lines(screen)), Ask::Terminal);
        }
    }
}
