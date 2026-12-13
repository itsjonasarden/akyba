//! New agent (⌘⇧N): name the work and Akyba starts an agent on it in a worktree of its own; with
//! a tracker connected, the same field searches your open tickets, grouped by status, and picking one
//! starts an agent on it the way the project's ticket settings say. Return with nothing typed
//! starts the agent here, with no task. The agent is the one Settings says new agents start;
//! ⌥Return starts the other one instead.

use akyba_core::agents::Agent;
use akyba_core::git;
use akyba_core::tracker::{self, Stage, Ticket};
use akyba_design::{color, radius, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, AppContext as _, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, prelude::FluentBuilder as _, px, rgb,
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
    let default = crate::agent_choice::current(cx);
    crate::agent_choice::ready(cx).into_iter().find(|agent| *agent != default)
}

/// Opens the dialog. `connected` says whether a tracker is, given by the caller: the workspace opens
/// this from inside its own update, where reading it would abort.
pub fn open(workspace: WeakEntity<Workspace>, connected: bool, window: &mut Window, cx: &mut App) {
    let placeholder = if connected { "Name the work, or search your tickets" } else { "Name the work, like fix-login" };
    // Screenshots type their name up front.
    let typed = std::env::var("AKYBA_NEW_AGENT_QUERY").unwrap_or_default();
    let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(typed));
    search.update(cx, |search, cx| search.focus(window, cx));
    // Later: the button and the shortcut that open this run inside the workspace's own update, and
    // updating it again from there aborts.
    let refresh = workspace.clone();
    cx.defer(move |cx| {
        let _ = refresh.update(cx, Workspace::refresh_tickets);
    });
    let handle = window.window_handle();
    window.open_dialog(cx, move |dialog, _, cx| {
        let Some(workspace) = workspace.upgrade() else { return dialog };
        let query = search.read(cx).value().to_string();
        let rows = picks(&workspace, &query, cx);
        let state = workspace.read(cx).tracker();
        let note = if let Some(problem) = state.problem().map(str::to_owned).filter(|_| state.connected()) {
            Some(problem)
        } else if state.loading && rows.is_empty() {
            Some("Reading your tickets…".to_owned())
        } else if rows.is_empty() && state.connected() {
            Some("No open tickets assigned to you. Type a name to start without one.".to_owned())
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
            .child(div().px(px(3.)).child(crate::chrome::input(&search))) // off-scale: the focus ring, 3px outside the field
            .children(also_in_row(&workspace, cx))
            .children(note.map(|note| {
                div()
                    .py(len(space::SPACE_4))
                    .text_scale(text::BODY)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(note)
            }))
            .child(list(&workspace, &rows, cx))
            .child(footer(state.connected(), other_agent(cx)));
        OPEN.with_borrow_mut(|open| *open = Some((handle, confirm.clone())));
        crate::chrome::dialog(dialog, "New agent", akyba_design::size::DIALOG_MEDIUM, content)
            .on_ok(move |_, window, cx| {
                confirmed(&confirm, crate::agent_choice::current(cx), window, cx);
                false
            })
            .on_close(|_, _, _| OPEN.with_borrow_mut(|open| *open = None))
    });
}

/// The window's other repos, to start the agent in them too: the work gets a worktree in each on
/// the same branch, and the agent reaches them all. Only with more than one repo open.
fn also_in_row(workspace: &Entity<Workspace>, cx: &App) -> Option<impl IntoElement + use<>> {
    let others = workspace.read(cx).other_repos();
    if others.is_empty() {
        return None;
    }
    let picked = workspace.read(cx).also_in().to_vec();
    let mut track = crate::chrome::track();
    for (index, repo) in others.into_iter().enumerate() {
        let name = repo.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let weak = workspace.downgrade();
        track = track.child(
            crate::chrome::track_item(("also-in", index), picked.contains(&repo))
                .px(len(space::SPACE_3))
                .text_scale(text::META)
                .child(name)
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |workspace, cx| workspace.toggle_also_in(&repo, cx));
                }),
        );
    }
    Some(
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .pt(len(space::SPACE_2))
            .child(div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child("Also in"))
            .child(track)
            .child(
                div()
                    .text_scale(text::META)
                    .text_color(theme::color(color::INK_FAINT))
                    .child("a worktree in each, on the same branch"),
            ),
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
    let tickets = workspace.read(cx).tickets_here().iter().filter(|ticket| ticket.matches(query)).cloned();
    let mut picks: Vec<Pick> = tickets.map(|ticket| Pick::Ticket(Box::new(ticket))).collect();
    let name = query.trim();
    if !git::branch_for(name).is_empty() {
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
    if query.trim().is_empty() {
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

/// One quiet line at the foot: Return starts (the default agent), ⌥Return the other one by its
/// mark when there is one; without a tracker, where tickets come from.
fn footer(connected: bool, other: Option<Agent>) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(len(space::SPACE_4))
        .pt(len(space::SPACE_3))
        .text_scale(text::META)
        .text_color(theme::color(color::INK_FAINT))
        .child(div().flex().items_center().gap(len(space::SPACE_2)).child("↩ start").children(other.map(|agent| {
            div().flex().items_center().gap(len(space::SPACE_2)).child("· ⌥↩").child(crate::chrome::agent_mark(
                agent,
                icon::SM,
                theme::color(color::INK_FAINT),
            ))
        })))
        .when(!connected, |footer| footer.child(div().flex_none().child("Tickets: connect a tracker in Settings")))
}

fn list(workspace: &Entity<Workspace>, picks: &[Pick], cx: &App) -> impl IntoElement {
    // The rows' text lines up with the labels above; their hover reaches out past it.
    let mut rows = div()
        .id("tickets")
        .flex()
        .flex_col()
        .max_h(px(440.))
        .overflow_y_scroll()
        .mt(len(space::SPACE_2))
        .mx(len(-space::SPACE_3));
    let tickets: Vec<Ticket> = picks
        .iter()
        .filter_map(|pick| if let Pick::Ticket(ticket) = pick { Some((**ticket).clone()) } else { None })
        .collect();
    let named = picks.iter().find_map(|pick| if let Pick::Name(name) = pick { Some(name.clone()) } else { None });
    let named_first = matches!(picks.first(), Some(Pick::Name(_)));
    let several = workspace.read(cx).tracker().several();
    if named_first && let Some(name) = &named {
        rows = rows.child(name_row(workspace, name, cx));
    }
    for (status, group) in tracker::by_status(&tickets) {
        rows = rows.child(
            div()
                .pt(len(space::SPACE_3))
                .pb(len(space::SPACE_1))
                .px(len(space::SPACE_3))
                .text_scale(text::MICRO)
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::color(color::INK_FAINT))
                .child(status.to_uppercase()),
        );
        for ticket in group {
            rows = rows.child(row(workspace, ticket, several));
        }
    }
    if !named_first && let Some(name) = &named {
        rows = rows.child(div().h(len(space::SPACE_2))).child(name_row(workspace, name, cx));
    }
    rows
}

/// Work named by hand: where its worktree will be, so the name's effect is plain before Return.
fn name_row(workspace: &Entity<Workspace>, name: &str, cx: &App) -> impl IntoElement {
    let repo = workspace
        .read(cx)
        .project_path()
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = format!("{repo}-{}", git::branch_for(name));
    let handle = workspace.downgrade();
    let pick = Pick::Name(name.to_owned());
    div()
        .id("named-work")
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .px(len(space::SPACE_3))
        .py(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .hover(|s| s.bg(theme::fill_hover()))
        .child(crate::chrome::icon("git-branch", icon::MD, theme::color(color::INK_MUTED)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_scale(text::BODY)
                .text_color(theme::color(color::INK))
                .truncate()
                .child(format!("Start “{name}”")),
        )
        .child(
            div()
                .flex_none()
                .font_family(akyba_design::font::MONO)
                .text_scale(text::META)
                .text_color(theme::color(color::INK_FAINT))
                .child(format!("new worktree {folder}")),
        )
        .on_click(move |_, window, cx| {
            if let Some(workspace) = handle.upgrade() {
                start(&workspace, Some(&pick), crate::agent_choice::current(cx), window, cx);
            }
        })
}

/// A ticket's row; with several trackers connected, the tracker's name is its quiet detail.
fn row(workspace: &Entity<Workspace>, ticket: &Ticket, several: bool) -> impl IntoElement {
    let workspace = workspace.downgrade();
    let picked = ticket.clone();
    div()
        .id(gpui_kit::SharedString::from(format!("ticket-{}-{}", ticket.source, ticket.id)))
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .px(len(space::SPACE_3))
        .py(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .hover(|s| s.bg(theme::fill_hover()))
        .child(status_dot(ticket))
        .child(
            div()
                .flex_none()
                .w(px(84.))
                .font_family(akyba_design::font::MONO)
                .text_scale(text::META)
                .text_color(theme::color(color::INK_MUTED))
                .truncate()
                .child(ticket.key().to_owned()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_scale(text::BODY)
                .text_color(theme::color(color::INK))
                .truncate()
                .child(ticket.title.clone()),
        )
        .children(if several { Some(ticket.source.clone()) } else { ticket.list.clone() }.map(|detail| {
            div().flex_none().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).child(detail)
        }))
        .on_click(move |_, window, cx| {
            if let Some(workspace) = workspace.upgrade() {
                start(
                    &workspace,
                    Some(&Pick::Ticket(Box::new(picked.clone()))),
                    crate::agent_choice::current(cx),
                    window,
                    cx,
                );
            }
        })
}

/// A dot in the status's own colour in the tracker, so statuses read as they do there.
pub fn status_dot(ticket: &Ticket) -> impl IntoElement {
    let colour = ticket
        .status_color
        .as_deref()
        .and_then(|hex| u32::from_str_radix(hex.trim_start_matches('#'), 16).ok())
        .map_or_else(
            || {
                // A tracker that gives a stage, not a colour, is drawn in Akyba's own: blue while it's
                // being worked on, neutral otherwise (green means your turn, so a done ticket
                // doesn't borrow it).
                theme::color(match ticket.stage {
                    Some(Stage::Doing) => color::BLUE,
                    Some(Stage::ToDo | Stage::Done) | None => color::INK_FAINT,
                })
            },
            |value| rgb(value).into(),
        );
    div().flex_none().size(px(akyba_design::size::DOT_LARGE)).map(crate::chrome::pill).bg(colour)
}
