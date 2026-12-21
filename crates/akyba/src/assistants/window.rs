//! Assistants: the window where they're made and changed, built as Automations is. The list on the
//! left, under a search, each by its persona's portrait, its name and its state's square; the one
//! picked on the right, its settings saved as they're changed, in two tabs: Settings (who it is,
//! what runs it, when it speaks) and Connections (the MCP servers it may use, what it watches, and
//! what each tool may do). A new one starts from a persona, whose name and instructions it takes
//! until they're changed. It's the same for Claude Code, Codex and Antigravity: the agent is one
//! setting among the others.

use std::collections::HashMap;

use akyba_core::agents::Agent;
use akyba_core::agents::models;
use akyba_core::agents::routines::{self, Day, Schedule};
use akyba_core::agents::state::AgentState;
use akyba_core::assistants::catalogue::{Auth, Server};
use akyba_core::assistants::connections;
use akyba_core::assistants::oauth::Client;
use akyba_core::assistants::persona::{self, Mood};
use akyba_core::assistants::policy::{self, Policy, Tool};
use akyba_core::assistants::service::Row;
use akyba_core::assistants::{Assistant, Engine, NotifyPolicy, Source};
use akyba_design::{color, icon, space, text};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
    actions, div, img, prelude::FluentBuilder as _, px,
};

use super::sprites;
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

actions!(assistants, [PauseAssistant, ExportAssistant, DeleteAssistant]);

/// How big a persona's portrait is on a line of the list, and in the persona picker.
pub const LINE_PORTRAIT: f32 = 20.;
const PICKER_PORTRAIT: f32 = 56.;
/// How many personas stand side by side in the picker.
const PICKER_COLUMNS: u16 = 6;

/// How often a digest comes: once at its time, or every few hours from it.
const OFTEN: [Option<u32>; 4] = [Some(1), Some(2), Some(3), None];
/// How often a source is looked at, in minutes.
const LOOKS: [u32; 5] = [5, 10, 15, 30, 60];

fn often_words(every: Option<u32>) -> String {
    match every {
        None => "Once a day".to_owned(),
        Some(1) => "Every hour".to_owned(),
        Some(hours) => format!("Every {hours} hours"),
    }
}

/// What the right side shows.
#[derive(Clone, PartialEq, Eq)]
enum Selected {
    Assistant(String),
    Draft,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Conversation,
    Settings,
    Connections,
    Learned,
}

/// The picked assistant's settings that aren't typed.
#[derive(Clone)]
struct Form {
    persona: String,
    engine: Engine,
    days: Vec<Day>,
    every: Option<u32>,
    status: bool,
    quiet: bool,
    quiet_silent: bool,
}

impl Form {
    fn new(agent: Agent) -> Self {
        let notify = NotifyPolicy::default();
        Self {
            persona: persona::PERSONAS[0].key.to_owned(),
            engine: Engine { agent, ..Engine::default() },
            days: notify.digest.days,
            every: notify.digest.every,
            status: notify.status.is_some(),
            quiet: false,
            quiet_silent: false,
        }
    }
}

/// A source being added: its server, its tool and how often it's looked at.
#[derive(Clone, Default)]
struct NewSource {
    server: Option<String>,
    tool: Option<String>,
    every: u32,
}

pub struct AssistantsView {
    selected: Option<Selected>,
    tab: Tab,
    search: Entity<InputState>,
    name: Entity<InputState>,
    instructions: Entity<TextareaState>,
    digest_at: Entity<InputState>,
    digest_until: Entity<InputState>,
    status_at: Entity<InputState>,
    quiet_from: Entity<InputState>,
    quiet_to: Entity<InputState>,
    source_label: Entity<InputState>,
    form: Form,
    /// Set while the fields are filled from a pick, so filling them isn't saved as an edit.
    filling: bool,
    problem: Option<String>,
    /// The header's ⋯ is open.
    menu: bool,
    models: Vec<(Agent, Vec<models::Model>)>,
    /// The servers there are to give, and those that have signed in.
    servers: Vec<Server>,
    signed: Vec<String>,
    /// The server being signed in to, while the browser has it.
    signing: Option<String>,
    /// Each server's tools as it listed them, by its name; none while they're asked for.
    tools: HashMap<String, Option<Result<Vec<Tool>, String>>>,
    new_source: NewSource,
    /// The server being added: a preset by its place in `PRESETS`, or by its address after them.
    new_server: usize,
    server_address: Entity<InputState>,
    client_id: Entity<InputState>,
    client_secret: Entity<InputState>,
    list_scroll: gpui_kit::ScrollHandle,
    detail_scroll: gpui_kit::ScrollHandle,
    /// The picked assistant's conversation and what it learned, made when their tab is first shown.
    conversation: Option<Entity<super::conversation::Conversation>>,
    learned: Option<Entity<super::learned::Learned>>,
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
        let instructions = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder("e.g. Tell me at once when someone waits on me").auto_grow(4, 10)
        });
        let digest_at = field(window, cx, "08:00", "08:00");
        let digest_until = field(window, cx, "18:00", "24:00");
        let status_at = field(window, cx, "09:00", "09:00");
        let quiet_from = field(window, cx, "22:00", "22:00");
        let quiet_to = field(window, cx, "07:00", "07:00");
        let source_label = field(window, cx, "", "e.g. Mail");
        let server_address = field(window, cx, "", "https://mcp.example.com/mcp");
        let client_id = field(window, cx, "", "Client ID");
        let client_secret = field(window, cx, "", "Client secret, if it has one");
        let mut subscriptions: Vec<Subscription> =
            [&name, &digest_at, &digest_until, &status_at, &quiet_from, &quiet_to]
                .into_iter()
                .map(|state| {
                    cx.subscribe(state, |this, _, event: &InputEvent, cx| {
                        if matches!(event, InputEvent::Change) {
                            this.edited(cx);
                        }
                    })
                })
                .collect();
        subscriptions.push(cx.subscribe(&instructions, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.edited(cx);
            }
        }));
        subscriptions.push(cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()));
        subscriptions.push(cx.subscribe(&source_label, |_, _, _: &InputEvent, cx| cx.notify()));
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
            digest_at,
            digest_until,
            status_at,
            quiet_from,
            quiet_to,
            source_label,
            form: Form::new(crate::agents::agent_choice::current(cx)),
            filling: false,
            problem: None,
            menu: false,
            models: vec![(Agent::Claude, models::claude())],
            servers: super::servers(cx),
            signed: Vec::new(),
            signing: None,
            tools: HashMap::new(),
            new_source: NewSource { every: LOOKS[0], ..NewSource::default() },
            new_server: 0,
            server_address,
            client_id,
            client_secret,
            list_scroll: gpui_kit::ScrollHandle::new(),
            detail_scroll: gpui_kit::ScrollHandle::new(),
            conversation: None,
            learned: None,
            _subscriptions: subscriptions,
        };
        Self::load_models(cx);
        Self::load_servers(cx);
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

    /// Reads the servers again, and which have signed in.
    fn load_servers(cx: &mut Context<Self>) {
        let reading = super::reload(cx);
        cx.spawn(async move |this, cx| {
            let servers = reading.await;
            let signing = cx.update(|cx| super::signed_in(servers.clone(), cx));
            let signed = signing.await;
            let _ = this.update(cx, |this, cx| {
                this.servers = servers;
                this.signed = signed;
                // Asked before the servers were known, they may have answered that a server isn't
                // there: ask again.
                this.tools.clear();
                if let Some(assistant) = this.picked(cx) {
                    for server in &assistant.servers {
                        this.ask_tools(server, cx);
                    }
                }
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
            Some(Selected::Draft) => true,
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
        self.filling = true;
        let defaults = NotifyPolicy::default();
        let notify = assistant.as_ref().map_or(&defaults, |assistant| &assistant.notify);
        let status_at = notify.status.as_ref().map_or_else(|| "09:00".to_owned(), |status| status.at.clone());
        let [quiet_from, quiet_to] =
            notify.quiet_hours.clone().unwrap_or_else(|| ["22:00".to_owned(), "07:00".to_owned()]);
        let fields = [
            (&self.digest_at, notify.digest.at.clone()),
            (&self.digest_until, notify.digest.until.clone().unwrap_or_default()),
            (&self.status_at, status_at),
            (&self.quiet_from, quiet_from),
            (&self.quiet_to, quiet_to),
        ];
        for (field, value) in fields {
            field.update(cx, |field, cx| field.set_value(value, window, cx));
        }
        self.form = match &assistant {
            Some(assistant) => Form {
                persona: persona::find(&assistant.persona).key.to_owned(),
                engine: assistant.engine.clone(),
                days: notify.digest.days.clone(),
                every: notify.digest.every,
                status: notify.status.is_some(),
                quiet: notify.quiet_hours.is_some(),
                quiet_silent: notify.quiet_means_silent,
            },
            None => Form::new(crate::agents::agent_choice::current(cx)),
        };
        let name = assistant.as_ref().map_or_else(|| persona::PERSONAS[0].name.to_owned(), |a| a.name.clone());
        self.name.update(cx, |field, cx| field.set_value(name, window, cx));
        let fresh = persona::PERSONAS[0].instructions.to_owned();
        let words = if assistant.is_some() { String::new() } else { fresh };
        self.instructions.update(cx, |field, cx| field.set_value(words, window, cx));
        if let Some(assistant) = &assistant {
            let reading = super::instructions(&assistant.id, cx);
            let id = assistant.id.clone();
            cx.spawn_in(window, async move |this, cx| {
                let words = reading.await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.selected == Some(Selected::Assistant(id)) {
                        this.filling = true;
                        this.instructions.update(cx, |field, cx| field.set_value(words, window, cx));
                        this.filling = false;
                    }
                });
            })
            .detach();
            let known: Vec<String> = assistant
                .servers
                .iter()
                .filter(|server| self.servers.iter().any(|known| known.name == **server))
                .cloned()
                .collect();
            for server in known {
                self.ask_tools(&server, cx);
            }
        }
        self.filling = false;
        self.selected = selected;
        self.problem = None;
        self.menu = false;
        self.new_source = NewSource { every: LOOKS[0], ..NewSource::default() };
        self.show_tab(window, cx);
        cx.notify();
    }

    /// Makes the picked assistant's conversation, or what it learned, when its tab shows and it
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
            _ => {}
        }
    }

    /// Asks a server for its tools, once.
    fn ask_tools(&mut self, server: &str, cx: &mut Context<Self>) {
        if self.tools.contains_key(server) {
            return;
        }
        self.tools.insert(server.to_owned(), None);
        let (asking, server) = (super::tools(server, cx), server.to_owned());
        cx.spawn(async move |this, cx| {
            let tools = asking.await;
            let _ = this.update(cx, |this, cx| {
                this.tools.insert(server, Some(tools));
                cx.notify();
            });
        })
        .detach();
    }

    /// The digest's schedule as the fields have it.
    fn digest(&self, cx: &App) -> Schedule {
        let days = Day::ALL.into_iter().filter(|day| self.form.days.contains(day)).collect();
        let until = self.digest_until.read(cx).value().trim().to_owned();
        let until = (self.form.every.is_some() && !until.is_empty() && until != "24:00").then_some(until);
        Schedule { days, at: self.digest_at.read(cx).value().trim().to_owned(), every: self.form.every, until }
    }

    /// `assistant` with what the fields say.
    fn with_fields(&self, mut assistant: Assistant, cx: &App) -> Assistant {
        self.name.read(cx).value().trim().clone_into(&mut assistant.name);
        assistant.persona.clone_from(&self.form.persona);
        assistant.engine = self.form.engine.clone();
        let digest = self.digest(cx);
        let status = self.form.status.then(|| Schedule {
            at: self.status_at.read(cx).value().trim().to_owned(),
            every: None,
            until: None,
            ..digest.clone()
        });
        let quiet = self.form.quiet.then(|| {
            [self.quiet_from.read(cx).value().trim().to_owned(), self.quiet_to.read(cx).value().trim().to_owned()]
        });
        assistant.notify =
            NotifyPolicy { digest, status, quiet_hours: quiet, quiet_means_silent: self.form.quiet_silent };
        assistant
    }

    /// A field changed: an assistant saves it at once, when it reads; a new one waits for Add.
    fn edited(&mut self, cx: &mut Context<Self>) {
        if self.filling {
            return;
        }
        let Some(assistant) = self.picked(cx) else {
            cx.notify();
            return;
        };
        let assistant = self.with_fields(assistant, cx);
        self.problem = assistant.problem();
        if self.problem.is_none() {
            self.save(assistant, cx);
        }
        cx.notify();
    }

    /// Saves an assistant as it now is, with its instructions.
    fn save(&self, assistant: Assistant, cx: &mut Context<Self>) {
        let words = self.instructions.read(cx).value().trim().to_owned();
        let view = cx.weak_entity();
        super::save(
            assistant,
            Some(words),
            move |saved, cx| {
                if let Err(why) = saved {
                    let _ = view.update(cx, |this, cx| {
                        this.problem = Some(why);
                        cx.notify();
                    });
                }
            },
            cx,
        );
    }

    /// Changes what isn't typed, then saves it as an edit.
    fn set(&mut self, change: impl FnOnce(&mut Form), cx: &mut Context<Self>) {
        change(&mut self.form);
        self.edited(cx);
    }

    /// Changes the picked assistant's connections (servers, sources, tools), and saves it.
    fn change(&mut self, change: impl FnOnce(&mut Assistant), cx: &mut Context<Self>) {
        let Some(mut assistant) = self.picked(cx) else { return };
        change(&mut assistant);
        let assistant = self.with_fields(assistant, cx);
        self.problem = assistant.problem();
        if self.problem.is_none() {
            self.save(assistant, cx);
        }
        cx.notify();
    }

    /// A new one's persona: its name and instructions follow while they're still the last persona's.
    fn pick_persona(&mut self, key: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let (before, after) = (persona::find(&self.form.persona), persona::find(key));
        if self.selected == Some(Selected::Draft) {
            self.filling = true;
            let name = self.name.read(cx).value().trim().to_owned();
            if name.is_empty() || name == before.name {
                self.name.update(cx, |field, cx| field.set_value(after.name, window, cx));
            }
            let words = self.instructions.read(cx).value().trim().to_owned();
            if words.is_empty() || words == before.instructions {
                self.instructions.update(cx, |field, cx| field.set_value(after.instructions, window, cx));
            }
            self.filling = false;
        }
        self.set(|form| key.clone_into(&mut form.persona), cx);
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = crate::git::worktrees_view::now();
        let fresh = Assistant::new(String::new(), "", self.form.engine.agent, now);
        let assistant = self.with_fields(fresh, cx);
        if let Some(problem) = assistant.problem() {
            self.problem = Some(problem);
            cx.notify();
            return;
        }
        let words = self.instructions.read(cx).value().trim().to_owned();
        let view = cx.weak_entity();
        let window_handle = window.window_handle();
        super::save(
            assistant,
            Some(words),
            move |saved, cx| {
                let _ = window_handle.update(cx, |_, window, cx| {
                    let _ = view.update(cx, |this, cx| match saved {
                        Ok(made) => {
                            this.selected = Some(Selected::Assistant(made.id));
                            this.name.update(cx, |field, cx| field.set_value("", window, cx));
                            cx.notify();
                        }
                        Err(why) => {
                            this.problem = Some(why);
                            cx.notify();
                        }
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
            self.change(|assistant| assistant.on = !assistant.on, cx);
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
                    .child(import),
            )
            .into_any_element()
    }

    /// The title: the name as typed, and the assistant's ⋯ (pause, delete).
    fn render_header(&self, assistant: Option<&Assistant>, cx: &mut Context<Self>) -> AnyElement {
        let typed = self.name.read(cx).value().trim().to_owned();
        let title = if typed.is_empty() { "New assistant".to_owned() } else { typed };
        let header = div().flex().flex_none().items_center().gap(len(space::SPACE_3)).pb(len(space::SPACE_2)).child(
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
            (Some(assistant), Tab::Connections) => self.render_connections(assistant, cx),
            (Some(_), Tab::Learned) => {
                self.learned.clone().map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
            }
            _ => self.render_settings(draft, window, cx),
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
                    chrome::button("assistant-add", "Add assistant", true)
                        .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                ],
            )),
        )
        .into_any_element()
    }

    /// Who it is, what runs it, and when it speaks.
    fn render_settings(&self, draft: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1));
        let chosen = persona::find(&self.form.persona);
        rows = if draft {
            rows.child(slab("Persona", Some(chosen.what.to_owned()), self.render_personas(window, cx), true))
        } else {
            rows.child(slab("Persona", Some(chosen.what.to_owned()), self.render_persona_choice(cx), false))
        };
        let name = chrome::input(&self.name).px(len(space::SPACE_2));
        rows = rows.child(slab(
            "Name",
            None,
            // off-scale: a name of a few words fits without scrolling, as an automation's.
            div().flex_none().w(px(240.)).child(name).into_any_element(),
            false,
        ));
        rows = rows.child(slab(
            "What it does",
            Some("In your words. It's told this on every run.".to_owned()),
            chrome::text_area(&self.instructions, None).into_any_element(),
            true,
        ));
        rows = rows.child(slab("Agent", None, self.render_agents(cx), false));
        rows = rows.child(slab(
            "Model",
            Some("For talking and tasks.".to_owned()),
            self.render_models("assistant-model", false, cx),
            false,
        ));
        rows = rows.child(slab(
            "Model for sorting",
            Some("Sorts what its sources bring: a small one is enough.".to_owned()),
            self.render_models("assistant-triage-model", true, cx),
            false,
        ));
        rows = rows.children(self.render_accounts(cx).map(|accounts| slab("Account", None, accounts, false)));
        if let Some(assistant) = self.picked(cx).filter(|_| !draft) {
            rows = rows.child(Self::render_runs_on(&assistant, cx));
        }
        let now = crate::git::worktrees_view::now();
        let next = akyba_core::assistants::schedule::next(&self.digest(cx), now)
            .map_or_else(String::new, |next| format!("Next: {}", routines::local_label(next)));
        rows = rows.child(wrapping_slab("Digest", Some(next), self.render_digest(cx)));
        let view = cx.weak_entity();
        rows = rows.child(slab(
            "Daily status",
            Some("What's open and what's coming, once a day.".to_owned()),
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_3))
                .when(self.form.status, |line| line.child(time_field(&self.status_at, cx)))
                .child(chrome::switch("assistant-status", self.form.status, move |on, _, cx| {
                    let on = *on;
                    let _ = view.update(cx, |this, cx| this.set(|form| form.status = on, cx));
                }))
                .into_any_element(),
            false,
        ));
        let view = cx.weak_entity();
        rows = rows.child(slab(
            "Quiet hours",
            Some("Only urgent news, or none at all.".to_owned()),
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_3))
                .when(self.form.quiet, |line| {
                    line.child(time_field(&self.quiet_from, cx)).child(to_word()).child(time_field(&self.quiet_to, cx))
                })
                .child(chrome::switch("assistant-quiet", self.form.quiet, move |on, _, cx| {
                    let on = *on;
                    let _ = view.update(cx, |this, cx| this.set(|form| form.quiet = on, cx));
                }))
                .into_any_element(),
            false,
        ));
        if self.form.quiet {
            let view = cx.weak_entity();
            rows = rows.child(slab(
                "Urgent news waits too",
                None,
                chrome::switch("assistant-quiet-silent", self.form.quiet_silent, move |on, _, cx| {
                    let on = *on;
                    let _ = view.update(cx, |this, cx| this.set(|form| form.quiet_silent = on, cx));
                }),
                false,
            ));
        }
        rows.into_any_element()
    }

    /// The twelve personas side by side, the picked one moving and outlined.
    fn render_personas(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let tiles = persona::PERSONAS.iter().enumerate().map(|(index, known)| {
            let picked = known.key == self.form.persona;
            let key = known.key;
            let picture = if picked {
                let image = sprites::picture(
                    key,
                    sprites::Picture::Mood(Mood::Done),
                    PICKER_PORTRAIT,
                    window.scale_factor(),
                    cx,
                );
                image.map(|image| {
                    img(image).id(("assistant-persona-picture", 0_usize)).size(px(PICKER_PORTRAIT)).into_any_element()
                })
            } else {
                Some(portrait(key, PICKER_PORTRAIT, window, cx))
            };
            let tile = div()
                .id(("assistant-persona", index))
                .flex()
                .flex_col()
                .items_center()
                .gap(len(space::SPACE_1))
                .py(len(space::SPACE_3))
                .cursor_pointer();
            // Picked as a group row or a day is: the stronger fill, a fainter one under the pointer.
            chrome::picked_fill(tile, picked)
                .child(div().size(px(PICKER_PORTRAIT)).children(picture))
                .child(
                    div()
                        .text_scale(text::LABEL)
                        .font_weight(theme::weight(text::LABEL))
                        .text_color(chrome::row_name())
                        .child(known.name),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.pick_persona(key, window, cx)))
        });
        div().grid().grid_cols(PICKER_COLUMNS).gap(len(space::SPACE_1)).children(tiles).into_any_element()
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
            });
        })
    }

    /// A model of the agent's, as a dropdown: its default, then its own models by family. One saved
    /// that the list no longer has stays, by its id. `triage`: the model that sorts.
    fn render_models(&self, id: &'static str, triage: bool, cx: &mut Context<Self>) -> AnyElement {
        let saved = if triage { &self.form.engine.triage_model } else { &self.form.engine.model };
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
        let values: Vec<chrome::Choice> = std::iter::once(chrome::Choice::new("Agent's default"))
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
                    |form| {
                        if triage {
                            form.engine.triage_model = model;
                        } else {
                            form.engine.model = model;
                        }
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
        // A borrowed one isn't offered: a Codex assistant's profile would have to be written in its folder.
        let mut accounts = crate::agents::accounts::of(agent, &settings);
        accounts.retain(|choice| !crate::agents::accounts::is_borrowed(agent, &choice.id, &settings));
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

    /// The digest's days, how often, and its hours, as an automation's schedule is laid out.
    fn render_digest(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut days = chrome::chip_row();
        for day in Day::ALL {
            let on = self.form.days.contains(&day);
            days = days.child(
                chrome::toggle_chip(("assistant-day", day as usize), day.short(), on)
                    .tooltip(chrome::tip(day.name()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set(
                            |form| {
                                if on {
                                    form.days.retain(|picked| *picked != day);
                                } else {
                                    form.days.push(day);
                                }
                            },
                            cx,
                        );
                    })),
            );
        }
        let mut often = OFTEN.to_vec();
        if !often.contains(&self.form.every) {
            often.push(self.form.every);
        }
        let words: Vec<chrome::Choice> = often.iter().map(|every| chrome::Choice::new(often_words(*every))).collect();
        let chosen = often.iter().position(|every| *every == self.form.every).unwrap_or(0);
        let weight = theme::weight(text::LABEL);
        let longest = words
            .iter()
            .map(|word| chrome::text_width(&word.label, text::LABEL, weight, cx))
            .fold(px(0.), gpui_kit::Pixels::max);
        let width = longest + len(space::SPACE_3 * 2. + space::SPACE_2 + icon::SM + space::SPACE_1);
        let view = cx.weak_entity();
        let how = chrome::choice("assistant-often", &words, chosen, Some(width), move |index, _, cx| {
            let every = often[index];
            let _ = view.update(cx, |this, cx| this.set(|form| form.every = every, cx));
        });
        div()
            .flex()
            .flex_grow(1.)
            .flex_wrap()
            .items_center()
            .gap(len(space::SPACE_3))
            .child(days)
            .child(
                div().flex().flex_none().ml_auto().items_center().gap(len(space::SPACE_3)).child(how).child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(len(space::SPACE_2))
                        .child(time_field(&self.digest_at, cx))
                        .when(self.form.every.is_some(), |times| {
                            times.child(to_word()).child(time_field(&self.digest_until, cx))
                        }),
                ),
            )
            .into_any_element()
    }

    /// The servers it may use, what it watches through them, and what each of their tools may do.
    fn render_connections(&self, assistant: &Assistant, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1));
        // The first heading takes no room over it: the tabs' 16 is the room.
        rows = rows.child(chrome::heading("Servers", Some(self.servers.len())).px_0().pt_0());
        if self.servers.is_empty() {
            rows = rows.child(
                chrome::slab(false).child(
                    chrome::slab_words().child(
                        div()
                            .text_scale(text::LABEL)
                            .line_height(px(text::LABEL.line_height))
                            .text_color(theme::color(color::INK_MUTED))
                            .child("No MCP servers yet. Those set up in Claude Code, Codex or Antigravity show here."),
                    ),
                ),
            );
        }
        for (index, server) in self.servers.iter().enumerate() {
            rows = rows.child(self.render_server(index, server, assistant, cx));
        }
        rows = rows.child(self.render_new_server(cx));
        rows = rows.child(chrome::heading("What it watches", Some(assistant.sources.len())).px_0());
        for (index, source) in assistant.sources.iter().enumerate() {
            let id = source.id.clone();
            let detail = format!("{} · {} · every {} minutes", source.server, source.tool, source.every_minutes);
            let stop = chrome::icon_button(("assistant-source-stop", index), "trash", true)
                .tooltip(chrome::tip("Stop watching"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let id = id.clone();
                    this.change(move |assistant| assistant.sources.retain(|source| source.id != id), cx);
                }));
            rows = rows.child(slab_owned(source.label.clone(), Some(detail), stop.into_any_element()));
        }
        rows = rows.child(self.render_new_source(assistant, cx));
        for server in &assistant.servers {
            rows = rows.child(chrome::heading(format!("Tools of {server}"), None).px_0());
            rows = rows.child(self.render_tools(server, assistant, cx));
        }
        rows.into_any_element()
    }

    /// A server: its name, where it was found, signing in when it needs to, and whether it's given.
    fn render_server(
        &self,
        index: usize,
        server: &Server,
        assistant: &Assistant,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let given = assistant.servers.contains(&server.name);
        let signed = self.signed.contains(&server.name);
        let mut detail = server.from.join(" · ");
        if server.auth == Auth::Oauth && signed {
            detail.push_str(" · Signed in");
        }
        let name = server.name.clone();
        let sign_in = (server.auth == Auth::Oauth && !signed).then(|| {
            let signing = self.signing.as_ref() == Some(&server.name);
            let name = server.name.clone();
            chrome::button(("assistant-sign-in", index), if signing { "Signing in…" } else { "Sign in" }, false)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.signing.is_some() {
                        return;
                    }
                    this.signing = Some(name.clone());
                    let view = cx.weak_entity();
                    super::sign_in(
                        &name,
                        move |done, cx| {
                            let _ = view.update(cx, |this, cx| {
                                this.signing = None;
                                if let Err(why) = done {
                                    this.problem = Some(why);
                                }
                                Self::load_servers(cx);
                                cx.notify();
                            });
                        },
                        cx,
                    );
                    cx.notify();
                }))
        });
        let view = cx.weak_entity();
        let switch = chrome::switch(leak(format!("assistant-server-{index}")), given, move |on, _, cx| {
            let (on, name) = (*on, name.clone());
            let _ = view.update(cx, |this, cx| {
                if on {
                    this.ask_tools(&name, cx);
                }
                this.change(
                    move |assistant| {
                        if on {
                            assistant.servers.push(name);
                        } else {
                            assistant.servers.retain(|known| *known != name);
                            assistant.sources.retain(|source| source.server != name);
                        }
                    },
                    cx,
                );
            });
        });
        let sign_out = (server.auth == Auth::Oauth && signed).then(|| {
            let name = server.name.clone();
            chrome::button(("assistant-sign-out", index), "Sign out", false).on_click(cx.listener(
                move |_, _, _, cx| {
                    super::sign_out(&name, cx);
                    Self::load_servers(cx);
                },
            ))
        });
        // One connected in Akyba can be taken out here; the agents' own are changed in them.
        let remove = server.from.iter().any(|from| from == "Akyba").then(|| {
            let name = server.name.clone();
            chrome::icon_button(("assistant-server-remove", index), "trash", true)
                .tooltip(chrome::tip("Remove the connection"))
                .on_click(cx.listener(move |_, _, window, cx| {
                    let name = name.clone();
                    chrome::confirm(
                        format!("Remove {name}?"),
                        "Assistants stop using it, and what it signed in with is forgotten.",
                        "Remove",
                        move |_, cx| {
                            super::remove_connection(&name, cx);
                        },
                        window,
                        cx,
                    );
                }))
        });
        let control = div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_3))
            .children(sign_in)
            .children(sign_out)
            .children(remove)
            .child(switch);
        slab_owned(server.name.clone(), Some(detail), control.into_any_element())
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

    /// Adding a server in Akyba: Gmail, Google Calendar or Slack by name (with the client made in
    /// its console, which they ask for), or any other by its address.
    fn render_new_server(&self, cx: &mut Context<Self>) -> AnyElement {
        let presets = connections::PRESETS;
        let values: Vec<chrome::Choice> = presets
            .iter()
            .map(|preset| chrome::Choice::new(preset.name))
            .chain(std::iter::once(chrome::Choice::new("By its address")))
            .collect();
        let view = cx.weak_entity();
        let kind = chrome::choice("assistant-new-server", &values, self.new_server, None, move |index, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.new_server = index;
                cx.notify();
            });
        });
        let preset = presets.get(self.new_server);
        let mut fields = div().flex().flex_wrap().items_center().gap(len(space::SPACE_3)).child(kind);
        if preset.is_none() {
            fields = fields.child(
                div().flex_1().min_w(px(240.)).child(chrome::input(&self.server_address).px(len(space::SPACE_2))),
            ); // off-scale: an address's least width
        }
        if preset.is_some_and(|preset| preset.needs_client) {
            fields = fields
                .child(div().flex_1().min_w(px(160.)).child(chrome::input(&self.client_id).px(len(space::SPACE_2)))) // off-scale: a field's least width
                .child(
                    div().flex_1().min_w(px(160.)).child(chrome::input(&self.client_secret).px(len(space::SPACE_2))),
                ); // off-scale: a field's least width
        }
        fields = fields.child(
            chrome::button("assistant-add-server", "Connect", false)
                .on_click(cx.listener(|this, _, window, cx| this.add_server(window, cx))),
        );
        let detail = match preset {
            Some(preset) if preset.needs_client => {
                format!("{} asks for a client made in its developer console; then Sign in.", preset.name)
            }
            Some(_) => "Then Sign in.".to_owned(),
            None => "Any MCP server on the network, by the address it gives.".to_owned(),
        };
        slab("Add a server", Some(detail), fields.into_any_element(), true)
    }

    fn add_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (server, client) = if let Some(preset) = connections::PRESETS.get(self.new_server) {
            let id = self.client_id.read(cx).value().trim().to_owned();
            let secret = self.client_secret.read(cx).value().trim().to_owned();
            if preset.needs_client && id.is_empty() {
                self.problem = Some(format!("{} needs the client ID from its developer console.", preset.name));
                cx.notify();
                return;
            }
            let client = (!id.is_empty()).then(|| Client { id, secret: (!secret.is_empty()).then_some(secret) });
            (preset.server(), client)
        } else {
            let address = self.server_address.read(cx).value().trim().to_owned();
            if address.is_empty() {
                self.problem = Some("Write the server's address.".to_owned());
                cx.notify();
                return;
            }
            (connections::by_address(&address), None)
        };
        match super::add_connection(&server, client, cx) {
            Ok(_) => {
                self.problem = None;
                for field in [&self.server_address, &self.client_id, &self.client_secret] {
                    field.update(cx, |field, cx| field.set_value("", window, cx));
                }
                Self::load_servers(cx);
            }
            Err(why) => self.problem = Some(why),
        }
        cx.notify();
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

    /// Adding a source: a server it's given, one of its read tools, how often, and its name.
    fn render_new_source(&self, assistant: &Assistant, cx: &mut Context<Self>) -> AnyElement {
        if assistant.servers.is_empty() {
            return slab("Add a source", Some("Give it a server first.".to_owned()), div().into_any_element(), false);
        }
        let servers = assistant.servers.clone();
        let server =
            self.new_source.server.clone().filter(|name| servers.contains(name)).unwrap_or_else(|| servers[0].clone());
        let view = cx.weak_entity();
        let server_values: Vec<chrome::Choice> = servers.iter().map(|name| chrome::Choice::new(name.clone())).collect();
        let chosen_server = servers.iter().position(|name| *name == server).unwrap_or(0);
        let pick_server =
            chrome::choice("assistant-source-server", &server_values, chosen_server, None, move |index, _, cx| {
                let name = servers[index].clone();
                let _ = view.update(cx, |this, cx| {
                    this.ask_tools(&name, cx);
                    this.new_source.server = Some(name);
                    this.new_source.tool = None;
                    cx.notify();
                });
            });
        // Only tools that read: allowed by their hints, or by you.
        let readers: Vec<String> = match self.tools.get(&server) {
            Some(Some(Ok(tools))) => tools
                .iter()
                .filter(|tool| policy::may_watch_with(&assistant.tools, &server, tool))
                .map(|tool| tool.name.clone())
                .collect(),
            _ => Vec::new(),
        };
        let tool_control = match self.tools.get(&server) {
            Some(Some(Err(why))) => chrome::problem(why.clone()).into_any_element(),
            None | Some(None) => quiet_words("Reading its tools…").into_any_element(),
            Some(Some(Ok(_))) if readers.is_empty() => quiet_words("None of its tools only reads.").into_any_element(),
            Some(Some(Ok(_))) => {
                let tool = self
                    .new_source
                    .tool
                    .clone()
                    .filter(|tool| readers.contains(tool))
                    .unwrap_or_else(|| readers[0].clone());
                let values: Vec<chrome::Choice> =
                    readers.iter().map(|name| chrome::Choice::new(name.clone())).collect();
                let chosen = readers.iter().position(|name| *name == tool).unwrap_or(0);
                let view = cx.weak_entity();
                chrome::choice("assistant-source-tool", &values, chosen, None, move |index, _, cx| {
                    let tool = readers[index].clone();
                    let _ = view.update(cx, |this, cx| {
                        this.new_source.tool = Some(tool);
                        cx.notify();
                    });
                })
            }
        };
        let looks: Vec<chrome::Choice> =
            LOOKS.iter().map(|minutes| chrome::Choice::new(format!("Every {minutes} minutes"))).collect();
        let chosen_look = LOOKS.iter().position(|minutes| *minutes == self.new_source.every).unwrap_or(0);
        let view = cx.weak_entity();
        let every = chrome::choice("assistant-source-every", &looks, chosen_look, None, move |index, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.new_source.every = LOOKS[index];
                cx.notify();
            });
        });
        let label =
            div().w(px(chrome::look().control_column)).child(chrome::input(&self.source_label).px(len(space::SPACE_2)));
        let add = chrome::button("assistant-source-add", "Watch", false)
            .on_click(cx.listener(|this, _, window, cx| this.add_source(window, cx)));
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(slab_title(
                "Add a source".to_owned(),
                Some("A tool that lists what's new, looked at without a model.".to_owned()),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .child(pick_server)
                    .child(tool_control)
                    .child(every)
                    .child(label)
                    .child(add),
            )
            .into_any_element()
    }

    /// Watches the tool picked in Add a source, under the name typed.
    fn add_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let label = self.source_label.read(cx).value().trim().to_owned();
        let Some((server, tool)) = self.watchable_tool(cx) else { return };
        if label.is_empty() {
            self.problem = Some("Give what it watches a name, like Mail.".to_owned());
            cx.notify();
            return;
        }
        let source = Source {
            id: format!("source-{}", crate::git::worktrees_view::now()),
            server,
            tool,
            arguments: serde_json::Value::Object(serde_json::Map::new()),
            every_minutes: self.new_source.every,
            label,
            items_at: None,
            id_field: None,
        };
        self.source_label.update(cx, |field, cx| field.set_value("", window, cx));
        self.change(move |assistant| assistant.sources.push(source), cx);
    }

    /// The server and tool a new source would watch, when its server has a tool that reads.
    fn watchable_tool(&self, cx: &App) -> Option<(String, String)> {
        let assistant = self.picked(cx)?;
        let server = self
            .new_source
            .server
            .clone()
            .filter(|name| assistant.servers.contains(name))
            .or_else(|| assistant.servers.first().cloned())?;
        let Some(Some(Ok(tools))) = self.tools.get(&server) else { return None };
        let readers: Vec<&Tool> =
            tools.iter().filter(|tool| policy::may_watch_with(&assistant.tools, &server, tool)).collect();
        let tool = self
            .new_source
            .tool
            .clone()
            .filter(|chosen| readers.iter().any(|tool| tool.name == *chosen))
            .or_else(|| readers.first().map(|tool| tool.name.clone()))?;
        Some((server, tool))
    }

    /// A server's tools, each with what it may do: allowed, held for you to approve, or off.
    fn render_tools(&self, server: &str, assistant: &Assistant, cx: &mut Context<Self>) -> AnyElement {
        let tools = match self.tools.get(server) {
            Some(Some(Ok(tools))) => tools.clone(),
            Some(Some(Err(why))) => return chrome::slab(false).child(chrome::problem(why.clone())).into_any_element(),
            _ => return chrome::slab(false).child(quiet_words("Reading its tools…")).into_any_element(),
        };
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1));
        for (index, tool) in tools.iter().enumerate() {
            let policy = policy::policy(&assistant.tools, server, tool);
            let values = [chrome::Choice::new("Allow"), chrome::Choice::new("Ask first"), chrome::Choice::new("Off")];
            let chosen = match policy {
                Policy::Allow => 0,
                Policy::Ask => 1,
                Policy::Off => 2,
            };
            let (server_name, tool_name) = (server.to_owned(), tool.name.clone());
            let view = cx.weak_entity();
            let control = chrome::choice(
                format!("assistant-tool-{server}-{index}"),
                &values,
                chosen,
                None,
                move |index, _, cx| {
                    let policy = [Policy::Allow, Policy::Ask, Policy::Off][index];
                    let (server, tool) = (server_name.clone(), tool_name.clone());
                    let _ = view.update(cx, |this, cx| {
                        let now = crate::git::worktrees_view::now();
                        this.change(
                            move |assistant| policy::choose(&mut assistant.tools, &server, &tool, policy, now),
                            cx,
                        );
                    });
                },
            );
            let detail = tool.description.lines().next().map(str::to_owned).filter(|words| !words.is_empty());
            rows = rows.child(slab_owned(tool.name.clone(), detail, control));
        }
        rows.into_any_element()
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
                    .child("An assistant watches your mail, chat and tracker, tells you at once only what can't wait, and gathers the rest into a digest."),
            )
            .child(
                chrome::button("assistant-first", "New assistant", true)
                    .on_click(cx.listener(|this, _, window, cx| this.select(Some(Selected::Draft), window, cx))),
            )
            .into_any_element()
    }
}

impl Render for AssistantsView {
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

/// A line of the list: Settings' section row, as Automations' lines are.
fn list_row(id: impl Into<gpui_kit::ElementId>, selected: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    chrome::list_item(id, selected).justify_start().px(len(space::SPACE_2))
}

fn line_name(name: String, tag: Option<&'static str>) -> gpui_kit::Div {
    chrome::row_words(chrome::name_with_tag(name, tag.map(SharedString::from))).flex_1().text_color(chrome::row_name())
}

/// A time field, just wide enough for "00:00", as an automation's are.
fn time_field(state: &Entity<InputState>, cx: &App) -> gpui_kit::Div {
    let width = chrome::text_width("00:00", text::LABEL, theme::weight(text::LABEL), cx)
        + len(space::SPACE_3 * 2. + space::SPACE_0);
    div().flex_none().w(width).child(chrome::input(state).px(len(space::SPACE_2)))
}

fn to_word() -> gpui_kit::Div {
    div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child("to")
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

/// A slab whose controls wrap under its words when the window is too narrow for both.
fn wrapping_slab(title: &'static str, detail: Option<String>, control: AnyElement) -> AnyElement {
    chrome::slab(false)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(len(space::SPACE_6))
        .gap_y(len(space::SPACE_3))
        .child(slab_title(title.to_owned(), detail).flex_none().flex_grow(1.))
        .child(control)
        .into_any_element()
}

fn slab_title(title: String, detail: Option<String>) -> gpui_kit::Div {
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
