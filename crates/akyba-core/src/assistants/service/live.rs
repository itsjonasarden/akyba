//! A turn as it runs: what the assistant does now, in words, for the conversation; the way to stop it; and
//! whether what it looked for came back.

use super::{Event, Route, RunResult, Service};
use crate::assistants::engine::RunKind;
use crate::assistants::gateway::Own;
use crate::assistants::servers::{self, Found};
use crate::assistants::wire::Stop;
use crate::assistants::{Assistant, policy::Leaves};

/// Why a turn ended that the person stopped.
pub(super) const STOPPED: &str = "you stopped it";

/// One turn that runs now.
#[derive(Debug, Clone)]
pub(super) struct Live {
    pub doing: String,
    pub stop: Stop,
    worked: usize,
    failed: Option<String>,
}

impl Service {
    /// Shows that an assistant's turn began, or ended. Sorting what's new isn't shown.
    pub(super) fn works(&self, assistant: &Assistant, kind: RunKind, on: bool) {
        if !kind.is_turn() {
            return;
        }
        let mut live = self.live.lock().expect("not poisoned");
        if on {
            let begun = Live { doing: "Thinking…".to_owned(), stop: Stop::default(), worked: 0, failed: None };
            live.insert(assistant.id.clone(), begun);
        } else {
            live.remove(&assistant.id);
        }
        drop(live);
        self.emit(Event::Working { assistant: assistant.id.clone(), on });
    }

    /// What asks an assistant's turn to stop: nothing does for one that isn't shown.
    pub(super) fn stop_of(&self, id: &str) -> Stop {
        self.live.lock().expect("not poisoned").get(id).map(|live| live.stop.clone()).unwrap_or_default()
    }

    /// The person stops what an assistant does now; whether it did anything. What it already did stays done.
    pub fn stop(&self, id: &str) -> bool {
        let asked = self.live.lock().expect("not poisoned").get_mut(id).map(|live| {
            live.stop.ask();
            "Stopping…".clone_into(&mut live.doing);
        });
        if asked.is_some() {
            self.emit(Event::Working { assistant: id.to_owned(), on: true });
        }
        asked.is_some()
    }

    fn does(&self, id: &str, words: String) {
        let mut live = self.live.lock().expect("not poisoned");
        let Some(live) = live.get_mut(id).filter(|live| live.doing != words && !live.stop.is_asked()) else { return };
        live.doing = words;
        self.emit(Event::Working { assistant: id.to_owned(), on: true });
    }

    /// Shows what a call does that goes `route`.
    pub(super) fn shows(&self, id: &str, route: &Route, servers: &[Found], leaves: &Leaves) {
        let words = match route {
            Route::Allow { server, tool, .. } => {
                let found = servers.iter().find(|found| found.key == *server);
                let name = servers::title(found.map_or(server.as_str(), |found| found.name.as_str()));
                let known = found.and_then(|found| found.tools.iter().find(|known| known.name == *tool));
                let looks = known.is_some_and(|known| leaves.reads(server, known));
                if looks { format!("Looking in {name}…") } else { format!("Working in {name}…") }
            }
            Route::Own(Own::Draft { .. }) => "Writing a draft…".to_owned(),
            Route::Own(Own::SetJob(_) | Own::StopJob { .. } | Own::SetReminder(_) | Own::CancelReminder { .. }) => {
                "Setting that up…".to_owned()
            }
            _ => "Writing…".to_owned(),
        };
        self.does(id, words);
    }

    /// A call of an assistant's turn came back, with what went wrong when it failed.
    pub(super) fn came_back(&self, id: &str, failed: Option<String>) {
        if let Some(live) = self.live.lock().expect("not poisoned").get_mut(id) {
            match failed {
                None => live.worked += 1,
                Some(why) => drop(live.failed.get_or_insert(why)),
            }
        }
        self.does(id, "Writing…".to_owned());
    }

    /// What a turn that ended came to, with what's known of it from the outside.
    pub(super) fn ended(&self, id: &str, result: &mut RunResult) {
        let live = self.live.lock().expect("not poisoned").get(id).cloned();
        let Some(live) = live else { return };
        if live.stop.is_asked() {
            result.error = Some(STOPPED.to_owned());
        }
        result.unseen = live.failed.filter(|_| live.worked == 0).map(|why| super::first_line(&why));
    }
}
