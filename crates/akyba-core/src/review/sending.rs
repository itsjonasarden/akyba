//! Sending To send, from the Mac's page or a phone, the same way: the comments saved as waiting for
//! their agent, then, once it can take a message, one message written from what still waits. Both
//! work on the saved review and share one outbox in the app, so a send from either goes once.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::model::{Author, Comment, Delivery, Finding, Severity, Subject, Target};
use super::store::ReviewState;
use crate::agents::Agent;

/// Saved reviews are read, changed and written one at a time, by the page, the phone and the
/// outbox alike, so none saves over another's change.
static SAVING: Mutex<()> = Mutex::new(());

/// Holds every other change to a saved review off until it's dropped.
pub fn saving() -> MutexGuard<'static, ()> {
    SAVING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Puts `comment` in the saved review, replacing the one with its id. One that has gone to an agent
/// (waiting for it or sent) stays so: a copy from before it went, saved late, mustn't put it back in
/// To send.
pub fn keep(state: &mut ReviewState, mut comment: Comment) {
    if let Some(kept) = state.comments.iter_mut().find(|kept| kept.id == comment.id) {
        if comment.delivery == Delivery::Queued && kept.delivery != Delivery::Queued {
            comment.delivery = kept.delivery.clone();
        }
        *kept = comment;
        return;
    }
    // Ids are "c" and a number: the counter stays past every one given out.
    if let Some(number) = comment.id.strip_prefix('c').and_then(|number| number.parse::<u64>().ok()) {
        state.counter = state.counter.max(number);
    }
    state.comments.push(comment);
}

/// Puts the page's `comments` in the saved review as waiting for `target`'s agent: new ones too, as
/// the page may not have saved them yet. One already sent stays sent. The ids now waiting.
pub fn wait(state: &mut ReviewState, comments: Vec<Comment>, target: &Target) -> Vec<String> {
    let mut waiting = Vec::new();
    for mut comment in comments {
        let sent =
            state.comments.iter().any(|kept| kept.id == comment.id && matches!(kept.delivery, Delivery::Sent { .. }));
        if sent {
            continue;
        }
        comment.delivery = Delivery::Waiting { target: target.clone() };
        waiting.push(comment.id.clone());
        keep(state, comment);
    }
    state.target = Some(target.clone());
    waiting
}

/// The message to paste for the comments `ids` that still wait for pane `tab`, and their ids: none
/// when none does any more (taken off, or sent already).
#[must_use]
pub fn delivery(state: &ReviewState, ids: &[String], tab: u64) -> Option<(String, Vec<String>)> {
    let waiting: Vec<&Comment> = state
        .comments
        .iter()
        .filter(|comment| ids.contains(&comment.id))
        .filter(|comment| matches!(&comment.delivery, Delivery::Waiting { target } if target.tab == tab))
        .collect();
    if waiting.is_empty() {
        return None;
    }
    let ids = waiting.iter().map(|comment| comment.id.clone()).collect();
    Some((message(&waiting, &state.findings), ids))
}

/// Puts the comments `ids` that waited for pane `tab` back in To send: its pane closed first.
pub fn put_back(state: &mut ReviewState, ids: &[String], tab: u64) {
    for comment in state.comments.iter_mut().filter(|comment| ids.contains(&comment.id)) {
        if matches!(&comment.delivery, Delivery::Waiting { target } if target.tab == tab) {
            comment.delivery = Delivery::Queued;
        }
    }
}

/// The comments as one message to the agent (`delivery::message`), a finding saying how bad it is
/// and how it fails rather than its headline alone.
#[must_use]
pub fn message(comments: &[&Comment], findings: &[Finding]) -> String {
    let worded: Vec<Comment> = comments
        .iter()
        .map(|comment| {
            let mut comment = (*comment).clone();
            if let Author::Finding { id, .. } = &comment.author
                && let Some(finding) = findings.iter().find(|finding| finding.id == *id)
            {
                let severity = match finding.severity {
                    Severity::High => "High",
                    Severity::Medium => "Medium",
                    Severity::Low => "Low",
                };
                comment.text = format!("{severity} severity: {}\n{}", finding.headline.trim(), finding.scenario.trim());
            }
            comment
        })
        .collect();
    super::delivery::message(&worded.iter().collect::<Vec<_>>())
}

/// Saves the page's `comments` as waiting for `target` in `subject`'s review kept in `data` (see
/// [`wait`]). The ids now waiting. Blocks.
pub fn wait_in(data: &Path, subject: &Subject, comments: Vec<Comment>, target: &Target) -> Result<Vec<String>, String> {
    let _saving = saving();
    let mut state = ReviewState::load(data, subject);
    let waiting = wait(&mut state, comments, target);
    state.save(data, subject).map_err(|_| "Akyba couldn't save the review.".to_owned())?;
    Ok(waiting)
}

/// [`delivery`] for the review of the branch checked out in `checkout`, kept in `data`. Blocks.
#[must_use]
pub fn due_in(data: &Path, checkout: &Path, ids: &[String], tab: u64) -> Option<(String, Vec<String>)> {
    let subject = crate::phone::review::subject(checkout, None)?;
    let _saving = saving();
    delivery(&ReviewState::load(data, &subject), ids, tab)
}

/// [`put_back`] in the review of the branch checked out in `checkout`, kept in `data`. Blocks.
pub fn put_back_in(data: &Path, checkout: &Path, ids: &[String], tab: u64) -> Result<(), String> {
    let subject = crate::phone::review::subject(checkout, None).ok_or("That folder isn't on a branch.")?;
    let _saving = saving();
    let mut state = ReviewState::load(data, &subject);
    put_back(&mut state, ids, tab);
    state.save(data, &subject).map_err(|_| "Akyba couldn't save the review.".to_owned())
}

/// Comments by the target they wait for (or waited for).
pub type ByTarget = Vec<(Target, Vec<String>)>;

/// What becomes of comments left waiting when Akyba quit before they went, given the panes there
/// are now in the review's checkout (number and agent): those whose pane is still there, with the
/// same agent, wait for it again; the rest go back to To send. Each list is grouped by target.
#[must_use]
pub fn resume(comments: &[Comment], panes: &[(u64, Agent)]) -> (ByTarget, ByTarget) {
    let mut again: BTreeMap<u64, (Target, Vec<String>)> = BTreeMap::new();
    let mut gone: BTreeMap<u64, (Target, Vec<String>)> = BTreeMap::new();
    for comment in comments {
        let Delivery::Waiting { target } = &comment.delivery else { continue };
        let there = panes.iter().any(|(tab, agent)| *tab == target.tab && *agent == target.agent);
        let list = if there { &mut again } else { &mut gone };
        list.entry(target.tab).or_insert_with(|| (target.clone(), Vec::new())).1.push(comment.id.clone());
    }
    (again.into_values().collect(), gone.into_values().collect())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::agents::Agent;
    use crate::agents::state::AgentState;
    use crate::phone::review::{mark_sent, queue_for_send, takes_message};
    use crate::review::delivery::Outbox;
    use crate::review::{Anchor, Confidence, FindingState};

    fn comment(id: &str, author: Author, text: &str) -> Comment {
        Comment {
            id: id.to_owned(),
            author,
            anchor: Anchor::Lines { path: "src/login.ts".to_owned(), start: 4, end: 4, removed: false },
            code: vec!["  redirect(next);".to_owned()],
            text: text.to_owned(),
            delivery: Delivery::Queued,
            written: 1,
        }
    }

    #[test]
    fn a_send_waits_while_the_agent_works_and_goes_once_when_it_can_take_it() {
        for (tab, agent) in [(1, Agent::Claude), (2, Agent::Codex), (3, Agent::Antigravity)] {
            let target = Target { agent, tab, checkout: PathBuf::from("/work/acme-web") };
            let mut state = ReviewState::default();
            state.findings.push(Finding {
                id: "f1".to_owned(),
                agent: Agent::Codex,
                severity: Severity::High,
                confidence: Confidence::Proven,
                path: "src/login.ts".to_owned(),
                line: 4,
                headline: "The redirect follows any URL".to_owned(),
                scenario: "A link to another site signs you in there.".to_owned(),
                state: FindingState::Queued { comment: "c2".to_owned() },
            });
            // Saved before the send: the page's first comment. Its second is new to the saved review.
            state.comments.push(comment("c1", Author::You, "Check next is ours."));
            let page = vec![
                comment("c1", Author::You, "Check next is ours."),
                comment("c2", Author::Finding { agent: Agent::Codex, id: "f1".to_owned() }, "The redirect"),
            ];
            let mut outbox = Outbox::default();
            let ids = wait(&mut state, page, &target);
            outbox.send(target.clone(), ids.clone());
            assert_eq!(ids, ["c1", "c2"]);
            assert_eq!(state.counter, 2, "{agent:?}: the next id comes after the page's");

            // The agent works, then asks something: nothing is pasted, the comments wait.
            for busy in [AgentState::Working, AgentState::NeedsYou] {
                assert_eq!(outbox.agent_state(tab, takes_message(busy)), None, "{agent:?}");
            }
            assert!(
                state.comments.iter().all(|comment| comment.delivery == Delivery::Waiting { target: target.clone() })
            );
            assert_eq!(state.queued().len(), 0, "{agent:?}: To send is empty while they wait");

            // The phone sends meanwhile: nothing is left to send, and the outbox holds them once.
            assert_eq!(queue_for_send(&mut state, &target), None);
            outbox.send(target.clone(), ids.clone());
            // A copy of the first comment saved late doesn't put it back in To send.
            keep(&mut state, comment("c1", Author::You, "Check next is ours."));

            let (to, due) = outbox.agent_state(tab, takes_message(AgentState::YourTurn)).expect("it can take it now");
            let (message, due) = delivery(&state, &due, to.tab).expect("both still wait");
            assert_eq!(due, ["c1", "c2"]);
            assert!(message.starts_with("Review comments on your changes."), "{message}");
            assert!(message.contains("Check next is ours."));
            assert!(message.contains("High severity: The redirect follows any URL\nA link to another site"));
            mark_sent(&mut state, &due, &to, 9, 4);
            assert!(state.comments.iter().all(|comment| matches!(comment.delivery, Delivery::Sent { turn: 4, .. })));

            // Gone once: the outbox is empty, and what's sent isn't sent again.
            assert_eq!(outbox.agent_state(tab, true), None, "{agent:?}");
            assert_eq!(delivery(&state, &due, tab), None);
            assert_eq!(wait(&mut state, vec![comment("c1", Author::You, "again")], &target), Vec::<String>::new());
        }
    }

    #[test]
    fn comments_for_a_pane_that_closed_go_back_to_to_send() {
        let target = Target { agent: Agent::Codex, tab: 7, checkout: PathBuf::from("/work/acme-web") };
        let mut state = ReviewState::default();
        let ids = wait(&mut state, vec![comment("c1", Author::You, "Rename it.")], &target);
        put_back(&mut state, &ids, 8);
        assert_eq!(state.queued().len(), 0, "another pane's closing changes nothing");
        put_back(&mut state, &ids, 7);
        assert_eq!(state.queued().len(), 1);
        assert_eq!(delivery(&state, &ids, 7), None);
    }

    #[test]
    fn comments_left_waiting_at_a_restart_wait_again_or_go_back_to_to_send() {
        let at = |agent, tab| Target { agent, tab, checkout: PathBuf::from("/work/acme-web") };
        let mut state = ReviewState::default();
        wait(&mut state, vec![comment("c1", Author::You, "a"), comment("c2", Author::You, "b")], &at(Agent::Claude, 1));
        wait(&mut state, vec![comment("c3", Author::You, "c")], &at(Agent::Codex, 2));
        wait(&mut state, vec![comment("c4", Author::You, "d")], &at(Agent::Antigravity, 3));
        state.comments.push(comment("c5", Author::You, "still in To send"));
        // After the restart pane 1 has Claude again, pane 2 has another agent now, pane 3 is gone.
        let (again, gone) = resume(&state.comments, &[(1, Agent::Claude), (2, Agent::Antigravity)]);
        assert_eq!(again, [(at(Agent::Claude, 1), vec!["c1".to_owned(), "c2".to_owned()])]);
        assert_eq!(
            gone,
            [(at(Agent::Codex, 2), vec!["c3".to_owned()]), (at(Agent::Antigravity, 3), vec!["c4".to_owned()])]
        );

        // Those that wait again go once their agent can take them; the others are in To send.
        let mut outbox = Outbox::default();
        for (target, ids) in again {
            outbox.send(target, ids);
        }
        let (to, due) = outbox.agent_state(1, true).expect("Claude can take them");
        assert_eq!(delivery(&state, &due, to.tab).map(|(_, ids)| ids), Some(vec!["c1".to_owned(), "c2".to_owned()]));
        for (target, ids) in gone {
            put_back(&mut state, &ids, target.tab);
        }
        let queued: Vec<&str> = state.queued().iter().map(|comment| comment.id.as_str()).collect();
        assert_eq!(queued, ["c3", "c4", "c5"]);
    }
}
