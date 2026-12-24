//! Assistants: the window where they're made and changed, built as Automations is. The list on the
//! left, under a search, each by its persona's portrait, its name and its state's square; the one
//! picked on the right, its settings saved as they're changed, in two tabs: Settings (who it is,
//! what it does in your words and the jobs that came of them, what runs it) and Connections (the MCP
//! servers it may use, what it watches, and what each tool may do). A new one is a persona and what you
//! want from it. It's the same for Claude Code, Codex and Antigravity: the agent is one
//! setting among the others.

use std::collections::HashMap;

use akyba_core::agents::Agent;
use akyba_core::agents::models;
use akyba_core::agents::state::AgentState;
use akyba_core::assistants::commands::Commands;
use akyba_core::assistants::examples::COUNT;
use akyba_core::assistants::length::{self, Length};
use akyba_core::assistants::persona::{self, Mood};
use akyba_core::assistants::personality::{Level, Personality};
use akyba_core::assistants::service::Row;
use akyba_core::assistants::{Assistant, Engine};
use akyba_design::{color, icon, space, text};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    actions, div, img, px,
};

use super::{Unsaved, Words, sprites};
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

actions!(assistants, [PauseAssistant, ExportAssistant, DeleteAssistant]);

/// How big a persona's portrait is on a line of the list, and in the persona picker.
pub const LINE_PORTRAIT: f32 = 20.;
const PICKER_PORTRAIT: f32 = 32.;

/// What the right side shows.
#[derive(Clone, PartialEq, Eq)]
enum Selected {
    Assistant(String),
    Draft,
    /// Every assistant with when it stands on screen.
    OnScreen,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Conversation,
    Settings,
    Connections,
    Learned,
}

/// Which of an assistant's models a dropdown picks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Models {
    Main,
    Sorting,
    News,
}

/// The picked assistant's settings that aren't typed.
#[derive(Clone)]
struct Form {
    level: Level,
    length: length::Level,
    persona: String,
    engine: Engine,
}

impl Form {
    fn new(agent: Agent) -> Self {
        let persona = persona::PERSONAS[0].key.to_owned();
        Self {
            level: Level::default(),
            length: length::Level::default(),
            persona,
            engine: Engine { agent, ..Engine::default() },
        }
    }
}

#[expect(clippy::struct_excessive_bools, reason = "each its own fact of what's open")]
pub struct AssistantsView {
    selected: Option<Selected>,
    tab: Tab,
    search: Entity<InputState>,
    name: Entity<InputState>,
    instructions: Entity<TextareaState>,
    /// How it talks, in the person's own words.
    own_talk: Entity<TextareaState>,
    /// How long it writes, in the person's own words.
    own_length: Entity<TextareaState>,
    /// The commands it may run without asking, and those it never runs, a line each.
    allowed: Entity<TextareaState>,
    never: Entity<TextareaState>,
    /// Where its commands run.
    folder: Entity<InputState>,
    form: Form,
    /// What each box holds as it's kept, once it's read: other words in it wait for Save.
    kept_words: HashMap<(String, Words), String>,
    /// What a new one could be asked.
    examples: Vec<&'static str>,
    /// More is unfolded: the models and where it runs.
    more: bool,
    /// Set while the fields are filled from a pick, so filling them isn't saved as an edit.
    filling: bool,
    problem: Option<String>,
    /// The header's ⋯ is open.
    menu: bool,
    models: Vec<(Agent, Vec<models::Model>)>,
    list_scroll: gpui_kit::ScrollHandle,
    detail_scroll: gpui_kit::ScrollHandle,
    /// The picked assistant's conversation, what it learned and its connections, each made when their tab is first shown.
    conversation: Option<Entity<super::conversation::Conversation>>,
    learned: Option<Entity<super::learned::Learned>>,
    connections: Option<Entity<super::connections::Connections>>,
    /// What it does on its own, in its settings.
    jobs: Option<Entity<super::jobs::Jobs>>,
    /// Whether it asks once a week what to remember.
    asks_weekly: bool,
    /// Its versions, while they're open in place of its settings.
    versions: Option<Entity<super::versions::Versions>>,
    /// Hears that one of them was tried.
    tried: Option<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl AssistantsView {
    fn new(picked: Option<String>, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |window: &mut Window, cx: &mut Context<Self>, value: &str, placeholder: &str| {
            let (value, placeholder) = (value.to_owned(), placeholder.to_owned());
            cx.new(|cx| InputState::new(window, cx).default_value(value).placeholder(placeholder))
        };
        let search = field(window, cx, "", "Search assistants");
        let name = field(window, cx, "", "e.g. Spool");
        let instructions = cx.new(|cx| TextareaState::new(window, cx).placeholder("What, and when").auto_grow(4, 14));
        let own_talk =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("Left empty, it talks plainly").auto_grow(3, 14));
        let own_length = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("e.g. Bullet points, at most five lines").auto_grow(3, 14)
        });
        let allowed = cx.new(|cx| TextareaState::new(window, cx).placeholder("docker system df").auto_grow(3, 14));
        let never = cx.new(|cx| TextareaState::new(window, cx).placeholder("docker volume prune").auto_grow(3, 14));
        let folder = field(window, cx, "", "~");
        let mut subscriptions = vec![cx.subscribe(&name, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.edited(cx);
            }
        })];
        // Return or leaving the field keeps the folder.
        subscriptions.push(cx.subscribe(&folder, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.save_folder(cx);
            }
        }));
        // What it does waits for Save: each saved change is read by a model.
        for field in [&instructions, &own_talk, &own_length, &allowed, &never] {
            subscriptions.push(cx.subscribe(field, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.set_aside_words(cx);
                }
                cx.notify();
            }));
        }
        subscriptions.push(cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()));
        // Once the assistants are read (or read again), the pick stays or moves to the first.
        subscriptions.push(cx.observe_global_in::<super::Shown>(window, Self::keep_pick));
        let mut view = Self {
            selected: None,
            // A spike opens on a tab of its choice (`AKYBA_ASSISTANT_TAB`).
            tab: match std::env::var("AKYBA_ASSISTANT_TAB").as_deref() {
                Ok("settings") => Tab::Settings,
                Ok("connections") => Tab::Connections,
                Ok("learned") => Tab::Learned,
                Ok("conversation") => Tab::Conversation,
                _ if page == Page::Settings => Tab::Settings,
                _ => Tab::Conversation,
            },
            search,
            name,
            instructions,
            own_talk,
            own_length,
            allowed,
            never,
            folder,
            kept_words: HashMap::new(),
            examples: Vec::new(),
            more: false,
            form: Form::new(crate::agents::agent_choice::current(cx)),
            filling: false,
            problem: None,
            menu: false,
            models: vec![(Agent::Claude, models::claude())],
            list_scroll: gpui_kit::ScrollHandle::new(),
            detail_scroll: gpui_kit::ScrollHandle::new(),
            conversation: None,
            learned: None,
            connections: None,
            jobs: None,
            asks_weekly: true,
            versions: None,
            tried: None,
            _subscriptions: subscriptions,
        };
        Self::load_models(cx);
        // A spike opens on a new one (`AKYBA_ASSISTANTS_DRAFT=1`).
        if std::env::var_os("AKYBA_ASSISTANTS_DRAFT").is_some() {
            view.select(Some(Selected::Draft), window, cx);
        } else {
            view.selected = picked.map(Selected::Assistant);
            view.keep_pick(window, cx);
        }
        view
    }

    /// Reads the models of the agents ready on this Mac that keep a list, off the main thread, as
    /// an automation's form does; Claude Code's are there from the start.
    fn load_models(cx: &mut Context<Self>) {
        let ready = crate::agents::agent_choice::ready(cx);
        let (codex, antigravity) = (ready.contains(&Agent::Codex), ready.contains(&Agent::Antigravity));
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_spawn(async move {
                    let mut read = Vec::new();
                    if codex {
                        let cache = models::codex_cache().and_then(|file| std::fs::read_to_string(file).ok());
                        read.push((Agent::Codex, models::codex(&cache.unwrap_or_default())));
                    }
                    if antigravity {
                        let listing = std::process::Command::new(Agent::Antigravity.program())
                            .arg("models")
                            .output()
                            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
                        read.push((Agent::Antigravity, models::antigravity(&listing.unwrap_or_default())));
                    }
                    read
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.models.extend(read);
                cx.notify();
            });
        })
        .detach();
    }

    /// The assistant `id`, as last read.
    fn assistant(id: &str, cx: &App) -> Option<Assistant> {
        super::shown(cx).1.iter().find(|assistant| assistant.id == id).cloned()
    }

    fn picked(&self, cx: &App) -> Option<Assistant> {
        match &self.selected {
            Some(Selected::Assistant(id)) => Self::assistant(id, cx),
            _ => None,
        }
    }

    /// Keeps the pick once the list changes: the one picked while it's there, else the first.
    fn keep_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keep = match &self.selected {
            Some(Selected::Draft | Selected::OnScreen) => true,
            Some(Selected::Assistant(id)) => Self::assistant(id, cx).is_some(),
            None => false,
        };
        if keep {
            // Picked before it was read: fill its fields now.
            if let Some(Selected::Assistant(id)) = &self.selected
                && self.name.read(cx).value().is_empty()
                && !self.filling
            {
                let id = id.clone();
                self.select(Some(Selected::Assistant(id)), window, cx);
            }
            cx.notify();
            return;
        }
        let first = super::shown(cx).1.first().map(|assistant| assistant.id.clone());
        // A spike picks the one at that place (`AKYBA_ASSISTANT_PICK=2`).
        let pick = std::env::var("AKYBA_ASSISTANT_PICK")
            .ok()
            .and_then(|at| at.parse::<usize>().ok())
            .and_then(|at| super::shown(cx).1.get(at).map(|assistant| assistant.id.clone()))
            .or(first);
        self.select(pick.map(Selected::Assistant), window, cx);
    }

    /// Shows `selected` on the right, its fields filled from it (a new one's from its persona).
    fn select(&mut self, selected: Option<Selected>, window: &mut Window, cx: &mut Context<Self>) {
        let assistant = match &selected {
            Some(Selected::Assistant(id)) => Self::assistant(id, cx),
            _ => None,
        };
        self.more = false;
        self.versions = None;
        self.detail_scroll.set_offset(gpui_kit::point(px(0.), px(0.)));
        self.filling = true;
        self.form = match &assistant {
            Some(assistant) => Form {
                level: Level::default(),
                length: length::Level::default(),
                persona: persona::find(&assistant.persona).key.to_owned(),
                engine: assistant.engine.clone(),
            },
            None => Form::new(crate::agents::agent_choice::current(cx)),
        };
        let name = assistant.as_ref().map_or_else(|| persona::PERSONAS[0].name.to_owned(), |a| a.name.clone());
        self.name.update(cx, |field, cx| field.set_value(name, window, cx));
        if selected == Some(Selected::Draft) {
            // What was typed for a new one is there again.
            self.fill(Words::Does, "", String::new(), window, cx);
            self.fill(Words::Talks, "", String::new(), window, cx);
            self.instructions.update(cx, |field, cx| field.focus(window, cx));
            self.read_examples(cx);
        } else {
            for field in [&self.instructions, &self.own_talk, &self.own_length] {
                field.update(cx, |field, cx| field.set_value("", window, cx));
            }
        }
        if let Some(assistant) = &assistant {
            // Its commands are in its settings already, read with the list.
            let commands = &assistant.commands;
            self.fill(Words::Allowed, &assistant.id, commands.allowed.join("\n"), window, cx);
            self.fill(Words::Never, &assistant.id, commands.never.join("\n"), window, cx);
            let folder = commands.folder.clone();
            self.folder.update(cx, |field, cx| field.set_value(folder, window, cx));
        }
        if let Some(assistant) = &assistant {
            let reading = super::told(&assistant.id, cx);
            let id = assistant.id.clone();
            cx.spawn_in(window, async move |this, cx| {
                let (does, talks, length, weekly) = reading.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.selected == Some(Selected::Assistant(id.clone())) {
                        this.form.level = talks.level;
                        this.form.length = length.level;
                        this.asks_weekly = weekly;
                        this.fill(Words::Does, &id, does.trim().to_owned(), window, cx);
                        this.fill(Words::Talks, &id, talks.own, window, cx);
                        this.fill(Words::Length, &id, length.own, window, cx);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        self.filling = false;
        self.selected = selected;
        self.problem = None;
        self.menu = false;
        self.show_tab(window, cx);
        cx.notify();
    }

    /// Makes the picked assistant's conversation, what it learned or its connections, when its tab shows and it
    /// isn't made for this one yet.
    fn show_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(assistant) = self.picked(cx) else { return };
        match self.tab {
            Tab::Conversation
                if self.conversation.as_ref().is_none_or(|view| view.read(cx).assistant() != assistant.id) =>
            {
                let (id, name) = (assistant.id.clone(), assistant.name.clone());
                self.conversation = Some(cx.new(|cx| super::conversation::Conversation::new(id, name, window, cx)));
            }
            Tab::Learned if self.learned.as_ref().is_none_or(|view| view.read(cx).assistant() != assistant.id) => {
                let id = assistant.id.clone();
                self.learned = Some(cx.new(|cx| super::learned::Learned::new(id, cx)));
            }
            Tab::Connections
                if self.connections.as_ref().is_none_or(|view| view.read(cx).assistant() != assistant.id) =>
            {
                let id = assistant.id.clone();
                self.connections = Some(cx.new(|cx| super::connections::Connections::new(id, window, cx)));
            }
            Tab::Settings if self.jobs.as_ref().is_none_or(|view| view.read(cx).assistant() != assistant.id) => {
                let id = assistant.id.clone();
                let jobs = cx.new(|cx| super::jobs::Jobs::new(id, cx));
                self.tried = Some(cx.subscribe_in(&jobs, window, |this, _, _: &super::jobs::Tried, window, cx| {
                    this.tab = Tab::Conversation;
                    this.show_tab(window, cx);
                    cx.notify();
                }));
                self.jobs = Some(jobs);
            }
            _ => {}
        }
    }

    fn field(&self, words: Words) -> &Entity<TextareaState> {
        match words {
            Words::Does => &self.instructions,
            Words::Talks => &self.own_talk,
            Words::Length => &self.own_length,
            Words::Allowed => &self.allowed,
            Words::Never => &self.never,
        }
    }

    /// Fills a box of `id`'s with what's kept, or what was typed there and never saved.
    fn fill(&mut self, words: Words, id: &str, kept: String, window: &mut Window, cx: &mut Context<Self>) {
        let key = (id.to_owned(), words);
        let typed = cx.default_global::<Unsaved>().0.get(&key).cloned();
        let shown = typed.unwrap_or_else(|| kept.clone());
        self.kept_words.insert(key, kept);
        self.field(words).update(cx, |field, cx| field.set_value(shown, window, cx));
    }

    /// Whose boxes are shown: a new one's are "".
    fn shown_id(&self) -> Option<String> {
        match &self.selected {
            Some(Selected::Assistant(id)) => Some(id.clone()),
            Some(Selected::Draft) => Some(String::new()),
            _ => None,
        }
    }

    /// What a box has, when that isn't what's kept.
    fn changed_words(&self, words: Words, cx: &App) -> Option<(String, String)> {
        let id = self.shown_id()?;
        let typed = self.field(words).read(cx).value().trim().to_owned();
        let kept = self.kept_words.get(&(id.clone(), words))?;
        (*kept != typed).then_some((id, typed))
    }

    /// Keeps what's typed and not saved, for when its assistant is shown again.
    fn set_aside_words(&self, cx: &mut Context<Self>) {
        let Some(id) = self.shown_id() else { return };
        for words in [Words::Does, Words::Talks, Words::Length, Words::Allowed, Words::Never] {
            let key = (id.clone(), words);
            if !self.kept_words.contains_key(&key) {
                continue;
            }
            let changed = self.changed_words(words, cx);
            let unsaved = &mut cx.default_global::<Unsaved>().0;
            match changed {
                Some((_, typed)) => drop(unsaved.insert(key, typed)),
                None => drop(unsaved.remove(&key)),
            }
        }
    }

    /// Saves a box. What the picked one does it takes in, and says in the conversation what it will do.
    fn save_words(&mut self, which: Words, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, words)) = self.changed_words(which, cx) else { return };
        let view = cx.weak_entity();
        let (key, kept) = ((id.clone(), which), words.clone());
        let saved = move |outcome: Result<(), String>, cx: &mut App| {
            if outcome.is_ok() {
                cx.default_global::<Unsaved>().0.remove(&key);
            }
            let _ = view.update(cx, |this, cx| {
                match outcome {
                    Ok(()) => drop(this.kept_words.insert(key, kept)),
                    Err(why) => this.problem = Some(why),
                }
                cx.notify();
            });
        };
        match which {
            Words::Does => {
                super::rewrite(&id, &words, saved, cx);
                if !words.is_empty() {
                    self.tab = Tab::Conversation;
                    self.show_tab(window, cx);
                }
            }
            Words::Talks => super::talk_as(&id, Personality { level: self.form.level, own: words }, saved, cx),
            Words::Length => super::write_as(&id, Length { level: self.form.length, own: words }, saved, cx),
            Words::Allowed | Words::Never => {
                let mut commands = Self::assistant(&id, cx).map(|assistant| assistant.commands).unwrap_or_default();
                let lines = Commands::lines(&words);
                if which == Words::Allowed {
                    commands.allowed = lines;
                } else {
                    commands.never = lines;
                }
                super::set_commands(&id, commands, saved, cx);
            }
        }
        cx.notify();
    }

    /// Keeps the folder its commands run in, when it changed.
    fn save_folder(&mut self, cx: &mut Context<Self>) {
        let Some(assistant) = self.picked(cx) else { return };
        let typed = self.folder.read(cx).value().trim().to_owned();
        if self.filling || typed == assistant.commands.folder {
            return;
        }
        let commands = Commands { folder: typed, ..assistant.commands };
        super::set_commands(&assistant.id, commands, Self::told(cx), cx);
    }

    /// Picks how much of its character it shows, or the person's own words; those stay with any level.
    fn pick_level(&mut self, level: Level, cx: &mut Context<Self>) {
        self.form.level = level;
        cx.notify();
        let Some(Selected::Assistant(id)) = self.selected.clone() else { return };
        let own = self.kept_words.get(&(id.clone(), Words::Talks)).cloned().unwrap_or_default();
        let told = Self::told(cx);
        super::talk_as(&id, Personality { level, own }, told, cx);
    }

    /// Picks how long its messages are, or the person's own words; those stay with any choice.
    fn pick_length(&mut self, level: length::Level, cx: &mut Context<Self>) {
        self.form.length = level;
        cx.notify();
        let Some(Selected::Assistant(id)) = self.selected.clone() else { return };
        let own = self.kept_words.get(&(id.clone(), Words::Length)).cloned().unwrap_or_default();
        let told = Self::told(cx);
        super::write_as(&id, Length { level, own }, told, cx);
    }

    /// Reads what a new one could be asked, by what the picked agent is signed in to.
    fn read_examples(&self, cx: &mut Context<Self>) {
        let mut asked = Assistant::new(String::new(), "", self.form.engine.agent, 0);
        asked.engine = self.form.engine.clone();
        let reading = super::examples(asked, cx);
        cx.spawn(async move |this, cx| {
            let examples = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.examples = examples;
                cx.notify();
            });
        })
        .detach();
    }

    /// Hears how a change went.
    fn told<T: 'static>(cx: &mut Context<Self>) -> impl FnOnce(Result<T, String>, &mut App) + 'static {
        let view = cx.weak_entity();
        move |outcome, cx| {
            if let Err(why) = outcome {
                let _ = view.update(cx, |this, cx| {
                    this.problem = Some(why);
                    cx.notify();
                });
            }
        }
    }

    /// Who it is or what runs it changed: it's saved at once; a new one waits for Create.
    fn edited(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.filling {
            return;
        }
        let Some(assistant) = self.picked(cx) else { return };
        let name = self.name.read(cx).value().trim().to_owned();
        self.problem = name.is_empty().then(|| "An assistant needs a name.".to_owned());
        if self.problem.is_none() {
            let told = Self::told(cx);
            super::dress(&assistant.id, (name, self.form.persona.clone()), self.form.engine.clone(), told, cx);
        }
    }

    fn set(&mut self, change: impl FnOnce(&mut Form), cx: &mut Context<Self>) {
        change(&mut self.form);
        self.edited(cx);
    }

    /// A persona was picked: a new one's name follows while it's still the last persona's.
    fn pick_persona(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let (before, after) = (persona::find(&self.form.persona), persona::find(key));
        if self.selected == Some(Selected::Draft) {
            self.filling = true;
            let name = self.name.read(cx).value().trim().to_owned();
            if name.is_empty() || name == before.name {
                self.name.update(cx, |field, cx| field.set_value(after.name, window, cx));
            }
            self.filling = false;
        }
        self.set(|form| key.clone_into(&mut form.persona), cx);
    }

    /// Makes the new one: its conversation opens, where it answers with what it set up.
    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let words = self.instructions.read(cx).value().trim().to_owned();
        let name = self.name.read(cx).value().trim().to_owned();
        self.problem = if words.is_empty() {
            Some("Say in your words what you want from it.".to_owned())
        } else {
            name.is_empty().then(|| "An assistant needs a name.".to_owned())
        };
        cx.notify();
        if self.problem.is_some() {
            return;
        }
        let mut assistant =
            Assistant::new(String::new(), &name, self.form.engine.agent, crate::git::worktrees_view::now());
        assistant.persona.clone_from(&self.form.persona);
        assistant.engine = self.form.engine.clone();
        let own = self.own_talk.read(cx).value().trim().to_owned();
        let talks = Personality { level: self.form.level, own };
        let view = cx.weak_entity();
        let window_handle = window.window_handle();
        super::begin(
            assistant,
            words,
            talks,
            move |made, cx| {
                let _ = window_handle.update(cx, |_, window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        match made {
                            Ok(made) => {
                                cx.default_global::<Unsaved>().0.retain(|(id, _), _| !id.is_empty());
                                this.selected = Some(Selected::Assistant(made.id));
                                this.tab = Tab::Conversation;
                                // Its fields fill once it's read.
                                this.name.update(cx, |field, cx| field.set_value("", window, cx));
                            }
                            Err(why) => this.problem = Some(why),
                        }
                        cx.notify();
                    });
                });
            },
            cx,
        );
    }

    fn pick(&mut self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = false;
        let Some(assistant) = self.picked(cx) else { return };
        let any = action.as_any();
        if any.is::<PauseAssistant>() {
            let told = Self::told(cx);
            super::pause(&assistant.id, !assistant.on, told, cx);
        } else if any.is::<ExportAssistant>() {
            Self::export(&assistant, window, cx);
        } else if any.is::<DeleteAssistant>() {
            let view = cx.weak_entity();
            let id = assistant.id.clone();
            chrome::confirm(
                format!("Delete {}?", assistant.name),
                "It stops watching. Its conversation, what it learned and its memory go with it.",
                "Delete",
                move |window, cx| {
                    super::delete(&id, cx);
                    let _ = view.update(cx, |this, cx| this.select(None, window, cx));
                },
                window,
                cx,
            );
        }
        cx.notify();
    }

    /// Whether a name is among those the search asks for: all of them while it's empty.
    fn found(&self, name: &str, cx: &App) -> bool {
        let typed = self.search.read(cx).value().trim().to_lowercase();
        typed.is_empty() || name.to_lowercase().contains(&typed)
    }

    /// A line of the list: its persona's portrait, its name ("paused" after it while it's off), and
    /// its state's square at the end.
    fn render_line(&self, index: usize, row: &Row, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected == Some(Selected::Assistant(row.id.clone()));
        let id = row.id.clone();
        list_row(("assistant", index), selected)
            .child(portrait(&row.persona, LINE_PORTRAIT, window, cx))
            .child(line_name(row.name.clone(), (!row.on).then_some("paused")))
            .children(line_state(row).map(chrome::state_mark))
            .on_click(
                cx.listener(move |this, _, window, cx| this.select(Some(Selected::Assistant(id.clone())), window, cx)),
            )
            .into_any_element()
    }

    /// The left side, as Automations' is: a search, the assistants, and New assistant at the foot.
    fn render_list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let rows: Vec<Row> = super::shown(cx).0.iter().filter(|row| self.found(&row.name, cx)).cloned().collect();
        let mut list = div().flex().flex_col().gap(len(space::SPACE_0));
        let drafting = self.selected == Some(Selected::Draft);
        if rows.is_empty() && !drafting {
            list = list.child(
                div()
                    .px(len(space::SPACE_2))
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("No assistant matches."),
            );
        }
        for (index, row) in rows.iter().enumerate() {
            list = list.child(self.render_line(index, row, window, cx));
        }
        if drafting {
            let typed = self.name.read(cx).value().trim().to_owned();
            let name = if typed.is_empty() { "New assistant".to_owned() } else { typed };
            list = list.child(
                list_row("assistant-draft", true)
                    .child(portrait(&self.form.persona, LINE_PORTRAIT, window, cx))
                    .child(line_name(name, Some("not saved"))),
            );
        }
        let new = list_row("assistant-new", false)
            .child(chrome::icon("plus", icon::MD, theme::color(color::INK_MUTED)))
            .child(div().flex_1().min_w_0().truncate().child("New assistant"))
            .on_click(cx.listener(|this, _, window, cx| this.select(Some(Selected::Draft), window, cx)));
        let import = list_row("assistant-import", false)
            .child(chrome::icon("file-plus", icon::MD, theme::color(color::INK_MUTED)))
            .child(div().flex_1().min_w_0().truncate().child("Import from a file"))
            .on_click(cx.listener(|_, _, window, cx| Self::import(window, cx)));
        let on_screen = (!super::shown(cx).0.is_empty()).then(|| {
            list_row("assistants-on-screen", self.selected == Some(Selected::OnScreen))
                .child(chrome::icon("monitor", icon::MD, theme::color(color::INK_MUTED)))
                .child(div().flex_1().min_w_0().truncate().child("On screen"))
                .on_click(cx.listener(|this, _, window, cx| this.select(Some(Selected::OnScreen), window, cx)))
        });
        div()
            .flex_none()
            .w(px(196.)) // off-scale: the list's width, as Automations' and Settings' are
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(chrome::search_field(&self.search))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("assistants-list")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.list_scroll)
                            .child(list),
                    )
                    .children(chrome::more_below(&self.list_scroll)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_1))
                    .child(div().h(px(1.)).bg(chrome::line::inside()))
                    .child(new)
                    .child(import)
                    .children(on_screen),
            )
            .into_any_element()
    }

    /// The title: the name as typed, and the assistant's ⋯ (pause, delete).
    fn render_header(&self, assistant: Option<&Assistant>, cx: &mut Context<Self>) -> AnyElement {
        let typed = self.name.read(cx).value().trim().to_owned();
        let title = if self.selected == Some(Selected::OnScreen) {
            "On screen".to_owned()
        } else if typed.is_empty() {
            "New assistant".to_owned()
        } else {
            typed
        };
        // On screen has no tabs under its title to keep it off the rows.
        let below = if self.selected == Some(Selected::OnScreen) { space::SPACE_4 } else { space::SPACE_2 };
        let row = div().flex().flex_none().items_center().min_h(px(chrome::CONTROL_HEIGHT + below));
        let header = row.gap(len(space::SPACE_3)).pb(len(below)).child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_scale(text::TITLE)
                .line_height(px(text::TITLE.line_height))
                .child(title),
        );
        let Some(assistant) = assistant else { return header.into_any_element() };
        let items: Vec<crate::shell::menu::Item> = vec![
            Some((
                if assistant.on { "pause" } else { "play" },
                if assistant.on { "Pause" } else { "Resume" },
                Box::new(PauseAssistant),
            )),
            Some(("file-archive", "Export to a file…", Box::new(ExportAssistant))),
            None,
            Some(("trash", "Delete", Box::new(DeleteAssistant))),
        ];
        let (picked, dismissed) = (cx.weak_entity(), cx.weak_entity());
        header
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(
                        chrome::icon_button("assistant-menu", "ellipsis", true)
                            .tooltip(chrome::tip("Pause, export or delete"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.menu = !this.menu;
                                cx.notify();
                            })),
                    )
                    .children(self.menu.then(|| {
                        crate::shell::menu::render(
                            "assistant-menu-lines",
                            None,
                            Vec::new(),
                            items,
                            move |action, window, cx| {
                                let _ = picked.update(cx, |this, cx| this.pick(action.as_ref(), window, cx));
                            },
                            move |_, cx| {
                                let _ = dismissed.update(cx, |this, cx| {
                                    this.menu = false;
                                    cx.notify();
                                });
                            },
                            cx,
                        )
                    })),
            )
            .into_any_element()
    }

    fn render_tabs(&self, cx: &mut Context<Self>) -> AnyElement {
        let tab = |id: &'static str, words: &'static str, which: Tab, cx: &mut Context<Self>| {
            chrome::tab(id, self.tab == which).px(len(space::SPACE_4)).child(words).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.tab = which;
                    this.versions = None;
                    this.show_tab(window, cx);
                    cx.notify();
                },
            ))
        };
        // 16 under the tabs to every tab's first line, as far as the conversation's sides.
        chrome::tab_row()
            .pb(len(space::SPACE_5))
            .child(tab("assistant-tab-conversation", "Conversation", Tab::Conversation, cx))
            .child(tab("assistant-tab-settings", "Settings", Tab::Settings, cx))
            .child(tab("assistant-tab-connections", "Connections", Tab::Connections, cx))
            .child(tab("assistant-tab-learned", "What it learned", Tab::Learned, cx))
            .into_any_element()
    }

    /// The right side: the title, the tabs (for one already made), and the tab's settings.
    fn render_detail(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let draft = self.selected == Some(Selected::Draft);
        let assistant = self.picked(cx);
        let header = self.render_header(assistant.as_ref(), cx);
        let tabs = assistant.is_some().then(|| self.render_tabs(cx));
        // The conversation scrolls by itself, its message box kept at the foot.
        if assistant.is_some()
            && self.tab == Tab::Conversation
            && let Some(conversation) = &self.conversation
        {
            return div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .child(header)
                .children(tabs)
                .child(div().flex_1().min_h_0().child(conversation.clone()))
                .into_any_element();
        }
        let body = match (&assistant, self.tab) {
            (Some(_), Tab::Connections) => {
                self.connections.clone().map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
            }
            (Some(_), Tab::Learned) => {
                self.learned.clone().map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
            }
            _ if self.selected == Some(Selected::OnScreen) => super::on_screen::page(window, cx),
            _ => match self.versions.clone() {
                Some(versions) => Self::render_versions(versions, cx),
                None => self.render_settings(draft, window, cx),
            },
        };
        let mut detail = div()
            .id("assistant-detail")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.detail_scroll)
            // A few points of room on the left, taken back by the margin, keep a focused field's
            // ring whole, as in Automations.
            .ml(len(-space::SPACE_1))
            .pl(len(space::SPACE_1))
            .child(body)
            .children(
                self.problem
                    .clone()
                    .map(|problem| chrome::problem(problem).pt(len(space::SPACE_2)).text_scale(text::META)),
            );
        if draft {
            detail = detail.child(Self::render_draft_buttons(cx));
        }
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .children(tabs)
            .child(div().relative().flex_1().min_h_0().child(detail).children(chrome::more_below(&self.detail_scroll)))
            .into_any_element()
    }

    fn render_draft_buttons(cx: &mut Context<Self>) -> AnyElement {
        chrome::over_buttons(
            div(),
            chrome::Above::Edge,
            div().flex().justify_end().child(chrome::button_group(
                space::SPACE_3,
                [
                    chrome::button("assistant-cancel", "Cancel", false).on_click(cx.listener(|this, _, window, cx| {
                        this.selected = None;
                        this.keep_pick(window, cx);
                    })),
                    chrome::button("assistant-create", "Create", true)
                        .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                ],
            )),
        )
        .into_any_element()
    }

    /// Who it is and how it talks, what it does in the person's words and the jobs that came of them, and
    /// what runs it. A new one asks what it should do, and who does it; the rest is under More.
    fn render_settings(&self, draft: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1));
        let chosen = persona::find(&self.form.persona);
        // off-scale: a name of a few words fits without scrolling, as an automation's.
        let name = div().flex_none().w(px(240.)).child(chrome::input(&self.name).px(len(space::SPACE_2)));
        let name = slab("Name", None, name.into_any_element(), false);
        if draft {
            rows = rows
                .child(self.render_question(cx))
                .child(self.render_personas(window, cx))
                .child(self.render_more("Its name, how it talks and what runs it", cx));
            if self.more {
                rows = rows.child(name).children(self.render_personality(cx));
                rows = rows.child(slab("Agent", None, self.render_agents(cx), false));
                rows = rows.children(self.render_accounts(cx).map(|accounts| slab("Account", None, accounts, false)));
                rows = rows.children(self.render_engine(cx));
            }
            return rows.into_any_element();
        }
        let assistant = self.picked(cx);
        rows = rows
            .child(slab("Persona", Some(chosen.title.to_owned()), self.render_persona_choice(cx), false))
            .child(name)
            .children(assistant.as_ref().map(|assistant| {
                slab(
                    "On screen",
                    Some("Beside your panes, to write to and answer there.".to_owned()),
                    super::on_screen::choice(&assistant.id, cx),
                    false,
                )
            }))
            .children(assistant.as_ref().map(|assistant| {
                slab(
                    "Where",
                    Some(
                        "In Akyba's windows, or on your Mac over every app, also with no window of Akyba's open."
                            .to_owned(),
                    ),
                    super::on_screen::stage_choice(&assistant.id, cx),
                    false,
                )
            }))
            .child(self.render_box(
                Words::Does,
                "What it does",
                "In your words: what, and when. Save, and it sets itself up and tells you what it will do.",
                cx,
            ))
            .children(self.jobs.clone())
            .child(chrome::heading("Commands on this Mac", None).px_0())
            .children(self.render_commands(cx))
            .child(chrome::heading("Its character", None).px_0())
            .children(self.render_personality(cx))
            .children(self.render_length(cx))
            .children(assistant.as_ref().map(Self::render_sounds))
            .child(chrome::heading("What runs it", None).px_0())
            .child(slab("Agent", None, self.render_agents(cx), false))
            .children(self.render_accounts(cx).map(|accounts| slab("Account", None, accounts, false)))
            .child(self.render_more("Models, the Mac it runs on, and its weekly question", cx));
        if self.more {
            rows = rows
                .children(self.render_engine(cx))
                .children(assistant.as_ref().map(|assistant| Self::render_runs_on(assistant, cx)))
                .children(assistant.map(|assistant| self.render_weekly(assistant.id, cx)));
        }
        rows.into_any_element()
    }

    /// The one thing a new one asks, and what it could be answered with: a click puts it in the box.
    fn render_question(&self, cx: &mut Context<Self>) -> AnyElement {
        let name = self.name.read(cx).value().trim().to_owned();
        let name = if name.is_empty() { "it".to_owned() } else { name };
        let picked = cx.weak_entity();
        let examples = example_rows(&self.examples, move |example, window, cx| {
            let _ = picked.update(cx, |this, cx| {
                let typed = this.instructions.read(cx).value().trim_end().to_owned();
                // Another joins what's there, on a line of its own.
                let words = if typed.is_empty() { format!("{example}.") } else { format!("{typed}\n{example}.") };
                this.instructions.update(cx, |field, cx| {
                    field.set_value(words, window, cx);
                    field.focus(window, cx);
                });
                this.set_aside_words(cx);
                cx.notify();
            });
        });
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(slab_title(
                format!("What should {name} do for you?"),
                Some("In your words: what, and when. It does that and nothing else.".to_owned()),
            ))
            .child(chrome::text_area(&self.instructions, None))
            .child(examples)
            .into_any_element()
    }

    /// How much of its persona's character it shows, or the person's own words, with their box.
    fn render_personality(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let values: Vec<chrome::Choice> = Level::ALL.iter().map(|level| chrome::Choice::new(level.name())).collect();
        let chosen = Level::ALL.iter().position(|level| *level == self.form.level).unwrap_or(1);
        let view = cx.weak_entity();
        let choice = chrome::choice("assistant-level", &values, chosen, None, move |index, _, cx| {
            let _ = view.update(cx, |this, cx| this.pick_level(Level::ALL[index], cx));
        });
        let name = persona::find(&self.form.persona).name;
        let detail = match self.form.level {
            Level::Subtle => format!("A touch of {name}'s character."),
            Level::Balanced => format!("{name}'s character, easy to notice and never in the way."),
            Level::Expressive => format!("All of {name}'s character."),
            Level::Own => format!("{name}'s character is off."),
        };
        let mut rows = vec![slab("Personality", Some(detail), choice, false)];
        if self.form.level == Level::Own {
            let detail = "In your words. What it may do and what it asks you first stay the same.";
            rows.push(self.render_box(Words::Talks, "How it talks", detail, cx));
        }
        rows
    }

    /// How long its messages are, or the person's own words, with their box: as Personality is chosen.
    fn render_length(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let levels = length::Level::ALL;
        let values: Vec<chrome::Choice> = levels.iter().map(|level| chrome::Choice::new(level.name())).collect();
        let chosen = levels.iter().position(|level| *level == self.form.length).unwrap_or(0);
        let view = cx.weak_entity();
        let choice = chrome::choice("assistant-length", &values, chosen, None, move |index, _, cx| {
            let _ = view.update(cx, |this, cx| this.pick_length(levels[index], cx));
        });
        // My own needs no line: its box, right under it, says the rest.
        let detail = match self.form.length {
            length::Level::Normal => Some("As long as it takes."),
            length::Level::Short => Some("Much shorter: one or two sentences for each thing."),
            length::Level::Shortest => Some("Only what you can act on, a line for each thing."),
            length::Level::Own => None,
        };
        let mut rows = vec![slab("Length", detail.map(str::to_owned), choice, false)];
        if self.form.length == length::Level::Own {
            let detail = "In your words. Who, what's asked of you, when, links and drafts always stay.";
            rows.push(self.render_box(Words::Length, "How long it writes", detail, cx));
        }
        rows
    }

    /// Its versions, under the way back to its settings.
    fn render_versions(versions: Entity<super::versions::Versions>, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .child(div().flex().child(chrome::button("assistant-versions-back", "Back to settings", false).on_click(
                cx.listener(|this, _, window, cx| {
                    this.versions = None;
                    // What came back is in the boxes and choices too.
                    let selected = this.selected.clone();
                    this.select(selected, window, cx);
                }),
            )))
            .child(versions)
            .into_any_element()
    }

    /// Opens the versions of the picked one.
    fn open_versions(&mut self, cx: &mut Context<Self>) {
        let Some(Selected::Assistant(id)) = self.selected.clone() else { return };
        self.versions = Some(cx.new(|cx| super::versions::Versions::new(id, cx)));
        self.detail_scroll.set_offset(gpui_kit::point(px(0.), px(0.)));
        cx.notify();
    }

    /// A box in the person's words. Once it has others than are kept, Save and the way back stand under it.
    fn render_box(
        &self,
        which: Words,
        title: &'static str,
        detail: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let made = self.selected != Some(Selected::Draft);
        let (back, save) = match which {
            Words::Does => ("assistant-words-back", "assistant-words-save"),
            Words::Talks => ("assistant-talk-back", "assistant-talk-save"),
            Words::Length => ("assistant-length-back", "assistant-length-save"),
            Words::Allowed => ("assistant-allowed-back", "assistant-allowed-save"),
            Words::Never => ("assistant-never-back", "assistant-never-save"),
        };
        let buttons = (made && self.changed_words(which, cx).is_some()).then(|| {
            div().flex().justify_end().child(chrome::button_group(
                space::SPACE_3,
                [
                    chrome::button(back, "Discard changes", false).on_click(cx.listener(move |this, _, window, cx| {
                        let Some((id, _)) = this.changed_words(which, cx) else { return };
                        let kept = this.kept_words.get(&(id, which)).cloned().unwrap_or_default();
                        this.field(which).update(cx, |field, cx| field.set_value(kept, window, cx));
                        this.set_aside_words(cx);
                        cx.notify();
                    })),
                    chrome::button(save, "Save", true)
                        .on_click(cx.listener(move |this, _, window, cx| this.save_words(which, window, cx))),
                ],
            ))
        });
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(len(space::SPACE_6))
                    .child(slab_title(title.to_owned(), Some(detail.to_owned())))
                    .children((made && which == Words::Does).then(|| {
                        chrome::button("assistant-versions", "Versions", false)
                            .on_click(cx.listener(|this, _, _, cx| this.open_versions(cx)))
                    })),
            )
            .child(chrome::text_area(self.field(which), None))
            .children(buttons)
            .into_any_element()
    }

    /// The commands it may run without asking, those it never runs, and where they run. Anything else it
    /// asks you first, in the conversation.
    fn render_commands(&self, cx: &mut Context<Self>) -> [AnyElement; 3] {
        // off-scale: a folder's path fits, as the name's field does.
        let folder = div().flex_none().w(px(240.)).child(chrome::input(&self.folder).px(len(space::SPACE_2)));
        [
            self.render_box(
                Words::Allowed,
                "Commands it may run",
                "A line each, as you'd type it; * is any value in a word. Anything else asks you first.",
                cx,
            ),
            self.render_box(
                Words::Never,
                "Never",
                "A line each, also with more after it. Refused even when you say yes.",
                cx,
            ),
            slab(
                "Folder",
                Some("Where they run. Empty for your home folder.".to_owned()),
                folder.into_any_element(),
                false,
            ),
        ]
    }

    /// The fold over what few change.
    fn render_more(&self, holds: &'static str, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("assistant-more")
            .cursor_pointer()
            .child(
                chrome::slab(false)
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .child(chrome::fold_chevron(self.more))
                    .child(slab_title("More".to_owned(), Some(holds.to_owned()))),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.more = !this.more;
                cx.notify();
            }))
            .into_any_element()
    }

    /// The models it talks and sorts with.
    fn render_engine(&self, cx: &mut Context<Self>) -> [AnyElement; 3] {
        [
            slab(
                "Model",
                Some("For talking and its jobs.".to_owned()),
                self.render_models("assistant-model", Models::Main, cx),
                false,
            ),
            slab(
                "Model for sorting",
                Some("Sorts what comes in: a small one is enough.".to_owned()),
                self.render_models("assistant-triage-model", Models::Sorting, cx),
                false,
            ),
            slab(
                "Model for news",
                Some("Tells you what its jobs found: a light one is enough.".to_owned()),
                self.render_models("assistant-news-model", Models::News, cx),
                false,
            ),
        ]
    }

    /// Its own sounds: as Settings has them for every assistant, or on or off for this one.
    fn render_sounds(assistant: &Assistant) -> AnyElement {
        const CHOICES: [Option<bool>; 3] = [None, Some(true), Some(false)];
        let values = [chrome::Choice::new("As in Settings"), chrome::Choice::new("On"), chrome::Choice::new("Off")];
        let chosen = CHOICES.iter().position(|choice| *choice == assistant.notify.sounds).unwrap_or(0);
        let id = assistant.id.clone();
        let choice = chrome::choice("assistant-sounds", &values, chosen, None, move |index, _, cx| {
            super::sound(&id, CHOICES[index], cx);
        });
        let everyone = crate::settings::load().assistant_sounds;
        let detail = match assistant.notify.sounds {
            None if everyone => "On, as for every assistant. Quiet in its quiet hours.",
            None => "Off, as for every assistant.",
            Some(true) => "Its own, when you carry it and when it tells you something. Quiet in its quiet hours.",
            Some(false) => "None for this one.",
        };
        slab("Sounds", Some(detail.to_owned()), choice, false)
    }

    fn render_weekly(&self, id: String, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let control = chrome::switch("assistant-asks-weekly", self.asks_weekly, move |on, _, cx| {
            let on = *on;
            let _ = view.update(cx, |this, cx| {
                this.asks_weekly = on;
                super::ask_weekly(&id, on, cx);
                cx.notify();
            });
        });
        let detail = "Only from what you write and do here. Nothing is kept until you say so.";
        slab("Ask me once a week what to remember", Some(detail.to_owned()), control.into_any_element(), false)
    }

    /// The twelve personas in a strip, and under it who the picked one is and how it may sound.
    fn render_personas(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let chosen = persona::find(&self.form.persona);
        let tiles = persona::PERSONAS.iter().enumerate().map(|(index, known)| {
            let (picked, key) = (known.key == chosen.key, known.key);
            let tile = div()
                .id(("assistant-persona", index))
                .flex()
                .flex_1()
                .justify_center()
                .py(len(space::SPACE_1))
                .cursor_pointer();
            // Picked as a group row or a day is: the stronger fill, a fainter one under the pointer.
            chrome::picked_fill(tile, picked)
                .child(if picked { moving(key, window, cx) } else { portrait(key, PICKER_PORTRAIT, window, cx) })
                .tooltip(chrome::tip(known.name))
                .on_click(cx.listener(move |this, _, window, cx| this.pick_persona(key, window, cx)))
        });
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(div().flex().children(tiles))
            .child(slab_title(
                format!("{}, {}", chosen.name, lower_first(chosen.title)),
                Some(format!("“{}”", chosen.sounds)),
            ))
            .into_any_element()
    }

    /// An assistant's persona, as a dropdown.
    fn render_persona_choice(&self, cx: &mut Context<Self>) -> AnyElement {
        let values: Vec<chrome::Choice> =
            persona::PERSONAS.iter().map(|known| chrome::Choice::new(known.name)).collect();
        let chosen = persona::PERSONAS.iter().position(|known| known.key == self.form.persona).unwrap_or(0);
        let view = cx.weak_entity();
        chrome::choice("assistant-persona-choice", &values, chosen, None, move |index, window, cx| {
            let key = persona::PERSONAS[index].key;
            let _ = view.update(cx, |this, cx| this.pick_persona(key, window, cx));
        })
    }

    /// The agents ready on this Mac, as a dropdown, each by its mark and name.
    fn render_agents(&self, cx: &mut Context<Self>) -> AnyElement {
        let ready = crate::agents::agent_choice::ready(cx);
        let values: Vec<chrome::Choice> = ready.iter().copied().map(chrome::Choice::agent).collect();
        let chosen = ready.iter().position(|agent| *agent == self.form.engine.agent).unwrap_or(0);
        let view = cx.weak_entity();
        chrome::choice("assistant-agent", &values, chosen, None, move |index, _, cx| {
            let agent = ready[index];
            let _ = view.update(cx, |this, cx| {
                this.set(
                    |form| {
                        // Accounts and models are the agent's own: another agent starts on its defaults.
                        if form.engine.agent != agent {
                            form.engine = Engine { agent, ..Engine::default() };
                        }
                    },
                    cx,
                );
                if this.selected == Some(Selected::Draft) {
                    this.read_examples(cx);
                }
            });
        })
    }

    /// A model of the agent's, as a dropdown: its default (for news, the sorting one), then its own
    /// models by family. One saved that the list no longer has stays, by its id.
    fn render_models(&self, id: &'static str, which: Models, cx: &mut Context<Self>) -> AnyElement {
        let saved = match which {
            Models::Main => &self.form.engine.model,
            Models::Sorting => &self.form.engine.triage_model,
            Models::News => &self.form.engine.news_model,
        };
        let mut known = self
            .models
            .iter()
            .find(|(agent, _)| *agent == self.form.engine.agent)
            .map(|(_, models)| models.clone())
            .unwrap_or_default();
        if let Some(saved) = saved
            && !known.iter().any(|model| model.id == *saved)
        {
            let name = models::name_of(&known, saved);
            known.insert(0, models::Model { id: saved.clone(), name, family: String::new() });
        }
        let ids: Vec<Option<String>> =
            std::iter::once(None).chain(known.iter().map(|model| Some(model.id.clone()))).collect();
        let first = if which == Models::News { "Like sorting" } else { "Agent's default" };
        let values: Vec<chrome::Choice> = std::iter::once(chrome::Choice::new(first))
            .chain(known.into_iter().map(|model| {
                let choice = chrome::Choice::new(model.name);
                if model.family.is_empty() { choice } else { choice.in_section(model.family) }
            }))
            .collect();
        let chosen = ids.iter().position(|id| id == saved).unwrap_or(0);
        let view = cx.weak_entity();
        chrome::choice(id, &values, chosen, None, move |index, _, cx| {
            let model = ids[index].clone();
            let _ = view.update(cx, |this, cx| {
                this.set(
                    |form| match which {
                        Models::Main => form.engine.model = model,
                        Models::Sorting => form.engine.triage_model = model,
                        Models::News => form.engine.news_model = model,
                    },
                    cx,
                );
            });
        })
    }

    /// The account it runs on, when the agent has more than one.
    fn render_accounts(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let settings = crate::settings::load();
        let agent = self.form.engine.agent;
        let default = crate::agents::accounts::default_for(agent, &settings);
        let accounts = crate::agents::accounts::of(agent, &settings);
        if accounts.len() < 2 {
            return None;
        }
        let default_name = accounts.iter().find(|choice| choice.id == default).map(|choice| choice.name.clone());
        let ids: Vec<Option<String>> =
            std::iter::once(None).chain(accounts.iter().map(|choice| Some(choice.id.clone()))).collect();
        let values: Vec<chrome::Choice> =
            std::iter::once(chrome::Choice::new(format!("Default ({})", default_name.unwrap_or_default())))
                .chain(accounts.into_iter().map(|choice| chrome::Choice::new(choice.name)))
                .collect();
        let current = ids.iter().position(|id| *id == self.form.engine.account).unwrap_or(0);
        let view = cx.weak_entity();
        Some(chrome::choice("assistant-account", &values, current, None, move |index, _, cx| {
            let account = ids[index].clone();
            let _ = view.update(cx, |this, cx| this.set(|form| form.engine.account = account, cx));
        }))
    }

    /// Where it runs: this Mac, or a linked one it moves to, with everything it knows.
    fn render_runs_on(assistant: &Assistant, cx: &mut Context<Self>) -> AnyElement {
        let linked = crate::machines::linked(cx);
        if linked.is_empty() {
            return slab(
                "Runs on",
                Some("Link another Mac in Settings to move it there.".to_owned()),
                quiet_words("This Mac").into_any_element(),
                false,
            );
        }
        let values: Vec<chrome::Choice> = std::iter::once(chrome::Choice::new("This Mac"))
            .chain(linked.iter().map(|(_, name)| chrome::Choice::new(name.clone())))
            .collect();
        let (view, id, name) = (cx.weak_entity(), assistant.id.clone(), assistant.name.clone());
        let control = chrome::choice("assistant-runs-on", &values, 0, None, move |index, window, cx| {
            let Some((machine, there)) = index.checked_sub(1).and_then(|at| linked.get(at)).cloned() else { return };
            let (view, id) = (view.clone(), id.clone());
            chrome::confirm(
                format!("Move {name} to {there}?"),
                "It moves with its conversation, what it learned and its memory, and runs there from then on.",
                "Move",
                move |_, cx| {
                    let view = view.clone();
                    super::move_to(
                        &id,
                        machine,
                        move |why, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.problem = Some(why);
                                cx.notify();
                            });
                        },
                        cx,
                    );
                },
                window,
                cx,
            );
        });
        slab("Runs on", Some("Its runs, its sources and its memory stay on one Mac.".to_owned()), control, false)
    }

    /// Saves an assistant to a file to give to someone: who it is and how it's set up, never its
    /// conversation, memory or sign-ins.
    fn export(assistant: &Assistant, window: &mut Window, cx: &mut Context<Self>) {
        let folder = dirs_home().join("Downloads");
        let path = cx.prompt_for_new_path(&folder, Some(&format!("{}.akyba-assistant.json", assistant.name)));
        let exporting = super::export(&assistant.id, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else { return };
            let written = match exporting.await {
                Ok(text) => {
                    cx.background_spawn(async move { std::fs::write(&path, text).map_err(|error| error.to_string()) })
                        .await
                }
                Err(why) => Err(why),
            };
            if let Err(why) = written {
                let _ = this.update(cx, |this, cx| {
                    this.problem = Some(format!("It couldn't be exported: {why}"));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Makes an assistant of a file someone gave you.
    fn import(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let read = cx.background_spawn(async move { std::fs::read_to_string(path) }).await;
            let imported = match read {
                Ok(text) => match this.update(cx, |_, cx| super::import(text, cx)) {
                    Ok(importing) => importing.await,
                    Err(_) => return,
                },
                Err(error) => Err(error.to_string()),
            };
            let _ = this.update(cx, |this, cx| {
                match imported {
                    Ok(()) => this.problem = None,
                    Err(why) => this.problem = Some(format!("It couldn't be imported: {why}")),
                }
                super::refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// No assistants yet: what one is, and how to make one.
    fn render_empty(cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(len(space::SPACE_4))
            .child(
                div()
                    .max_w(px(520.)) // off-scale: a sentence's measure, as Automations' empty one
                    .text_center()
                    .text_scale(text::BODY)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("An assistant watches your mail, chat and tracker, and does what you ask in your own words, when you want it."),
            )
            .child(
                chrome::button("assistant-first", "New assistant", true)
                    .on_click(cx.listener(|this, _, window, cx| this.select(Some(Selected::Draft), window, cx))),
            )
            .into_any_element()
    }
}

impl Render for AssistantsView {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = div().flex().w_full().h(chrome::dialog_room(window, px(540.)));
        if cx.try_global::<super::Shown>().is_none() {
            return frame
                .child(
                    div()
                        .text_scale(text::LABEL)
                        .text_color(theme::color(color::INK_MUTED))
                        .child("Reading the assistants…"),
                )
                .into_any_element();
        }
        if super::shown(cx).0.is_empty() && self.selected != Some(Selected::Draft) {
            return frame.child(Self::render_empty(cx)).into_any_element();
        }
        frame
            .gap(len(space::SPACE_5))
            .child(self.render_list(window, cx))
            .child(div().w(px(1.)).h_full().bg(chrome::line::inside()))
            .child(self.render_detail(window, cx))
            .into_any_element()
    }
}

/// What an assistant's line marks at its end: working, waiting on you, said something unread, or a
/// source failing; nothing while it's caught up.
pub fn line_state(row: &Row) -> Option<AgentState> {
    if row.problem.is_some() {
        Some(AgentState::Error)
    } else if row.waiting > 0 || row.mood == Mood::NeedsYou {
        Some(AgentState::NeedsYou)
    } else if row.working {
        Some(AgentState::Working)
    } else if row.unread > 0 {
        Some(AgentState::YourTurn)
    } else {
        None
    }
}

/// A persona's still portrait, `points` square; an empty square of that size while it's read.
pub fn portrait(persona_key: &str, points: f32, window: &Window, cx: &mut App) -> AnyElement {
    let image = sprites::portrait(persona_key, points, window.scale_factor(), cx);
    div().flex_none().size(px(points)).children(image.map(|image| img(image).size_full())).into_any_element()
}

/// The picked persona's picture, which moves.
fn moving(persona_key: &str, window: &Window, cx: &mut App) -> AnyElement {
    let look = sprites::Picture::Mood(Mood::Done);
    let image = sprites::picture(persona_key, look, PICKER_PORTRAIT, window.scale_factor(), cx);
    let picture = image.map(|image| img(image).id("assistant-persona-picture").size_full());
    div().flex_none().size(px(PICKER_PORTRAIT)).children(picture).into_any_element()
}

/// A line of the list: Settings' section row, as Automations' lines are.
fn list_row(id: impl Into<gpui_kit::ElementId>, selected: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    chrome::list_item(id, selected).justify_start().px(len(space::SPACE_2))
}

/// What could be asked, a line each; `pick` gets the one clicked. Their room is there while they're read,
/// so nothing under them moves when they come.
pub fn example_rows(
    examples: &[&'static str],
    pick: impl Fn(&'static str, &mut Window, &mut App) + Clone + 'static,
) -> AnyElement {
    let rows = examples.iter().enumerate().map(|(index, example)| {
        let (example, pick) = (*example, pick.clone());
        list_row(("assistant-example", index), false)
            .child(chrome::icon("plus", icon::SM, theme::color(color::INK_MUTED)))
            .child(div().flex_1().min_w_0().truncate().child(example))
            .on_click(move |_, window, cx| pick(example, window, cx))
    });
    div()
        .flex()
        .flex_col()
        .children(rows)
        .children((examples.len()..COUNT).map(|_| div().flex_none().h(len(chrome::CONTROL_HEIGHT))))
        .into_any_element()
}

fn line_name(name: String, tag: Option<&'static str>) -> gpui_kit::Div {
    chrome::row_words(chrome::name_with_tag(name, tag.map(SharedString::from))).flex_1().text_color(chrome::row_name())
}

/// "the perfectionist", inside a sentence.
fn lower_first(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(|first| first.to_lowercase().chain(letters).collect()).unwrap_or_default()
}

fn quiet_words(words: &'static str) -> gpui_kit::Div {
    div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child(words)
}

/// A switch's id, which must live as long as the app: one per server, made once.
pub fn leak(id: String) -> &'static str {
    use std::sync::Mutex;
    static MADE: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(known) = made.iter().find(|known| **known == id) {
        return known;
    }
    let leaked: &'static str = Box::leak(id.into_boxed_str());
    made.push(leaked);
    leaked
}

/// A setting, as Automations draws its: its title and line on the left, its control on the right,
/// or under them when `wide`.
pub fn slab(title: &'static str, detail: Option<String>, control: AnyElement, wide: bool) -> AnyElement {
    if wide {
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(slab_title(title.to_owned(), detail))
            .child(control)
            .into_any_element()
    } else {
        slab_owned(title.to_owned(), detail, control)
    }
}

pub fn slab_owned(title: String, detail: Option<String>, control: AnyElement) -> AnyElement {
    chrome::slab(false)
        .flex()
        .items_center()
        .justify_between()
        .gap(len(space::SPACE_6))
        .child(slab_title(title, detail))
        .child(control)
        .into_any_element()
}

pub fn slab_title(title: String, detail: Option<String>) -> gpui_kit::Div {
    chrome::slab_words()
        .child(
            div()
                .text_scale(text::LABEL)
                .line_height(px(text::LABEL.line_height))
                .font_weight(theme::name_weight())
                .child(title),
        )
        .children(detail.filter(|detail| !detail.is_empty()).map(|detail| {
            div()
                .text_scale(text::META)
                .line_height(px(text::META.line_height))
                .text_color(theme::color(color::INK_MUTED))
                .child(detail)
        }))
}

/// Which of an assistant's tabs Assistants opens on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Conversation,
    Settings,
}

/// The person's home folder, where Downloads is.
fn dirs_home() -> std::path::PathBuf {
    std::env::var_os("HOME").map_or_else(std::env::temp_dir, std::path::PathBuf::from)
}

/// Opens Assistants, on `picked`'s conversation when it's given.
pub fn open(picked: Option<String>, window: &mut Window, cx: &mut App) {
    open_on(picked, Page::Conversation, window, cx);
}

/// Opens Assistants on `picked` (or the first), at `page`.
pub fn open_on(picked: Option<String>, page: Page, window: &mut Window, cx: &mut App) {
    super::refresh(cx);
    let view = cx.new(|cx| AssistantsView::new(picked, page, window, cx));
    let search = view.read(cx).search.clone();
    chrome::open_dialog_at(&search, window, cx, move |dialog, _, _| {
        chrome::dialog(dialog, "Assistants", akyba_design::size::DIALOG_LARGE, view.clone())
    });
}
