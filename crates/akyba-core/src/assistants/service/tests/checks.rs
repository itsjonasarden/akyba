//! Trying a job, being honest when it couldn't look, and what a turn shows while it runs, on every agent.

use super::*;
use crate::assistants::jobs::When;

/// An assistant with one job that needs Mail, on and set.
fn with_a_job(agent: Agent, what: &str) -> World {
    let mut world = world(agent);
    world.service.delete(&world.assistant.id).expect("deleted");
    let assistant = Assistant { servers: vec!["mail".into()], ..world.assistant.clone() };
    world.assistant = world.service.begin(assistant, &Personality::default(), 1000).expect("made");
    world.service.set_asks_weekly(&world.assistant.id, false).expect("off");
    let asked = world.service.say(&world.assistant.id, "Every hour from nine, my mail.", None, 1000).expect("said");
    let run = running(&world, Some(&asked));
    let job = json!({"what": what, "at": "09:00", "every_hours": 1, "needs": "Mail", "quote": "every hour from nine"});
    let (words, refused) = own(&world, &run, "set_job", &job, at(8, 0).timestamp());
    assert!(!refused, "{words}");
    world
}

fn last(world: &World) -> (From, String) {
    texts(world).pop().expect("a message")
}

fn came(world: &World, job: &str) -> Vec<String> {
    world.service.job_runs(&world.assistant.id, job).iter().map(|ran| ran.came.words()).collect()
}

/// A turn in which the agent calls Mail once, which answers as `failed` says, and then says `answer`.
fn turn_with_a_call(agent: Agent, failed: bool, answer: &str) -> String {
    let words = if failed { "401 Unauthorized" } else { "[]" };
    let lines = match agent {
        Agent::Claude => vec![
            json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "is_error": failed, "content": words}]}}),
            json!({"type": "result", "subtype": "success", "is_error": false, "result": answer}),
        ],
        Agent::Antigravity => {
            let update =
                |update: Value| json!({"jsonrpc": "2.0", "method": "session/update", "params": {"update": update}});
            vec![
                update(
                    json!({"sessionUpdate": "tool_call_update", "status": if failed { "failed" } else { "completed" },
                    "rawInput": {"ServerName": "mail", "ToolName": "list_messages", "Arguments": {}}, "rawOutput": words}),
                ),
                update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": answer}})),
                json!({"jsonrpc": "2.0", "id": "PROMPT", "result": {"stopReason": "end_turn"}}),
            ]
        }
        Agent::Codex => vec![
            json!({"type": "item.completed", "item": {"id": "i", "type": "agent_message", "text": answer}}),
            json!({"type": "turn.completed", "usage": {"input_tokens": 1, "output_tokens": 1}}),
        ],
    };
    lines.iter().map(|line| line.to_string() + "\n").collect()
}

/// Has the next turns look in Mail once and answer `answer`. Codex asks through the gateway while its turn runs,
/// so it waits there until `calls_from_codex` made the call.
fn looks(world: &World, failed: bool, answer: &str) {
    let agent = world.assistant.engine.agent;
    *world.mail.broken.lock().expect("broken") = failed.then(|| "401 Unauthorized".to_owned());
    std::fs::write(world.bin.join("looked.jsonl"), turn_with_a_call(agent, failed, answer)).expect("written");
    let ask = match agent {
        Agent::Claude => json!({"type": "control_request", "request_id": "ask-1", "request": {
            "subtype": "can_use_tool", "tool_name": "mcp__mail__list_messages", "tool_use_id": "toolu_1",
            "mcp_server": {"name": "mail", "source": "user"}, "input": {}}}),
        Agent::Antigravity => json!({"jsonrpc": "2.0", "id": 900, "method": "session/request_permission", "params": {
            "options": [{"kind": "allow_once", "optionId": "allow"}, {"kind": "reject_once", "optionId": "deny"}],
            "toolCall": {"name": "call_mcp_tool", "toolCallId": "call-1", "rawInput":
                {"ServerName": "mail", "ToolName": "list_messages", "Arguments": {}}}}}),
        Agent::Codex => {
            return turns_run(world, "while [ ! -e called ]; do sleep 0.05; done; rm called; cat looked.jsonl");
        }
    };
    std::fs::write(world.bin.join("asks.jsonl"), ask.to_string() + "\n").expect("written");
    turns_run(world, "cat looked.jsonl");
}

/// Runs `work`, with Codex's call to Mail made from its turn meanwhile.
fn meanwhile(world: &World, work: impl FnOnce() + Send) {
    std::thread::scope(|scope| {
        let working = scope.spawn(work);
        if world.assistant.engine.agent == Agent::Codex {
            let run = loop {
                let run = world
                    .service
                    .runs
                    .lock()
                    .expect("runs")
                    .iter()
                    .find(|(_, run)| run.kind == RunKind::Task)
                    .map(|(run, _)| run.clone());
                match run {
                    Some(run) => break run,
                    None if working.is_finished() => return,
                    None => std::thread::sleep(std::time::Duration::from_millis(10)),
                }
            };
            let call = json!({"name": "mail__list_messages", "arguments": {}});
            world.service.tool_call(&world.assistant.id, &run, "tools/call", &call, 10);
            std::fs::write(world.bin.join("called"), "").expect("written");
        }
    });
}

#[test]
fn a_job_that_couldnt_look_says_so_once_and_when_it_works_again_on_every_agent() {
    for agent in Agent::ALL {
        let world = with_a_job(agent, "what's late, only if something is");
        let name = agent.name();
        let said = texts(&world).len();
        // Signed out: no model is asked what it can't know.
        *world.mail.state.lock().expect("state") = Some(State::SignIn);
        tick(&world, &at(9, 0));
        let (from, words) = last(&world);
        assert_eq!((from, texts(&world).len(), runs(&world).len()), (From::Akyba, said + 1, 0), "{name}");
        assert!(
            words.starts_with("\"what's late, only if something is\" didn't work: Mail isn't signed in. Sign in"),
            "{words}"
        );
        tick(&world, &at(10, 0));
        assert_eq!(texts(&world).len(), said + 1, "{name}: once, not at every run");
        assert!(came(&world, "j1").iter().all(|words| words.starts_with("Didn't work: Mail")), "{name}");
        // Signed in, but it refuses: "nothing" isn't what it saw.
        *world.mail.state.lock().expect("state") = None;
        looks(&world, true, "NOTHING: nothing is late");
        meanwhile(&world, || tick(&world, &at(11, 0)));
        assert_eq!(came(&world, "j1")[0], "Didn't work: 401 Unauthorized", "{name}");
        assert_eq!(texts(&world).len(), said + 1, "{name}: the person knows already");
        looks(&world, false, "FAILED: Mail refused the search");
        meanwhile(&world, || tick(&world, &at(12, 0)));
        assert_eq!(came(&world, "j1")[0], "Didn't work: Mail refused the search", "{name}");
        // It works again, and there's nothing to tell.
        looks(&world, false, "NOTHING: nothing is late");
        meanwhile(&world, || tick(&world, &at(13, 0)));
        assert_eq!(came(&world, "j1")[0], "Nothing to say: nothing is late", "{name}");
        assert_eq!(last(&world).1, "\"what's late, only if something is\" works again.", "{name}");
        meanwhile(&world, || tick(&world, &at(14, 0)));
        assert_eq!(texts(&world).len(), said + 2, "{name}: and once");
    }
}

#[test]
fn an_agent_at_its_plans_limit_answers_nothing_and_the_person_is_told_on_every_agent() {
    for agent in Agent::ALL {
        let world = with_a_job(agent, "what's late");
        let name = agent.name();
        let refused = match agent {
            Agent::Claude => {
                json!({"type": "result", "subtype": "success", "is_error": true, "result": "Limit reached."})
                    .to_string()
            }
            Agent::Codex => json!({"type": "turn.failed", "error": {"message": "Limit reached."}}).to_string(),
            Agent::Antigravity => turn_with_a_call(agent, false, "\n⚠ Limit reached.\n"),
        };
        std::fs::write(world.bin.join("refused.jsonl"), refused + "\n").expect("written");
        turns_run(&world, "cat refused.jsonl");
        tick(&world, &at(9, 0));
        assert!(came(&world, "j1")[0].starts_with("Didn't work: Limit reached"), "{name}: {:?}", came(&world, "j1"));
        let (from, words) = last(&world);
        assert_eq!(from, From::Akyba, "{name}: {words}");
        assert!(words.starts_with("\"what's late\" didn't work: Limit reached."), "{name}: {words}");

        let asked = world.service.say(&world.assistant.id, "Anything late?", None, 2000).expect("said");
        world.service.answer(&world.assistant.id, &asked, 2000);
        let (from, words) = last(&world);
        assert_eq!(from, From::Akyba, "{name}: {words}");
        assert!(words.starts_with(&format!("{name} couldn't answer: Limit reached")), "{words}");
    }
}

#[test]
fn a_job_is_tried_at_once_with_its_answer_and_its_times_stay_on_every_agent() {
    for agent in Agent::ALL {
        let world = with_a_job(agent, "what's late, only if something is");
        let (id, name) = (world.assistant.id.clone(), agent.name());
        let (before, now) = (world.service.jobs(&id), at(8, 30).timestamp());
        let clock = || std::fs::read_to_string(world.service.home(&id).clock()).expect("a clock");
        let was = clock();
        world.service.try_job(&id, "j1", now).expect("tried");
        assert!(last(&world).1.contains("ABC-123"), "{name}: {:?}", last(&world));
        assert_eq!((world.service.jobs(&id), clock()), (before, was), "{name}: its times stay");
        assert_eq!(came(&world, "j1").len(), 1, "{name}");
        // Nothing to say is said: they asked.
        looks(&world, false, "NOTHING: nothing is late");
        meanwhile(&world, || world.service.try_job(&id, "j1", now).expect("tried"));
        let nothing = "Tried \"what's late, only if something is\". Nothing to say: nothing is late.";
        assert_eq!(last(&world), (From::Akyba, nothing.to_owned()), "{name}");
        // So is each failure.
        *world.mail.state.lock().expect("state") = Some(State::SignIn);
        for _ in 0..2 {
            let said = texts(&world).len();
            world.service.try_job(&id, "j1", now).expect("tried");
            assert_eq!(texts(&world).len(), said + 1, "{name}");
            assert!(last(&world).1.contains("Mail isn't signed in"), "{name}: {:?}", last(&world));
        }
        // One whose server is off asks for it.
        *world.mail.state.lock().expect("state") = None;
        world.service.give(&id, "mail", false).expect("off");
        assert_eq!(world.service.try_job(&id, "j1", now), Err("It waits until Mail is on.".to_owned()), "{name}");
        let card = world.service.thread(&id, None, 1).0.remove(0).card;
        assert!(matches!(card, Some(Card::Connect { .. })), "{name}: {card:?}");
    }
}

#[test]
fn what_it_watches_is_looked_at_when_tried_and_told_of_once_when_that_stays_broken() {
    let world = with_a_job(Agent::Codex, "my mail");
    let id = world.assistant.id.clone();
    let asked = world.service.say(&id, "Tell me when mail comes.", None, 1000).expect("said");
    let run = running(&world, Some(&asked));
    let watch = json!({"what": "tell me when mail comes", "needs": "Mail", "quote": "tell me when mail comes",
        "watch": {"tool": "list_messages", "arguments": {}}, "watching": "Mail: new mail"});
    let (words, refused) = own(&world, &run, "set_job", &watch, 1000);
    assert!(!refused, "{words}");
    let job =
        world.service.jobs(&id).into_iter().find(|job| matches!(job.when, When::Comes(Some(_)))).expect("it watches");
    *world.mail.mails.lock().expect("mails") = vec![json!({"id": "m1", "subject": "Lunch"})];
    world.service.try_job(&id, &job.id, 2000).expect("tried");
    assert!(last(&world).1.starts_with("Looked in ") && last(&world).1.contains("Lunch"), "{:?}", last(&world));
    assert!(runs(&world).is_empty(), "no model");

    let said = texts(&world).len();
    *world.mail.broken.lock().expect("broken") = Some("502".into());
    let minute = |hour, minute| world.service.watch_at(&id, &at(hour, minute));
    minute(9, 0);
    minute(9, 10);
    assert_eq!(texts(&world).len(), said, "a look or two that fail may pass");
    assert!(came(&world, &job.id)[0].starts_with("Didn't work: 502"), "but it's no \"nothing new\"");
    minute(9, 20);
    minute(9, 30);
    assert_eq!(texts(&world).len(), said + 1, "then it's said, once");
    *world.mail.broken.lock().expect("broken") = None;
    minute(9, 40);
    assert_eq!(last(&world).1, "\"tell me when mail comes\" works again.");
}

#[test]
fn a_turn_shows_what_it_does_and_stops_when_asked_on_every_agent() {
    for agent in Agent::ALL {
        let world = with_a_job(agent, "my mail");
        let (id, name) = (world.assistant.id.clone(), agent.name());
        let doing = || world.service.rows(10).remove(0).doing;
        assert!(doing().is_none() && !world.service.stop(&id), "{name}: nothing runs");
        ask(&world, "Hello.", 15);
        looks(&world, false, "Never said.");
        // The call was let through and hasn't come back.
        let hangs = if agent == Agent::Codex { "touch began; sleep 60" } else { "sleep 60; cat looked.jsonl" };
        turns_run(&world, hangs);
        let sessions = Home::of(&world.service.setup.root, &id).load_sessions();
        let asked = world.service.say(&id, "What's new?", None, 20).expect("said");
        let started = Instant::now();
        std::thread::scope(|scope| {
            let answering = scope.spawn(|| world.service.answer(&id, &asked, 20));
            let until = |words: &str| {
                while doing().as_deref() != Some(words) {
                    assert!(started.elapsed().as_secs() < 20 && !answering.is_finished(), "{name}: {:?}", doing());
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            };
            until("Thinking…");
            if agent == Agent::Codex {
                while !world.bin.join("began").exists() {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                let run = world
                    .service
                    .runs
                    .lock()
                    .expect("runs")
                    .iter()
                    .find(|(_, run)| run.said.as_ref().is_some_and(|said| said.message == asked.id))
                    .map(|(run, _)| run.clone());
                let context = world.service.runs.lock().expect("runs")[&run.expect("a run")].clone();
                let route = Route::Allow { server: "mail".into(), tool: "list_messages".into(), arguments: json!({}) };
                let servers = world.service.look(&world.assistant, Look::Known).expect("servers");
                world.service.shows(&context.assistant, &route, &servers, &world.service.may(&id).leaves());
            }
            until("Looking in Mail…");
            assert!(world.service.stop(&id), "{name}");
            assert_eq!(doing().as_deref(), Some("Stopping…"), "{name}");
        });
        assert!(started.elapsed().as_secs() < 20, "{name}: at once");
        assert_eq!(last(&world), (From::Akyba, "Stopped.".to_owned()), "{name}");
        assert!(doing().is_none(), "{name}");
        let after = Home::of(&world.service.setup.root, &id).load_sessions();
        assert_eq!(after.failures, sessions.failures, "{name}: its conversation isn't held against it");
    }
}
