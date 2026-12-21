//! An assistant's Connections: the MCP servers its agent has, each on or off for it; opened, what each
//! of a server's tools may do, in two groups that fold (those that only read, and those that change
//! things); and what it watches through them. The same for Claude Code, Codex and Antigravity: the
//! servers are the agent's own, signed in to there, and only what an agent can't say is left out.

use std::collections::HashSet;

use akyba_core::agents::Agent;
use akyba_core::assistants::held;
use akyba_core::assistants::policy::{self, Policy, ToolRow};
use akyba_core::assistants::reach::Look;
use akyba_core::assistants::servers::{self, Input, Origin, State};
use akyba_core::assistants::service::{Connection, Service};
use akyba_core::assistants::{Assistant, Source, watch};
use akyba_design::{color, icon, space, text};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    actions, div, prelude::FluentBuilder as _, px,
};

use super::window::{leak, slab_owned};
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

actions!(assistant_connections, [ResetTools]);

/// How many tools a server has before they get a search.
const SEARCHED: usize = 10;
/// How often a source is looked at, in minutes; and where each look takes a model.
const LOOKS: [u32; 5] = [5, 10, 15, 30, 60];
const LOOKS_WITH_MODEL: [u32; 4] = [15, 30, 60, 120];
/// What a tool may do, as the dropdowns name it.
const LEAVES: [(Policy, &str); 3] = [(Policy::Allow, "Allow"), (Policy::Ask, "Ask first"), (Policy::Off, "Off")];

/// The two groups of a server's tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Group {
    Reads,
    Changes,
}

/// A source being added: its server, its tool and how often it's looked at.
#[derive(Clone, Default)]
struct NewSource {
    server: Option<String>,
    tool: Option<String>,
    every: Option<u32>,
}

pub struct Connections {
    assistant: String,
    /// The servers as last read, or why they couldn't be; `None` until then.
    servers: Option<Result<Vec<Connection>, String>>,
    /// They're being asked for anew.
    asking: bool,
    problem: Option<String>,
    /// The server whose permissions are open, and whether its ⋯ is.
    opened: Option<String>,
    menu: bool,
    /// What its tools are for is being found out.
    describing: bool,
    folded: HashSet<Group>,
    unfolded: HashSet<String>,
    search: Entity<InputState>,
    new_source: NewSource,
    source_label: Entity<InputState>,
    reading: Option<Task<()>>,
    listening: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Connections {
    pub fn new(assistant: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search tools"));
        let source_label = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Mail"));
        let subscriptions = vec![
            cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()),
            cx.subscribe(&source_label, |_, _, _: &InputEvent, cx| cx.notify()),
            // Another agent chosen in Settings, or a change from another Mac.
            cx.observe_global::<super::Shown>(|this: &mut Self, cx| this.load(Look::Known, cx)),
        ];
        let mut this = Self {
            assistant,
            servers: None,
            asking: false,
            problem: None,
            opened: None,
            menu: false,
            describing: false,
            folded: HashSet::new(),
            // A spike opens on a server and a tool of its choice.
            unfolded: std::env::var("AKYBA_ASSISTANT_TOOL").into_iter().collect(),
            search,
            new_source: NewSource::default(),
            source_label,
            reading: None,
            listening: None,
            _subscriptions: subscriptions,
        };
        this.ask_again(cx);
        if let Ok(server) = std::env::var("AKYBA_ASSISTANT_SERVER") {
            this.open(server, cx);
        }
        this
    }

    pub fn assistant(&self) -> &str {
        &self.assistant
    }

    fn settings(&self, cx: &App) -> Option<Assistant> {
        super::shown(cx).1.iter().find(|assistant| assistant.id == self.assistant).cloned()
    }

    /// Shows what's known at once, then what the agent says now.
    fn ask_again(&mut self, cx: &mut Context<Self>) {
        self.asking = true;
        let asking = super::connections(&self.assistant, Look::Fresh, cx);
        cx.spawn(async move |this, cx| {
            let servers = asking.await;
            let _ = this.update(cx, |this, cx| {
                this.asking = false;
                // What was known stays when the agent can't be asked now, with why.
                match (&this.servers, servers) {
                    (Some(Ok(_)), Err(why)) => this.problem = Some(why),
                    (_, servers) => this.servers = Some(servers),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load(&mut self, look: Look, cx: &mut Context<Self>) {
        // The first look is the agent's own answer.
        if self.servers.is_none() {
            return;
        }
        let reading = super::connections(&self.assistant, look, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let servers = reading.await;
            let _ = this.update(cx, |this, cx| {
                this.servers = Some(servers);
                cx.notify();
            });
        }));
    }

    /// Changes something, then shows how it is.
    fn change(
        &mut self,
        change: impl FnOnce(&Service, &str) -> Result<(), String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let id = self.assistant.clone();
        let changing = super::change_connections(move |service| change(service, &id), cx);
        cx.spawn(async move |this, cx| {
            let outcome = changing.await;
            let _ = this.update(cx, |this, cx| {
                this.problem = outcome.err();
                this.load(Look::Known, cx);
                super::refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens a server's permissions, and finds out what its tools are for when that isn't known.
    fn open(&mut self, server: String, cx: &mut Context<Self>) {
        let told = super::describe(&self.assistant, &server, cx);
        self.opened = Some(server);
        (self.menu, self.describing, self.problem) = (false, true, None);
        self.listening = Some(cx.spawn(async move |this, cx| {
            while told.recv().await.is_ok() {
                let _ = this.update(cx, |this, cx| this.load(Look::Known, cx));
            }
            let _ = this.update(cx, |this, cx| {
                this.describing = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        (self.opened, self.menu, self.listening) = (None, false, None);
        self.unfolded.clear();
        self.search.update(cx, |field, cx| field.set_value("", window, cx));
        cx.notify();
    }

    fn known(&self) -> &[Connection] {
        self.servers.as_ref().and_then(|servers| servers.as_ref().ok()).map_or(&[], Vec::as_slice)
    }

    /// Every server its agent has, each on or off; a click opens its permissions.
    fn render_servers(&self, agent: Agent, cx: &mut Context<Self>) -> gpui_kit::Div {
        let again = chrome::icon_button("assistant-servers-again", "refresh-cw", true)
            .tooltip(chrome::tip("Look again"))
            .on_click(cx.listener(|this, _, _, cx| this.ask_again(cx)));
        // The first heading takes no room over it: the tabs' 16 is the room.
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .child(chrome::heading("Servers", Some(self.known().len())).px_0().pt_0())
            .child(again);
        let rows = div().flex().flex_col().gap(len(space::SPACE_1)).child(heading);
        match &self.servers {
            None => rows.child(quiet_slab(format!("Asking {} which servers it has…", agent.name()))),
            Some(Err(why)) => rows.child(chrome::slab(false).child(chrome::problem(why.clone()))),
            Some(Ok(servers)) => rows
                .children(
                    servers
                        .iter()
                        .enumerate()
                        .map(|(index, server)| Self::render_server(index, server, agent, cx))
                        .collect::<Vec<_>>(),
                )
                // A service it hasn't: its agent's own way to add it, as for a pane.
                .child(slab_owned(
                    "Add another".to_owned(),
                    Some(servers::how_to_add(agent).to_owned()),
                    div().into_any_element(),
                )),
        }
    }

    fn render_server(index: usize, server: &Connection, agent: Agent, cx: &mut Context<Self>) -> AnyElement {
        let new = server.tools.iter().filter(|tool| tool.is_new).count();
        let tag = (server.given && new > 0).then(|| SharedString::from(format!("{new} new")));
        let key = server.key.clone();
        let words = div()
            .id(("assistant-server", index))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(len(space::SPACE_3))
            .cursor_pointer()
            .child(chrome::fold_chevron(false))
            .child(titled(server.name.clone(), tag, Some(state_words(server, agent))))
            .on_click(cx.listener(move |this, _, _, cx| this.open(key.clone(), cx)));
        chrome::slab(false)
            .flex()
            .items_center()
            .gap(len(space::SPACE_6))
            .child(words)
            .child(Self::render_switch(server, cx))
            .into_any_element()
    }

    fn render_switch(server: &Connection, cx: &mut Context<Self>) -> AnyElement {
        let (view, key) = (cx.weak_entity(), server.key.clone());
        let id = leak(format!("assistant-server-{}", server.key));
        chrome::switch(id, server.given, move |on, _, cx| {
            let (on, key) = (*on, key.clone());
            let _ = view.update(cx, |this, cx| this.change(move |service, id| service.give(id, &key, on), cx));
        })
    }

    /// A server's permissions: its groups of tools, each tool with what it may do.
    fn render_permissions(&self, server: &Connection, agent: Agent, cx: &mut Context<Self>) -> gpui_kit::Div {
        let typed = self.search.read(cx).value().trim().to_lowercase();
        let found = |tool: &&ToolRow| {
            typed.is_empty()
                || [&tool.name, &tool.label, &tool.description]
                    .iter()
                    .any(|words| words.to_lowercase().contains(&typed))
        };
        let (reads, changes): (Vec<&ToolRow>, Vec<&ToolRow>) = server.tools.iter().partition(|tool| tool.reads);
        let mut rows =
            div().flex().flex_col().gap(len(space::SPACE_1)).child(self.render_server_header(server, agent, cx));
        if server.gone || server.state != State::Ready {
            rows = rows.child(chrome::slab(false).child(chrome::problem(state_words(server, agent))));
        }
        if server.tools.is_empty() && !server.gone && server.state == State::Ready {
            rows = rows.child(quiet_slab("It has no tools.".to_owned()));
        }
        if self.describing && server.tools.iter().any(|tool| tool.description.is_empty()) {
            rows = rows.child(quiet_slab("Finding out what its tools are for…".to_owned()));
        }
        if server.tools.len() > SEARCHED {
            rows = rows.child(chrome::search_field(&self.search));
        }
        let guessed: Vec<&ToolRow> = server.tools.iter().filter(|tool| tool.may_read).collect();
        if reads.is_empty() && !guessed.is_empty() {
            rows = rows.child(Self::render_guess(server, &guessed, cx));
        }
        for (group, tools) in [(Group::Reads, reads), (Group::Changes, changes)] {
            if tools.is_empty() {
                continue;
            }
            rows = rows.child(self.render_group(server, group, &tools, cx));
            if self.folded.contains(&group) {
                continue;
            }
            let shown: Vec<&ToolRow> = tools.into_iter().filter(found).collect();
            if shown.is_empty() {
                rows = rows.child(quiet_slab("No tool matches.".to_owned()));
            }
            rows = rows.children(shown.into_iter().map(|tool| self.render_tool(server, tool, agent, cx)));
        }
        rows
    }

    /// Back to every server, this one's name, its ⋯ and its switch.
    fn render_server_header(&self, server: &Connection, agent: Agent, cx: &mut Context<Self>) -> AnyElement {
        let back = chrome::icon_button("assistant-server-back", "chevron-left", true)
            .tooltip(chrome::tip("All servers"))
            .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        let (picked, dismissed, key) = (cx.weak_entity(), cx.weak_entity(), server.key.clone());
        let menu = self.menu.then(|| {
            let items: Vec<crate::shell::menu::Item> =
                vec![Some(("rotate-ccw", "Reset to defaults", Box::new(ResetTools)))];
            crate::shell::menu::render(
                "assistant-server-menu-lines",
                None,
                Vec::new(),
                items,
                move |_: Box<dyn Action>, _, cx| {
                    let key = key.clone();
                    let _ = picked.update(cx, |this, cx| {
                        this.menu = false;
                        this.change(move |service, id| service.reset(id, &key), cx);
                    });
                },
                move |_, cx| {
                    let _ = dismissed.update(cx, |this, cx| {
                        this.menu = false;
                        cx.notify();
                    });
                },
                cx,
            )
        });
        let more = div()
            .relative()
            .flex_none()
            .child(
                chrome::icon_button("assistant-server-menu", "ellipsis", true)
                    .tooltip(chrome::tip("Reset its tools"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.menu = !this.menu;
                        cx.notify();
                    })),
            )
            .children(menu);
        let ready = server.state == State::Ready && !server.gone;
        chrome::slab(false)
            .flex()
            .items_center()
            .gap(len(space::SPACE_3))
            .child(back)
            .child(titled(server.name.clone(), None, ready.then(|| state_words(server, agent))))
            .children((!server.gone).then_some(more))
            .child(Self::render_switch(server, cx))
            .into_any_element()
    }

    /// A group's heading, which folds it, and what all its tools may do at once.
    fn render_group(
        &self,
        server: &Connection,
        group: Group,
        tools: &[&ToolRow],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, title) = match group {
            Group::Reads => ("assistant-tools-reads", "Reads"),
            Group::Changes => ("assistant-tools-changes", "Changes things"),
        };
        let header = chrome::section_header(
            id,
            !self.folded.contains(&group),
            title,
            theme::color(color::INK),
            Some(tools.len()),
        )
        .pl_0()
        .flex_1()
        .on_click(cx.listener(move |this, _, _, cx| {
            if !this.folded.remove(&group) {
                this.folded.insert(group);
            }
            cx.notify();
        }));
        let names: Vec<String> = tools.iter().map(|tool| tool.name.clone()).collect();
        let leave = policy::group_leave(tools.iter().copied());
        // The dropdown stands over the tools' own.
        div()
            .flex()
            .items_center()
            .pt(len(space::SPACE_3))
            .pr(len(space::SPACE_4))
            .child(header)
            .child(Self::render_leave(format!("{id}-leave"), server.key.clone(), names, leave, cx))
            .into_any_element()
    }

    /// The dropdown of what some tools may do: "Mixed" when they differ.
    fn render_leave(
        id: String,
        server: String,
        tools: Vec<String>,
        leave: Option<Policy>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut values: Vec<chrome::Choice> = LEAVES.iter().map(|(_, words)| chrome::Choice::new(*words)).collect();
        let chosen = LEAVES.iter().position(|(known, _)| Some(*known) == leave).unwrap_or_else(|| {
            values.push(chrome::Choice::new("Mixed"));
            LEAVES.len()
        });
        let view = cx.weak_entity();
        chrome::choice(id, &values, chosen, None, move |index, _, cx| {
            // Mixed is how they are, not something to set.
            let Some((leave, _)) = LEAVES.get(index).copied() else { return };
            let (server, tools) = (server.clone(), tools.clone());
            let now = crate::git::worktrees_view::now();
            let _ = view.update(cx, |this, cx| {
                this.change(move |service, id| service.choose(id, &server, &tools, leave, now), cx);
            });
        })
    }

    /// In the place of the tools that read, when the server doesn't say which do: a guess from their
    /// names, which counts once the person says so.
    fn render_guess(server: &Connection, guessed: &[&ToolRow], cx: &mut Context<Self>) -> AnyElement {
        let names: Vec<String> = guessed.iter().map(|tool| tool.name.clone()).collect();
        let labels: Vec<&str> = guessed.iter().map(|tool| tool.label.as_str()).collect();
        let key = server.key.clone();
        let confirm = chrome::button("assistant-tools-confirm", "They only read", false).on_click(cx.listener(
            move |this, _, _, cx| {
                let (key, names) = (key.clone(), names.clone());
                this.change(move |service, id| service.confirm_reads(id, &key, &names), cx);
            },
        ));
        let detail = format!("By their names, these might: {}.", labels.join(", "));
        slab_owned("Akyba can't tell which tools only read".to_owned(), Some(detail), confirm.into_any_element())
    }

    /// A tool: its name and what it's for on a line, and what it may do. Unfolded, all of what it says
    /// of itself.
    fn render_tool(&self, server: &Connection, tool: &ToolRow, agent: Agent, cx: &mut Context<Self>) -> AnyElement {
        let open = self.unfolded.contains(&tool.name);
        let name = tool.name.clone();
        let line = tool.description.split_whitespace().collect::<Vec<_>>().join(" ");
        let words = div()
            .id(SharedString::from(format!("assistant-tool-{}", tool.name)))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(len(space::SPACE_3))
            .cursor_pointer()
            .child(chrome::fold_chevron(open))
            .child(titled(
                tool.label.clone(),
                tool.is_new.then(|| SharedString::from("New")),
                (!open && !line.is_empty()).then_some(line),
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.unfolded.remove(&name) {
                    this.unfolded.insert(name.clone());
                }
                cx.notify();
            }));
        let leave = Self::render_leave(
            format!("assistant-tool-leave-{}", tool.name),
            server.key.clone(),
            vec![tool.name.clone()],
            Some(tool.leave),
            cx,
        );
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(div().flex().items_center().gap(len(space::SPACE_6)).child(words).child(leave))
            .when(open, |slab| slab.child(tool_details(tool, agent)))
            .into_any_element()
    }

    /// What it watches: each source, and adding one.
    fn render_sources(&self, assistant: &Assistant, cx: &mut Context<Self>) -> gpui_kit::Div {
        let mut rows = div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_1))
            .child(chrome::heading("What it watches", Some(assistant.sources.len())).px_0());
        for (index, source) in assistant.sources.iter().enumerate() {
            let id = source.id.clone();
            let server = self.known().iter().find(|server| server.key == source.server);
            let name = server.map_or_else(|| held::spoken(&source.server), |server| server.name.clone());
            let model = server.is_some_and(|server| server.takes_a_model);
            let every = if model { source.every_minutes.max(watch::FLOOR_WITH_MODEL) } else { source.every_minutes };
            let mut detail = format!("{name} · {} · every {every} minutes", held::spoken(&source.tool));
            if model {
                detail.push_str(" · ");
                detail.push_str(&cost_words(every));
            }
            let stop = chrome::icon_button(("assistant-source-stop", index), "trash", true)
                .tooltip(chrome::tip("Stop watching"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let id = id.clone();
                    this.change(move |service, assistant| service.unwatch(assistant, &id), cx);
                }));
            rows = rows.child(slab_owned(source.label.clone(), Some(detail), stop.into_any_element()));
        }
        rows.child(self.render_new_source(cx))
    }

    /// The server a new source would watch, the tools of it that may, and the one picked.
    fn watchable(&self) -> Option<(&Connection, Vec<&ToolRow>, Option<&ToolRow>)> {
        let given: Vec<&Connection> = self.known().iter().filter(|server| server.given && !server.gone).collect();
        let picked = given.iter().find(|server| Some(&server.key) == self.new_source.server.as_ref());
        let server = *picked.or_else(|| given.first())?;
        let readers: Vec<&ToolRow> =
            server.tools.iter().filter(|tool| tool.reads && tool.leave == Policy::Allow).collect();
        let picked = readers.iter().find(|tool| Some(&tool.name) == self.new_source.tool.as_ref());
        let tool = picked.or_else(|| readers.first()).copied();
        Some((server, readers, tool))
    }

    fn every(&self, model: bool) -> u32 {
        let (looks, default): (&[u32], u32) =
            if model { (&LOOKS_WITH_MODEL, watch::EVERY_WITH_MODEL) } else { (&LOOKS, watch::EVERY) };
        self.new_source.every.filter(|every| looks.contains(every)).unwrap_or(default)
    }

    /// Adding a source: a server it's given, one of its read tools, how often, and its name.
    fn render_new_source(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some((server, readers, tool)) = self.watchable() else {
            return slab_owned(
                "Add a source".to_owned(),
                Some("Switch on a server first.".to_owned()),
                div().into_any_element(),
            );
        };
        let given: Vec<(String, String)> = self
            .known()
            .iter()
            .filter(|server| server.given && !server.gone)
            .map(|server| (server.key.clone(), server.name.clone()))
            .collect();
        let values: Vec<chrome::Choice> = given.iter().map(|(_, name)| chrome::Choice::new(name.clone())).collect();
        let chosen = given.iter().position(|(key, _)| *key == server.key).unwrap_or(0);
        let view = cx.weak_entity();
        let pick_server = chrome::choice("assistant-source-server", &values, chosen, None, move |index, _, cx| {
            let key = given[index].0.clone();
            let _ = view.update(cx, |this, cx| {
                (this.new_source.server, this.new_source.tool) = (Some(key), None);
                cx.notify();
            });
        });
        let pick_tool = tool.map(|tool| {
            let values: Vec<chrome::Choice> =
                readers.iter().map(|tool| chrome::Choice::new(tool.label.clone())).collect();
            let chosen = readers.iter().position(|known| known.name == tool.name).unwrap_or(0);
            let names: Vec<String> = readers.iter().map(|tool| tool.name.clone()).collect();
            let view = cx.weak_entity();
            chrome::choice("assistant-source-tool", &values, chosen, None, move |index, _, cx| {
                let name = names[index].clone();
                let _ = view.update(cx, |this, cx| {
                    this.new_source.tool = Some(name);
                    cx.notify();
                });
            })
        });
        let model = server.takes_a_model;
        let looks: &'static [u32] = if model { &LOOKS_WITH_MODEL } else { &LOOKS };
        let every = self.every(model);
        let values: Vec<chrome::Choice> =
            looks.iter().map(|minutes| chrome::Choice::new(format!("Every {minutes} minutes"))).collect();
        let chosen = looks.iter().position(|minutes| *minutes == every).unwrap_or(0);
        let view = cx.weak_entity();
        let pick_every = chrome::choice("assistant-source-every", &values, chosen, None, move |index, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.new_source.every = Some(looks[index]);
                cx.notify();
            });
        });
        let detail = if tool.is_none() {
            "None of its tools only reads and is set to Allow.".to_owned()
        } else if model {
            format!("Each look takes a small model: {}.", cost_words(every))
        } else {
            "A tool that lists what's new, looked at without a model.".to_owned()
        };
        let label =
            div().w(px(chrome::look().control_column)).child(chrome::input(&self.source_label).px(len(space::SPACE_2)));
        let fields = div().flex().flex_wrap().items_center().gap(len(space::SPACE_3)).child(pick_server);
        let fields = if tool.is_some() {
            fields.children(pick_tool).child(pick_every).child(label).child(
                chrome::button("assistant-source-add", "Watch", false)
                    .on_click(cx.listener(|this, _, window, cx| this.add_source(window, cx))),
            )
        } else {
            fields
        };
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(titled("Add a source".to_owned(), None, Some(detail)))
            .child(fields)
            .into_any_element()
    }

    /// Watches the tool picked in Add a source, under the name typed.
    fn add_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((server, _, Some(tool))) = self.watchable() else { return };
        let label = self.source_label.read(cx).value().trim().to_owned();
        let source = Source {
            id: format!("source-{}", crate::git::worktrees_view::now()),
            server: server.key.clone(),
            tool: tool.name.clone(),
            arguments: serde_json::Value::Object(serde_json::Map::new()),
            every_minutes: self.every(server.takes_a_model),
            label: if label.is_empty() { server.name.clone() } else { label },
            items_at: None,
            id_field: None,
        };
        self.source_label.update(cx, |field, cx| field.set_value("", window, cx));
        self.change(move |service, id| service.watch(id, source), cx);
    }
}

impl Render for Connections {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(assistant) = self.settings(cx) else { return div().into_any_element() };
        let agent = assistant.engine.agent;
        let opened = self.opened.as_ref().and_then(|key| self.known().iter().find(|server| server.key == *key));
        let page = match opened {
            Some(server) => self.render_permissions(server, agent, cx),
            None => div()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_1))
                .child(self.render_servers(agent, cx))
                .child(self.render_sources(&assistant, cx)),
        };
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .children(self.problem.clone().map(|why| div().text_scale(text::LABEL).child(chrome::problem(why))))
            .child(page)
            .into_any_element()
    }
}

/// How a server is, in a line: where it's from and its tools, or what's wrong and where to put it right.
fn state_words(server: &Connection, agent: Agent) -> String {
    let how = servers::how_to_sign_in(agent, &server.name);
    let agent = agent.name();
    if server.gone {
        return format!("{agent} no longer has it.");
    }
    match server.state {
        State::SignIn => how,
        State::Offline => format!("Not answering in {agent}."),
        State::Ready => {
            let from = match server.origin {
                Origin::Setup => format!("Set up in {agent}"),
                Origin::Plugin => format!("From a plugin of {agent}"),
                Origin::Account => format!("From your {agent} account"),
            };
            let count = server.tools.len();
            format!("{from} · {count} {}", if count == 1 { "tool" } else { "tools" })
        }
    }
}

/// What looking so often costs where each look takes a model: about 25,000 tokens, as measured.
fn cost_words(every: u32) -> String {
    let millions = f64::from(24 * 60 / every.max(1)) * 0.025;
    format!("about {millions:.1}M tokens a day")
}

/// A setting's name with a tag after it, over a line cut where there's no room.
fn titled(name: String, tag: Option<SharedString>, line: Option<String>) -> gpui_kit::Div {
    chrome::slab_words()
        .child(
            chrome::name_with_tag(name, tag)
                .text_scale(text::LABEL)
                .line_height(px(text::LABEL.line_height))
                .font_weight(theme::name_weight()),
        )
        .children(line.map(|line| {
            div()
                .text_scale(text::META)
                .line_height(px(text::META.line_height))
                .text_color(theme::color(color::INK_MUTED))
                .truncate()
                .child(line)
        }))
}

fn quiet_slab(words: String) -> gpui_kit::Div {
    chrome::slab(false)
        .flex()
        .items_center()
        .child(div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child(words))
}

/// All a tool says of itself: what it's for, its exact name, and what it takes.
fn tool_details(tool: &ToolRow, agent: Agent) -> gpui_kit::Div {
    let line = |ink| div().text_scale(text::META).line_height(px(text::META.line_height)).text_color(theme::color(ink));
    let mono = |words: &str| line(color::INK).flex_none().font_family(akyba_design::font::MONO).child(words.to_owned());
    let about = if tool.description.is_empty() {
        format!("{} doesn't say what it's for.", agent.name())
    } else {
        tool.description.clone()
    };
    let input = |input: &Input| {
        let kind = if input.required { format!("{}, required", input.kind) } else { input.kind.clone() };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(len(space::SPACE_3))
                    .child(mono(&input.name))
                    .child(line(color::INK_FAINT).min_w_0().child(kind)),
            )
            .children((!input.description.is_empty()).then(|| line(color::INK_MUTED).child(input.description.clone())))
    };
    // Under the name's words, past the chevron.
    div()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_3))
        .pl(len(icon::SM + space::SPACE_3))
        .child(line(color::INK_MUTED).child(about))
        .child(mono(&tool.name))
        .children(tool.inputs.iter().map(input))
}
