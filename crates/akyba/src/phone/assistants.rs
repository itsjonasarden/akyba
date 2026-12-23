//! The Mac's assistants for phones and linked Macs: the list and the threads they follow, their
//! messages and card buttons, an assistant's settings for another Mac to edit, and one on its way
//! between two Macs. Everything is read and done by the assistants' service off the main thread.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use akyba_core::assistants::Assistant;
use akyba_core::assistants::service::{Event, Service};
use akyba_core::assistants::thread::{self, Message};
use akyba_core::phone::protocol::{AssistantChange, FromPhone, KeptAssistant, ToPhone};
use akyba_phone::{ClientId, Server};
use gpui_kit::{App, AppContext as _};

use super::send_json;
use crate::git::worktrees_view::now;

/// How many messages a page of a thread holds; also how far back a follower hears of changes.
const PAGE: usize = 50;

const GONE: &str = "That assistant isn't there any more.";

/// Who hears what of the assistants.
#[derive(Default)]
pub struct Watching {
    /// Who asked for the list, so gets it again when it changes.
    lists: HashSet<ClientId>,
    /// The threads followed, by who and which assistant, with the newest messages as last sent.
    threads: HashMap<(ClientId, String), Vec<Message>>,
}

impl Watching {
    /// A phone went away.
    pub fn forget(&mut self, client: ClientId) {
        self.lists.remove(&client);
        self.threads.retain(|(phone, _), _| *phone != client);
    }

    /// The assistants whose threads are followed by someone `here`.
    pub fn read_by(&self, here: impl Fn(ClientId) -> bool) -> Vec<String> {
        self.threads.keys().filter(|(client, _)| here(*client)).map(|(_, assistant)| assistant.clone()).collect()
    }
}

/// What answering needs: where to send, and who hears what.
#[derive(Clone)]
pub struct Reach {
    pub server: Rc<Server>,
    pub watching: Rc<RefCell<Watching>>,
}

impl Reach {
    fn send(&self, client: ClientId, message: &ToPhone) {
        send_json(&self.server, client, message);
    }

    /// Does `work` off the main thread, then sends what it came to.
    fn answer_with(
        &self,
        client: ClientId,
        work: impl FnOnce(&Arc<Service>) -> Option<ToPhone> + Send + 'static,
        cx: &mut App,
    ) {
        let Some(service) = crate::assistants::service(cx) else { return };
        let reach = self.clone();
        let working = cx.background_spawn(async move { work(&service) });
        cx.spawn(async move |_| {
            if let Some(message) = working.await {
                reach.send(client, &message);
            }
        })
        .detach();
    }

    /// The newest of a followed thread: all of it at first (`asked`), then what changed.
    fn send_thread(&self, client: ClientId, assistant: String, asked: bool, cx: &mut App) {
        let Some(service) = crate::assistants::service(cx) else { return };
        let (reach, id) = (self.clone(), assistant.clone());
        let reading = cx.background_spawn(async move { service.thread(&id, None, PAGE) });
        cx.spawn(async move |_| {
            let (messages, more) = reading.await;
            let key = (client, assistant.clone());
            let Some(before) = reach.watching.borrow_mut().threads.get_mut(&key).map(|last| {
                // A look that began earlier can end later: one that knows less than was sent is old.
                let newest = |messages: &[Message]| messages.last().map_or(0, |last| last.id);
                if newest(&messages) < newest(last) { None } else { Some(std::mem::replace(last, messages.clone())) }
            }) else {
                return;
            };
            if asked {
                reach.send(client, &ToPhone::AssistantThread { assistant, messages, more });
                return;
            }
            for message in before.map(|before| thread::news(&before, &messages)).unwrap_or_default() {
                reach.send(client, &ToPhone::AssistantMessage { assistant: assistant.clone(), message });
            }
        })
        .detach();
    }

    fn send_lists(&self, cx: &mut App) {
        let Some(service) = crate::assistants::service(cx) else { return };
        let reach = self.clone();
        let reading = cx.background_spawn(async move { service.rows(now()) });
        cx.spawn(async move |_| {
            let message = ToPhone::Assistants { items: reading.await };
            let clients: Vec<ClientId> = reach.watching.borrow().lists.iter().copied().collect();
            for client in clients {
                reach.send(client, &message);
            }
        })
        .detach();
    }

    /// Tells who follows what happened: the list, the threads, and what can't wait.
    pub fn tell(&self, events: &[Event], cx: &mut App) {
        let followed: Vec<(ClientId, String)> = {
            let watching = self.watching.borrow();
            if watching.lists.is_empty() && watching.threads.is_empty() {
                return;
            }
            let changed: HashSet<&str> = events.iter().map(Event::assistant).collect();
            watching.threads.keys().filter(|(_, id)| changed.contains(id.as_str())).cloned().collect()
        };
        for (client, assistant) in followed {
            self.send_thread(client, assistant, false, cx);
        }
        self.send_lists(cx);
        for event in events {
            let (kind, title, body) = match event {
                Event::Urgent { name, title, body, .. } => ("urgent", format!("{name}: {title}"), body.clone()),
                Event::Action { name, title, .. } => ("action", name.clone(), title.clone()),
                _ => continue,
            };
            let message = ToPhone::AssistantNews { assistant: event.assistant().to_owned(), kind, title, body };
            for client in &self.watching.borrow().lists {
                self.send(*client, &message);
            }
        }
    }

    /// Answers a phone's or a linked Mac's message about the assistants.
    #[expect(clippy::too_many_lines, reason = "the messages, one after the other")]
    pub fn answer(&self, client: ClientId, message: FromPhone, cx: &mut App) {
        if crate::assistants::service(cx).is_none() {
            // A list is an empty one; anything else names one that can't be here.
            let answer = match message {
                FromPhone::Assistants => ToPhone::Assistants { items: Vec::new() },
                _ => ToPhone::Failed { message: "Assistants aren't running on this Mac.".into() },
            };
            return self.send(client, &answer);
        }
        match message {
            FromPhone::Assistants => {
                self.watching.borrow_mut().lists.insert(client);
                self.answer_with(client, |service| Some(ToPhone::Assistants { items: service.rows(now()) }), cx);
            }
            FromPhone::AssistantThread { assistant, before, follow } => {
                self.thread(client, assistant, before, follow, cx);
            }
            FromPhone::AssistantSay { assistant, text, reply_to } => {
                if crate::assistants::service(cx).is_some_and(|service| service.get(&assistant).is_some()) {
                    let reach = self.clone();
                    let failed = move |why: String, _: &mut App| reach.send(client, &ToPhone::Failed { message: why });
                    crate::assistants::say(&assistant, &text, reply_to, failed, cx);
                } else {
                    self.send(client, &ToPhone::Failed { message: GONE.into() });
                }
            }
            FromPhone::AssistantAct { assistant, card, act, text } => self.answer_with(
                client,
                move |service| {
                    let done = service.act(&assistant, card, act, text.as_deref(), now());
                    done.err().map(|message| ToPhone::Failed { message })
                },
                cx,
            ),
            FromPhone::AssistantLearned { assistant } => {
                self.answer_with(client, move |service| Some(learned(service, assistant)), cx);
            }
            FromPhone::AssistantRule { assistant, rule, change } => self.answer_with(
                client,
                move |service| {
                    if service.get(&assistant).is_some() {
                        let _ = service.change_learned(&assistant, &rule, &change);
                    }
                    Some(learned(service, assistant))
                },
                cx,
            ),
            FromPhone::AssistantSetup { assistant } => {
                self.answer_with(client, move |service| Some(setup(service, &assistant)), cx);
            }
            FromPhone::AssistantChange { assistant, change: AssistantChange::Try { job } } => {
                let reach = self.clone();
                let done = move |outcome: Result<(), String>, _: &mut App| {
                    if let Err(message) = outcome {
                        reach.send(client, &ToPhone::Failed { message });
                    }
                };
                crate::assistants::try_job(&assistant, &job, done, cx);
            }
            FromPhone::AssistantChange { assistant, change } => self.answer_with(
                client,
                move |service| {
                    let changed = service.change_setup(&assistant, &change, now());
                    Some(changed.map_or_else(|message| ToPhone::Failed { message }, |()| setup(service, &assistant)))
                },
                cx,
            ),
            FromPhone::AssistantStop { assistant } => crate::assistants::stop(&assistant, cx),
            FromPhone::AssistantBook => self.send_book(client, cx),
            FromPhone::SaveAssistant { assistant, instructions: Some(words), by_words: true, personality, length } => {
                let (reach, id) = (self.clone(), assistant.id.clone());
                let told = move |outcome: Result<(), String>, cx: &mut App| {
                    if let Err(message) = outcome {
                        reach.send(client, &ToPhone::Failed { message });
                    }
                    reach.send_book(client, cx);
                };
                if id.is_empty() {
                    let talks = personality.unwrap_or_default();
                    let length_too = move |made: Result<Assistant, String>, cx: &mut App| match (made, length) {
                        (Ok(made), Some(length)) => crate::assistants::changing(
                            move |service| service.set_length(&made.id, &length, now()),
                            told,
                            cx,
                        ),
                        (made, _) => told(made.map(drop), cx),
                    };
                    crate::assistants::begin(*assistant, words, talks, length_too, cx);
                    return;
                }
                let reach = self.clone();
                let saved = move |saved: Result<Assistant, String>, cx: &mut App| match saved {
                    Ok(_) => crate::assistants::rewrite(&id, &words, told, cx),
                    Err(message) => reach.send(client, &ToPhone::Failed { message }),
                };
                crate::assistants::changing(
                    move |service| {
                        let kept = service.put(*assistant, None, now())?;
                        personality.map_or(Ok(()), |talks| service.set_personality(&kept.id, &talks, now()))?;
                        length.map_or(Ok(()), |length| service.set_length(&kept.id, &length, now())).map(|()| kept)
                    },
                    saved,
                    cx,
                );
            }
            FromPhone::SaveAssistant { assistant, instructions, personality, length, .. } => {
                self.change(
                    client,
                    move |service| {
                        let kept = service.put(*assistant, instructions.as_deref(), now())?;
                        personality.map_or(Ok(()), |talks| service.set_personality(&kept.id, &talks, now()))?;
                        length.map_or(Ok(()), |length| service.set_length(&kept.id, &length, now()))
                    },
                    cx,
                );
            }
            FromPhone::DeleteAssistant { id } => {
                self.change(client, move |service| service.delete(&id).map_err(|error| error.to_string()), cx);
            }
            message => self.answer_move(client, message, cx),
        }
    }

    /// An assistant moving between this Mac and the one that's linked.
    fn answer_move(&self, client: ClientId, message: FromPhone, cx: &mut App) {
        let reach = self.clone();
        match message {
            FromPhone::FetchAssistant { id } => {
                let failing = self.clone();
                crate::assistants::send_away(
                    &id,
                    move |part, _| send_json(&reach.server, client, &ToPhone::AssistantPart(part)),
                    move |message, _| failing.send(client, &ToPhone::Failed { message }),
                    cx,
                );
            }
            FromPhone::AssistantPart(part) => {
                let transfer = part.transfer.clone();
                let done = move |outcome: Result<(), String>, _: &mut App| {
                    let answer = match outcome {
                        Ok(()) => ToPhone::AssistantArrived { transfer },
                        Err(message) => ToPhone::AssistantRefused { transfer, message },
                    };
                    reach.send(client, &answer);
                };
                crate::assistants::part_came(&format!("client {client}"), &part, done, cx);
            }
            FromPhone::AssistantArrived { transfer } => crate::assistants::move_ended(&transfer, Ok(()), cx),
            FromPhone::AssistantRefused { transfer, message } => {
                crate::assistants::move_ended(&transfer, Err(message), cx);
            }
            _ => {}
        }
    }

    fn thread(&self, client: ClientId, assistant: String, before: Option<u64>, follow: bool, cx: &mut App) {
        if crate::assistants::service(cx).is_none_or(|service| service.get(&assistant).is_none()) {
            return self.send(client, &ToPhone::Failed { message: GONE.into() });
        }
        if before.is_some() {
            return self.answer_with(
                client,
                move |service| {
                    let (messages, more) = service.thread(&assistant, before, PAGE);
                    Some(ToPhone::AssistantThread { assistant, messages, more })
                },
                cx,
            );
        }
        let key = (client, assistant.clone());
        if !follow {
            // Unfollowing asks for nothing; a page alone is followed for as long as it takes.
            self.watching.borrow_mut().threads.remove(&key);
            return;
        }
        self.watching.borrow_mut().threads.insert(key, Vec::new());
        self.send_thread(client, assistant.clone(), true, cx);
        crate::assistants::stir(&assistant, cx);
        crate::assistants::read(&assistant, cx);
    }

    /// Changes something off the main thread, then sends the book again, or why it wasn't changed.
    fn change(
        &self,
        client: ClientId,
        change: impl FnOnce(&Arc<Service>) -> Result<(), String> + Send + 'static,
        cx: &mut App,
    ) {
        let Some(service) = crate::assistants::service(cx) else { return };
        let reach = self.clone();
        let changing = cx.background_spawn(async move { change(&service) });
        cx.spawn(async move |cx| {
            let outcome = changing.await;
            cx.update(|cx| {
                if let Err(message) = outcome {
                    reach.send(client, &ToPhone::Failed { message });
                }
                reach.send_book(client, cx);
            });
        })
        .detach();
    }

    fn send_book(&self, client: ClientId, cx: &mut App) {
        let Some(service) = crate::assistants::service(cx) else { return };
        let reach = self.clone();
        let reading = cx.background_spawn(async move {
            let kept = service.list().into_iter().map(|assistant| KeptAssistant {
                instructions: service.instructions(&assistant.id),
                personality: service.personality(&assistant.id),
                length: service.length(&assistant.id),
                assistant,
            });
            (kept.collect::<Vec<_>>(), service.servers())
        });
        cx.spawn(async move |_| {
            let (items, servers) = reading.await;
            let message = ToPhone::AssistantBook { items, servers };
            reach.send(client, &message);
        })
        .detach();
    }
}

fn setup(service: &Arc<Service>, assistant: &str) -> ToPhone {
    service.setup(assistant, now()).unwrap_or_else(|| ToPhone::Failed { message: GONE.into() })
}

fn learned(service: &Arc<Service>, assistant: String) -> ToPhone {
    if service.get(&assistant).is_none() {
        return ToPhone::Failed { message: GONE.into() };
    }
    let (rules, memory) = service.learned(&assistant);
    ToPhone::AssistantLearned { assistant, rules, memory }
}

/// Whether a message is about the assistants.
pub fn is_about(message: &FromPhone) -> bool {
    matches!(
        message,
        FromPhone::Assistants
            | FromPhone::AssistantThread { .. }
            | FromPhone::AssistantSay { .. }
            | FromPhone::AssistantAct { .. }
            | FromPhone::AssistantLearned { .. }
            | FromPhone::AssistantRule { .. }
            | FromPhone::AssistantSetup { .. }
            | FromPhone::AssistantChange { .. }
            | FromPhone::AssistantStop { .. }
            | FromPhone::AssistantBook
            | FromPhone::SaveAssistant { .. }
            | FromPhone::DeleteAssistant { .. }
            | FromPhone::FetchAssistant { .. }
            | FromPhone::AssistantPart(_)
            | FromPhone::AssistantArrived { .. }
            | FromPhone::AssistantRefused { .. }
    )
}
