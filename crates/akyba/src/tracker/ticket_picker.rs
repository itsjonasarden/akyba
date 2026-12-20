//! New agent (⇧⌘N): name the work and Akyba starts an agent on it in a worktree of its own; with
//! a tracker connected, the same field searches your open issues, grouped by status, and picking one
//! starts an agent on it the way the project's issue settings say. ⇧⌘I opens it for your issues
//! alone. Return with nothing typed
//! starts the agent here, with no task. The agent is the one Settings says new agents start;
//! ⌥Return starts the other one instead.

use akyba_core::agents::Agent;
use akyba_core::git;
use akyba_core::tracker::{Stage, Ticket};
use akyba_design::{color, radius, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, AppContext as _, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};

use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::Workspace;
use akyba_design::icon;
use akyba_design::text;

gpui_kit::actions!(new_agent, [StartOtherAgent]);

/// What Return and ⌥Return act on: the workspace and the dialog's field.
type Confirm = (WeakEntity<Workspace>, Entity<InputState>);

thread_local! {
    /// The New agent dialog while it's open: ⌥Return reaches the app, not the dialog's content (the
    /// dialog keeps the focus), so the app finds the dialog here.
    static OPEN: std::cell::RefCell<Option<(gpui_kit::AnyWindowHandle, Confirm)>> = std::cell::RefCell::default();
}

/// ⌥Return starts the agent that isn't the default: bound in dialogs only, so it's Option-Return
/// everywhere else, and acting only while the New agent dialog is open.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([gpui_kit::KeyBinding::new("alt-enter", StartOtherAgent, Some("Dialog"))]);
    cx.on_action(|_: &StartOtherAgent, cx| {
        let (Some((window, open)), Some(agent)) = (OPEN.with_borrow(Clone::clone), other_agent(cx)) else { return };
        // The key arrives while its window is being updated: the start waits until it's free.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| confirmed(&open, agent, window, cx));
        });
    });
}

/// The ready agent that isn't the one new agents start, when there's one.
fn other_agent(cx: &App) -> Option<Agent> {
    let default = crate::agents::agent_choice::current(cx);
    crate::agents::agent_choice::ready(cx).into_iter().find(|agent| *agent != default)
}

/// Opens the dialog. `connected` says whether a tracker is, given by the caller: the workspace opens
/// this from inside its own update, where reading it would abort.
pub fn open(workspace: WeakEntity<Workspace>, connected: bool, window: &mut Window, cx: &mut App) {
    ISSUES_ONLY.set(false);
    open_dialog(workspace, connected, "What should the agent work on?", window, cx);
}

/// Opens it for your issues alone (⇧⌘I): the field finds one of them, and typed words don't start
/// work of their own.
pub fn open_issues(workspace: WeakEntity<Workspace>, connected: bool, window: &mut Window, cx: &mut App) {
    ISSUES_ONLY.set(true);
    open_dialog(workspace, connected, "Find one of your issues", window, cx);
}

fn open_dialog(
    workspace: WeakEntity<Workspace>,
    connected: bool,
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut App,
) {
    let _ = connected;
    // A spike opens the group chip's list (`AKYBA_GROUP_CHIP=1`).
    CHOOSING.set(std::env::var_os("AKYBA_GROUP_CHIP").is_some());
    // And the account chip's (`AKYBA_ACCOUNT_CHIP=1`).
    ACCOUNT_CHOOSING.set(std::env::var_os("AKYBA_ACCOUNT_CHIP").is_some());
    // And the repositories chip's (`AKYBA_REPOS_CHIP=1`).
    REPOS_CHOOSING.set(std::env::var_os("AKYBA_REPOS_CHIP").is_some());
    // Screenshots type their name up front.
    let typed = std::env::var("AKYBA_NEW_AGENT_QUERY").unwrap_or_default();
    let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(typed));
    // Later: the button and the shortcut that open this run inside the workspace's own update, and
    // updating it again from there aborts.
    let refresh = workspace.clone();
    cx.defer(move |cx| {
        let _ = refresh.update(cx, |workspace, cx| {
            // Each time it opens, the work starts in the group showing until a new one is picked.
            workspace.choose_destination(crate::workspace::Destination::GroupShowing, cx);
            // And on the agent's default account, until another is picked.
            workspace.pick_account(None, cx);
            // In this repository alone, until others are picked too.
            workspace.clear_also_in(cx);
            workspace.pick_remote_account(None, cx);
            workspace.refresh_tickets(cx);
        });
    });
    let handle = window.window_handle();
    let field = search.clone();
    crate::chrome::open_dialog_at(&field, window, cx, move |dialog, window, cx| {
        // Holding ⌥ swaps the top row's mark to the other agent, which ⌥Return starts.
        let alt = window.modifiers().alt;
        let Some(workspace) = workspace.upgrade() else { return dialog };
        let query = search.read(cx).value().to_string();
        let rows = picks(&workspace, &query, cx);
        // On a linked Mac's repo, the agent starts on that Mac.
        let on = workspace.read(cx).remote_machine_name(cx);
        let state = workspace.read(cx).tracker();
        let problem = state.problem().map(str::to_owned).filter(|_| state.connected() && on.is_none());
        let note = if problem.is_some() {
            None
        } else if state.loading && rows.is_empty() {
            Some("Reading your issues…".to_owned())
        } else if ISSUES_ONLY.get() && !state.connected() {
            Some("Connect an issue tracker in Settings → Integrations to start on your issues.".to_owned())
        } else if rows.is_empty() && ISSUES_ONLY.get() && query.trim().is_empty() {
            Some("No open issues assigned to you.".to_owned())
        } else if rows.is_empty() && ISSUES_ONLY.get() {
            Some("None of your open issues matches.".to_owned())
        } else if rows.is_empty() && state.connected() {
            Some("No open issues assigned to you. Type a name to start without one.".to_owned())
        } else {
            None
        };
        // Return is the dialog's OK: it starts the top row, so typing a name and pressing it is all
        // it takes; with nothing typed, the agent starts on its own.
        let confirm = (workspace.downgrade(), search.clone());
        let content = div()
            .flex()
            .flex_col()
            // Room around the field inside the dialog, which clips at its edge, so the focus ring is
            // whole.
            .on_modifiers_changed(|_, window, _| window.refresh())
            // The field, and the rows under it, on the dialog's one inset and the field's width.
            // Groups and the other repos here are this Mac's: none of it applies on another Mac.
            .child(div().relative().child(crate::chrome::input(&search).px(len(FIELD_INSET))).child(field_chips(
                &workspace,
                on.is_some(),
                cx,
            )))
            .children(
                problem.map(|problem| crate::chrome::problem(problem).py(len(space::SPACE_4)).text_scale(text::BODY)),
            )
            .children(note.filter(|_| on.is_none()).map(|note| {
                div()
                    .py(len(space::SPACE_4))
                    .text_scale(text::BODY)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(note)
            }))
            .child(list(&workspace, &rows, alt, cx));
        OPEN.with_borrow_mut(|open| *open = Some((handle, confirm.clone())));
        let title: gpui_kit::SharedString = match on {
            Some(on) => format!("New agent on {on}").into(),
            None if ISSUES_ONLY.get() => "Start on an issue".into(),
            None => "New agent".into(),
        };
        crate::chrome::dialog(dialog, title, akyba_design::size::DIALOG_MEDIUM, content)
            .on_ok(move |_, window, cx| {
                confirmed(&confirm, crate::agents::agent_choice::current(cx), window, cx);
                false
            })
            .on_close(|_, _, _| OPEN.with_borrow_mut(|open| *open = None))
    });
}

thread_local! {
    /// Whether it's open for your issues alone (⇧⌘I).
    static ISSUES_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether the group chip's list is open.
    static CHOOSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The group the work starts in, as a quiet chip at the field's end ("in Billing ⌄"); clicking it
/// lists the repo's groups and New group…. Picking a group shows it; New group… gives the work a
/// group of its own, named after it.
fn group_chip(workspace: &Entity<Workspace>, (): (), cx: &App) -> impl IntoElement + use<> {
    use crate::workspace::Destination;
    let (showing, new) = workspace.read(cx).group_choice();
    let label = if new { "in a new group".to_owned() } else { format!("in {showing}") };
    let open = CHOOSING.get();
    let list = open.then(|| {
        let mark = |name: &'static str| crate::chrome::icon(name, icon::SM, theme::color(color::INK_MUTED));
        let mut facts = Vec::new();
        for (group, name, ungrouped) in workspace.read(cx).group_choices() {
            let weak = workspace.downgrade();
            facts.push(crate::shell::menu::Fact::new(mark(if ungrouped { "inbox" } else { "layers" }), name).act(
                move |window, cx| {
                    CHOOSING.set(false);
                    let _ = weak.update(cx, |workspace, cx| {
                        workspace.choose_destination(Destination::GroupShowing, cx);
                        workspace.go_to_group(group.clone(), window, cx);
                    });
                },
            ));
        }
        let weak = workspace.downgrade();
        facts.push(crate::shell::menu::Fact::new(mark("plus"), "New group…").act(move |window, cx| {
            CHOOSING.set(false);
            let _ = weak.update(cx, |workspace, cx| workspace.choose_destination(Destination::NewGroup, cx));
            window.refresh();
        }));
        crate::shell::menu::render_in_dialog(
            "group-chip-menu",
            facts,
            |window, _| {
                CHOOSING.set(false);
                window.refresh();
            },
            cx,
        )
    });
    div()
        .id("group-chip")
        .relative()
        .flex()
        .items_center()
        .gap(len(space::SPACE_1))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .text_color(theme::color(if open { color::INK } else { color::INK_MUTED }))
        .hover(|s| s.text_color(theme::color(color::INK)))
        .child(label)
        .child(crate::chrome::icon("chevron-down", icon::SM, theme::color(color::INK_FAINT)))
        .on_click(|_, window, _| {
            CHOOSING.set(!CHOOSING.get());
            ACCOUNT_CHOOSING.set(false);
            REPOS_CHOOSING.set(false);
            window.refresh();
        })
        .children(list)
}

/// The field's chips at its end, on the field's own padding: plain words and a chevron, part of
/// the field, not more controls. The account ("as Work"), when the agent has more than one, the
/// repositories, when more than one is open, then the group.
fn field_chips(workspace: &Entity<Workspace>, remote: bool, cx: &App) -> impl IntoElement + use<> {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right(len(FIELD_INSET))
        .flex()
        .items_center()
        .gap(len(space::SPACE_4))
        .children(account_chip(workspace, remote, cx))
        // The other repos and the groups are this Mac's; another Mac's work starts in the group
        // showing there.
        .children((!remote).then(|| repos_chip(workspace, cx)).flatten())
        .children((!remote).then(|| group_chip(workspace, (), cx)))
}

thread_local! {
    /// Whether the account chip's list is open.
    static ACCOUNT_CHOOSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The account the agent starts on ("as Work ⌄"), when the agent new agents start has more than
/// one: its list holds only that agent's accounts, the default marked.
fn account_chip(workspace: &Entity<Workspace>, remote: bool, cx: &App) -> Option<impl IntoElement + use<>> {
    let agent = crate::agents::agent_choice::current(cx);
    // On another Mac's repo, that Mac's accounts: the ids are its own.
    let (accounts, default, picked) = if remote {
        let (key, _) = workspace.read(cx).remote_repo()?;
        let rows = crate::machines::get(key, cx)?.accounts.get(akyba_core::phone::protocol::agent_name(agent))?.clone();
        let default = rows
            .iter()
            .find(|row| row.default)
            .map_or_else(|| akyba_core::agents::accounts::MAIN.to_owned(), |row| row.id.clone());
        let accounts: Vec<crate::agents::accounts::Choice> =
            rows.into_iter().map(|row| crate::agents::accounts::Choice { id: row.id, name: row.name }).collect();
        let picked = workspace.read(cx).remote_account(agent).unwrap_or_else(|| default.clone());
        (accounts, default, picked)
    } else {
        let settings = workspace.read(cx).settings();
        let default = crate::agents::accounts::default_for(agent, settings);
        (crate::agents::accounts::of(agent, settings), default, workspace.read(cx).next_account(agent))
    };
    if accounts.len() < 2 {
        return None;
    }
    let label = accounts.iter().find(|account| account.id == picked).map(|account| format!("as {}", account.name))?;
    let open = ACCOUNT_CHOOSING.get();
    // The agent's accounts as a dropdown's list: the one picked checked, the default tagged.
    let list = open.then(|| {
        let rows = accounts
            .into_iter()
            .enumerate()
            .map(|(index, account)| {
                let weak = workspace.downgrade();
                let is_default = account.id == default;
                // Another Mac's are its own to know.
                let email = (!remote).then(|| crate::agents::accounts::email(agent, &account.id, cx)).flatten();
                crate::chrome::dropdown_row_with(("account-chip-row", index), None, "", account.id == picked)
                    .child(div().flex_none().child(account.name.clone()))
                    .children(is_default.then(|| crate::chrome::tag("Default")))
                    // The email gives way before the name does, at the list's right edge.
                    .children(email.map(|email| {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_right()
                            .text_scale(text::META)
                            .text_color(theme::color(color::INK_FAINT))
                            .child(email)
                    }))
                    .on_click(move |_, window, cx| {
                        ACCOUNT_CHOOSING.set(false);
                        let id = account.id.clone();
                        let _ = weak.update(cx, |workspace, cx| {
                            if remote {
                                workspace.pick_remote_account(Some((agent, id)), cx);
                            } else {
                                workspace.pick_account(Some((agent, id)), cx);
                            }
                        });
                        window.refresh();
                    })
                    .into_any_element()
            })
            .collect();
        let width = px(akyba_design::size::ROW * 10.);
        crate::chrome::dropdown_list_sized("account-chip-list", None, rows, width, |window, _| {
            ACCOUNT_CHOOSING.set(false);
            window.refresh();
        })
    });
    Some(
        div()
            .id("account-chip")
            .relative()
            .flex()
            .items_center()
            .gap(len(space::SPACE_1))
            .cursor_pointer()
            .text_scale(text::LABEL)
            .text_color(theme::color(if open { color::INK } else { color::INK_MUTED }))
            .hover(|s| s.text_color(theme::color(color::INK)))
            .child(label)
            .child(crate::chrome::icon("chevron-down", icon::SM, theme::color(color::INK_FAINT)))
            .on_click(|_, window, _| {
                ACCOUNT_CHOOSING.set(!ACCOUNT_CHOOSING.get());
                CHOOSING.set(false);
                REPOS_CHOOSING.set(false);
                window.refresh();
            })
            .children(list),
    )
}

thread_local! {
    /// Whether the repositories chip's list is open.
    static REPOS_CHOOSING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The repositories the work starts in, as a quiet chip between the account and the group
/// ("akyba + acme-api ⌄"), only with more than one repo open: its menu checks the window's other
/// repos, one a click, and each picked gets a worktree on the same branch that the agent reaches
/// too.
fn repos_chip(workspace: &Entity<Workspace>, cx: &App) -> Option<impl IntoElement + use<>> {
    let others = workspace.read(cx).other_repos();
    if others.is_empty() {
        return None;
    }
    let name_of =
        |repo: &std::path::Path| repo.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let picked = workspace.read(cx).also_in().to_vec();
    let label = std::iter::once(name_of(workspace.read(cx).root()))
        .chain(picked.iter().map(|repo| name_of(repo)))
        .collect::<Vec<_>>()
        .join(" + ");
    let open = REPOS_CHOOSING.get();
    // The other repos as a menu hung from the chip, as the group chip's is: a check by each picked.
    let list = open.then(|| {
        let facts = others
            .into_iter()
            .map(|repo| {
                let weak = workspace.downgrade();
                let mark = if picked.contains(&repo) {
                    crate::chrome::icon("check", icon::SM, theme::color(color::INK)).into_any_element()
                } else {
                    div().size(px(icon::SM)).into_any_element()
                };
                crate::shell::menu::Fact::new(mark, name_of(&repo)).act(move |window, cx| {
                    REPOS_CHOOSING.set(false);
                    let _ = weak.update(cx, |workspace, cx| workspace.toggle_also_in(&repo, cx));
                    window.refresh();
                })
            })
            .collect();
        crate::shell::menu::render_in_dialog(
            "repos-chip-menu",
            facts,
            |window, _| {
                REPOS_CHOOSING.set(false);
                window.refresh();
            },
            cx,
        )
    });
    Some(
        div()
            .id("repos-chip")
            .relative()
            .flex()
            .items_center()
            .gap(len(space::SPACE_1))
            .cursor_pointer()
            .text_scale(text::LABEL)
            .text_color(theme::color(if open { color::INK } else { color::INK_MUTED }))
            .hover(|s| s.text_color(theme::color(color::INK)))
            .child(label)
            .child(crate::chrome::icon("chevron-down", icon::SM, theme::color(color::INK_FAINT)))
            .tooltip(crate::chrome::tip("Start in other repositories too: a worktree in each, on the same branch"))
            .on_click(|_, window, _| {
                REPOS_CHOOSING.set(!REPOS_CHOOSING.get());
                CHOOSING.set(false);
                ACCOUNT_CHOOSING.set(false);
                window.refresh();
            })
            .children(list),
    )
}

/// A row of the dialog: a ticket, or work named by what was typed.
#[derive(Clone)]
enum Pick {
    Ticket(Box<Ticket>),
    Name(String),
}

/// The rows for `query`: the tickets it matches, and the typed name as work of its own, first when
/// no ticket matches so that Return starts it.
fn picks(workspace: &Entity<Workspace>, query: &str, cx: &App) -> Vec<Pick> {
    // This Mac's tickets don't start on another Mac: there, only a name or the agent on its own.
    let remote = workspace.read(cx).remote_machine_name(cx).is_some();
    let tickets = workspace.read(cx).tickets_here().iter().filter(|ticket| !remote && ticket.matches(query)).cloned();
    let mut picks: Vec<Pick> = tickets.map(|ticket| Pick::Ticket(Box::new(ticket))).collect();
    let name = query.trim();
    if !ISSUES_ONLY.get() && !git::branch_for(name).is_empty() {
        picks.push(Pick::Name(name.to_owned()));
    }
    // With no ticket matching, the name is the only row and comes first; Return takes it.
    picks
}

/// Return (with the default agent) or ⌥Return (with the other): the top row, or with nothing typed
/// the agent on its own, here.
fn confirmed((workspace, search): &Confirm, agent: Agent, window: &mut Window, cx: &mut App) {
    let Some(workspace) = workspace.upgrade() else { return };
    let query = search.read(cx).value().to_string();
    if query.trim().is_empty() && !ISSUES_ONLY.get() {
        start(&workspace, None, agent, window, cx);
        return;
    }
    if let Some(pick) = picks(&workspace, &query, cx).into_iter().next() {
        start(&workspace, Some(&pick), agent, window, cx);
    }
}

/// Starts `pick` with `agent`; with no pick, the agent on its own, here.
fn start(workspace: &Entity<Workspace>, pick: Option<&Pick>, agent: Agent, window: &mut Window, cx: &mut App) {
    let agent = Some(agent);
    workspace.update(cx, |workspace, cx| match pick {
        Some(Pick::Ticket(ticket)) => workspace.start_ticket(ticket, agent, window, cx),
        Some(Pick::Name(name)) => workspace.start_named(name, agent, window, cx),
        None => workspace.start_here(agent, window, cx),
    });
    OPEN.with_borrow_mut(|open| *open = None);
    window.close_dialog(cx);
}

fn list(workspace: &Entity<Workspace>, picks: &[Pick], alt: bool, cx: &App) -> impl IntoElement {
    // The field's width, its text on the field's inset; as far below the field as the title is
    // above it.
    let mut rows = div().id("tickets").flex().flex_col().max_h(px(440.)).overflow_y_scroll().mt(len(space::SPACE_3));
    for (index, pick) in picks.iter().enumerate() {
        let top = index == 0;
        rows = match pick {
            Pick::Name(name) => rows.child(name_row(workspace, name, top && alt, top, cx).into_any_element()),
            Pick::Ticket(ticket) => rows.child(row(workspace, ticket, top && alt, top, cx).into_any_element()),
        };
    }
    rows
}

/// Work named by hand: where its worktree will be, so the name's effect is plain before Return.
fn name_row(workspace: &Entity<Workspace>, name: &str, alt: bool, top: bool, cx: &App) -> impl IntoElement {
    let handle = workspace.downgrade();
    let pick = Pick::Name(name.to_owned());
    result_row("named-work", alt, top, cx)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_scale(text::BODY)
                .text_color(crate::chrome::row_name())
                .truncate()
                .child(format!("Start “{name}”")),
        )
        .children(return_keys(top, cx))
        .on_click(move |event, window, cx| {
            if let Some(workspace) = handle.upgrade() {
                start(&workspace, Some(&pick), clicked_agent(event, cx), window, cx);
            }
        })
}

/// How far the field's text sits from its edge, and so the rows' too.
const FIELD_INSET: f32 = space::SPACE_3;

/// A result, a control high: the agent's mark first (the other agent's while ⌥ is held, on the
/// top row), the words after; the top one, which Return starts, lit.
fn result_row(id: impl Into<gpui_kit::ElementId>, alt: bool, top: bool, cx: &App) -> gpui_kit::Stateful<gpui_kit::Div> {
    let default = crate::agents::agent_choice::current(cx);
    let agent = if alt { other_agent(cx).unwrap_or(default) } else { default };
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .h(len(crate::chrome::CONTROL_HEIGHT))
        .px(len(FIELD_INSET))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .when(top, |row| row.bg(theme::fill_hover()))
        .hover(|s| s.bg(theme::fill_hover()))
        .child(crate::chrome::agent_mark(agent, icon::SM, theme::color(color::INK_MUTED)))
}

/// The top row's key: Return.
fn return_keys(top: bool, _: &App) -> Option<impl IntoElement + use<>> {
    top.then(|| div().flex_none().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child("↩"))
}

/// The agent a click starts: the other one with ⌥.
fn clicked_agent(event: &gpui_kit::ClickEvent, cx: &App) -> Agent {
    let default = crate::agents::agent_choice::current(cx);
    if event.modifiers().alt { other_agent(cx).unwrap_or(default) } else { default }
}

/// A ticket's row; with several trackers connected, the tracker's name is its quiet detail.
fn row(workspace: &Entity<Workspace>, ticket: &Ticket, alt: bool, top: bool, cx: &App) -> impl IntoElement {
    let workspace = workspace.downgrade();
    let picked = ticket.clone();
    result_row(gpui_kit::SharedString::from(format!("ticket-{}-{}", ticket.source, ticket.id)), alt, top, cx)
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_baseline()
                .gap(len(space::SPACE_2))
                .text_scale(text::BODY)
                // Keys in the monospaced face, so the titles after them line up.
                .child(
                    div()
                        .flex_none()
                        .font_family(akyba_design::font::MONO)
                        .text_scale(text::LABEL)
                        .text_color(crate::chrome::row_quiet_lit())
                        .child(ticket.key().to_owned()),
                )
                .child(div().min_w_0().truncate().text_color(crate::chrome::row_name()).child(ticket.title.clone())),
        )
        .children(return_keys(top, cx))
        .on_click(move |event, window, cx| {
            if let Some(workspace) = workspace.upgrade() {
                start(&workspace, Some(&Pick::Ticket(Box::new(picked.clone()))), clicked_agent(event, cx), window, cx);
            }
        })
}

/// A dot for the status in Akyba's own colours: the tracker's colour moved to the nearest of
/// blue, orange, green, red or grey, so statuses read alike in every tracker and each appearance
/// has one set.
pub fn status_dot(ticket: &Ticket) -> impl IntoElement {
    use akyba_core::grid::status_hue::{self, Hue};
    let hue = ticket.status_color.as_deref().and_then(status_hue::of).unwrap_or(
        // A tracker that gives a stage, not a colour: blue while it's being worked on, neutral
        // otherwise (green means your turn, so a done ticket doesn't borrow it).
        match ticket.stage {
            Some(Stage::Doing) => Hue::Blue,
            Some(Stage::ToDo | Stage::Done) | None => Hue::Neutral,
        },
    );
    let colour = theme::color(match hue {
        Hue::Blue => color::BLUE,
        Hue::Orange => color::ORANGE,
        Hue::Green => color::GREEN,
        Hue::Red => color::RED,
        Hue::Neutral => color::INK_FAINT,
    });
    div().flex_none().size(px(akyba_design::size::DOT_LARGE)).map(crate::chrome::pill).bg(colour)
}
