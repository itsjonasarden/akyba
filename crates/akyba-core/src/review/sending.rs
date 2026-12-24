//! Sending To send, from the Mac's page or a phone, the same way: the comments saved as waiting for
//! their agent, then, once it can take a message, one message written from what still waits. Both
//! work on the saved review and share one outbox in the app, so a send from either goes once.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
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

/// How many times [`Resume::step`] looks for a pane that isn't there yet before its comments go
/// back to To send. The app looks once a second: long enough for restored panes to find their
/// checkouts and for agents started again to report their sessions.
pub const RESUME_TRIES: u32 = 30;

/// Comments some saved review still had waiting for an agent when Akyba quit before they went:
/// handed back at the next start, whether or not anyone opens that review, on the Mac or a phone.
/// Panes are numbered afresh at each start, so a comment's pane is found by its checkout and agent
/// (the same number preferred), once that pane has said which agent it runs; one whose agent
/// doesn't turn up in time goes back to To send.
#[derive(Debug, Default)]
pub struct Resume {
    left: Vec<Left>,
    tries: u32,
}

/// Comments left waiting for one pane, in the review file they're saved in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub file: PathBuf,
    /// The pane they waited for, as it was numbered before the quit.
    pub target: Target,
    pub ids: Vec<String>,
}

/// What one look at the panes hands back.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Handed {
    /// Comments whose agent is there again, each with the pane it runs in now: saved as waiting
    /// for that pane ([`wait_again_at`]), they go through the outbox again.
    pub again: Vec<(Left, Target)>,
    /// Comments whose agent didn't turn up: back to To send ([`put_back_at`]).
    pub gone: Vec<Left>,
}

impl Resume {
    /// Every review saved in the data folder `data` with comments still waiting. Blocks.
    #[must_use]
    pub fn read(data: &Path) -> Self {
        let _saving = saving();
        let mut files: Vec<PathBuf> = std::fs::read_dir(data.join("reviews"))
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|repo| std::fs::read_dir(repo.path()).into_iter().flatten().flatten())
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
            .collect();
        files.sort();
        let mut left = Vec::new();
        for file in files {
            let mut by_target: BTreeMap<u64, (Target, Vec<String>)> = BTreeMap::new();
            for comment in ReviewState::load_at(&file).comments {
                let Delivery::Waiting { target } = comment.delivery else { continue };
                by_target.entry(target.tab).or_insert_with(|| (target, Vec::new())).1.push(comment.id);
            }
            left.extend(by_target.into_values().map(|(target, ids)| Left { file: file.clone(), target, ids }));
        }
        Self { left, tries: 0 }
    }

    /// Whether everything has been handed back.
    #[must_use]
    pub fn is_done(&self) -> bool {
        self.left.is_empty()
    }

    /// Looks at the panes once: `pane` finds the number of the pane running the target's agent in
    /// its checkout now, none while no such pane is known. The last try gives up on the rest.
    pub fn step(&mut self, pane: impl Fn(&Target) -> Option<u64>) -> Handed {
        self.tries += 1;
        let last = self.tries >= RESUME_TRIES;
        let mut handed = Handed::default();
        for left in std::mem::take(&mut self.left) {
            match pane(&left.target) {
                Some(tab) => {
                    let now = Target { tab, ..left.target.clone() };
                    handed.again.push((left, now));
                }
                None if !last => self.left.push(left),
                None => handed.gone.push(left),
            }
        }
        handed
    }
}

/// The pane among `panes` (number, agent, checkout) that comments waiting for `target` go to
/// after a restart: one running its agent in its checkout, the one with its old number first.
#[must_use]
pub fn pane_now(target: &Target, panes: &[(u64, Agent, PathBuf)]) -> Option<u64> {
    let fits: Vec<u64> = panes
        .iter()
        .filter(|(_, agent, checkout)| *agent == target.agent && *checkout == target.checkout)
        .map(|(tab, _, _)| *tab)
        .collect();
    fits.iter().find(|tab| **tab == target.tab).or(fits.first()).copied()
}

/// Comments `left` waited for, saved as waiting for `now`, the pane their agent runs in after a
/// restart. The ids that still wait. Blocks.
pub fn wait_again_at(left: &Left, now: &Target) -> Result<Vec<String>, String> {
    let _saving = saving();
    let mut state = ReviewState::load_at(&left.file);
    let mut waiting = Vec::new();
    for comment in state.comments.iter_mut().filter(|comment| left.ids.contains(&comment.id)) {
        if matches!(&comment.delivery, Delivery::Waiting { target } if target.tab == left.target.tab) {
            comment.delivery = Delivery::Waiting { target: now.clone() };
            waiting.push(comment.id.clone());
        }
    }
    state.save_at(&left.file).map_err(|_| "Akyba couldn't save the review.".to_owned())?;
    Ok(waiting)
}

/// Puts comments `left` waited for back in To send, in the review file they're saved in. Blocks.
pub fn put_back_at(left: &Left) -> Result<(), String> {
    let _saving = saving();
    let mut state = ReviewState::load_at(&left.file);
    put_back(&mut state, &left.ids, left.target.tab);
    state.save_at(&left.file).map_err(|_| "Akyba couldn't save the review.".to_owned())
}

#[cfg(test)]
mod tests {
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
    fn a_start_hands_back_every_saved_review_s_waiting_comments_once_their_agents_are_known() {
        let data = tempfile::tempdir().expect("a temporary folder");
        let subject = |repo: &str, branch: &str| Subject {
            repo: PathBuf::from(repo),
            checkout: PathBuf::from(repo),
            branch: branch.to_owned(),
            base: "main".to_owned(),
            pull_request: None,
        };
        let at = |agent, tab, checkout: &str| Target { agent, tab, checkout: PathBuf::from(checkout) };
        // Two branches' reviews, saved with comments waiting when Akyba quit, neither open since.
        let (web, api) = (subject("/work/acme-web", "fix-login"), subject("/work/acme-api", "add-rate-limit"));
        let mut state = ReviewState::default();
        let two = vec![comment("c1", Author::You, "a"), comment("c2", Author::You, "b")];
        wait(&mut state, two, &at(Agent::Claude, 4, "/work/acme-web"));
        wait(&mut state, vec![comment("c3", Author::You, "c")], &at(Agent::Codex, 5, "/work/acme-web"));
        state.comments.push(comment("c4", Author::You, "still in To send"));
        state.save(data.path(), &web).expect("saved");
        let mut other = ReviewState::default();
        wait(&mut other, vec![comment("c1", Author::You, "d")], &at(Agent::Antigravity, 1, "/work/acme-api"));
        other.save(data.path(), &api).expect("saved");

        let mut resume = Resume::read(data.path());
        let mut panes: Vec<(u64, Agent, PathBuf)> = Vec::new();
        // At first no pane has said its agent: nothing goes back to To send too early.
        assert_eq!(resume.step(|target| pane_now(target, &panes)), Handed::default());

        // The panes come back numbered afresh: Claude reports in acme-web's pane 1, pane 2 runs a
        // shell there, the Codex pane hasn't said yet, acme-api's has another agent.
        panes.push((1, Agent::Claude, PathBuf::from("/work/acme-web")));
        panes.push((3, Agent::Claude, PathBuf::from("/work/acme-api")));
        let handed = resume.step(|target| pane_now(target, &panes));
        assert_eq!(handed.gone, Vec::<Left>::new());
        let web_file = ReviewState::path(data.path(), &web);
        let claude_now = at(Agent::Claude, 1, "/work/acme-web");
        assert_eq!(
            handed.again,
            [(
                Left {
                    file: web_file.clone(),
                    target: at(Agent::Claude, 4, "/work/acme-web"),
                    ids: vec!["c1".to_owned(), "c2".to_owned()]
                },
                claude_now.clone()
            )]
        );
        // Saved as waiting for the pane Claude runs in now, they go once it can take them.
        let mut outbox = Outbox::default();
        for (left, now) in &handed.again {
            let ids = wait_again_at(left, now).expect("saved");
            outbox.send(now.clone(), ids);
        }
        let (to, due) = outbox.agent_state(1, true).expect("Claude can take them");
        let saved = ReviewState::load_at(&web_file);
        assert_eq!(delivery(&saved, &due, to.tab).map(|(_, ids)| ids), Some(vec!["c1".to_owned(), "c2".to_owned()]));

        // Codex reports a little later in pane 2, its old number taken by nobody.
        panes.push((2, Agent::Codex, PathBuf::from("/work/acme-web")));
        let handed = resume.step(|target| pane_now(target, &panes));
        assert_eq!(handed.again.len(), 1);
        assert_eq!(handed.again[0].1, at(Agent::Codex, 2, "/work/acme-web"));

        // acme-api's Antigravity never turns up: after the last try its comment is in To send.
        let mut gone = Vec::new();
        while !resume.is_done() {
            gone.extend(resume.step(|target| pane_now(target, &panes)).gone);
        }
        assert_eq!(
            gone.iter().map(|left| left.target.clone()).collect::<Vec<_>>(),
            [at(Agent::Antigravity, 1, "/work/acme-api")]
        );
        for left in &gone {
            put_back_at(left).expect("put back");
        }
        assert_eq!(ReviewState::load(data.path(), &api).queued().len(), 1);
        assert_eq!(ReviewState::load(data.path(), &web).queued().len(), 1, "only the comment never sent");
    }

    #[test]
    fn a_restarted_pane_is_found_by_its_checkout_and_agent_its_old_number_first() {
        let target = Target { agent: Agent::Codex, tab: 3, checkout: PathBuf::from("/work/acme-web") };
        let web = || PathBuf::from("/work/acme-web");
        assert_eq!(
            pane_now(&target, &[(3, Agent::Claude, web()), (7, Agent::Codex, PathBuf::from("/work/acme-api"))]),
            None
        );
        assert_eq!(pane_now(&target, &[(1, Agent::Codex, web()), (3, Agent::Codex, web())]), Some(3));
        assert_eq!(pane_now(&target, &[(1, Agent::Codex, web()), (2, Agent::Codex, web())]), Some(1));
    }
}
