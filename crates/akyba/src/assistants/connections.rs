//! An assistant's Connections: the MCP servers its agent has, a row each, on or off for it; a row
//! unfolds in place to what the server's tools may do, in two groups that fold (those that only read,
//! and those that change things); then what it watches through them. The same for Claude Code, Codex and Antigravity: the
//! servers are the agent's own, signed in to there, and only what an agent can't say is left out.

use std::collections::HashSet;

use akyba_core::agents::Agent;
use akyba_core::assistants::held;
use akyba_core::assistants::policy::{self, Policy, ToolRow};
use akyba_core::assistants::servers::{self, Input, Origin, State};
use akyba_core::assistants::service::{Connection, Service};
use akyba_core::assistants::{Assistant, Source, watch};
use akyba_design::{color, icon, size, space, text};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div,
    prelude::FluentBuilder as _, px,
};

use super::window::{leak, slab_owned};
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// How many tools a server has before they get a search.
const SEARCHED: usize = 10;
/// How often a source is looked at, in minutes; and where each look takes a model.
/// The first, [`watch::EVERY`], is the source's kind's own pace: a chat's is every minute.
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
    /// Why they couldn't be read anew: what's shown is as last read.
    unread: Option<String>,
    /// Why no assistant runs on its agent now.
    stopped: Option<String>,
    /// That's being tried again.
    trying: bool,
    /// The server that's unfolded, one at a time.
    opened: Option<String>,
    /// What its tools are for is being found out.
    describing: bool,
    /// The groups and the tools unfolded in it.
    groups: HashSet<Group>,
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
            cx.observe_global::<super::Shown>(|this: &mut Self, cx| this.load(cx)),
        ];
        let mut this = Self {
            assistant,
            servers: None,
            asking: false,
            problem: None,
            unread: None,
            stopped: None,
            trying: false,
            opened: None,
            describing: false,
            groups: HashSet::new(),
            unfolded: HashSet::new(),
            search,
            new_source: NewSource::default(),
            source_label,
            reading: None,
            listening: None,
            _subscriptions: subscriptions,
        };
        this.ask_again(cx);
        if let Ok(server) = std::env::var("AKYBA_ASSISTANT_SERVER") {
            // A spike opens on a server, and on a tool of it with both groups unfolded.
            this.open(server, cx);
            if let Ok(tool) = std::env::var("AKYBA_ASSISTANT_TOOL") {
                this.groups.extend([Group::Reads, Group::Changes]);
                this.unfolded.insert(tool);
            }
        }
        this
    }

    pub fn assistant(&self) -> &str {
        &self.assistant
    }

    fn settings(&self, cx: &App) -> Option<Assistant> {
        super::shown(cx).1.iter().find(|assistant| assistant.id == self.assistant).cloned()
    }

    /// Asks the agent for its servers. What was known stays when it can't be asked now, with why.
    fn ask_again(&mut self, cx: &mut Context<Self>) {
        self.asking = true;
        let asking = super::connections_now(&self.assistant, cx);
        cx.spawn(async move |this, cx| {
            let answer = asking.await;
            let _ = this.update(cx, |this, cx| {
                this.asking = false;
                this.servers = Some(answer.map(|listed| {
                    (this.unread, this.stopped) = (listed.unread, listed.stopped);
                    listed.servers
                }));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Has its agent tried again, for whether assistants may run on it.
    fn try_again(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.trying, true) {
            return;
        }
        let trying = super::try_again(&self.assistant, cx);
        cx.spawn(async move |this, cx| {
            let outcome = trying.await;
            let _ = this.update(cx, |this, cx| {
                this.trying = false;
                this.stopped = outcome.err();
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        // The first look is the agent's own answer.
        if self.servers.is_none() {
            return;
        }
        let reading = super::connections(&self.assistant, cx);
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
                this.load(cx);
                super::refresh(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Unfolds a server, and finds out what its tools are for when that isn't known.
    fn open(&mut self, server: String, cx: &mut Context<Self>) {
        let told = super::describe(&self.assistant, &server, cx);
        self.opened = Some(server);
        (self.describing, self.problem) = (true, None);
        self.listening = Some(cx.spawn(async move |this, cx| {
            while told.recv().await.is_ok() {
                let _ = this.update(cx, Self::load);
            }
            let _ = this.update(cx, |this, cx| {
                this.describing = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Unfolds a server's row, folding the one that was, or folds it.
    fn toggle(&mut self, server: String, window: &mut Window, cx: &mut Context<Self>) {
        let was_open = self.opened.as_ref() == Some(&server);
        (self.opened, self.listening) = (None, None);
        self.groups.clear();
        self.unfolded.clear();
        self.search.update(cx, |field, cx| field.set_value("", window, cx));
        if !was_open {
            self.open(server, cx);
        }
        cx.notify();
    }

    fn known(&self) -> &[Connection] {
        self.servers.as_ref().and_then(|servers| servers.as_ref().ok()).map_or(&[], Vec::as_slice)
    }

    /// Every server its agent has, each on or off; a click unfolds it.
    fn render_servers(&self, agent: Agent, cx: &mut Context<Self>) -> gpui_kit::Div {
        let again = chrome::icon_button("assistant-servers-again", "refresh-cw", true)
            .tooltip(chrome::tip("Look again"))
            .on_click(cx.listener(|this, _, _, cx| this.ask_again(cx)));
        // The first heading takes no room over it: the tabs' 16 is the room.
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                chrome::heading("Servers", matches!(self.servers, Some(Ok(_))).then(|| self.known().len()))
                    .px_0()
                    .pt_0(),
            )
            // Said beside why, when it couldn't.
            .children((self.unread.is_none() && !matches!(self.servers, Some(Err(_)))).then_some(again));
        let rows = div().flex().flex_col().gap(len(space::SPACE_1)).child(heading);
        match &self.servers {
            None => rows.child(quiet_slab(format!("Asking {} which servers it has…", agent.name()))),
            Some(Err(why)) => rows.child(self.render_unread(why, None, cx)),
            Some(Ok(servers)) => rows
                .children(
                    self.unread.as_ref().map(|why| self.render_unread(why, Some("This is what it had last time."), cx)),
                )
                .children(
                    servers
                        .iter()
                        .enumerate()
                        .map(|(index, server)| self.render_server(index, server, agent, cx))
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

    /// Why its agent couldn't be asked, what's shown instead, and a way to ask again.
    fn render_unread(&self, why: &str, instead: Option<&'static str>, cx: &mut Context<Self>) -> gpui_kit::Div {
        let words = instead.map_or_else(|| why.to_owned(), |instead| format!("{why} {instead}"));
        let again =
            chrome::row_button("assistant-servers-retry", if self.asking { "Looking…" } else { "Look again" }, false)
                .on_click(cx.listener(|this, _, _, cx| this.ask_again(cx)));
        problem_slab(words, again)
    }

    /// Why no assistant runs on its agent, and a way to have that tried again.
    fn render_stopped(&self, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let label = if self.trying { "Trying…" } else { "Try again" };
        let again = chrome::row_button("assistant-agent-retry", label, false)
            .on_click(cx.listener(|this, _, _, cx| this.try_again(cx)));
        self.stopped.clone().map(|why| problem_slab(why, again))
    }

    fn render_server(&self, index: usize, server: &Connection, agent: Agent, cx: &mut Context<Self>) -> AnyElement {
        let open = self.opened.as_ref() == Some(&server.key);
        let new = server.tools.iter().filter(|tool| tool.is_new).count();
        let tag = (server.given && new > 0).then(|| SharedString::from(format!("{new} new")));
        let key = server.key.clone();
        // Broken is said in red only of one the assistant is to use.
        let broken = server.given && (server.gone || server.state != State::Ready);
        let line = if broken {
            chrome::problem_line(state_words(server, agent))
                .text_scale(text::META)
                .line_height(px(text::META.line_height))
                .into_any_element()
        } else {
            quiet_line(state_words(server, agent)).into_any_element()
        };
        let words = div()
            .id(("assistant-server", index))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(len(space::SPACE_3))
            .cursor_pointer()
            .child(chrome::fold_chevron(open))
            .child(titled(server.name.clone(), tag, Some(line)))
            .on_click(cx.listener(move |this, _, window, cx| this.toggle(key.clone(), window, cx)));
        // As tall in an unfolded server as in a folded one, so its name stays where it was.
        let row = div()
            .flex()
            .items_center()
            .min_h(px(size::SETTING_ROW - 2. * space::SPACE_3))
            .gap(len(space::SPACE_3))
            .child(words)
            .child(Self::render_switch(server, cx));
        chrome::slab(false)
            .flex()
            .flex_col()
            .justify_center()
            .gap(len(space::SPACE_3))
            .child(row)
            .when(open, |slab| slab.child(self.render_permissions(server, agent, cx)))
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

    /// What an unfolded server's tools may do, under its row: a search when there are many, and the two
    /// groups, folded until they're opened or searched.
    fn render_permissions(&self, server: &Connection, agent: Agent, cx: &mut Context<Self>) -> gpui_kit::Div {
        let typed = self.search.read(cx).value().trim().to_lowercase();
        let found = |tool: &&ToolRow| {
            [&tool.name, &tool.label, &tool.description].iter().any(|words| words.to_lowercase().contains(&typed))
        };
        // Under the name's words, past the chevron.
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1)).pl(len(icon::SM + space::SPACE_3));
        if server.tools.is_empty() {
            let known = server.state == State::Ready && !server.gone;
            return rows.child(quiet_line(if known { "It has no tools." } else { "Its tools aren't known yet." }));
        }
        if self.describing && server.tools.iter().any(|tool| tool.description.is_empty()) {
            rows = rows.child(quiet_line("Finding out what its tools are for…"));
        }
        if server.tools.len() > SEARCHED {
            rows = rows.child(chrome::search_field(&self.search));
        }
        let (reads, changes): (Vec<&ToolRow>, Vec<&ToolRow>) = server.tools.iter().partition(|tool| tool.reads);
        let guessed: Vec<&ToolRow> = server.tools.iter().filter(|tool| tool.may_read).collect();
        if reads.is_empty() && !guessed.is_empty() {
            rows = rows.child(Self::render_guess(server, &guessed, cx));
        }
        let mut any = false;
        for (group, tools) in [(Group::Reads, reads), (Group::Changes, changes)] {
            let shown: Vec<&ToolRow> = tools.iter().copied().filter(found).collect();
            if shown.is_empty() {
                continue;
            }
            any = true;
            // A search shows what it finds, folded or not.
            let open = !typed.is_empty() || self.groups.contains(&group);
            rows = rows.child(Self::render_group(server, group, open, &tools, cx));
            if open {
                rows = rows.children(shown.into_iter().map(|tool| self.render_tool(server, tool, agent, cx)));
            }
        }
        if !any {
            rows = rows.child(quiet_line("No tool matches."));
        }
        let key = server.key.clone();
        let reset = chrome::button("assistant-tools-reset", "Reset to defaults", false).on_click(cx.listener(
            move |this, _, _, cx| {
                let key = key.clone();
                this.change(move |service, id| service.reset(id, &key), cx);
            },
        ));
        rows.child(div().flex().pt(len(space::SPACE_2)).child(reset))
    }

    /// A group's heading, which unfolds it, and what all its tools may do at once.
    fn render_group(
        server: &Connection,
        group: Group,
        open: bool,
        tools: &[&ToolRow],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (id, title) = match group {
            Group::Reads => ("assistant-tools-reads", "Reads"),
            Group::Changes => ("assistant-tools-changes", "Changes things"),
        };
        let header = chrome::section_header(id, open, title, theme::color(color::INK), Some(tools.len()))
            .pl_0()
            .flex_1()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.groups.remove(&group) {
                    this.groups.insert(group);
                }
                cx.notify();
            }));
        let names: Vec<String> = tools.iter().map(|tool| tool.name.clone()).collect();
        let leave = policy::group_leave(tools.iter().copied());
        div()
            .flex()
            .items_center()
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
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_6))
            .py(len(space::SPACE_2))
            .child(titled("Akyba can't tell which tools only read".to_owned(), None, Some(quiet_line(detail))))
            .child(confirm)
            .into_any_element()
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
                (!open && !line.is_empty()).then(|| quiet_line(line)),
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
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .py(len(space::SPACE_2))
            .pl(len(icon::SM + space::SPACE_2))
            .child(div().flex().items_center().gap(len(space::SPACE_6)).child(words).child(leave))
            .when(open, |row| row.child(tool_details(tool, agent)))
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
            let name = server.map_or_else(
                || servers::title_of_key(assistant.engine.agent, &source.server),
                |server| server.name.clone(),
            );
            let model = server.is_some_and(|server| server.takes_a_model);
            let every = if model { source.every_minutes.max(watch::FLOOR_WITH_MODEL) } else { watch::interval(source) };
            let tool = server.and_then(|server| server.tools.iter().find(|tool| tool.name == source.tool));
            let tool = tool.map_or_else(|| held::spoken(&source.tool), |tool| tool.label.clone());
            let mut detail = if every == 1 {
                format!("{name} · {tool} · every minute")
            } else {
                format!("{name} · {tool} · every {every} minutes")
            };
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
        let kind = watch::Kind::of(&server.key, tool.map_or("", |tool| tool.name.as_str()));
        let spoken = |minutes: u32| match if !model && minutes == watch::EVERY { kind.every() } else { minutes } {
            1 => "Every minute".to_owned(),
            minutes => format!("Every {minutes} minutes"),
        };
        let values: Vec<chrome::Choice> = looks.iter().map(|minutes| chrome::Choice::new(spoken(*minutes))).collect();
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
            .child(titled("Add a source".to_owned(), None, Some(quiet_line(detail))))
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
            ..Default::default()
        };
        self.source_label.update(cx, |field, cx| field.set_value("", window, cx));
        self.change(move |service, id| service.watch(id, source), cx);
    }
}

impl Render for Connections {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(assistant) = self.settings(cx) else { return div().into_any_element() };
        let agent = assistant.engine.agent;
        let page = div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_1))
            .child(self.render_servers(agent, cx))
            .child(self.render_sources(&assistant, cx));
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .children(self.problem.clone().map(|why| div().text_scale(text::LABEL).child(chrome::problem(why))))
            // Said of the agent it had when they were asked for, so not once it's on another.
            .children(self.render_stopped(cx).filter(|_| agent == Agent::Antigravity))
            .child(page)
            .into_any_element()
    }
}

/// What went wrong, with the button that tries again.
fn problem_slab(why: String, again: impl IntoElement) -> gpui_kit::Div {
    chrome::slab(false)
        .flex()
        .items_center()
        .justify_between()
        .gap(len(space::SPACE_6))
        .child(chrome::problem(why).text_scale(text::LABEL).min_w_0())
        .child(again)
}

/// How a server is, in a line: where it's from and its tools, or what's wrong and where to put it right.
fn state_words(server: &Connection, agent: Agent) -> String {
    let agent = agent.name();
    if server.gone {
        return format!("{agent} no longer has it.");
    }
    match server.state {
        State::SignIn => server.how_to_sign_in.clone(),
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
fn titled(name: String, tag: Option<SharedString>, line: Option<impl IntoElement>) -> gpui_kit::Div {
    chrome::slab_words()
        .child(
            chrome::name_with_tag(name, tag)
                .text_scale(text::LABEL)
                .line_height(px(text::LABEL.line_height))
                .font_weight(theme::name_weight()),
        )
        .children(line)
}

/// A line of plain words, quieter than a name, cut where there's no room.
fn quiet_line(words: impl Into<SharedString>) -> gpui_kit::Div {
    div()
        .text_scale(text::META)
        .line_height(px(text::META.line_height))
        .text_color(theme::color(color::INK_MUTED))
        .truncate()
        .child(words.into())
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
