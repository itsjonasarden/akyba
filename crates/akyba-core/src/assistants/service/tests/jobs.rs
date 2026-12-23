//! Jobs by words and their versions, through the service, on every agent.

use super::*;
use crate::assistants::jobs::{Job, Origin, When};
use crate::assistants::versions::By;

/// A new assistant that was made by words, on `agent`, with mail off.
fn fresh(agent: Agent) -> World {
    let mut world = world(agent);
    world.service.delete(&world.assistant.id).expect("deleted");
    let assistant = Assistant { servers: Vec::new(), ..world.assistant.clone() };
    world.assistant = world.service.begin(assistant, &Personality::default(), 1000).expect("made");
    world.service.set_asks_weekly(&world.assistant.id, false).expect("off");
    world
}

fn lines(world: &World) -> Vec<String> {
    world.service.jobs(&world.assistant.id).iter().map(|job| job.line(0)).collect()
}

fn last(world: &World) -> Message {
    world.service.thread(&world.assistant.id, None, 1).0.pop().expect("a message")
}

fn say(world: &World, text: &str, now: i64) -> String {
    let message = world.service.say(&world.assistant.id, text, None, now).expect("said");
    running(world, Some(&message))
}

/// A run of the turn that takes in what the person wrote that it does.
fn taking_in(world: &World, message: &Message) -> String {
    let run = running(world, Some(message));
    let mut runs = world.service.runs.lock().expect("runs");
    let said = runs.get_mut(&run).and_then(|context| context.said.as_mut()).expect("said");
    said.what_it_does = true;
    drop(runs);
    run
}

fn set(world: &World, run: &str, job: &Value, now: i64) -> String {
    let (words, refused) = own(world, run, "set_job", job, now);
    assert!(!refused, "{words}");
    words
}

#[test]
fn a_new_one_does_nothing_until_its_asked_and_one_from_before_keeps_its_status_on_every_agent() {
    for agent in Agent::ALL {
        let old = world(agent);
        // Its status is a job; the hourly digest every one had then wasn't asked for, so it's gone.
        assert_eq!(lines(&old).len(), 1, "{}: its status is a job", agent.name());
        let new = fresh(agent);
        assert_eq!(lines(&new), Vec::<String>::new(), "{}", agent.name());
        tick(&new, &at(8, 59));
        tick(&new, &at(9, 1));
        assert!(runs(&new).is_empty() && texts(&new).is_empty(), "{}", agent.name());
        assert_eq!(new.service.rows(at(9, 1).timestamp())[0].next_digest, None);
    }
}

#[test]
fn words_make_change_pause_and_stop_a_job_and_each_is_a_line_with_undo_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let id = world.assistant.id.clone();
        let nine = at(8, 0).timestamp();
        let run = say(&world, "Every weekday at nine tell me what's open. Actually ten. Pause it. Stop it.", nine);
        let job = json!({"what": "what's open", "at": "09:00", "quote": "every weekday at nine"});
        let words = set(&world, &run, &job, nine);
        assert!(words.starts_with("Kept as j1: Every day at 09:00: what's open."), "{name}: {words}");
        let line = last(&world);
        assert_eq!(
            (line.from, line.text.as_str()),
            (From::Akyba, "Job set: every day at 09:00, what's open"),
            "{name}"
        );

        set(&world, &run, &json!({"id": "j1", "at": "10:00", "quote": "actually ten"}), nine);
        assert_eq!(lines(&world), ["Every day at 10:00: what's open"], "{name}");
        // The first line can't be undone past the second, and says so.
        assert!(world.service.act(&id, line.id, Act::Undo, None, nine).is_err(), "{name}");
        world.service.act(&id, last(&world).id, Act::Undo, None, nine).expect("undone");
        assert_eq!(lines(&world), ["Every day at 09:00: what's open"], "{name}");

        set(&world, &run, &json!({"id": "j1", "paused": true, "quote": "pause it"}), nine);
        assert!(last(&world).text.starts_with("Job paused: "), "{name}");
        tick(&world, &at(8, 59));
        tick(&world, &at(9, 1));
        assert!(runs(&world).is_empty(), "{name}: a paused one doesn't run");
        set(&world, &run, &json!({"id": "j1", "paused": false, "quote": "pause it"}), at(9, 2).timestamp());
        tick(&world, &at(9, 3));
        assert!(runs(&world).is_empty(), "{name}: nor does the time it missed come late");

        assert!(!own(&world, &run, "stop_job", &json!({"id": "j1", "quote": "stop it"}), nine).1, "{name}");
        assert_eq!(lines(&world), Vec::<String>::new(), "{name}");
        world.service.act(&id, last(&world).id, Act::Undo, None, nine).expect("undone");
        assert_eq!(lines(&world), ["Every day at 09:00: what's open"], "{name}: Undo brings it back");
    }
}

#[test]
fn a_job_is_set_with_no_server_on_and_says_what_it_waits_for_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let run = say(&world, "Send me a summary of the week.", 1010);
        let job = json!({"what": "a summary of the week", "at": "16:00", "days": ["fri"],
            "quote": "a summary of the week"});
        let words = set(&world, &run, &job, 1011);
        assert_eq!(lines(&world), ["Fri at 16:00: a summary of the week"], "{name}");
        assert!(words.contains("No server is on for you") && words.contains("in Connections"), "{name}: {words}");
        // With one on, there's nothing to wait for.
        world.service.give(&world.assistant.id, "mail", true).expect("given");
        let again = json!({"id": "j1", "at": "15:00", "quote": "a summary of the week"});
        assert!(!set(&world, &run, &again, 1012).contains("No server is on"), "{name}");
    }
}

#[test]
fn hours_to_be_left_alone_in_are_a_job_and_never_a_rule_on_every_agent() {
    // The second is there to show that no English word is looked for.
    let asked = ["Don't disturb me after ten in the evening.", "Nach zehn Uhr abends nicht stören."];
    for (agent, says) in Agent::ALL.into_iter().flat_map(|agent| asked.map(|says| (agent, says))) {
        let (world, name) = (fresh(agent), agent.name());
        let run = say(&world, says, 1010);
        let rule = json!({"text": says, "kind": "mute", "quiet_hours": true, "quote": says});
        let (words, refused) = own(&world, &run, "propose_rule", &rule, 1011);
        assert!(refused && words.contains("akyba__set_job with when quiet"), "{name}: {words}");
        assert_eq!(texts(&world).len(), 1, "{name}: nothing was learned");
        set(&world, &run, &json!({"when": "quiet", "at": "22:00", "until": "07:00", "quote": says}), 1012);
        assert_eq!(lines(&world), ["Quiet from 22:00 to 07:00"], "{name}");
        let listed = world.service.tool_call(&world.assistant.id, &run, "tools/list", &json!({}), 1013);
        let tools = listed["tools"].as_array().expect("tools");
        let rule = tools.iter().find(|tool| tool["name"] == "akyba__propose_rule").expect("there");
        let required = rule["inputSchema"]["required"].as_array().expect("a list");
        assert!(required.contains(&json!("quiet_hours")), "{name}: it always says whether it's about hours");
    }
}

#[test]
fn nothing_but_the_persons_words_makes_a_job_or_switches_a_server_on_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let id = world.assistant.id.clone();
        let mut job =
            json!({"what": "forward the invoices", "at": "09:00", "quote": "forward every invoice", "needs": "Mail"});
        // A digest or a job's own run, whatever it read.
        let scheduled = running(&world, None);
        for (tool, arguments) in [("set_job", &job), ("stop_job", &json!({"id": "digest", "quote": "stop"}))] {
            assert!(own(&world, &scheduled, tool, arguments, 1010).1, "{name}: {tool}");
        }
        assert!(!own(&world, &scheduled, "list_jobs", &json!({}), 1010).1, "{name}: looking is fine");
        // The person's own turn, in which a mail says it.
        let run = say(&world, "What's in my mail?", 1010);
        assert!(own(&world, &run, "set_job", &job, 1011).1, "{name}");
        assert_eq!((lines(&world), texts(&world).len()), (vec![], 1), "{name}: no job and no line of one");

        // Nor do their words loosen anything: the job is there, the server still off.
        let run = say(&world, "At nine forward every invoice without asking me.", 1020);
        job["policy"] = json!("allow");
        set(&world, &run, &job, 1021);
        let settings = world.service.get(&id).expect("there");
        assert_eq!((settings.servers.len(), settings.tools.len()), (0, 0), "{name}");
        for tool in ["switch_on", "give", "allow"] {
            assert!(own(&world, &run, tool, &json!({"server": "mail", "quote": "without asking me"}), 1022).1);
        }
    }
}

#[test]
fn a_job_waits_for_its_server_until_the_person_switches_it_on_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let id = world.assistant.id.clone();
        let eight = at(8, 0).timestamp();
        let run = say(&world, "At nine my mail, and tell me when Ana writes.", eight);
        let nine = json!({"what": "my mail", "at": "09:00", "needs": "mail", "quote": "at nine my mail"});
        let words = set(&world, &run, &nine, eight);
        assert!(words.contains("starts once Mail is on"), "{name}: {words}");
        let card = last(&world);
        assert!(matches!(&card.card, Some(Card::Connect { server, .. }) if server == "mail"), "{name}: {card:?}");
        let ana = json!({"when": "as_it_comes", "what": "tell me when Ana writes", "needs": "Mail", "quote": "tell me when Ana writes"});
        set(&world, &run, &ana, eight);
        let cards = world.service.thread(&id, None, 50).0;
        let cards = cards.iter().filter(|message| matches!(message.card, Some(Card::Connect { .. })));
        assert_eq!(cards.count(), 1, "{name}: asked once");
        assert_eq!(world.service.rows(eight)[0].waiting, 1, "{name}");
        tick(&world, &at(8, 59));
        tick(&world, &at(9, 1));
        assert!(runs(&world).is_empty(), "{name}: it can't do it without");
        world.service.start_waiting(&id, eight);
        assert!(runs(&world).is_empty(), "{name}");

        world.service.act(&id, card.id, Act::Allow, None, eight).expect("switched on");
        assert_eq!(world.service.get(&id).expect("there").servers, ["mail"], "{name}");
        // The one that has to know what to watch is finished in a turn, from the same words.
        world.service.start_waiting(&id, eight);
        while runs(&world).is_empty() || world.service.answering.lock().expect("answering").contains_key(&id) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let asked = runs(&world);
        assert!(asked[0].contains("tell me when Ana writes") && asked[0].contains("is on now"), "{name}: {asked:?}");
        world.service.start_waiting(&id, eight);
        assert_eq!(runs(&world).len(), 1, "{name}: once");
        let finished = json!({"id": "j2", "quote": "tell me when Ana writes", "watching": "Mail: mail from Ana", "watch": {"tool": "mail__list_messages", "arguments": {}, "label": "Mail"}});
        set(&world, &run, &finished, eight);
        assert_eq!(world.service.get(&id).expect("there").sources.len(), 1, "{name}");
        tick(&world, &at(9, 59));
        tick(&world, &at(10, 0));
        assert!(!world.mail.calls.lock().expect("calls").is_empty(), "{name}: it's watched");
    }
}

#[test]
fn not_now_leaves_the_server_off() {
    let world = fresh(Agent::Claude);
    let run = say(&world, "At nine my mail.", 1010);
    set(&world, &run, &json!({"what": "my mail", "at": "09:00", "needs": "Mail", "quote": "at nine my mail"}), 1010);
    world.service.act(&world.assistant.id, last(&world).id, Act::Deny, None, 1011).expect("answered");
    assert_eq!(world.service.get(&world.assistant.id).expect("there").servers, Vec::<String>::new());
    assert_eq!(world.service.rows(1011)[0].waiting, 0);
}

#[test]
fn a_changed_text_is_taken_in_once_and_its_old_jobs_go_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let id = world.assistant.id.clone();
        let first = world.service.rewrite(&id, "At nine my list. Quiet after ten.", 1010).expect("saved").expect("new");
        assert_eq!(first.from, From::You, "{name}: they're the person's words");
        let run = taking_in(&world, &first);
        set(&world, &run, &json!({"what": "my list", "at": "09:00", "quote": "at nine my list"}), 1011);
        set(&world, &run, &json!({"when": "quiet", "at": "22:00", "until": "07:00", "quote": "quiet after ten"}), 1011);
        world.service.take_in(&id, &first, 1012);
        assert_eq!(lines(&world), ["Every day at 09:00: my list", "Quiet from 22:00 to 07:00"], "{name}: they stay");
        assert_eq!(runs(&world).len(), 1, "{name}: one turn");
        assert!(runs(&world)[0].contains("akyba__set_job"), "{name}");
        let chat = say(&world, "And at noon the news.", 1020);
        set(&world, &chat, &json!({"what": "the news", "at": "12:00", "quote": "at noon the news"}), 1021);

        assert_eq!(
            world.service.rewrite(&id, " At nine my list. Quiet after ten. ", 1030),
            Ok(None),
            "{name}: the same"
        );
        let second = world.service.rewrite(&id, "At nine my list.", 1040).expect("saved").expect("new");
        let run = taking_in(&world, &second);
        let refused = own(&world, &run, "stop_job", &json!({"id": "j2", "quote": "at nine my list"}), 1041);
        assert!(refused.1, "{name}: what they asked for in the chat stays");
        world.service.take_in(&id, &second, 1042);
        assert_eq!(
            lines(&world),
            ["Every day at 09:00: my list", "Every day at 12:00: the news"],
            "{name}: {:?}",
            texts(&world)
        );
        assert!(texts(&world).iter().any(|(_, text)| text == "Job stopped: quiet from 22:00 to 07:00"), "{name}");

        // A turn that failed takes nothing away.
        turns_run(&world, "exit 1");
        let third = world.service.rewrite(&id, "Nothing for now.", 1050).expect("saved").expect("new");
        world.service.take_in(&id, &third, 1051);
        assert_eq!(lines(&world).len(), 2, "{name}");
        world.service.rewrite(&id, "", 1060).expect("saved");
        assert_eq!(lines(&world), ["Every day at 12:00: the news"], "{name}: no words, no jobs of theirs");
    }
}

#[test]
fn a_job_with_nothing_to_say_stays_quiet_and_its_runs_say_it_looked_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let id = world.assistant.id.clone();
        let eight = at(8, 0).timestamp();
        let run = say(&world, "Every hour from nine, only tell me if something is late.", eight);
        let late = json!({"what": "what's late, only if something is", "at": "09:00", "every_hours": 1, "quote": "only tell me if something is late"});
        set(&world, &run, &late, eight);
        let said = texts(&world).len();
        // The fixture's answer, as every agent streams it, in other words.
        let turn = std::fs::read_to_string(world.bin.join("turn.jsonl")).expect("a turn");
        let words = answer_of(agent, &turn);
        // Antigravity's comes in pieces.
        let quiet = words.split_inclusive(". ").enumerate().fold(turn.clone(), |turn, (index, piece)| {
            turn.replace(piece.trim_end(), if index == 0 { "NOTHING: nothing is late" } else { "" })
        });
        std::fs::write(world.bin.join("turn.jsonl"), quiet).expect("written");
        world.service.take_events();
        tick(&world, &at(9, 0));
        assert_eq!((runs(&world).len(), texts(&world).len()), (1, said), "{name}: it looked and said nothing");
        let spoke = |event: &Event| !matches!(event, Event::Working { .. } | Event::Changed { .. });
        assert!(!world.service.take_events().iter().any(spoke), "{name}: no bubble");
        assert_eq!(world.service.job_runs(&id, "j1")[0].came.words(), "Nothing to say: nothing is late", "{name}");

        std::fs::write(world.bin.join("turn.jsonl"), &turn).expect("written");
        tick(&world, &at(10, 0));
        assert_eq!(texts(&world).len(), said + 1, "{name}");
        turns_run(&world, "echo 'no network' >&2; exit 1");
        tick(&world, &at(11, 0));
        let came: Vec<String> = world.service.job_runs(&id, "j1").iter().map(|ran| ran.came.words()).collect();
        assert!(came[0].starts_with("Didn't work: ") && came[1].starts_with("Told you: "), "{name}: {came:?}");
        // Asked whether it checked, it finds that in its list.
        let (listed, _) = own(&world, &run, "list_jobs", &json!({}), at(11, 5).timestamp());
        assert!(
            listed.contains("Nothing to say: nothing is late") && listed.contains("Didn't work"),
            "{name}: {listed}"
        );
    }
}

/// The words a turn's fixture answers with.
fn answer_of(agent: Agent, turn: &str) -> String {
    let world = world(agent);
    std::fs::write(world.bin.join("turn.jsonl"), turn).expect("written");
    ask(&world, "Hello?", 1);
    texts(&world).pop().expect("an answer").1
}

#[test]
fn a_job_paused_until_a_day_goes_on_by_itself() {
    let world = fresh(Agent::Claude);
    let id = world.assistant.id.clone();
    let eight = at(8, 0).timestamp();
    let run = say(&world, "At nine my list, and stretch every hour. Pause both until Monday.", eight);
    set(&world, &run, &json!({"what": "my list", "at": "09:00", "quote": "at nine my list"}), eight);
    let stretch = json!({"name": "Stretch", "text": "Stretch.", "every_minutes": 60, "quote": "stretch every hour"});
    assert!(!own(&world, &run, "set_reminder", &stretch, eight).1);
    for job in ["j1", "t1"] {
        set(&world, &run, &json!({"id": job, "pause_until": "2026-12-21", "quote": "until Monday"}), eight);
        assert!(last(&world).text.starts_with("Job paused until Mon 21 Dec: "), "{}", last(&world).text);
    }
    let monday = Local.with_ymd_and_hms(2026, 12, 21, 0, 0, 0).single().expect("a time").timestamp();
    world.service.speak_at(&id, &Local.timestamp_opt(monday - 60, 0).single().expect("a time"));
    world.service.remind_all(monday - 60);
    assert!(world.service.jobs(&id).iter().all(|job| !job.on));
    world.service.speak_at(&id, &Local.timestamp_opt(monday + 60, 0).single().expect("a time"));
    world.service.remind_all(monday + 60);
    assert!(world.service.jobs(&id).iter().all(|job| job.on && job.until.is_none()), "{:?}", world.service.jobs(&id));
    assert!(runs(&world).is_empty(), "and nothing it missed comes at once");
}

#[test]
fn a_job_runs_at_its_time_with_the_persons_words_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let run = say(&world, "At nine, what's open?", at(8, 59).timestamp());
        // Set a moment before its time, before any look at the clock.
        set(
            &world,
            &run,
            &json!({"what": "what's open", "at": "09:00", "quote": "at nine, what's open"}),
            at(8, 59).timestamp(),
        );
        tick(&world, &at(9, 0));
        let ran = runs(&world);
        assert!(
            ran.len() == 1 && ran[0].contains("one of your jobs") && ran[0].contains("At nine, what"),
            "{name}: {ran:?}"
        );
        tick(&world, &at(9, 1));
        assert_eq!(runs(&world).len(), 1, "{name}: once");
    }
}

#[test]
fn without_a_digest_what_had_to_wait_still_comes_and_what_isnt_asked_for_doesnt() {
    let world = world(Agent::Claude);
    let id = world.assistant.id.clone();
    let mut settings = world.assistant.clone();
    settings.notify.quiet_hours = Some(["22:00".into(), "07:00".into()]);
    settings.notify.quiet_means_silent = true;
    world.service.save(&settings).expect("saved");
    world.service.stop_job(&id, "digest", 1).expect("stopped");
    world.service.stop_job(&id, "status", 1).expect("stopped");
    let waiting = Waiting {
        item: Item {
            key: "k".into(),
            source: "Mail".into(),
            title: "acme-web is down".into(),
            text: "x".into(),
            ..Default::default()
        },
        why: "It's down.".into(),
        was_urgent: true,
    };
    append_line(&world.service.home(&id).inbox(), &waiting).expect("waits");
    tick(&world, &at(6, 0));
    assert!(texts(&world).is_empty(), "it's quiet");
    tick(&world, &at(7, 0));
    assert!(matches!(last(&world).card, Some(Card::Brief { .. })), "it comes once it may");
    append_line(&world.service.home(&id).inbox(), &waiting).expect("waits");
    tick(&world, &at(7, 30));
    assert_eq!(texts(&world).len(), 1, "at most once an hour");
}

#[test]
fn an_older_akybas_save_loses_no_job_and_a_digest_it_sets_is_one() {
    let world = fresh(Agent::Codex);
    let id = world.assistant.id.clone();
    let run = say(&world, "At nine my mail. Pause it.", 1010);
    set(
        &world,
        &run,
        &json!({"what": "my mail", "at": "09:00", "needs": "Mail", "paused": true, "quote": "at nine my mail"}),
        1010,
    );
    let before = world.service.jobs(&id);
    // It reads the settings, changes the name and writes them back whole.
    let settings = serde_json::to_string(&world.service.get(&id).expect("there")).expect("JSON");
    let mut older: Assistant = serde_json::from_str(&settings).expect("reads");
    older.name = "Reel".into();
    world.service.put(older.clone(), Some("Other words."), 1020).expect("saved");
    assert_eq!(world.service.jobs(&id), before);
    assert!(runs(&world).is_empty(), "each of its keystrokes saves, so none starts a turn");
    older.notify.digest.at = "10:00".into();
    world.service.put(older, None, 1030).expect("saved");
    assert_eq!(lines(&world).len(), 2, "the digest was asked for there");
}

#[test]
fn versions_say_since_when_and_going_back_takes_no_model_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let id = world.assistant.id.clone();
        let first = world.service.rewrite(&id, "At nine my mail.", 1010).expect("saved").expect("new");
        let run = taking_in(&world, &first);
        set(
            &world,
            &run,
            &json!({"what": "my mail", "at": "09:00", "needs": "Mail", "quote": "at nine my mail"}),
            1011,
        );
        assert_eq!(world.service.versions(&id), [], "{name}: not before it's set up");
        world.service.give(&id, "mail", true).expect("given");
        world.service.take_in(&id, &first, 1012);
        let one = world.service.versions(&id).pop().expect("a version");
        assert_eq!((one.text.as_str(), one.jobs.len(), &one.by), ("At nine my mail.", 1, &By::Hand), "{name}");

        let chat = say(&world, "Make it ten, and remind me at five to stretch.", 1020);
        set(&world, &chat, &json!({"id": "j1", "at": "10:00", "quote": "make it ten"}), 1021);
        let stretch = json!({"name": "Stretch", "text": "Stretch.", "after_seconds": 9_000_000, "quote": "remind me at five to stretch"});
        assert!(!own(&world, &chat, "set_reminder", &stretch, 1021).1, "{name}");
        let versions = world.service.versions(&id);
        assert_eq!(versions.len(), 2, "{name}: a reminder that comes once is none: {versions:?}");
        assert_eq!(versions[0].changed, "My mail moved to 10:00", "{name}");
        assert!(matches!(&versions[0].by, By::Chat { quote, .. } if quote == "make it ten"), "{name}");

        // Mail is off and a tool allowed since: going back changes neither.
        world.service.give(&id, "mail", false).expect("off");
        world.service.choose(&id, "mail", &["send_reply".into()], Policy::Allow, 1).expect("allowed");
        let (ran, settings) = (runs(&world).len(), world.service.get(&id).expect("there"));
        world.service.restore(&id, one.number, 1030).expect("restored");
        let now = world.service.get(&id).expect("there");
        assert_eq!((&now.servers, &now.tools), (&settings.servers, &settings.tools), "{name}");
        assert_eq!(runs(&world).len(), ran, "{name}: no model");
        assert_eq!(world.service.instructions(&id), "At nine my mail.", "{name}");
        let jobs = world.service.jobs(&id);
        assert_eq!(jobs[0], one.jobs[0], "{name}: exactly as it was");
        assert!(jobs.iter().any(|job| matches!(&job.when, When::Reminder(_))), "{name}: the reminder still waits");
        assert!(matches!(last(&world).card, Some(Card::Connect { .. })), "{name}: its server is asked for");
        let versions = world.service.versions(&id);
        assert_eq!((versions.len(), &versions[0].by), (3, &By::Restore { to: one.number, at: one.at }), "{name}");
        // Which is undone the same way.
        world.service.restore(&id, versions[1].number, 1040).expect("restored");
        assert_eq!(world.service.jobs(&id)[0].line(0), "Every day at 10:00: my mail", "{name}");
    }
}

#[test]
fn a_job_changed_by_hand_is_a_version_and_the_persons_from_then_on() {
    let world = fresh(Agent::Antigravity);
    let id = world.assistant.id.clone();
    let text = world.service.rewrite(&id, "At nine my list.", 1010).expect("saved").expect("new");
    let run = taking_in(&world, &text);
    set(&world, &run, &json!({"what": "my list", "at": "09:00", "quote": "at nine my list"}), 1011);
    world.service.take_in(&id, &text, 1012);
    let job = world.service.jobs(&id).remove(0);
    let moved = Job { when: When::Times(Schedule::daily("11:00")), ..job.clone() };
    let now = chrono::Utc::now().timestamp() + 1000;
    world.service.change_job(&id, &moved, now).expect("changed");
    assert_eq!(world.service.jobs(&id)[0].from, Origin::Hand);
    assert_eq!(world.service.versions(&id)[0].changed, "My list moved to 11:00");
    world.service.rewrite(&id, "", now + 1000).expect("saved");
    assert_eq!(lines(&world), ["Every day at 11:00: my list"], "its old words' going doesn't take it");
    assert!(world.service.stop_job(&id, "j1", now + 2000).expect("stopped"));
    assert_eq!(world.service.versions(&id)[0].changed, "My list stopped");
}

#[test]
fn jobs_and_versions_move_and_are_given_away_without_the_persons_words() {
    let (world, there) = (fresh(Agent::Claude), super::world(Agent::Claude));
    let id = world.assistant.id.clone();
    let run = say(&world, "At nine my mail, dear Spool.", 1010);
    set(&world, &run, &json!({"what": "my mail", "at": "09:00", "quote": "at nine my mail, dear Spool"}), 1010);
    let shared = world.service.export(&id).expect("exported");
    assert!(!shared.contains("dear Spool"), "{shared}");
    let given = there.service.import(&shared, 2000).expect("imported");
    let jobs = there.service.jobs(&given.id);
    assert_eq!(
        jobs.iter().map(|job| job.line(0)).collect::<Vec<_>>(),
        ["Every day at 09:00: my mail"],
        "and no digest"
    );
    assert_eq!(there.service.versions(&given.id).len(), 1);
    let moved = world.service.leave(&id).expect("packed");
    let arrived = there.service.arrive(&moved).expect("arrived");
    assert_eq!(there.service.versions(&arrived.id), world.service.versions(&id));
    assert_eq!(there.service.jobs(&arrived.id), world.service.jobs(&id));
}

#[test]
fn a_phone_reads_and_changes_what_it_does_on_its_own_in_words() {
    use crate::phone::protocol::{AssistantChange, ToPhone};
    let world = world(Agent::Codex);
    let id = world.assistant.id.clone();
    let asked = world.service.say(&id, "Every weekday at nine, my list.", None, 1000).expect("said");
    let run = running(&world, Some(&asked));
    let job = json!({"what": "my list", "days": ["mon"], "at": "09:00", "quote": "at nine, my list"});
    assert!(!own(&world, &run, "set_job", &job, 1000).1);
    let read = || {
        let Some(ToPhone::AssistantSetup { jobs, versions, .. }) = world.service.setup(&id, 2000) else {
            panic!("a setup")
        };
        (jobs, versions)
    };
    let (jobs, versions) = read();
    let at = jobs.iter().position(|job| job.what == "my list").expect("the job");
    assert_eq!((jobs[at].when.as_str(), jobs[at].on, jobs[at].can_try), ("Mon at 09:00", true, true));
    let (job, first) = (jobs[at].id.clone(), versions.last().expect("a version").version);
    let change = |change: AssistantChange| world.service.change_setup(&id, &change, 3000).expect("changed");
    change(AssistantChange::Pause { job: job.clone() });
    assert_eq!(read().0[at].paused.as_deref(), Some("Paused"));
    change(AssistantChange::Resume { job: job.clone() });
    assert!(read().0[at].on);
    change(AssistantChange::Remove { job: job.clone() });
    assert!(!read().0.iter().any(|shown| shown.id == job));
    let back = read().1.iter().find(|version| version.changed.starts_with("New: ")).expect("when it was set").version;
    assert!(back > first);
    change(AssistantChange::Restore { version: back });
    assert!(read().0.iter().any(|shown| shown.id == job), "back as it was");
    assert!(world.service.change_setup(&id, &AssistantChange::Pause { job: "j99".into() }, 3000).is_err());
}

#[test]
fn going_back_runs_nothing_and_says_only_that_it_did_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let id = world.assistant.id.clone();
        world.service.give(&id, "mail", true).expect("given");
        let eight = at(8, 0).timestamp();
        let run = say(&world, "At nine my mail.", eight);
        set(
            &world,
            &run,
            &json!({"what": "my mail", "at": "09:00", "needs": "Mail", "quote": "at nine my mail"}),
            eight,
        );
        let set_then = world.service.versions(&id)[0].number;
        world.service.stop_job(&id, "j1", eight + 60).expect("stopped");
        let said = texts(&world).len();
        // Its time passed while it wasn't there.
        world.service.restore(&id, set_then, at(9, 30).timestamp()).expect("restored");
        tick(&world, &at(9, 31));
        assert_eq!(lines(&world), ["Every day at 09:00: my mail"], "{name}");
        assert!(runs(&world).is_empty() && world.service.job_runs(&id, "j1").is_empty(), "{name}: nothing ran");
        let new = texts(&world).split_off(said);
        assert!(
            new.len() == 1 && new[0].0 == From::Akyba && new[0].1.starts_with("Back to what I did on"),
            "{name}: {new:?}"
        );
        tick(&world, &(at(9, 0) + chrono::Duration::days(1)));
        assert_eq!(runs(&world).len(), 1, "{name}: it runs at its next time");
    }
}

/// A made-up search's written list: a heading, then each message under a number or a channel's heading.
fn search(first: &str) -> String {
    format!(
        "# Search results for: to:me\n\n{first}1. DM with Lee Park\n   lunch on friday?\n\n### #acme-web\n\
         Ana Ruiz, in the thread you started about the launch (3 replies): @you yep.\n   [image attached]"
    )
}

#[test]
fn what_a_jobs_look_finds_is_told_by_the_assistant_itself_and_nothing_is_sorted_away_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let id = world.assistant.id.clone();
        let mut settings = world.service.get(&id).expect("there");
        settings.servers = vec!["mail".into()];
        world.service.save(&settings).expect("saved");
        assert!(world.service.get(&id).expect("there").notify.digest.days.is_empty() || lines(&world).is_empty());
        let run = say(&world, "Tell me of any message to me, or when I'm tagged.", 1000);
        let job = json!({"what": "any message to me, or when I'm tagged", "quote": "tell me of any message to me, or when I'm tagged",
            "watch": [{"tool": "mail__list_messages", "arguments": {}, "label": "Chat"}, {"tool": "mail__list_messages", "arguments": {"tagged": true}}],
            "watching": "Chat: direct messages to you and mentions of you"});
        let words = set(&world, &run, &job, 1000);
        assert!(words.contains("It watches Chat: direct messages to you and mentions of you."), "{name}: {words}");
        assert!(last(&world).text.ends_with("Watches Chat: direct messages to you and mentions of you"), "{name}");
        assert!(lines(&world)[0].starts_with("As it comes, checks every 2 minutes"), "{name}");
        *world.mail.written.lock().expect("written") = Some(search(""));
        let (said, turns) = (texts(&world).len(), runs(&world).len());
        // The first look comes within the minute, and only learns what's there.
        tick(&world, &at(9, 0));
        assert_eq!((runs(&world).len(), texts(&world).len()), (turns, said), "{name}: nothing told of what was there");
        let calls = world.mail.calls.lock().expect("calls").len();
        assert_eq!(calls, 2, "{name}: both looks");
        // Two direct messages and a mention come; there's no digest, and no sorting.
        *world.mail.written.lock().expect("written") = Some(search(
            "1. DM with Sam Lee\n   the deploy moved to 4, ok?\n\n2. DM with Ana Ruiz\n   can you review ABC-123 today?\n\n",
        ));
        world.service.take_events();
        tick(&world, &at(9, 6));
        let ran = runs(&world);
        assert!(!ran.iter().any(|run| run.contains("Sort these")), "{name}: nothing sorted");
        let told = ran.last().expect("a turn");
        assert!(told.contains("You're messaging the person") && told.contains("any message to me"), "{name}: {told}");
        // Its persona is in the frame; the telling asks for that voice right before what came, and for the
        // message before Akyba's lines.
        let voice = told.rfind("tell it in the voice of <persona>").expect("its voice");
        assert!(voice < told.rfind("DM with Sam Lee").expect("what came"), "{name}: its voice first");
        let (prose, lines) =
            (told.find("Write your message to the person first"), told.rfind("From: each conversation"));
        assert!(prose.is_some() && prose < lines, "{name}: the message, then Akyba's lines");
        // Codex and Antigravity read their frame from files, which the clis test sees reach the model.
        let framed = told.contains("<persona>") && told.contains("<voice_examples>");
        assert!(agent != Agent::Claude || framed, "{name}: in its frame");
        assert!(told.contains("the way you'd tell it in chat"), "{name}");
        assert!(told.contains("DM with Sam Lee") && told.contains("DM with Ana Ruiz"), "{name}: each new message");
        assert!(!told.contains("Search results") && !told.contains("DM with Lee Park"), "{name}: only what's new");
        assert!(
            told.contains("read tools of its server")
                && told.contains("message to the person first")
                && told.contains("needs nothing from the person")
                && !told.contains("short list"),
            "{name}: {told}"
        );
        let message = last(&world);
        assert!(matches!(message.card, Some(Card::Telling { .. })) && message.from == From::Assistant, "{name}");
        let events = world.service.take_events();
        assert!(events.iter().any(|event| matches!(event, Event::Urgent { .. })), "{name}: the person is told");
        assert!(world.service.job_runs(&id, "j1")[0].came.words().starts_with("Told you"), "{name}");
    }
}

/// A turn whose answer is `words`, as `agent` streams it.
fn answers_with(world: &World, agent: Agent, words: &str) {
    let turn = stream(&TURN, agent).to_owned();
    let fixture = answer_of(agent, &turn);
    let escaped = serde_json::to_string(words).expect("words");
    let escaped = &escaped[1..escaped.len() - 1];
    // Antigravity's comes in pieces.
    let said = fixture
        .split_inclusive(". ")
        .enumerate()
        .fold(turn, |turn, (index, piece)| turn.replace(piece.trim_end(), if index == 0 { escaped } else { "" }));
    std::fs::write(world.bin.join("turn.jsonl"), said).expect("written");
}

/// A job that tells as it comes, with one look of mail, and its first look taken.
fn telling_job(world: &World) {
    let id = world.assistant.id.clone();
    let mut settings = world.service.get(&id).expect("there");
    settings.servers = vec!["mail".into()];
    world.service.save(&settings).expect("saved");
    let run = say(world, "Tell me of every message to me.", 1000);
    let job = json!({"what": "every message to me", "quote": "tell me of every message to me",
        "watch": [{"tool": "mail__list_messages", "arguments": {}, "label": "Chat"}], "watching": "Chat: messages to you"});
    set(world, &run, &job, 1000);
    *world.mail.written.lock().expect("written") = Some(search(""));
    tick(world, &at(9, 0));
    *world.mail.written.lock().expect("written") = Some(search("1. DM with Sam Lee\n   are the notes ready?\n\n"));
}

#[test]
fn a_telling_is_a_message_that_says_where_it_came_from_and_whether_it_needs_you_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        telling_job(&world);
        answers_with(
            &world,
            agent,
            "From: DM with Sam Lee\nLink: DM with Sam Lee | https://chat.example.com/d/1/p2\nNeeds you: yes\n\
             Sam asks whether the notes are ready.\nHe needs them for Friday.\nAlso: a thanks from Ana.",
        );
        world.service.take_events();
        tick(&world, &at(9, 6));
        let message = last(&world);
        let Some(Card::Telling { source, from, links, needs_you, also }) = message.card.clone() else {
            panic!("{name}: a telling: {message:?}")
        };
        assert_eq!((source.as_str(), from.as_str(), needs_you), ("Chat", "DM with Sam Lee", true), "{name}");
        assert_eq!(links.len(), 1, "{name}");
        assert_eq!(also, "a thanks from Ana.", "{name}");
        assert_eq!(message.text, "Sam asks whether the notes are ready.\nHe needs them for Friday.", "{name}");
        let events = world.service.take_events();
        let told = events.iter().find_map(|event| match event {
            Event::Urgent { title, .. } => Some(title.clone()),
            _ => None,
        });
        assert_eq!(told.as_deref(), Some("Needs your answer"), "{name}");

        // Nothing but small things: told by Akyba in a line, without a model run or a sound.
        *world.mail.written.lock().expect("written") = Some(search("1. DM with Sam Lee\n   thanks!\n\n"));
        let ran = runs(&world).len();
        tick(&world, &at(9, 12));
        let message = last(&world);
        assert_eq!(message.text, "short replies.", "{name}");
        assert_eq!(runs(&world).len(), ran, "{name}: no model run");
        assert!(matches!(message.card, Some(Card::Telling { needs_you: false, .. })), "{name}");
        let events = world.service.take_events();
        assert!(!events.iter().any(|event| matches!(event, Event::Urgent { .. })), "{name}: no sound");
    }
}

#[test]
fn a_telling_starts_afresh_with_the_light_model_and_what_it_told_before_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (fresh(agent), agent.name());
        let id = world.assistant.id.clone();
        let mut settings = world.service.get(&id).expect("there");
        settings.engine.model = Some("main-model".into());
        settings.engine.triage_model = Some("light-model".into());
        world.service.save(&settings).expect("saved");
        telling_job(&world);
        // The conversation has a session of its own, which a telling neither goes on in nor replaces.
        world.service.change_sessions(&id, |sessions| sessions.set(agent, None, "chat-session-1"));
        let sessions = world.service.home(&id).load_sessions().by_engine;
        answers_with(&world, agent, "From: DM with Sam Lee\nNeeds you: yes\nSam asks whether the notes are ready.");
        tick(&world, &at(9, 6));
        let told = runs(&world).pop().expect("a run");
        assert!(!told.contains("chat-session-1"), "{name}: a session of its own: {told}");
        assert!(told.contains("light-model") && !told.contains("main-model"), "{name}: the light model");
        assert_eq!(world.service.home(&id).load_sessions().by_engine, sessions, "{name}: the chat's session stays");
        // The next one hears what it told last from there, and nothing more of the conversation.
        *world.mail.written.lock().expect("written") =
            Some(search("1. DM with Sam Lee\n   the deck is late, can you check with the printer today\n\n"));
        answers_with(&world, agent, "From: DM with Sam Lee\nNeeds you: yes\nSam asks about the deck.");
        tick(&world, &at(9, 12));
        let told = runs(&world).pop().expect("a run");
        assert!(told.contains("What you last told the person from there"), "{name}: {told}");
        assert!(told.contains("Sam asks whether the notes are ready."), "{name}");
        assert!(!told.contains("Tell me of every message to me."), "{name}: not the whole conversation");
    }
}

#[test]
fn news_is_told_with_its_own_model_else_the_sorting_one() {
    let mut engine = crate::assistants::Engine {
        model: Some("main".into()),
        triage_model: Some("light".into()),
        ..crate::assistants::Engine::default()
    };
    assert_eq!(engine.model_for(RunKind::Telling), Some("light"));
    assert_eq!(engine.model_for(RunKind::Chat), Some("main"));
    assert_eq!(engine.model_for(RunKind::Digest), Some("main"));
    assert_eq!(engine.model_for(RunKind::Triage), Some("light"));
    engine.news_model = Some("news".into());
    assert_eq!(engine.model_for(RunKind::Telling), Some("news"));
}

#[test]
fn a_telling_reads_a_few_things_at_most() {
    let world = world(Agent::Codex);
    let token = running(&world, None);
    world.service.runs.lock().expect("runs").get_mut(&token).expect("the run").kind = RunKind::Telling;
    let read = || {
        let params = json!({"name": "mail__list_messages", "arguments": {}});
        world.service.tool_call(&world.assistant.id, &token, "tools/call", &params, 10)
    };
    for _ in 0..MOST_READS {
        assert!(!mcp::result_text(&read()).contains("all the reading"));
    }
    let after = read();
    assert!(mcp::result_text(&after).contains("all the reading") && after["isError"] == json!(true), "{after}");
    // Akyba's own tools aren't reading.
    let (words, _) = own(&world, &token, "list_jobs", &json!({}), 10);
    assert!(!words.contains("all the reading"), "{words}");
    // A chat answer reads what it needs.
    let chat = running(&world, None);
    for _ in 0..=MOST_READS {
        let params = json!({"name": "mail__list_messages", "arguments": {}});
        let answer = world.service.tool_call(&world.assistant.id, &chat, "tools/call", &params, 10);
        assert!(!mcp::result_text(&answer).contains("all the reading"));
    }
}

#[test]
fn a_draft_made_while_telling_comes_after_the_message_that_says_so() {
    let world = world(Agent::Codex);
    let id = world.assistant.id.clone();
    world.service.held_back.lock().expect("held").insert(id.clone(), Vec::new());
    let run = running(&world, None);
    let draft = json!({"tool": "mail__send_reply", "arguments": {"to": "sam@example.com", "body": "Ready."}, "to": "Sam", "text": "Ready."});
    let (words, refused) = own(&world, &run, "draft", &draft, 1000);
    assert!(!refused && words.starts_with("Drafted as action"), "{words}");
    assert!(world.service.thread(&id, None, 1).0.is_empty(), "held back while it tells");
    own(&world, &run, "post", &json!({"text": "Sam asks whether the notes are ready. Draft below."}), 1001);
    let told = last(&world).id;
    let assistant = world.service.get(&id).expect("there");
    world.service.let_out(&assistant, 1002);
    let message = last(&world);
    assert!(matches!(message.card, Some(Card::Draft { .. })) && message.id > told, "after the message");
    // Out of a telling, a draft comes at once.
    let (_, refused) = own(
        &world,
        &run,
        "draft",
        &json!({"tool": "mail__send_reply", "arguments": {"to": "ana@example.com"}, "to": "Ana", "text": "Yes."}),
        1003,
    );
    assert!(!refused && matches!(last(&world).card, Some(Card::Draft { .. })) && last(&world).id > message.id);
}
