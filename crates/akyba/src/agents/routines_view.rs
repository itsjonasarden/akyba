//! Automations ("routines" in the code): agents Akyba starts on a schedule
//! (`akyba_core::agents::routines`). The dialog lists them on the left under a search, as Settings lists its sections; the
//! one picked is edited on the right, each change saved as it's made, with its own runs under it.
//! An automation opens a pane in its repository, named after it, and starts its agent with its
//! prompt; a run whose time passed while Akyba was closed shows as missed, to run by hand. The
//! schedule is looked at every half minute, by one loop for the whole app.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use akyba_core::agents::Agent;
use akyba_core::agents::models;
use akyba_core::agents::routines::{self, Book, Day, Routine, Run, Schedule};
use akyba_core::phone::remote::AutomationsThere;
use akyba_design::{color, icon, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::{
    Action, AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity,
    Window, actions, div, prelude::FluentBuilder as _, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::Workspace;
use akyba_core::grid::layout::TabId;
use akyba_design::text;

/// How often the schedule is looked at.
const EVERY: Duration = Duration::from_secs(30);

/// One change to the book at a time: the loop and the list both write it.
static BOOK: Mutex<()> = Mutex::new(());

/// What runs did since Automations was last opened, as the book last read said: the title bar's
/// Automations button carries its square then (`Book::news`).
static NEWS: Mutex<Option<routines::News>> = Mutex::new(None);

/// How each run's agent was last heard to be doing, by the run's automation and time: a pane
/// reports its state again and again, and the book is written only when it changes.
static HEARD: Mutex<Vec<(String, i64, routines::Outcome)>> = Mutex::new(Vec::new());

/// What runs did since Automations was last opened, the one that matters most.
pub fn news() -> Option<routines::News> {
    NEWS.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

fn note_news(book: &Book) {
    *NEWS.lock().unwrap_or_else(PoisonError::into_inner) = book.news();
}

/// Notes how a run's agent is doing, from its pane's state, once per change, for its line in
/// Automations and the title bar's button. It's the pane's state, so it's the same for Claude
/// Code, Codex and Antigravity. The pane's own notifications are untouched: this adds none.
pub fn note_run(routine: String, due: i64, state: akyba_core::agents::state::AgentState, cx: &mut App) {
    let Some(outcome) = routines::Outcome::of(state) else { return };
    {
        let mut heard = HEARD.lock().unwrap_or_else(PoisonError::into_inner);
        if heard.iter().any(|(known, at, said)| *known == routine && *at == due && *said == outcome) {
            return;
        }
        heard.retain(|(known, at, _)| !(*known == routine && *at == due));
        heard.push((routine.clone(), due, outcome));
        // Only the latest runs' are worth keeping.
        let extra = heard.len().saturating_sub(64);
        heard.drain(..extra);
    }
    let now = crate::git::worktrees_view::now();
    cx.spawn(async move |cx| {
        cx.background_spawn(async move { change_book(|book| book.note_outcome(&routine, due, outcome, now)) }).await;
        cx.update(App::refresh_windows);
    })
    .detach();
}

/// Notes that a run's pane closed: a run still at work or waiting is closed, one that finished or
/// failed stays so.
pub fn run_closed(routine: String, due: i64, cx: &mut App) {
    let now = crate::git::worktrees_view::now();
    cx.spawn(async move |cx| {
        cx.background_spawn(async move { change_book(|book| book.closed(&routine, due, now)) }).await;
        cx.update(App::refresh_windows);
    })
    .detach();
}

fn book_file() -> Option<PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join("routines.json"))
}

/// Reads the book. Off the main thread.
pub fn read_book() -> Book {
    let _held = BOOK.lock().unwrap_or_else(PoisonError::into_inner);
    let book = book_file().map(|file| Book::load(&file)).unwrap_or_default();
    note_news(&book);
    book
}

/// Changes the book on disk. Off the main thread.
pub fn change_book<T>(change: impl FnOnce(&mut Book) -> T) -> Option<T> {
    let _held = BOOK.lock().unwrap_or_else(PoisonError::into_inner);
    let file = book_file()?;
    let mut book = Book::load(&file);
    let result = change(&mut book);
    let _ = book.save(&file);
    note_news(&book);
    Some(result)
}

/// Starts looking at the schedule, for as long as Akyba runs. Automated runs don't, unless
/// `AKYBA_ROUTINES=1` asks.
pub fn start(cx: &mut App) {
    // What runs did while Akyba was closed (missed ones), for the title bar, at once. Runs left at
    // work when it quit are closed: their panes are gone. One left waiting for you still waits.
    cx.spawn(async move |cx| {
        cx.background_spawn(async {
            if read_book().has_open_runs() {
                change_book(|book| book.close_open_runs(crate::git::worktrees_view::now()));
            }
        })
        .await;
        cx.update(App::refresh_windows);
    })
    .detach();
    if crate::spike::is_automated() && std::env::var_os("AKYBA_ROUTINES").is_none() {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            let due = cx
                .background_spawn(async {
                    change_book(|book| {
                        let due = routines::check_now(book);
                        due.into_iter()
                            .filter_map(|(id, at)| book.routine(&id).cloned().map(|routine| (routine, at)))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
                })
                .await;
            cx.update(App::refresh_windows);
            for (routine, at) in due {
                cx.update(|cx| {
                    let _ = run_routine(routine, at, cx);
                });
            }
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

/// Starts a routine for its time `due` in the window that has its repository open (else the one in
/// front, else the first), and writes the run down; with no window open, it's missed. Answers the
/// window and pane it opened.
pub fn run_routine(routine: Routine, due: i64, cx: &mut App) -> Option<(AnyWindowHandle, TabId)> {
    let holder =
        crate::workspace::all().into_iter().find(|(_, workspace)| workspace.read(cx).repos().contains(&routine.folder));
    let opened = if let Some((window, workspace)) = holder {
        window
            .update(cx, |_, window, cx| {
                workspace.update(cx, |workspace, cx| workspace.start_routine(&routine, due, window, cx))
            })
            .ok()
            .flatten()
            .map(|tab| (window, tab))
    } else {
        let mut opened = None;
        crate::workspace::in_any(cx, |workspace, window, cx| {
            opened = workspace.start_routine(&routine, due, window, cx).map(|tab| (window.window_handle(), tab));
        });
        opened
    };
    let started = opened.is_some();
    let now = crate::git::worktrees_view::now();
    cx.background_spawn(async move {
        change_book(|book| {
            if started {
                book.started(&routine.id, due, now);
            } else {
                book.runs.push(Run::missed(&routine.id, due));
            }
        })
    })
    .detach();
    opened
}

/// Notes the fresh worktree a run went in.
pub fn ran_in(routine: String, due: i64, worktree: PathBuf, cx: &mut App) {
    cx.background_spawn(async move { change_book(|book| book.ran_in(&routine, due, &worktree)) }).detach();
}

/// Removes a run's fresh worktree once its pane closed, off the main thread, unless the run left
/// work there; then it stays, and a notification says why.
pub fn tidy(dir: PathBuf, base: String, cx: &mut App) {
    cx.background_spawn(async move {
        if let Ok(routines::Tidied::Kept(why)) = routines::tidy_fresh_worktree(&dir, &base) {
            let name = dir.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            crate::shell::notify::post(
                &name,
                &format!("{name} stays"),
                &format!("The automation's worktree stays: {why}."),
                false,
            );
        }
    })
    .detach();
}

/// Ties a routine's run to the Claude session it started, so the list can resume it.
pub fn tie_session(routine: String, due: i64, session: String, cx: &mut App) {
    cx.background_spawn(async move { change_book(|book| book.tie_session(&routine, due, &session)) }).detach();
}

/// How often on a day it runs: once at its time, or every few hours from it until midnight or the
/// end of its window.
const OFTEN: [Option<u32>; 5] = [None, Some(1), Some(2), Some(3), Some(6)];

/// The words for how often it runs, in its dropdown.
fn often_words(every: Option<u32>) -> String {
    match every {
        None => "At a time".to_owned(),
        Some(1) => "Every hour".to_owned(),
        Some(hours) => format!("Every {hours} hours"),
    }
}

actions!(automations, [PauseAutomation, DuplicateAutomation, OpenLastRun, DeleteAutomation]);

/// What the right side shows: an automation, by its id, or one being drafted.
#[derive(Clone, PartialEq, Eq)]
enum Selected {
    Automation(String),
    Draft,
    /// A linked Mac's automation whose schedule this Mac can't read (that Mac is newer), by its id.
    Unreadable(String),
}

/// Where an automation's ⋯ menu is open: by its title, or on its line in the list.
#[derive(Clone, PartialEq, Eq)]
enum MenuAt {
    Header,
    /// The line of the automation, by the Mac it's on (none: this one) and its id.
    Line(Option<u64>, String),
}

/// The picked automation's settings that aren't typed.
#[derive(Clone)]
struct Form {
    /// The days it runs on, Monday first.
    days: Vec<Day>,
    /// Every this many hours from its time; `None` once a day.
    every: Option<u32>,
    agent: Agent,
    /// The agent's account, by its id; none, its default when it runs.
    account: Option<String>,
    /// The model it starts on, by its id; none, the agent's default.
    model: Option<String>,
    fresh_worktree: bool,
    folder: PathBuf,
}

pub struct RoutinesView {
    workspace: WeakEntity<Workspace>,
    /// Where a new automation runs to begin with: the focused pane's checkout.
    folder: PathBuf,
    /// The repositories to pick from: the open ones, then the others Akyba knows.
    repos: Vec<PathBuf>,
    /// `None` while it's read.
    book: Option<Book>,
    selected: Option<Selected>,
    name: Entity<InputState>,
    prompt: Entity<TextareaState>,
    at: Entity<InputState>,
    /// The end of the window it runs every few hours in; empty runs until midnight.
    until: Entity<InputState>,
    form: Form,
    /// Set while the fields are filled from a pick, so filling them isn't saved as an edit.
    filling: bool,
    /// What's wrong with what was typed, so it isn't saved.
    problem: Option<String>,
    /// Where the ⋯ menu is open, if it is.
    menu: Option<MenuAt>,
    /// The repository dropdown is open, and what's typed to find one in it.
    repos_open: bool,
    repo_search: Entity<InputState>,
    /// What's typed to find an automation by its name, over the list.
    search: Entity<InputState>,
    list_scroll: gpui_kit::ScrollHandle,
    detail_scroll: gpui_kit::ScrollHandle,
    _edits: [Subscription; 6],
    /// The Mac the selected automation (or the draft) is on: none for this one, else a linked
    /// Mac's key (Machines).
    on: Option<u64>,
    /// Each linked Mac's automations, by its key and name, as it last sent them.
    linked: Vec<(u64, String, AutomationsThere)>,
    /// Keeps `linked` current while the window is open.
    _machines: Subscription,
    /// The linked Macs asked for their automations.
    asked: Vec<u64>,
    /// Each agent's models, as far as they've been read (`load_models`).
    models: Vec<(Agent, Vec<models::Model>)>,
}

impl RoutinesView {
    fn new(
        workspace: WeakEntity<Workspace>,
        folder: PathBuf,
        mut repos: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The open repositories first, then the others Akyba has opened.
        for known in crate::settings::load().recent_projects {
            if !repos.contains(&known) {
                repos.push(known);
            }
        }
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Morning dependency check"));
        let prompt = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder("e.g. Update outdated packages and run the tests")
                .auto_grow(3, 8)
        });
        let at = cx.new(|cx| InputState::new(window, cx).default_value("09:00"));
        // Left empty, it runs until midnight, as an automation from before windows does.
        let until = cx.new(|cx| InputState::new(window, cx).placeholder("24:00"));
        let repo_search = cx.new(|cx| InputState::new(window, cx).placeholder("Find a repository"));
        let edited = |this: &mut Self, event: &InputEvent, cx: &mut Context<Self>| {
            if matches!(event, InputEvent::Change) {
                this.edited(cx);
            }
        };
        let search = cx.subscribe(&repo_search, |_, _, _: &InputEvent, cx| cx.notify());
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Search automations"));
        let found = cx.subscribe(&find, |_, _, _: &InputEvent, cx| cx.notify());
        let edits = [
            cx.subscribe(&name, move |this, _, event: &InputEvent, cx| edited(this, event, cx)),
            cx.subscribe(&prompt, move |this, _, event: &InputEvent, cx| edited(this, event, cx)),
            cx.subscribe(&at, move |this, _, event: &InputEvent, cx| edited(this, event, cx)),
            cx.subscribe(&until, move |this, _, event: &InputEvent, cx| edited(this, event, cx)),
            search,
            found,
        ];
        let form = Form {
            days: Day::ALL.to_vec(),
            every: None,
            agent: crate::agents::agent_choice::current(cx),
            account: None,
            model: None,
            // A spike shows it on (`AKYBA_AUTOMATIONS_FRESH=1`).
            fresh_worktree: std::env::var_os("AKYBA_AUTOMATIONS_FRESH").is_some(),
            folder: folder.clone(),
        };
        let view = Self {
            workspace,
            folder,
            repos,
            book: None,
            selected: None,
            name,
            prompt,
            at,
            until,
            form,
            filling: false,
            problem: None,
            menu: None,
            // A spike shows it open (`AKYBA_AUTOMATIONS_REPOS=1`).
            repos_open: std::env::var_os("AKYBA_AUTOMATIONS_REPOS").is_some(),
            repo_search,
            search: find,
            list_scroll: gpui_kit::ScrollHandle::new(),
            detail_scroll: gpui_kit::ScrollHandle::new(),
            _edits: edits,
            on: None,
            linked: linked_books(cx),
            _machines: cx.observe_global::<crate::machines::Machines>(|this, cx| {
                this.ask_linked(cx);
                this.linked = linked_books(cx);
                cx.notify();
            }),
            asked: Vec::new(),
            models: vec![(Agent::Claude, models::claude())],
        };
        let mut view = view;
        view.ask_linked(cx);
        Self::load_models(cx);
        Self::reload(window, cx);
        Self::spike_linked(window, cx);
        view
    }

    /// A spike picks a linked Mac's first automation once it's there (`AKYBA_AUTOMATION_LINKED=pick`),
    /// and pauses it too with `pause`.
    fn spike_linked(window: &mut Window, cx: &mut Context<Self>) {
        if let Ok(what) = std::env::var("AKYBA_AUTOMATION_LINKED") {
            cx.spawn_in(window, async move |this, cx| {
                for _ in 0..80 {
                    cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                    let done = this.update_in(cx, |this, window, cx| {
                        let Some((key, there)) = this.linked.first().map(|(key, _, there)| (*key, there.clone()))
                        else {
                            return false;
                        };
                        let picked = if what == "unreadable" {
                            there.unreadable.first().map(|unreadable| Selected::Unreadable(unreadable.id.clone()))
                        } else {
                            there.book.routines.first().map(|routine| Selected::Automation(routine.id.clone()))
                        };
                        let Some(picked) = picked else { return false };
                        this.on = Some(key);
                        this.select(Some(picked), window, cx);
                        if what == "pause" {
                            this.pick(&PauseAutomation, window, cx);
                        }
                        true
                    });
                    if done.unwrap_or(true) {
                        break;
                    }
                }
            })
            .detach();
        }
    }

    /// Reads the models of the agents ready on this Mac that keep a list (Codex's file, Antigravity's
    /// `agy models`), off the main thread; Claude Code's are its aliases, there from the start.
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

    /// Asks each linked Mac for its automations, once, as it links, so they show under its name.
    fn ask_linked(&mut self, cx: &mut Context<Self>) {
        for (key, _) in crate::machines::linked(cx) {
            if !self.asked.contains(&key) {
                self.asked.push(key);
                crate::machines::tell(key, &akyba_core::phone::protocol::FromPhone::AutomationBook, cx);
            }
        }
    }

    /// The automations of the Mac the selection is on.
    fn book_here(&self) -> Option<&Book> {
        match self.on {
            None => self.book.as_ref(),
            Some(key) => self.linked.iter().find(|(known, ..)| *known == key).map(|(_, _, there)| &there.book),
        }
    }

    fn reload(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let book = cx.background_spawn(async { read_book() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.book = Some(book);
                // Still there, or the first one; a draft stays a draft.
                let first = this.book.as_ref().and_then(|book| book.routines.first()).map(|routine| routine.id.clone());
                let keep = match &this.selected {
                    Some(Selected::Draft | Selected::Unreadable(_)) => true,
                    Some(Selected::Automation(id)) => this.routine(id).is_some(),
                    None => false,
                };
                if !keep {
                    // A spike opens on a draft (`AKYBA_AUTOMATIONS_DRAFT=1`).
                    let draft = std::env::var_os("AKYBA_AUTOMATIONS_DRAFT").is_some();
                    let pick = if draft { Some(Selected::Draft) } else { first.map(Selected::Automation) };
                    this.select(pick, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Changes the book, then reads it again. A linked Mac's changes are sent to it, as the
    /// automations they add, replace or delete, and it sends its book back.
    fn change(&mut self, change: impl FnOnce(&mut Book) + Send + 'static, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.on {
            let Some(before) = self.book_here().cloned() else { return };
            let mut after = before.clone();
            change(&mut after);
            for routine in &after.routines {
                if before.routine(&routine.id) != Some(routine) {
                    let save = akyba_core::phone::protocol::FromPhone::SaveAutomation { automation: routine.clone() };
                    crate::machines::tell(key, &save, cx);
                }
            }
            for gone in before.routines.iter().filter(|routine| after.routine(&routine.id).is_none()) {
                let delete = akyba_core::phone::protocol::FromPhone::DeleteAutomation { id: gone.id.clone() };
                crate::machines::tell(key, &delete, cx);
            }
            if let Some((_, _, there)) = self.linked.iter_mut().find(|(known, ..)| *known == key) {
                there.book = after;
            }
            cx.notify();
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            cx.background_spawn(async move { change_book(change) }).await;
            let _ = this.update_in(cx, |_, window, cx| Self::reload(window, cx));
        })
        .detach();
    }

    fn routine(&self, id: &str) -> Option<&Routine> {
        self.book_here().and_then(|book| book.routine(id))
    }

    /// Shows `selected` on the right, its fields filled from it (or empty, for a draft).
    fn select(&mut self, selected: Option<Selected>, window: &mut Window, cx: &mut Context<Self>) {
        let routine = match &selected {
            Some(Selected::Automation(id)) => self.routine(id).cloned(),
            _ => None,
        };
        self.filling = true;
        let (name, prompt) = routine.as_ref().map_or_else(Default::default, |r| (r.name.clone(), r.prompt.clone()));
        let at = routine.as_ref().map_or_else(|| "09:00".to_owned(), |routine| routine.schedule.at.clone());
        self.name.update(cx, |input, cx| input.set_value(name, window, cx));
        self.prompt.update(cx, |input, cx| input.set_value(prompt, window, cx));
        self.at.update(cx, |input, cx| input.set_value(at, window, cx));
        let until = routine.as_ref().and_then(|routine| routine.schedule.until.clone()).unwrap_or_default();
        self.until.update(cx, |input, cx| input.set_value(until, window, cx));
        self.form = match &routine {
            Some(routine) => Form {
                days: routine.schedule.days.clone(),
                every: routine.schedule.every,
                agent: routine.agent,
                account: routine.account.clone(),
                model: routine.model.clone(),
                fresh_worktree: routine.fresh_worktree,
                folder: routine.folder.clone(),
            },
            None => Form {
                days: Day::ALL.to_vec(),
                every: None,
                agent: crate::agents::agent_choice::current(cx),
                account: None,
                model: None,
                fresh_worktree: std::env::var_os("AKYBA_AUTOMATIONS_FRESH").is_some(),
                // Another Mac's runs in one of its repositories.
                folder: match self.on {
                    Some(key) => self.repos_on(key, cx).into_iter().next().unwrap_or_default(),
                    None => self.folder.clone(),
                },
            },
        };
        self.filling = false;
        self.selected = selected;
        self.problem = None;
        // A spike opens the selected automation's ⋯ (`AKYBA_AUTOMATION_MENU=1`).
        self.menu = (matches!(self.selected, Some(Selected::Automation(_)))
            && std::env::var_os("AKYBA_AUTOMATION_MENU").is_some())
        .then_some(MenuAt::Header);
        cx.notify();
    }

    /// The schedule as the fields have it.
    fn schedule(&self, cx: &App) -> Schedule {
        let at = self.at.read(cx).value().trim().to_owned();
        // Monday first, however they were picked.
        let days = Day::ALL.into_iter().filter(|day| self.form.days.contains(day)).collect();
        // Its window's end, every few hours: empty, or midnight written as 24:00, runs until midnight.
        let until = self.until.read(cx).value().trim().to_owned();
        let until = (self.form.every.is_some() && !until.is_empty() && until != "24:00").then_some(until);
        Schedule { days, at, every: self.form.every, until }
    }

    /// What's wrong with the fields, if anything.
    fn check(&self, cx: &App) -> Option<&'static str> {
        if self.name.read(cx).value().trim().is_empty() {
            Some("Give it a name.")
        } else if self.prompt.read(cx).value().trim().is_empty() {
            Some("Say what the agent is asked.")
        } else {
            self.schedule(cx).problem()
        }
    }

    /// A field changed: an automation saves it at once, when it reads; a draft waits for Add.
    fn edited(&mut self, cx: &mut Context<Self>) {
        if self.filling {
            return;
        }
        let Some(Selected::Automation(id)) = self.selected.clone() else {
            cx.notify();
            return;
        };
        self.problem = self.check(cx).map(str::to_owned);
        if self.problem.is_some() {
            cx.notify();
            return;
        }
        let (name, prompt, schedule) = (
            self.name.read(cx).value().trim().to_owned(),
            self.prompt.read(cx).value().trim().to_owned(),
            self.schedule(cx),
        );
        let form = self.form.clone();
        let saved = move |routine: &mut Routine| {
            routine.name = name;
            routine.prompt = prompt;
            routine.schedule = schedule;
            routine.agent = form.agent;
            routine.account = form.account;
            routine.model = form.model;
            routine.fresh_worktree = form.fresh_worktree;
            routine.folder = form.folder;
        };
        // Another Mac's is saved there.
        if let Some(key) = self.on {
            let book = self.linked.iter_mut().find(|(known, ..)| *known == key).map(|(_, _, there)| &mut there.book);
            if let Some(routine) = book.and_then(|book| book.routines.iter_mut().find(|r| r.id == id)) {
                saved(routine);
                let save = akyba_core::phone::protocol::FromPhone::SaveAutomation { automation: routine.clone() };
                crate::machines::tell(key, &save, cx);
            }
            cx.notify();
            return;
        }
        // What's shown changes now; the book on disk off the main thread.
        if let Some(routine) = self.book.as_mut().and_then(|book| book.routines.iter_mut().find(|r| r.id == id)) {
            saved.clone()(routine);
        }
        cx.background_spawn(async move {
            change_book(|book| {
                if let Some(routine) = book.routines.iter_mut().find(|routine| routine.id == id) {
                    saved(routine);
                }
            })
        })
        .detach();
        cx.notify();
    }

    /// Changes a setting that isn't typed, then saves as an edit.
    fn set(&mut self, change: impl FnOnce(&mut Form), cx: &mut Context<Self>) {
        change(&mut self.form);
        self.edited(cx);
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(problem) = self.check(cx) {
            self.problem = Some(problem.to_owned());
            cx.notify();
            return;
        }
        // Unique enough: two automations aren't added in the same nanosecond.
        let made = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        let id = format!("routine-{}", made.as_nanos());
        let routine = Routine {
            id: id.clone(),
            name: self.name.read(cx).value().trim().to_owned(),
            folder: self.form.folder.clone(),
            prompt: self.prompt.read(cx).value().trim().to_owned(),
            schedule: self.schedule(cx),
            on: true,
            agent: self.form.agent,
            fresh_worktree: self.form.fresh_worktree,
            account: self.form.account.clone(),
            model: self.form.model.clone(),
        };
        self.selected = Some(Selected::Automation(id));
        self.change(move |book| book.routines.push(routine), window, cx);
    }

    fn pick(&mut self, action: &dyn Action, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(Selected::Automation(id)) = self.selected.clone() else { return };
        let Some(routine) = self.routine(&id).cloned() else { return };
        let any = action.as_any();
        if any.is::<PauseAutomation>() {
            self.change(
                move |book| {
                    if let Some(routine) = book.routines.iter_mut().find(|routine| routine.id == id) {
                        routine.on = !routine.on;
                    }
                },
                window,
                cx,
            );
        } else if any.is::<DuplicateAutomation>() {
            let made = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
            let copy = Routine {
                id: format!("routine-{}", made.as_nanos()),
                name: format!("{} copy", routine.name),
                ..routine
            };
            self.selected = Some(Selected::Automation(copy.id.clone()));
            self.change(move |book| book.routines.push(copy), window, cx);
        } else if any.is::<OpenLastRun>() {
            self.open_last_run(&routine, window, cx);
        } else if any.is::<DeleteAutomation>() {
            let view = cx.weak_entity();
            chrome::confirm(
                format!("Delete {}?", routine.name),
                "It won't run again. Its past runs go with it; panes it opened stay.",
                "Delete",
                move |window, cx| {
                    let id = id.clone();
                    let _ = view.update(cx, |this, cx| {
                        this.selected = None;
                        this.change(
                            move |book| {
                                book.routines.retain(|routine| routine.id != id);
                                book.runs.retain(|run| run.routine != id);
                            },
                            window,
                            cx,
                        );
                    });
                },
                window,
                cx,
            );
        }
        cx.notify();
    }

    /// A line of the list on the left, drawn as Settings draws its sections: the agent's mark, the
    /// name ("paused" after it while it's off), its last run's time and state square at its end, and
    /// under the pointer its ⋯ in their place. Its schedule and repository are in its tooltip.
    fn render_item(
        &self,
        index: usize,
        routine: &Routine,
        (on, book): (Option<u64>, &Book),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = self.on == on && self.selected == Some(Selected::Automation(routine.id.clone()));
        let last = last_run(Some(book), &routine.id).cloned();
        let id = routine.id.clone();
        let line_id = on.map_or(index, |key| index + 1000 * usize::try_from(key % 1000).unwrap_or(0) + 1000);
        let hover = SharedString::from(format!("automation-line-{line_id}"));
        let at = MenuAt::Line(on, routine.id.clone());
        let open = self.menu.as_ref() == Some(&at);
        // What its last run did, at the end of the line; its ⋯ takes that place under the pointer
        // and while its menu is open. The place is a control wide, so the ⋯ never covers the name.
        let end = div()
            .relative()
            .flex()
            .flex_none()
            .h_full()
            .min_w(len(chrome::CONTROL_HEIGHT))
            .items_center()
            .justify_end()
            .child(
                div()
                    .flex()
                    .items_center()
                    .group_hover(hover.clone(), gpui_kit::Styled::invisible)
                    .when(open, gpui_kit::Styled::invisible)
                    .children(last.map(|run| last_run_mark(&run))),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .flex()
                    .items_center()
                    .invisible()
                    .group_hover(hover.clone(), gpui_kit::Styled::visible)
                    .when(open, gpui_kit::Styled::visible)
                    .child(self.render_menu(("automation-line-menu", line_id), routine, at, cx)),
            );
        list_row(("automation", line_id), selected, hover)
            .tooltip(chrome::tip_saying(format!("{} · {}", routine.schedule.describe(), folder_name(&routine.folder))))
            .child(chrome::agent_mark(routine.agent, icon::MD, line_mark(selected)))
            .child(line_name(routine.name.clone(), selected, (!routine.on).then_some("paused")))
            .child(end)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.on = on;
                this.select(Some(Selected::Automation(id.clone())), window, cx);
            }))
            .into_any_element()
    }

    /// Whether a name is among those the search asks for: all of them while it's empty.
    fn found(&self, name: &str, cx: &App) -> bool {
        let typed = self.search.read(cx).value().trim().to_lowercase();
        typed.is_empty() || name.to_lowercase().contains(&typed)
    }

    /// The left side, as Settings' is: a search on top, then this Mac's automations, then each
    /// linked Mac's under its name (this Mac's under "This Mac" too, once another's are listed),
    /// and New automation at the foot, under a rule.
    fn render_list(&self, book: &Book, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col().gap(len(space::SPACE_0));
        let mine: Vec<(usize, &Routine)> =
            book.routines.iter().enumerate().filter(|(_, routine)| self.found(&routine.name, cx)).collect();
        // A Mac's name heads its automations only when it has some, and this Mac's only when
        // another Mac's are listed too: with one Mac's, there's nothing to tell apart.
        let drafting_here = self.on.is_none() && self.selected == Some(Selected::Draft);
        let others: Vec<_> = self.linked.iter().filter(|(key, _, there)| self.shows_linked(*key, there, cx)).collect();
        if !others.is_empty() && (!mine.is_empty() || drafting_here) {
            list = list.child(mac_header("This Mac".to_owned()));
        }
        let anything = !mine.is_empty() || drafting_here || !others.is_empty();
        for (index, routine) in mine {
            list = list.child(self.render_item(index, routine, (None, book), cx));
        }
        if drafting_here {
            list = list.child(self.render_draft_line("automation-draft", cx));
        }
        for (key, name, there) in others {
            list = list.child(self.render_linked(*key, name, there, cx));
        }
        if !anything {
            list = list.child(
                div()
                    .px(len(space::SPACE_2))
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("No automation matches."),
            );
        }
        let new = list_row("automation-new", false, SharedString::from("automation-new-line"))
            .child(chrome::icon("plus", icon::MD, theme::color(color::INK_MUTED)))
            .child(div().flex_1().min_w_0().truncate().child("New automation"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.on = None;
                this.select(Some(Selected::Draft), window, cx);
            }));
        div()
            .flex_none()
            .w(px(196.))
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(chrome::search_field(&self.search))
            .child(
                // In a small window the list scrolls, as Settings' sections do.
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id("automations-list")
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&self.list_scroll)
                            .child(list),
                    )
                    .children(chrome::more_below(&self.list_scroll)),
            )
            // Apart from the list as Settings' groups are: a faint line, the row's full width.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_2))
                    .child(div().h(px(1.)).bg(chrome::line::inside()))
                    .child(new),
            )
            .into_any_element()
    }

    /// The draft's line, picked, under the Mac it runs on: its name as typed so far, "not saved".
    fn render_draft_line(&self, id: impl Into<gpui_kit::ElementId>, cx: &App) -> AnyElement {
        let typed = self.name.read(cx).value().trim().to_owned();
        let name = if typed.is_empty() { "New automation".to_owned() } else { typed };
        list_row(id, true, SharedString::from("automation-draft-line"))
            .child(chrome::agent_mark(self.form.agent, icon::MD, line_mark(true)))
            .child(line_name(name, true, Some("not saved")))
            .into_any_element()
    }

    /// Whether a linked Mac has anything to list: an automation the search finds, one this Mac
    /// can't read, or the draft, there.
    fn shows_linked(&self, key: u64, there: &AutomationsThere, cx: &App) -> bool {
        there.book.routines.iter().any(|routine| self.found(&routine.name, cx))
            || there.unreadable.iter().any(|unreadable| self.found(&unreadable.name, cx))
            || (self.on == Some(key) && self.selected == Some(Selected::Draft))
    }

    /// A linked Mac's automations under its name, as this Mac's are listed, then a draft there.
    fn render_linked(&self, key: u64, name: &str, there: &AutomationsThere, cx: &mut Context<Self>) -> AnyElement {
        let book = &there.book;
        let mut section = div().flex().flex_col().gap(len(space::SPACE_0)).child(mac_header(name.to_owned()));
        for (index, routine) in book.routines.iter().enumerate() {
            if self.found(&routine.name, cx) {
                section = section.child(self.render_item(index, routine, (Some(key), book), cx));
            }
        }
        // Those whose schedule this Mac can't read: listed in that Mac's words, opened read-only.
        for (index, unreadable) in there.unreadable.iter().enumerate() {
            if !self.found(&unreadable.name, cx) {
                continue;
            }
            let selected = self.on == Some(key) && self.selected == Some(Selected::Unreadable(unreadable.id.clone()));
            let id = unreadable.id.clone();
            let line_id = index + usize::try_from(key % 1000).unwrap_or(0) * 1000;
            section = section.child(
                list_row(
                    ("automation-unreadable", line_id),
                    selected,
                    SharedString::from(format!("unreadable-{line_id}")),
                )
                .tooltip(chrome::tip_saying(format!(
                    "{} · {}",
                    unreadable.described,
                    folder_name(Path::new(&unreadable.folder))
                )))
                .child(chrome::icon("calendar-clock", icon::MD, line_mark(selected)))
                .child(line_name(unreadable.name.clone(), selected, (!unreadable.on).then_some("paused")))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.on = Some(key);
                    this.select(Some(Selected::Unreadable(id.clone())), window, cx);
                })),
            );
        }
        // A draft whose Runs on is this Mac shows under it.
        if self.on == Some(key) && self.selected == Some(Selected::Draft) {
            section = section.child(self.render_draft_line(("automation-draft-on", key), cx));
        }
        section.into_any_element()
    }

    /// The Macs an automation can run on: this one, then each linked Mac, by key and name.
    fn macs(&self) -> Vec<(Option<u64>, String)> {
        std::iter::once((None, "This Mac".to_owned()))
            .chain(self.linked.iter().map(|(key, name, _)| (Some(*key), name.clone())))
            .collect()
    }

    /// Runs on: which Mac the automation (or the draft) is on, as a dropdown; there only while a
    /// Mac is linked, since with this one alone there's nothing to choose.
    fn render_runs_on(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let macs = self.macs();
        if macs.len() < 2 {
            return None;
        }
        let values: Vec<chrome::Choice> = macs.iter().map(|(_, name)| chrome::Choice::new(name.clone())).collect();
        let chosen = macs.iter().position(|(key, _)| *key == self.on).unwrap_or(0);
        let view = cx.weak_entity();
        Some(chrome::choice("automation-runs-on", &values, chosen, None, move |index, window, cx| {
            let target = macs[index].0;
            let _ = view.update(cx, |this, cx| this.move_to(target, window, cx));
        }))
    }

    /// Puts the draft, or the picked automation, on another Mac (`None`: this one). Its repository
    /// stays when that Mac has the same folder, else it's that Mac's first. A saved one is added
    /// there and deleted here, with its runs: they were this Mac's.
    fn move_to(&mut self, target: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        if target == self.on {
            return;
        }
        let repos = match target {
            Some(key) => self.repos_on(key, cx),
            None => self.repos.clone(),
        };
        if !repos.contains(&self.form.folder) {
            let first = repos.into_iter().next();
            self.form.folder = match target {
                Some(_) => first.unwrap_or_default(),
                None => first.unwrap_or_else(|| self.folder.clone()),
            };
        }
        self.repos_open = false;
        let Some(Selected::Automation(id)) = self.selected.clone() else {
            // A draft just goes; Add puts it on the Mac it's on.
            self.on = target;
            cx.notify();
            return;
        };
        let Some(mut routine) = self.routine(&id).cloned() else { return };
        routine.folder.clone_from(&self.form.folder);
        let gone = id.clone();
        self.change(
            move |book| {
                book.routines.retain(|routine| routine.id != gone);
                book.runs.retain(|run| run.routine != gone);
            },
            window,
            cx,
        );
        self.on = target;
        self.change(move |book| book.routines.push(routine), window, cx);
        cx.notify();
    }

    /// The pane a linked Mac's automation's last run still has open there.
    fn open_there(&self, key: u64, id: &str) -> Option<String> {
        self.linked.iter().find(|(known, ..)| *known == key).and_then(|(_, _, there)| there.open.get(id).cloned())
    }

    /// A linked Mac's repositories, by their folders there.
    fn repos_on(&self, key: u64, cx: &App) -> Vec<PathBuf> {
        let _ = self;
        crate::machines::get(key, cx)
            .map(|machine| machine.repos.iter().map(|repo| PathBuf::from(&repo.id)).collect())
            .unwrap_or_default()
    }

    /// The title: the name as typed in its field, or "New automation" until it has one; for a saved
    /// automation Run now (primary when its last run was missed) and its ⋯.
    fn render_header(&self, routine: Option<&Routine>, cx: &mut Context<Self>) -> AnyElement {
        let typed = self.name.read(cx).value().trim().to_owned();
        let title = if typed.is_empty() { "New automation".to_owned() } else { typed };
        // As Settings titles a section.
        let mut header =
            div().flex().flex_none().items_center().gap(len(space::SPACE_3)).pb(len(space::SPACE_2)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_scale(text::TITLE)
                    .line_height(px(text::TITLE.line_height))
                    .child(title),
            );
        if let Some(routine) = routine {
            let missed = last_run(self.book_here(), &routine.id).is_some_and(|run| run.ran.is_none());
            let run = routine.clone();
            let on = self.on;
            header = header
                .child(chrome::button("automation-run", "Run now", missed).on_click(move |_, window, cx| {
                    // Another Mac's runs there; its pane shows in its repository here.
                    if let Some(key) = on {
                        let run_there = akyba_core::phone::protocol::FromPhone::RunAutomation { id: run.id.clone() };
                        crate::machines::tell(key, &run_there, cx);
                        return;
                    }
                    window.close_dialog(cx);
                    // After this click: the run opens its pane through this very window, which is
                    // busy with the click until it's done.
                    let run = run.clone();
                    cx.defer(move |cx| {
                        let _ = run_routine(run, crate::git::worktrees_view::now(), cx);
                    });
                }))
                .child(self.render_menu("automation-menu", routine, MenuAt::Header, cx));
        }
        header.into_any_element()
    }

    /// The picked automation, or the draft: its title, Run now and ⋯, its settings (its name first),
    /// its runs.
    fn render_detail(&self, cx: &mut Context<Self>) -> AnyElement {
        if let (Some(key), Some(Selected::Unreadable(id))) = (self.on, &self.selected) {
            return self.render_unreadable(key, id);
        }
        let draft = self.selected == Some(Selected::Draft);
        let routine = match &self.selected {
            Some(Selected::Automation(id)) => self.routine(id).cloned(),
            _ => None,
        };
        let now = crate::git::worktrees_view::now();
        let header = self.render_header(routine.as_ref(), cx);
        let mut rows = div().flex().flex_col().gap(len(space::SPACE_1));
        // The name is a field like the others, in its own slab, as wide as the dropdowns under it.
        // Its words start where theirs do: the field keeps 2 of its own inside its padding, so 6
        // here lands them on the dropdowns' 8.
        let name = chrome::input(&self.name).px(len(space::SPACE_2));
        rows = rows.child(slab(
            "Name",
            None,
            div().flex_none().w(px(chrome::look().control_column)).child(name).into_any_element(),
            false,
        ));
        rows = rows.children(self.render_runs_on(cx).map(|macs| slab("Runs on", None, macs, false)));
        rows = rows.child(slab(
            "What the agent is asked",
            None,
            chrome::text_area(&self.prompt, None).into_any_element(),
            true,
        ));
        rows = rows.child(slab("Agent", None, self.render_agents(cx), false));
        rows = rows.child(slab("Model", None, self.render_models(cx), false));
        rows = rows.children(self.render_accounts(cx).map(|accounts| slab("Account", None, accounts, false)));
        rows = rows.child(slab("Repository", None, self.render_repos(cx), false));
        let next = if routine.as_ref().is_some_and(|routine| !routine.on) {
            "Paused".to_owned()
        } else {
            let probe = Routine {
                id: String::new(),
                name: String::new(),
                folder: PathBuf::new(),
                prompt: String::new(),
                schedule: self.schedule(cx),
                on: true,
                agent: self.form.agent,
                fresh_worktree: false,
                account: None,
                model: None,
            };
            routines::next_time(&probe, now).map_or_else(String::new, |next| {
                let label = routines::local_label(next);
                if draft { format!("First run: {label}") } else { format!("Next: {label}") }
            })
        };
        rows = rows.child(wrapping_slab("Schedule", Some(next), self.render_schedule(cx)));
        let view = cx.weak_entity();
        rows = rows.child(slab(
            "Run in a fresh worktree",
            Some("Removed when its pane closes, unless work is left.".to_owned()),
            chrome::switch("automation-fresh", self.form.fresh_worktree, move |on, _, cx| {
                let on = *on;
                let _ = view.update(cx, |this, cx| this.set(|form| form.fresh_worktree = on, cx));
            }),
            false,
        ));
        // Its settings scroll under the title, which stays. They clip at their edges: a few points
        // of room on the left, taken back by the margin, keep a focused field's ring whole.
        let mut detail = div()
            .id("automation-detail")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.detail_scroll)
            .ml(len(-space::SPACE_1))
            .pl(len(space::SPACE_1))
            .child(rows)
            .children(
                self.problem
                    .clone()
                    .map(|problem| chrome::problem(problem).pt(len(space::SPACE_2)).text_scale(text::META)),
            );
        if let Some(routine) = &routine {
            detail = detail.child(self.render_runs(routine, cx));
        }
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
            .child(div().relative().flex_1().min_h_0().child(detail).children(chrome::more_below(&self.detail_scroll)))
            .into_any_element()
    }

    /// The draft's Cancel and Add automation, at the foot of its form.
    fn render_draft_buttons(cx: &mut Context<Self>) -> AnyElement {
        chrome::over_buttons(
            div(),
            chrome::Above::Edge,
            div().flex().justify_end().child(chrome::button_group(
                space::SPACE_3,
                [
                    chrome::button("automation-cancel", "Cancel", false).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.on = None;
                            let first = this.book.as_ref().and_then(|book| book.routines.first()).map(|r| r.id.clone());
                            this.select(first.map(Selected::Automation), window, cx);
                        },
                    )),
                    chrome::button("automation-add", "Add automation", true)
                        .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                ],
            )),
        )
        .into_any_element()
    }

    /// A linked Mac's automation this Mac can't read: its name and schedule in that Mac's words,
    /// what to do to edit it, and Run now, which works whatever its shape.
    fn render_unreadable(&self, key: u64, id: &str) -> AnyElement {
        let Some(unreadable) = self
            .linked
            .iter()
            .find(|(known, ..)| *known == key)
            .and_then(|(_, _, there)| there.unreadable.iter().find(|unreadable| unreadable.id == id))
        else {
            return div().into_any_element();
        };
        let run_id = unreadable.id.clone();
        let line = |words: String, ink| div().text_scale(text::LABEL).text_color(theme::color(ink)).child(words);
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_scale(text::TITLE)
                            .font_weight(theme::name_weight())
                            .child(unreadable.name.clone()),
                    )
                    .child(chrome::button("automation-run", "Run now", false).on_click(move |_, _, cx| {
                        let run = akyba_core::phone::protocol::FromPhone::RunAutomation { id: run_id.clone() };
                        crate::machines::tell(key, &run, cx);
                    })),
            )
            .child(line(
                format!("{} · {}", unreadable.described, folder_name(Path::new(&unreadable.folder))),
                color::INK_MUTED,
            ))
            .child(line("Update Akyba on this Mac to edit it.".to_owned(), color::INK_MUTED))
            .into_any_element()
    }

    /// The routine's last run that ran, newest first.
    fn last_run(&self, routine: &Routine) -> Option<Run> {
        self.book_here()?.runs.iter().rev().find(|run| run.routine == routine.id && run.ran.is_some()).cloned()
    }

    /// Whether the last run can be opened: its pane is still open, or its session can be resumed.
    fn last_run_opens(&self, routine: &Routine, cx: &App) -> bool {
        // Another Mac's opens while its pane there is open.
        if let Some(key) = self.on {
            return self.open_there(key, &routine.id).is_some();
        }
        let Some(run) = self.last_run(routine) else { return false };
        let pane = self.workspace.upgrade().and_then(|workspace| workspace.read(cx).pane_of_run(&routine.id, run.due));
        pane.is_some() || (run.session.is_some() && routine.folder.is_dir())
    }

    /// Goes to the last run's pane, or resumes its session in a new one, as its line under Runs does.
    fn open_last_run(&self, routine: &Routine, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.on {
            let Some(pane) = self.open_there(key, &routine.id) else { return };
            let Some(workspace) = self.workspace.upgrade() else { return };
            window.close_dialog(cx);
            workspace.update(cx, |workspace, cx| workspace.show_remote_pane(key, &pane, window, cx));
            return;
        }
        let Some(run) = self.last_run(routine) else { return };
        let Some(workspace) = self.workspace.upgrade() else { return };
        let pane = workspace.read(cx).pane_of_run(&routine.id, run.due);
        window.close_dialog(cx);
        match (pane, run.session) {
            (Some(tab), _) => workspace.update(cx, |workspace, cx| workspace.go_to_tab(tab, window, cx)),
            (None, Some(session)) => workspace.update(cx, |workspace, cx| {
                workspace.resume_session(&routine.folder, routine.agent, &session, window, cx);
            }),
            (None, None) => {}
        }
    }

    /// An automation's ⋯ (`id`), by its title or on its line (`at`), and its menu while it's open:
    /// Pause or Resume, Duplicate, Open the last run while it can be, and Delete. The line's picks
    /// its automation first, since the menu acts on the one picked.
    fn render_menu(
        &self,
        id: impl Into<gpui_kit::ElementId>,
        routine: &Routine,
        at: MenuAt,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let items: Vec<crate::shell::menu::Item> = vec![
            Some((
                if routine.on { "pause" } else { "play" },
                if routine.on { "Pause" } else { "Resume" },
                Box::new(PauseAutomation),
            )),
            Some(("files", "Duplicate", Box::new(DuplicateAutomation))),
        ];
        // Its last run, while it can be opened (its pane) or resumed (its session).
        let items: Vec<crate::shell::menu::Item> = items
            .into_iter()
            .chain(
                self.last_run_opens(routine, cx)
                    .then(|| Some(("external-link", "Open the last run", OpenLastRun.boxed_clone()))),
            )
            .chain([None, Some(("trash", "Delete", DeleteAutomation.boxed_clone()))])
            .collect();
        let open = self.menu.as_ref() == Some(&at);
        let (picked, dismissed) = (cx.weak_entity(), cx.weak_entity());
        let picks = routine.id.clone();
        div()
            .relative()
            .flex_none()
            .child(
                chrome::icon_button(id, "ellipsis", true)
                    .tooltip(chrome::tip("Pause, duplicate, open its last run or delete"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        // Not a click on the line under it.
                        cx.stop_propagation();
                        if this.menu.as_ref() == Some(&at) {
                            this.menu = None;
                            cx.notify();
                            return;
                        }
                        if let MenuAt::Line(on, _) = &at {
                            let picking = Some(Selected::Automation(picks.clone()));
                            if this.on != *on || this.selected != picking {
                                this.on = *on;
                                this.select(picking, window, cx);
                            }
                        }
                        this.menu = Some(at.clone());
                        cx.notify();
                    })),
            )
            .children(open.then(|| {
                crate::shell::menu::render(
                    "automation-menu-lines",
                    None,
                    Vec::new(),
                    items,
                    move |action, window, cx| {
                        let _ = picked.update(cx, |this, cx| this.pick(action.as_ref(), window, cx));
                    },
                    move |_, cx| {
                        let _ = dismissed.update(cx, |this, cx| {
                            this.menu = None;
                            cx.notify();
                        });
                    },
                    cx,
                )
            }))
            .into_any_element()
    }

    /// The agents ready on this Mac, as a dropdown, each by its mark and name.
    fn render_agents(&self, cx: &mut Context<Self>) -> AnyElement {
        let ready = crate::agents::agent_choice::ready(cx);
        let values: Vec<chrome::Choice> = ready.iter().copied().map(chrome::Choice::agent).collect();
        let chosen = ready.iter().position(|agent| *agent == self.form.agent).unwrap_or(0);
        let view = cx.weak_entity();
        chrome::choice("automation-agent", &values, chosen, None, move |index, _, cx| {
            let agent = ready[index];
            let _ = view.update(cx, |this, cx| {
                this.set(
                    |form| {
                        // Accounts and models are the agent's own: another agent starts on its
                        // defaults.
                        if form.agent != agent {
                            form.account = None;
                            form.model = None;
                        }
                        form.agent = agent;
                    },
                    cx,
                );
            });
        })
    }

    /// The model the agent starts on, as a dropdown: its default, then the agent's own models with
    /// their versions, newest first under each family (`akyba_core::agents::models`). One saved
    /// that the list no longer has stays, by its id.
    fn render_models(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut models = self
            .models
            .iter()
            .find(|(agent, _)| *agent == self.form.agent)
            .map(|(_, models)| models.clone())
            .unwrap_or_default();
        if let Some(saved) = &self.form.model
            && !models.iter().any(|model| model.id == *saved)
        {
            // Right under the default, outside the families: the list doesn't have it any more.
            let name = models::name_of(&models, saved);
            models.insert(0, models::Model { id: saved.clone(), name, family: String::new() });
        }
        let ids: Vec<Option<String>> =
            std::iter::once(None).chain(models.iter().map(|model| Some(model.id.clone()))).collect();
        let values: Vec<chrome::Choice> = std::iter::once(chrome::Choice::new("Agent's default"))
            // Each under its family, when the agent's list is long enough to need them.
            .chain(models.into_iter().map(|model| {
                let choice = chrome::Choice::new(model.name);
                if model.family.is_empty() { choice } else { choice.in_section(model.family) }
            }))
            .collect();
        let chosen = ids.iter().position(|id| *id == self.form.model).unwrap_or(0);
        let view = cx.weak_entity();
        chrome::choice("automation-model", &values, chosen, None, move |index, _, cx| {
            let id = ids[index].clone();
            let _ = view.update(cx, |this, cx| this.set(|form| form.model = id, cx));
        })
    }

    /// The account the agent runs on, as a dropdown, when it has more than one: its default (named,
    /// so you see which it is now), or one of them for good.
    fn render_accounts(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        // Another Mac's accounts are its own, as it listed them.
        let (accounts, default): (Vec<crate::agents::accounts::Choice>, String) = if let Some(key) = self.on {
            let name = akyba_core::phone::protocol::agent_name(self.form.agent);
            let rows = crate::machines::get(key, cx)?.accounts.get(name)?.clone();
            let default = rows
                .iter()
                .find(|row| row.default)
                .map_or_else(|| akyba_core::agents::accounts::MAIN.to_owned(), |row| row.id.clone());
            (
                rows.into_iter().map(|row| crate::agents::accounts::Choice { id: row.id, name: row.name }).collect(),
                default,
            )
        } else {
            let settings = crate::settings::load();
            let default = crate::agents::accounts::default_for(self.form.agent, &settings);
            (crate::agents::accounts::of(self.form.agent, &settings), default)
        };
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
        let current = ids.iter().position(|id| *id == self.form.account).unwrap_or(0);
        let view = cx.weak_entity();
        Some(chrome::choice("automation-account", &values, current, None, move |index, _, cx| {
            let id = ids[index].clone();
            let _ = view.update(cx, |this, cx| this.set(|form| form.account = id, cx));
        }))
    }

    /// The automation's repository, as a dropdown of those Akyba knows; past a few, a field on top
    /// finds one by name.
    fn render_repos(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut repos = match self.on {
            Some(key) => self.repos_on(key, cx),
            None => self.repos.clone(),
        };
        if !repos.contains(&self.form.folder) {
            repos.insert(0, self.form.folder.clone());
        }
        let field = chrome::dropdown("automation-repository", folder_name(&self.form.folder), self.repos_open)
            .on_click(cx.listener(|this, _, window, cx| {
                this.repos_open = !this.repos_open;
                this.repo_search.update(cx, |search, cx| search.set_value("", window, cx));
                cx.notify();
            }));
        if !self.repos_open {
            return field.into_any_element();
        }
        let many = repos.len() > 6;
        let typed = self.repo_search.read(cx).value().trim().to_lowercase();
        let rows = repos
            .into_iter()
            .filter(|repo| typed.is_empty() || folder_name(repo).to_lowercase().contains(&typed))
            .enumerate()
            .map(|(index, repo)| {
                let chosen = repo == self.form.folder;
                chrome::dropdown_row(("automation-repository-row", index), folder_name(&repo), chosen)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.repos_open = false;
                        let folder = repo.clone();
                        this.set(|form| form.folder = folder, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let search = many.then(|| chrome::input(&self.repo_search).into_any_element());
        let view = cx.weak_entity();
        field
            .child(chrome::dropdown_list("automation-repositories", search, rows, move |_, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.repos_open = false;
                    cx.notify();
                });
            }))
            .into_any_element()
    }

    /// Its days, as a toggle each (all on to begin with), then how often on those days and the
    /// time: once at it, or every few hours from it until midnight or until the end of a window
    /// ("Every hour", 08:00 to 17:00), which may cross midnight.
    fn render_schedule(&self, cx: &mut Context<Self>) -> AnyElement {
        // The days are toggle chips side by side, starting where the schedule's words do.
        let mut days = chrome::chip_row();
        for day in Day::ALL {
            let on = self.form.days.contains(&day);
            days = days.child(
                chrome::toggle_chip(("automation-day", day as usize), day.short(), on)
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
        // An automation saved every 4 or 12 hours keeps that, among the usual choices.
        let mut often = OFTEN.to_vec();
        if !often.contains(&self.form.every) {
            often.push(self.form.every);
            often.sort_by_key(|every| every.unwrap_or(0));
        }
        let view = cx.weak_entity();
        let chosen = often.iter().position(|every| *every == self.form.every).unwrap_or(0);
        let words: Vec<chrome::Choice> = often.iter().map(|every| chrome::Choice::new(often_words(*every))).collect();
        // The dropdown as wide as its longest choice: its words, then its padding, gap and chevron
        // (`chrome::dropdown`), and 4 to spare, as the words' measure runs a little under what
        // they take drawn and a word cut to an ellipsis would hide the choice.
        let weight = theme::weight(text::LABEL);
        let longest = words
            .iter()
            .map(|word| chrome::text_width(&word.label, text::LABEL, weight, cx))
            .fold(px(0.), gpui_kit::Pixels::max);
        let width = longest + len(space::SPACE_3 * 2. + space::SPACE_2 + icon::SM + space::SPACE_1);
        let how = chrome::choice("automation-often", &words, chosen, Some(width), move |index, _, cx| {
            let every = often[index];
            let _ = view.update(cx, |this, cx| this.set(|form| form.every = every, cx));
        });
        // A time field just wide enough for "00:00": its words inset 8 a side, as the name's are,
        // and room for the caret.
        let time = chrome::text_width("00:00", text::LABEL, weight, cx) + len(space::SPACE_3 * 2. + space::SPACE_0);
        let field =
            |state: &Entity<InputState>| div().flex_none().w(time).child(chrome::input(state).px(len(space::SPACE_2)));
        // The days on the left, how often and the times flush right, ending where the dropdowns
        // above do; the line takes the slab's width. When it's too narrow for both, the times'
        // group wraps under the days and still keeps to the right (its left margin is auto).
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
                        .child(field(&self.at))
                        // Every few hours, within a window: from its time to this one (empty:
                        // midnight).
                        .when(self.form.every.is_some(), |times| {
                            times
                                .child(
                                    div()
                                        .text_scale(text::LABEL)
                                        .text_color(theme::color(color::INK_MUTED))
                                        .child("to"),
                                )
                                .child(field(&self.until))
                        }),
                ),
            )
            .into_any_element()
    }

    /// The automation's own runs, newest first: when, how it went (its square and words: running,
    /// finished, needs you, failed, missed, closed), and its pane while it's open.
    fn render_runs(&self, routine: &Routine, cx: &mut Context<Self>) -> AnyElement {
        let runs: Vec<Run> = self
            .book_here()
            .map(|book| book.runs.iter().rev().filter(|run| run.routine == routine.id).take(20).cloned().collect())
            .unwrap_or_default();
        let workspace = self.workspace.upgrade();
        let mut list = div().flex().flex_col().pt(len(space::SPACE_4)).child(
            div()
                .pb(len(space::SPACE_1))
                .text_scale(text::MICRO)
                .font_weight(theme::name_weight())
                .text_color(theme::color(color::INK_FAINT))
                .child("RUNS"),
        );
        if runs.is_empty() {
            list = list.child(
                div()
                    .py(len(space::SPACE_1))
                    .text_scale(text::META)
                    .text_color(theme::color(color::INK_FAINT))
                    .child("No runs yet."),
            );
        }
        for (index, run) in runs.into_iter().enumerate() {
            let pane = workspace.as_ref().and_then(|workspace| workspace.read(cx).pane_of_run(&routine.id, run.due));
            let action = match (pane, &run.session) {
                (Some(tab), _) => {
                    let workspace = self.workspace.clone();
                    Some(quiet_action(("run-open", index), "Open").on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let _ = workspace.update(cx, |workspace, cx| workspace.go_to_tab(tab, window, cx));
                    }))
                }
                (None, Some(session)) if run.ran.is_some() && routine.folder.is_dir() => {
                    let (workspace, folder, session, agent) =
                        (self.workspace.clone(), routine.folder.clone(), session.clone(), routine.agent);
                    Some(quiet_action(("run-resume", index), "Resume").on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        let _ = workspace
                            .update(cx, |workspace, cx| workspace.resume_session(&folder, agent, &session, window, cx));
                    }))
                }
                _ => None,
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_4))
                    .h(len(chrome::CONTROL_HEIGHT))
                    .border_b_1()
                    .border_color(chrome::line::inside())
                    .text_scale(text::LABEL)
                    .child(
                        div()
                            .flex_none()
                            .w(px(150.))
                            .text_color(theme::color(color::INK_MUTED))
                            .child(routines::local_label(run.due)),
                    )
                    // What became of it: its state's square, then its words in ink.
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(len(space::SPACE_2))
                            .text_color(theme::color(color::INK_BODY))
                            // A slot as wide as the mark, so the words line up with or without one.
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(akyba_design::size::DOT))
                                    .children(chrome::run_mark(run.state().mark())),
                            )
                            .child(run.state().words()),
                    )
                    .children(action),
            );
        }
        list.into_any_element()
    }

    /// No automations yet: what one is, and how to make one.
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
                    .max_w(px(520.))
                    .text_center()
                    .text_scale(text::BODY)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("Start an agent on a schedule, while Akyba is open."),
            )
            .child(
                chrome::button("automation-first", "New automation", true)
                    .on_click(cx.listener(|this, _, window, cx| this.select(Some(Selected::Draft), window, cx))),
            )
            .into_any_element()
    }
}

impl Render for RoutinesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // As tall as Settings, or what a small window has room for.
        let frame = div().flex().w_full().h(chrome::dialog_room(window, px(540.)));
        let Some(book) = self.book.clone() else {
            return frame
                .child(
                    div()
                        .text_scale(text::LABEL)
                        .text_color(theme::color(color::INK_MUTED))
                        .child("Reading the automations…"),
                )
                .into_any_element();
        };
        let none_anywhere = book.routines.is_empty()
            && self.linked.iter().all(|(_, _, there)| there.book.routines.is_empty() && there.unreadable.is_empty());
        // No automations on any Mac: what one is, rather than Macs' names over nothing.
        if none_anywhere && self.selected != Some(Selected::Draft) {
            return frame.child(Self::render_empty(cx)).into_any_element();
        }
        frame
            .gap(len(space::SPACE_5))
            .child(self.render_list(&book, cx))
            .child(div().w(px(1.)).h_full().bg(chrome::line::inside()))
            .child(self.render_detail(cx))
            .into_any_element()
    }
}

/// Each linked Mac's automations, by its key and name, as far as it has sent them.
fn linked_books(cx: &App) -> Vec<(u64, String, AutomationsThere)> {
    crate::machines::linked(cx)
        .into_iter()
        .filter_map(|(key, name)| Some((key, name, crate::machines::get(key, cx)?.automations.clone()?)))
        .collect()
}

/// The newest run of the automation `id`.
fn last_run<'a>(book: Option<&'a Book>, id: &str) -> Option<&'a Run> {
    book?.runs.iter().rev().find(|run| run.routine == id)
}

/// A run's time and its state's square, at the end of its automation's line: the time faint, as a
/// list's times are, the square filled in its state's colour (none when there's nothing to tell).
fn last_run_mark(run: &Run) -> gpui_kit::Div {
    let now = crate::git::worktrees_view::now();
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .child(
            div()
                .text_scale(text::META)
                .text_color(theme::color(color::INK_FAINT))
                .child(routines::short_local_label(run.ran.unwrap_or(run.due), now)),
        )
        .children(chrome::run_mark(run.state().mark()))
}

/// A line of the list on the left: Settings' section row (`chrome::list_item`), so it has their
/// height, padding, selection and hover. `hover` names its hover group, for what shows only under
/// the pointer.
fn list_row(
    id: impl Into<gpui_kit::ElementId>,
    selected: bool,
    hover: SharedString,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    chrome::list_item(id, selected).justify_start().px(len(space::SPACE_2)).group(hover)
}

/// A line's mark, in ink on the picked line, as Settings' section icons are.
fn line_mark(selected: bool) -> gpui_kit::Hsla {
    theme::color(if selected { color::INK } else { color::INK_MUTED })
}

/// A line's name, in a list's row-name ink, with a faint tag after it ("paused", "not saved").
fn line_name(name: String, selected: bool, tag: Option<&'static str>) -> gpui_kit::Div {
    chrome::row_words(chrome::name_with_tag(name, tag.map(SharedString::from)))
        .flex_1()
        .text_color(chrome::row_name(selected))
}

/// The Mac the automations under it run on: its mark and name, a label and not a button, so
/// nothing in it reacts to the pointer. Lined up with the lines' marks and names.
fn mac_header(name: String) -> gpui_kit::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(chrome::CONTROL_HEIGHT))
        // A line's padding (`chrome::list_item`), so the marks line up.
        .px(len(space::SPACE_2))
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .text_color(theme::color(color::INK_MUTED))
        .child(chrome::icon("monitor", icon::MD, theme::color(color::INK_MUTED)))
        .child(div().min_w_0().truncate().child(name))
}

/// A setting on the right, as Settings draws its rows: its title (and a line under it) on the left
/// and its control on the right, or under them when `wide`.
fn slab(title: &'static str, detail: Option<String>, control: AnyElement, wide: bool) -> AnyElement {
    let words = slab_title(title, detail);
    let line = chrome::slab(false);
    if wide {
        line.flex().flex_col().gap(len(space::SPACE_2)).child(words).child(control).into_any_element()
    } else {
        line.flex()
            .items_center()
            .justify_between()
            .gap(len(space::SPACE_6))
            .child(words)
            .child(control)
            .into_any_element()
    }
}

/// A slab whose controls sit on its right in one line, as the others' do, and wrap under its
/// words, on their left edge, when the dialog is too narrow for both: never clipped.
fn wrapping_slab(title: &'static str, detail: Option<String>, control: AnyElement) -> AnyElement {
    // The words keep their own width (no basis of 0), so the controls go under them rather than
    // squeezing them, and grow into what's left so the controls end on the right.
    let words = slab_title(title, detail).flex_none().flex_grow(1.);
    chrome::slab(false)
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(len(space::SPACE_6))
        .gap_y(len(space::SPACE_3))
        .child(words)
        .child(control)
        .into_any_element()
}

/// A slab's title, and the line under it when there is one.
fn slab_title(title: &'static str, detail: Option<String>) -> gpui_kit::Div {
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

/// Words that do something, quiet until the pointer is on them.
fn quiet_action(id: impl Into<gpui_kit::ElementId>, words: &'static str) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex_none()
        .cursor_pointer()
        .text_color(theme::word(color::BLUE))
        .hover(|style| style.text_color(theme::color(color::INK)))
        .child(words)
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// Opens Automations; new ones run in `folder` to begin with, and `repos` are the repositories to
/// pick from.
pub fn open(workspace: WeakEntity<Workspace>, folder: PathBuf, repos: Vec<PathBuf>, window: &mut Window, cx: &mut App) {
    // Opening it sees what the runs did: the title bar's button loses its square until more happens.
    *NEWS.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let seen = crate::git::worktrees_view::now();
    cx.spawn(async move |cx| {
        cx.background_spawn(async move { change_book(|book| book.seen = seen) }).await;
        cx.update(App::refresh_windows);
    })
    .detach();
    let view = cx.new(|cx| RoutinesView::new(workspace, folder, repos, window, cx));
    // The search has the keyboard, as Settings' has.
    let search = view.read(cx).search.clone();
    chrome::open_dialog_at(&search, window, cx, move |dialog, _, _| {
        chrome::dialog(dialog, "Automations", akyba_design::size::DIALOG_LARGE, view.clone())
    });
}
