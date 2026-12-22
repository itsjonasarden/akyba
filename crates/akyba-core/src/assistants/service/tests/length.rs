//! How long an assistant writes, through the service, on every agent.

use super::*;
use crate::assistants::length::{Length, Level};

const MINE: &str = "Numbered points, never more than five.";

fn chosen(level: Level, own: &str) -> Length {
    Length { level, own: own.into() }
}

#[test]
fn each_length_reaches_every_turn_after_the_character_and_my_own_replaces_it_on_every_agent() {
    for agent in Agent::ALL {
        let (world, name) = (world(agent), agent.name());
        let id = world.assistant.id.clone();
        let assistant = world.service.get(&id).expect("there");
        let last = |kind: RunKind| {
            world.service.turn(&assistant, kind, "Now.", None, 20);
            runs(&world).pop().expect("a run")
        };
        let frame = |kind: RunKind| frame_of(&world.service.home(&id), &assistant, kind, false, 0);
        for kind in [RunKind::Chat, RunKind::Digest, RunKind::Task] {
            assert!(
                !last(kind).contains("How long you write") && !frame(kind).contains("Length,"),
                "{name}: Normal adds nothing"
            );
        }
        for (level, says, not) in [
            (Level::Short, "one or two sentences per item", "one line per item"),
            (Level::Shortest, "one line per item", "one or two sentences per item"),
            (Level::Own, MINE, "one line per item"),
        ] {
            world.service.set_length(&id, &chosen(level, MINE), 30).expect("chosen");
            for kind in [RunKind::Chat, RunKind::Digest, RunKind::Task] {
                let told = last(kind);
                let note = told.find("(From Akyba, on how your answer").expect("the note");
                let length = told.rfind(says).unwrap_or_else(|| panic!("{name} {level:?} {kind:?}: {told}"));
                assert!(note < length, "{name}: inside the note, last");
                assert!(!told.contains(not), "{name} {level:?}");
                let frame = frame(kind);
                let (character, length) = (frame.find("Never invent information"), frame.find(says));
                assert!(character.is_some() && character < length, "{name} {level:?}: after the character: {frame}");
                assert!(frame.contains("links and drafts always stay"), "{name}: never at the cost of facts");
            }
            if level != Level::Own {
                assert!(!last(RunKind::Chat).contains(MINE), "{name}: the person's words wait");
            }
        }
        // Sorting talks to no one: it hears nothing of length.
        world.service.turn(&assistant, RunKind::Triage, "Sort these.", None, 50);
        assert!(!runs(&world).pop().expect("a run").contains(MINE), "{name}");
        assert!(!frame(RunKind::Triage).contains(MINE), "{name}");
        // The choice and the person's words are kept, and a version says so (the three were one edit).
        assert_eq!(world.service.length(&id), chosen(Level::Own, MINE), "{name}");
        let versions = world.service.versions(&id);
        assert!(versions.iter().any(|version| version.changed == "Length set to My own"), "{name}: {versions:?}");
    }
}
