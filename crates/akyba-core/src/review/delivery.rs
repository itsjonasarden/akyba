//! Sending To send to an agent: the comments written as one message it can act on, and the outbox
//! that holds them until the agent is idle, so nothing is pasted into a turn that's still going.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use super::model::{Anchor, Author, Comment, Delivery, Target};

/// Lines of code quoted with a comment, at most; the agent can read the rest.
const QUOTED: usize = 8;

/// The comments as one message to the agent, numbered, each saying what it's about: lines (with
/// their code), a file, a commit, one of its turns, or the whole change, and who it's from when it
/// isn't you.
#[must_use]
pub fn message(comments: &[&Comment]) -> String {
    let mut out = String::from(if comments.len() == 1 {
        "A review comment on your changes. Please address it:\n"
    } else {
        "Review comments on your changes. Please address each one:\n"
    });
    for (index, comment) in comments.iter().enumerate() {
        let place = match &comment.anchor {
            Anchor::Lines { path, start, end, removed } => {
                let lines = if start == end { format!("line {start}") } else { format!("lines {start}–{end}") };
                format!("{path}, {lines}{}", if *removed { " (removed)" } else { "" })
            }
            Anchor::File { path } => format!("{path} (the whole file)"),
            Anchor::Commit { hash } => format!("Commit {}", hash.get(..7).unwrap_or(hash)),
            Anchor::Turn { number } => format!("Your turn {number}"),
            Anchor::Note => "The whole change".to_owned(),
        };
        let from = match &comment.author {
            Author::You => String::new(),
            Author::GitHub { login, .. } => format!(" (from {login} on GitHub)"),
            Author::Finding { agent, .. } => format!(" (found in {}'s review)", agent.name()),
        };
        let _ = write!(out, "\n{}. {place}{from}:\n", index + 1);
        if !comment.code.is_empty() {
            out.push_str("```\n");
            for line in comment.code.iter().take(QUOTED) {
                out.push_str(line);
                out.push('\n');
            }
            if comment.code.len() > QUOTED {
                out.push_str("…\n");
            }
            out.push_str("```\n");
        }
        out.push_str(comment.text.trim());
        out.push('\n');
    }
    out
}

/// To send's groups: what's still to send, oldest first; what was sent to a busy agent and waits
/// until it finishes, oldest first; and what the agent was given, newest first. A comment waiting
/// for its agent isn't sent yet, so it's never among the sent: it can still come back to To send
/// if its pane closes. Addressed comments are in none.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Groups<'a> {
    pub queued: Vec<&'a Comment>,
    pub waiting: Vec<&'a Comment>,
    pub sent: Vec<&'a Comment>,
}

/// `comments` in To send's groups.
#[must_use]
pub fn groups(comments: &[Comment]) -> Groups<'_> {
    let mut groups = Groups::default();
    for comment in comments {
        match comment.delivery {
            Delivery::Queued => groups.queued.push(comment),
            Delivery::Waiting { .. } => groups.waiting.push(comment),
            Delivery::Sent { .. } => groups.sent.push(comment),
            Delivery::Addressed { .. } => {}
        }
    }
    groups.sent.reverse();
    groups
}

/// Comments sent to agents that were busy, waiting per pane until it's idle. It only keeps count;
/// the app pastes what it hands back, and marks the comments sent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outbox {
    waiting: BTreeMap<u64, (Target, Vec<String>)>,
}

impl Outbox {
    /// The outbox as saved comments left it: the ones still waiting for their agent, per pane.
    #[must_use]
    pub fn from_comments(comments: &[Comment]) -> Self {
        let mut outbox = Self::default();
        for comment in comments {
            if let Delivery::Waiting { target } = &comment.delivery {
                outbox.send(target.clone(), vec![comment.id.clone()]);
            }
        }
        outbox
    }

    /// Sends comments to `target`: they wait until its agent is idle (see `agent_state`). Sent
    /// again, a comment still goes once.
    pub fn send(&mut self, target: Target, ids: Vec<String>) {
        let entry = self.waiting.entry(target.tab).or_insert_with(|| (target.clone(), Vec::new()));
        entry.0 = target;
        for id in ids {
            if !entry.1.contains(&id) {
                entry.1.push(id);
            }
        }
    }

    /// Tells the outbox where a pane's agent stands. When it's idle and comments wait for it, they
    /// come back, all together and once, to be pasted; a busy agent keeps them waiting.
    pub fn agent_state(&mut self, tab: u64, idle: bool) -> Option<(Target, Vec<String>)> {
        if !idle {
            return None;
        }
        self.waiting.remove(&tab).filter(|(_, ids)| !ids.is_empty())
    }

    /// The panes comments wait for.
    #[must_use]
    pub fn tabs(&self) -> Vec<u64> {
        self.waiting.keys().copied().collect()
    }

    /// How many comments wait for a pane's agent.
    #[must_use]
    pub fn waiting(&self, tab: u64) -> usize {
        self.waiting.get(&tab).map_or(0, |(_, ids)| ids.len())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::agents::Agent;

    fn comment(id: &str, author: Author, anchor: Anchor, code: &[&str], text: &str) -> Comment {
        Comment {
            id: id.to_owned(),
            author,
            anchor,
            code: code.iter().map(|line| (*line).to_owned()).collect(),
            text: text.to_owned(),
            delivery: Delivery::Queued,
            written: 0,
        }
    }

    fn target(agent: Agent, tab: u64) -> Target {
        Target { agent, tab, checkout: PathBuf::from("/work/acme-web") }
    }

    #[test]
    fn one_message_says_what_each_comment_is_about_and_who_it_is_from() {
        let lines = Anchor::Lines { path: "src/cart.ts".to_owned(), start: 12, end: 12, removed: false };
        let one = comment("c1", Author::You, lines.clone(), &["  return total;"], " Round to cents here. ");
        assert_eq!(
            message(&[&one]),
            "A review comment on your changes. Please address it:\n\n1. src/cart.ts, line 12:\n```\n  return total;\n```\nRound to cents here.\n"
        );

        let long: Vec<String> = (1..=10).map(|n| format!("line {n}")).collect();
        let long: Vec<&str> = long.iter().map(String::as_str).collect();
        let all = [
            comment(
                "c1",
                Author::You,
                Anchor::Lines { path: "src/a.ts".to_owned(), start: 1, end: 10, removed: true },
                &long,
                "Why?",
            ),
            comment("c2", Author::You, Anchor::File { path: "src/b.ts".to_owned() }, &[], "Split this file."),
            comment("c3", Author::You, Anchor::Commit { hash: "abc1234def".to_owned() }, &[], "Reword it."),
            comment("c4", Author::You, Anchor::Turn { number: 3 }, &[], "Undo this turn."),
            comment("c5", Author::You, Anchor::Note, &[], "Squash before merging."),
            comment(
                "c6",
                Author::GitHub { login: "octo".to_owned(), thread: Some("T1".to_owned()) },
                lines.clone(),
                &[],
                "Needs a test.",
            ),
            comment(
                "c7",
                Author::Finding { agent: Agent::Antigravity, id: "f1".to_owned() },
                lines,
                &[],
                "High severity: Totals round twice",
            ),
        ];
        let text = message(&all.iter().collect::<Vec<_>>());
        assert!(text.starts_with("Review comments on your changes. Please address each one:\n"));
        assert!(text.contains("\n1. src/a.ts, lines 1–10 (removed):\n```\nline 1\n"));
        assert!(text.contains("line 8\n…\n```\nWhy?\n") && !text.contains("line 9"));
        assert!(text.contains("\n2. src/b.ts (the whole file):\nSplit this file.\n"));
        assert!(text.contains("\n3. Commit abc1234:\nReword it.\n"));
        assert!(text.contains("\n4. Your turn 3:\nUndo this turn.\n"));
        assert!(text.contains("\n5. The whole change:\nSquash before merging.\n"));
        assert!(text.contains("\n6. src/cart.ts, line 12 (from octo on GitHub):\nNeeds a test.\n"));
        assert!(text.contains(
            "\n7. src/cart.ts, line 12 (found in Antigravity's review):\nHigh severity: Totals round twice\n"
        ));
    }

    #[test]
    fn to_send_keeps_what_waits_for_a_busy_agent_apart_from_what_it_was_given() {
        let with = |id: &str, delivery| Comment { delivery, ..comment(id, Author::You, Anchor::Note, &[], "x") };
        let busy = target(Agent::Codex, 2);
        let comments = [
            with("c1", Delivery::Sent { target: target(Agent::Claude, 1), at: 10, turn: 1 }),
            with("c2", Delivery::Queued),
            with("c3", Delivery::Waiting { target: busy.clone() }),
            with("c4", Delivery::Addressed { turn: 2 }),
            with("c5", Delivery::Sent { target: target(Agent::Antigravity, 3), at: 20, turn: 2 }),
            with("c6", Delivery::Waiting { target: busy }),
            with("c7", Delivery::Queued),
        ];
        let ids = |list: &[&Comment]| list.iter().map(|comment| comment.id.clone()).collect::<Vec<_>>();
        let grouped = groups(&comments);
        assert_eq!(ids(&grouped.queued), ["c2", "c7"]);
        assert_eq!(ids(&grouped.waiting), ["c3", "c6"], "waiting for the busy agent, oldest first");
        assert_eq!(ids(&grouped.sent), ["c5", "c1"], "given to the agent, newest first; nothing waiting");
        assert_eq!(groups(&[]), Groups::default());
    }

    #[test]
    fn comments_wait_for_a_busy_agent_and_go_once_when_it_is_idle() {
        let mut outbox = Outbox::default();
        outbox.send(target(Agent::Claude, 1), vec!["c1".to_owned(), "c2".to_owned()]);
        assert_eq!(outbox.agent_state(1, false), None, "busy: it waits");
        outbox.send(target(Agent::Claude, 1), vec!["c2".to_owned(), "c3".to_owned()]);
        outbox.send(target(Agent::Codex, 2), vec!["c4".to_owned()]);
        assert_eq!((outbox.waiting(1), outbox.waiting(2), outbox.waiting(3)), (3, 1, 0));
        assert_eq!(outbox.agent_state(1, false), None);

        let delivered = outbox.agent_state(1, true);
        assert_eq!(
            delivered,
            Some((target(Agent::Claude, 1), vec!["c1".to_owned(), "c2".to_owned(), "c3".to_owned()]))
        );
        assert_eq!(outbox.agent_state(1, true), None, "delivered once");
        assert_eq!(outbox.waiting(1), 0);
        assert_eq!(outbox.waiting(2), 1, "another pane's wait goes on");

        // After a restart the waiting comments are read back from where they were saved.
        let mut saved = comment("c4", Author::You, Anchor::Note, &[], "x");
        saved.delivery = Delivery::Waiting { target: target(Agent::Antigravity, 5) };
        let mut restored = Outbox::from_comments(&[saved, comment("c5", Author::You, Anchor::Note, &[], "y")]);
        assert_eq!(restored.waiting(5), 1);
        assert_eq!(restored.agent_state(5, true), Some((target(Agent::Antigravity, 5), vec!["c4".to_owned()])));
    }
}
