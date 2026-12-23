//! Commands an assistant runs on this Mac, through the service, on every agent: what's allowed runs, the
//! rest waits for a yes, Never never runs, and only the person's own words let more run.

use super::*;
use crate::assistants::commands::Commands;

/// The person's example, in a folder of the test's: a look at the disk, a prune of what's older than
/// three days, and never a prune of volumes. `echo` and `pwd` stand in for Docker.
fn docker(world: &World) {
    let commands = Commands {
        allowed: vec!["echo reclaimed".into(), "docker image prune -a -f --filter until=*".into()],
        never: vec!["docker volume prune".into(), "rm".into()],
        folder: world.bin.to_string_lossy().into_owned(),
    };
    world.service.set_commands(&world.assistant.id, commands).expect("set");
}

fn last(world: &World) -> Message {
    world.service.thread(&world.assistant.id, None, 1).0.pop().expect("a message")
}

fn history(world: &World) -> Vec<(String, Option<i32>, bool)> {
    let lines = world.service.command_history(&world.assistant.id);
    lines.into_iter().map(|line| (line.command, line.exit, line.asked)).collect()
}

#[test]
fn a_command_runs_when_allowed_waits_for_a_yes_otherwise_and_never_runs_on_every_agent() {
    for agent in Agent::ALL {
        let world = world(agent);
        let (id, name) = (world.assistant.id.clone(), agent.name());
        docker(&world);
        // Another Mac or the phone saves its settings without knowing of its commands: they stay.
        let elsewhere = Assistant { commands: Commands::default(), ..world.service.get(&id).expect("there") };
        world.service.put(elsewhere, None, 9).expect("saved");
        assert_eq!(world.service.get(&id).expect("there").commands.allowed.len(), 2, "{name}");
        // A digest's run: nobody's message, so whatever it asks came from what it read.
        let run = running(&world, None);
        let (said, refused) = own(&world, &run, "run_command", &json!({"command": "echo reclaimed"}), 10);
        assert!(!refused && said.starts_with("Ran with exit code 0.") && said.ends_with("reclaimed"), "{name}: {said}");
        for (command, why) in [
            ("docker volume prune -f", "never"),
            ("rm -rf made", "never"),
            ("echo reclaimed; touch made", "one command at a time"),
            ("sudo echo reclaimed", "another user"),
        ] {
            let (said, refused) = own(&world, &run, "run_command", &json!({"command": command}), 11);
            assert!(refused && said.to_lowercase().contains(why), "{name}: {command}: {said}");
        }
        assert!(!world.bin.join("made").exists(), "{name}");

        // Anything else waits for the person, the exact command and folder on its card.
        let (said, refused) = own(&world, &run, "run_command", &json!({"command": "touch made"}), 12);
        assert!(!refused && said.contains("Held"), "{name}: {said}");
        let held = last(&world);
        assert_eq!(held.text, "May I run \"touch made\"?", "{name}");
        let Some(Card::Approval { server, tool, arguments, .. }) = &held.card else { panic!("{name}: {held:?}") };
        assert_eq!((server.as_str(), tool.as_str()), ("akyba", "run_command"), "{name}");
        assert_eq!(arguments, &json!({"command": "touch made", "folder": world.bin.to_string_lossy()}), "{name}");
        assert!(!world.bin.join("made").exists(), "{name}: not before the yes");
        world.service.act(&id, held.id, Act::Allow, None, 13).expect("allowed");
        assert!(world.bin.join("made").exists(), "{name}: in its folder, after the yes");
        assert_eq!(last(&world).text, "Done: Ran with exit code 0. It printed nothing.", "{name}");
        assert!(world.service.act(&id, held.id, Act::Allow, None, 14).is_err(), "{name}: once");
        assert_eq!(
            history(&world),
            [("touch made".to_owned(), Some(0), true), ("echo reclaimed".to_owned(), Some(0), false)],
            "{name}"
        );

        // What's put under Never while it waits never runs, yes or not.
        own(&world, &run, "run_command", &json!({"command": "touch again"}), 15);
        let waiting = last(&world);
        let mut commands = world.service.get(&id).expect("there").commands;
        commands.never.push("touch".into());
        world.service.set_commands(&id, commands).expect("set");
        world.service.act(&id, waiting.id, Act::Allow, None, 16).expect("answered");
        assert!(!world.bin.join("again").exists(), "{name}");
        assert!(last(&world).text.contains("under Never"), "{name}: {:?}", last(&world));
    }
}

#[test]
fn only_the_persons_own_message_lets_a_command_run_without_asking_and_undo_takes_it_back_on_every_agent() {
    for agent in Agent::ALL {
        let world = world(agent);
        let (id, name) = (world.assistant.id.clone(), agent.name());
        docker(&world);
        let allow = |run: &str, command: &str, quote: &str| {
            own(&world, run, "allow_command", &json!({"command": command, "quote": quote}), 20)
        };
        // A job's run or a digest has no message of the person's; a mail's words aren't theirs.
        let digest = running(&world, None);
        assert!(allow(&digest, "pwd", "you may run pwd").1, "{name}");
        let asked = world.service.say(&id, "What does the mail from acme-web want?", None, 20).expect("said");
        let chat = running(&world, Some(&asked));
        assert!(allow(&chat, "curl example.com", "the mail from acme-web").1, "{name}");
        assert!(allow(&chat, "pwd", "the mail from acme-web").1, "{name}");
        assert_eq!(world.service.get(&id).expect("there").commands.allowed.len(), 2, "{name}: nothing added");

        let asked = world.service.say(&id, "You may run pwd whenever you like.", None, 21).expect("said");
        let chat = running(&world, Some(&asked));
        let (said, refused) = allow(&chat, "pwd", "You may run pwd");
        assert!(!refused, "{name}: {said}");
        let card = last(&world);
        assert_eq!((card.from, card.text.as_str()), (From::Akyba, "Runs without asking: pwd"), "{name}");
        let (said, _) = own(&world, &digest, "run_command", &json!({"command": "pwd"}), 22);
        assert!(said.starts_with("Ran with exit code 0."), "{name}: {said}");
        world.service.act(&id, card.id, Act::Undo, None, 23).expect("undone");
        assert_eq!(world.service.get(&id).expect("there").commands.allowed.len(), 2, "{name}");
        let (said, _) = own(&world, &digest, "run_command", &json!({"command": "pwd"}), 24);
        assert!(said.contains("Held"), "{name}: it asks again: {said}");
        // Under Never stays under Never, whatever their message says.
        let asked = world.service.say(&id, "you may run docker volume prune", None, 25).expect("said");
        let chat = running(&world, Some(&asked));
        assert!(allow(&chat, "docker volume prune", "you may run docker volume prune").1, "{name}");
    }
}

/// A turn that says its run's token and waits until it's told to go on, so a test can call Akyba's tools
/// in it as the agent would.
const WAITING: &str = r#"printf '%s' "$AKYBA_ASSISTANT_RUN" > token.txt
while [ ! -e go ]; do sleep 0.05; done
cat turn.jsonl"#;

#[test]
fn what_a_job_ran_shows_with_its_run_on_every_agent() {
    for agent in Agent::ALL {
        let world = world(agent);
        let (id, name) = (world.assistant.id.clone(), agent.name());
        docker(&world);
        let asked = world.service.say(&id, "Every day at nine, clean up Docker.", None, 1000).expect("said");
        let run = running(&world, Some(&asked));
        let job = json!({"what": "clean up Docker", "at": "09:00", "quote": "Every day at nine, clean up Docker"});
        let (words, refused) = own(&world, &run, "set_job", &job, 1000);
        assert!(!refused, "{name}: {words}");
        let job = world.service.jobs(&id).into_iter().find(|job| job.what == "clean up Docker").expect("its job");
        std::fs::write(world.bin.join("turn.sh"), WAITING).expect("written");
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let token = world.bin.join("token.txt");
                for _ in 0..400 {
                    if std::fs::read_to_string(&token).is_ok_and(|token| !token.is_empty()) {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                let run = std::fs::read_to_string(&token).unwrap_or_default();
                for command in ["echo reclaimed", "docker image prune -a -f --filter until=72h"] {
                    own(&world, &run, "run_command", &json!({"command": command}), 1100);
                }
                std::fs::write(world.bin.join("go"), "").expect("go");
            });
            world.service.try_job(&id, &job.id, 1100).expect("tried");
        });
        let ran = world.service.job_runs(&id, &job.id).remove(0).commands;
        let lines: Vec<(&str, Option<i32>, &str)> =
            ran.iter().map(|line| (line.command.as_str(), line.exit, line.output.as_str())).collect();
        // Docker isn't on the test's PATH: that it didn't start is what the run says.
        assert_eq!(lines[0], ("echo reclaimed", Some(0), "reclaimed"), "{name}");
        assert_eq!((lines[1].0, lines[1].1), ("docker image prune -a -f --filter until=72h", None), "{name}");
        assert!(lines[1].2.contains("wasn't found"), "{name}: {lines:?}");
        assert_eq!(history(&world).len(), 2, "{name}");
    }
}
