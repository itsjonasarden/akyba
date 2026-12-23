//! Commands an assistant runs on this Mac, through the service: the person's rules put to each
//! ([`crate::assistants::commands`]), what they allowed run at once, the rest held for their yes in the
//! conversation with the exact command and folder, and each that ran kept in its history and with the
//! run that ran it.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::{Card, CardState, Event, From, RunContext, Service, Thread};
use crate::assistants::commands::{self, Commands, Decision, LIMITS, Line, List, Plan};
use crate::assistants::policy::ActionKind;
use crate::assistants::{Assistant, gateway, held, reach};

/// The person's home folder, where commands run unless they chose another.
fn home_folder() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// A folder as the person wrote it, the home folder as `~`.
fn written(folder: &str) -> String {
    if folder.trim().is_empty() { "~".to_owned() } else { folder.trim().to_owned() }
}

impl Service {
    /// A run asks to run `text`: run now when the person allowed it, held for their yes when not, refused
    /// when they never allow it or it can't run as asked. The answer is the model's.
    pub(super) fn run_command(&self, assistant: &Assistant, run: &str, text: &str, now: i64) -> Value {
        let folder = written(&assistant.commands.folder);
        match commands::decide(&assistant.commands, text) {
            Decision::Refused(why) => gateway::said(&why, true),
            Decision::Never(line) => gateway::said(
                &format!("The person never lets you run that (\"{line}\"), not even with their yes. Don't ask for it."),
                true,
            ),
            Decision::Run(plan) => {
                let (line, answer) = self.execute(assistant, &plan, &folder, false, now);
                let failed = line.exit != Some(0);
                self.ran.lock().expect("not poisoned").entry(run.to_owned()).or_default().push(line);
                gateway::said(&answer, failed)
            }
            Decision::Ask(plan) => {
                let question = format!("May I run \"{}\"?", held::visible(&plan.text));
                let arguments = json!({"command": plan.text, "folder": folder});
                let card = Card::Approval {
                    action: 0,
                    server: gateway::OWN.to_owned(),
                    tool: commands::TOOL.to_owned(),
                    arguments: arguments.clone(),
                    read_only: false,
                };
                let call = (gateway::OWN, commands::TOOL, arguments);
                match self.hold(assistant, ActionKind::Approval, call, &question, card, now) {
                    Some(action) => gateway::said(&gateway::held(action), false),
                    None => gateway::said("Couldn't hold the command, so it didn't run.", true),
                }
            }
        }
    }

    /// Runs `plan` in `folder` (as the person wrote it) and keeps it in the history: what's kept, and what
    /// the model is told.
    fn execute(&self, assistant: &Assistant, plan: &Plan, folder: &str, asked: bool, now: i64) -> (Line, String) {
        let place = Commands { folder: folder.to_owned(), ..Commands::default() }.folder_in(&home_folder());
        let ran = commands::run(plan, &place, &self.setup.path_env.now(), LIMITS);
        let line = |exit, output: String, stopped| Line {
            at: now,
            command: plan.text.clone(),
            folder: folder.to_owned(),
            exit,
            output,
            stopped,
            asked,
        };
        let (line, answer) = match ran {
            Ok(ran) => (line(ran.exit, commands::trimmed(&ran.output), ran.stopped), commands::answer(&ran, LIMITS)),
            Err(why) => (line(None, why.clone(), false), why),
        };
        commands::note(&self.home(&assistant.id).commands(), &line);
        self.changed(&assistant.id);
        (line, answer)
    }

    /// Runs a command the person allowed in the conversation, as it was asked for and in the folder its card
    /// showed. What's under Never by now still never runs.
    pub(super) fn run_held_command(
        &self,
        assistant: &Assistant,
        arguments: &Value,
        now: i64,
    ) -> Result<reach::Called, String> {
        let text = arguments.get("command").and_then(Value::as_str).unwrap_or_default();
        let folder = written(arguments.get("folder").and_then(Value::as_str).unwrap_or_default());
        let rules = self.get(&assistant.id).map(|now| now.commands).unwrap_or_default();
        let plan = match commands::decide(&rules, text) {
            Decision::Run(plan) | Decision::Ask(plan) => plan,
            Decision::Never(line) => return Err(format!("it's under Never now (\"{line}\").")),
            Decision::Refused(why) => return Err(why),
        };
        let (line, answer) = self.execute(assistant, &plan, &folder, true, now);
        Ok(reach::Called { result: gateway::said(&answer, line.exit != Some(0)), usage: None })
    }

    /// The person's message asks that a command run from now on without asking, or never: kept when it's
    /// their own words, and said in the conversation with Undo.
    pub(super) fn allow_command(
        &self,
        assistant: &Assistant,
        context: &RunContext,
        (line, never, quote): (&str, bool, &str),
        now: i64,
    ) -> Value {
        let list = if never { List::Never } else { List::Allowed };
        let rules = self.get(&assistant.id).map(|now| now.commands).unwrap_or_default();
        let after = match commands::allow(&rules, line, list, quote, context.said.as_ref()) {
            Ok(after) => after,
            Err(why) => return gateway::said(&why, true),
        };
        if let Err(why) = self.change_settings(&assistant.id, |assistant| assistant.commands = after) {
            return gateway::said(&why, true);
        }
        let line = line.trim().to_owned();
        let text = if never { format!("Never runs: {line}") } else { format!("Runs without asking: {line}") };
        let card = Card::Commands { line, never, text: text.clone() };
        let said = self.with_files(&assistant.id, |home| {
            Thread::at(&home.thread()).say(From::Akyba, &text, Some(card), None, now).ok()
        });
        if let Some(message) = said {
            self.emit(Event::Said { assistant: assistant.id.clone(), message: message.id });
        }
        gateway::said("Done. Akyba says so in the conversation, with Undo.", false)
    }

    /// Undo on a command that was added in the conversation: it comes out of its list again.
    pub(super) fn undo_command(
        &self,
        id: &str,
        card: u64,
        (line, never): (&str, bool),
        now: i64,
    ) -> Result<(), String> {
        let mut there = false;
        self.change_settings(id, |assistant| {
            let list = if never { &mut assistant.commands.never } else { &mut assistant.commands.allowed };
            let before = list.len();
            list.retain(|known| known != line);
            there = list.len() < before;
        })?;
        if !there {
            return Err("It isn't there any more.".to_owned());
        }
        Thread::at(&self.home(id).thread()).mark(card, CardState::Undone, now).map_err(|error| error.to_string())
    }

    /// The person sets an assistant's commands in Settings.
    ///
    /// # Errors
    /// A line that can't be read, or a folder that isn't there, in words.
    pub fn set_commands(&self, id: &str, commands: Commands) -> Result<(), String> {
        if let Some(problem) = commands.problem() {
            return Err(problem);
        }
        if !commands.folder.trim().is_empty() && !commands.folder_in(&home_folder()).is_dir() {
            return Err(format!("There's no folder {}.", commands.folder.trim()));
        }
        self.change_settings(id, |assistant| assistant.commands = commands)
    }

    /// The commands an assistant ran last, the newest first.
    #[must_use]
    pub fn command_history(&self, id: &str) -> Vec<Line> {
        commands::last(&self.home(id).commands(), commands::SHOWN)
    }
}
