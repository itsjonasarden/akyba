//! Your issues, a panel on the window's right (⌘I; "tickets" in the code): your tracker's issues assigned to you, by
//! status, searchable and filtered by status, priority, group, list, tag and due date. Clicking one
//! starts an agent on it, as the ticket picker does; one that already has a pane says so. Without a
//! tracker it says where to choose one.

use std::collections::{BTreeSet, HashSet};

use akyba_core::tracker::{self, Due, Filter, Ticket};
use akyba_design::{color, radius, space};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::ticket_picker::status_dot;
use crate::workspace::{OpenSettings, Workspace};
use akyba_design::icon;
use akyba_design::text;

pub struct TicketsView {
    workspace: WeakEntity<Workspace>,
    search: Entity<InputState>,
    /// The filters are open under the search.
    filtering: bool,
    _search_events: Subscription,
    /// Redraws when the workspace's tickets change.
    _workspace: Option<Subscription>,
}

impl TicketsView {
    pub fn new(workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search issues"));
        let search_events = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let observed = workspace.upgrade().map(|workspace| cx.observe(&workspace, |_, _, cx| cx.notify()));
        // Spikes open the filters (`AKYBA_TICKET_FILTERS=1`).
        let filtering = std::env::var_os("AKYBA_TICKET_FILTERS").is_some();
        Self { workspace, search, filtering, _search_events: search_events, _workspace: observed }
    }

    /// Changes the filter, which Akyba remembers.
    fn change_filter(&self, cx: &mut App, change: impl FnOnce(&mut Filter)) {
        let _ = self.workspace.update(cx, |workspace, cx| {
            workspace.change_settings(|settings| change(&mut settings.ticket_filter), cx);
        });
    }

    /// One value to filter by: raised in blue while chosen.
    fn chip(&self, id: String, label: String, on: bool, change: impl Fn(&mut Filter) + 'static) -> AnyElement {
        let view = self.workspace.clone();
        crate::chrome::chip(gpui_kit::SharedString::from(id), label, on)
            .on_click(move |_, _, cx| {
                let _ = view.update(cx, |workspace, cx| {
                    workspace.change_settings(|settings| change(&mut settings.ticket_filter), cx);
                });
            })
            .into_any_element()
    }

    /// The filters: for each kind, the values the tickets have, as chips.
    fn render_filters(&self, tickets: &[Ticket], filter: &Filter, cx: &mut Context<Self>) -> impl IntoElement {
        // What the tracker calls its groupings: ClickUp's spaces and lists, Jira's projects and types.
        let (group_name, list_name) = self
            .workspace
            .upgrade()
            .map_or(("Group", "List"), |workspace| workspace.read(cx).tracker().grouping_names());
        let statuses = statuses_of(tickets, filter);
        let present = |values: &mut dyn Iterator<Item = &String>, chosen: &BTreeSet<String>| -> Vec<String> {
            let mut all: BTreeSet<String> = values.cloned().collect();
            all.extend(chosen.iter().cloned());
            all.into_iter().collect()
        };
        let priorities: Vec<String> = tracker::PRIORITIES
            .iter()
            .map(|&priority| priority.to_owned())
            .filter(|priority| {
                filter.priorities.contains(priority) || tickets.iter().any(|t| t.priority.as_ref() == Some(priority))
            })
            .collect();
        let spaces = present(&mut tickets.iter().filter_map(|ticket| ticket.group.as_ref()), &filter.groups);
        let lists = present(&mut tickets.iter().filter_map(|ticket| ticket.list.as_ref()), &filter.lists);
        let tags = present(&mut tickets.iter().flat_map(|ticket| ticket.tags.iter()), &filter.tags);
        let group = |title: &'static str, chips: Vec<AnyElement>| {
            (!chips.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_1))
                    .child(
                        div()
                            .text_scale(text::MICRO)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme::color(color::INK_FAINT))
                            .child(title.to_uppercase()),
                    )
                    .child(div().flex().flex_wrap().gap(len(space::SPACE_1)).children(chips))
            })
        };
        let chips = |kind: &'static str,
                     values: Vec<String>,
                     chosen: &BTreeSet<String>,
                     pick: fn(&mut Filter) -> &mut BTreeSet<String>| {
            values
                .into_iter()
                .map(|value| {
                    let on = chosen.contains(&value);
                    let label = if kind == "priority" { capitalised(&value) } else { value.clone() };
                    self.chip(format!("filter-{kind}-{value}"), label, on, move |filter| {
                        tracker::toggle(pick(filter), value.clone());
                    })
                })
                .collect::<Vec<_>>()
        };
        let due = Due::ALL
            .into_iter()
            .map(|due| {
                self.chip(
                    format!("filter-due-{}", due.name()),
                    due.name().to_owned(),
                    filter.due.contains(&due),
                    move |filter| {
                        tracker::toggle(&mut filter.due, due);
                    },
                )
            })
            .collect();
        let count = filter.count();
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .px(len(space::SPACE_2))
            .py(len(space::SPACE_2))
            .border_b_1()
            .border_color(crate::chrome::line::inside())
            .children(group("Status", chips("status", statuses, &filter.statuses, |filter| &mut filter.statuses)))
            .children(group(
                "Priority",
                chips("priority", priorities, &filter.priorities, |filter| &mut filter.priorities),
            ))
            .children(group("Due", due))
            .children(group(group_name, chips("space", spaces, &filter.groups, |filter| &mut filter.groups)))
            .children(group(list_name, chips("list", lists, &filter.lists, |filter| &mut filter.lists)))
            .children(group("Tags", chips("tag", tags, &filter.tags, |filter| &mut filter.tags)))
            .when(count > 0, |filters| {
                filters.child(
                    div()
                        .id("filter-clear")
                        .text_scale(text::META)
                        .text_color(theme::color(color::BLUE))
                        .cursor_pointer()
                        .child("Clear filters")
                        .on_click(
                            cx.listener(|this, _, _, cx| this.change_filter(cx, |filter| *filter = Filter::default())),
                        ),
                )
            })
    }

    fn render_ticket(ticket: &Ticket, running: bool, tracker: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let (picked, url) = (ticket.clone(), ticket.url.clone());
        let group = gpui_kit::SharedString::from(format!("ticket-{}", ticket.id));
        div()
            .id(gpui_kit::SharedString::from(format!("panel-ticket-{}", ticket.id)))
            .group(group.clone())
            .flex()
            // The square centred on the ticket's two lines, as every list's state square is.
            .items_center()
            .gap(len(space::SPACE_2))
            .px(len(space::SPACE_2))
            .pt(len(space::SPACE_2))
            // off-scale: Rajdhani leaves more room above its capitals than its words use below, so
            // the foot gets 2px more to look even, as the iPhone's rows do.
            .pb(len(space::SPACE_2) + px(2.))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .hover(|s| s.bg(theme::fill_hover()))
            .child(status_dot(ticket))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(len(space::SPACE_2))
                            .text_scale(text::MICRO)
                            .font_family(akyba_design::font::MONO)
                            .text_color(theme::color(color::INK_MUTED))
                            .child(ticket.key().to_owned())
                            .when(running, |line| {
                                line.child(
                                    div()
                                        .font_family(akyba_design::look().sans)
                                        .text_color(theme::color(color::BLUE))
                                        .child("● agent running"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_scale(text::LABEL)
                            .line_height(px(text::BODY.line_height))
                            .text_color(theme::color(color::INK))
                            .child(ticket.title.clone()),
                    ),
            )
            .child(
                chrome::icon_button(gpui_kit::SharedString::from(format!("open-{}", ticket.id)), "external-link", true)
                    .invisible()
                    .group_hover(group, gpui_kit::Styled::visible)
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(format!("Open in {tracker}")).build(window, cx)
                    })
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        let _ = std::process::Command::new("open").arg(&url).spawn();
                    }),
            )
            .tooltip(chrome::tip("Start an agent on this issue"))
            .on_click(cx.listener(move |this, _, window, cx| {
                let agent = crate::agent_choice::current(cx);
                let _ =
                    this.workspace.update(cx, |workspace, cx| workspace.start_ticket(&picked, Some(agent), window, cx));
            }))
            .into_any_element()
    }
}

impl TicketsView {
    /// Opens and closes the filters; a badge says how many are on.
    fn render_filter_button(&self, count: usize, cx: &mut Context<Self>) -> impl IntoElement {
        chrome::icon_button("tickets-filter", "list-filter", true)
            .relative()
            .when(self.filtering, |button| button.bg(theme::fill_pressed()))
            .when(count > 0, |button| {
                button.child(
                    div()
                        .absolute()
                        .top(px(1.))
                        .right(px(1.))
                        .min_w(px(14.))
                        .h(px(14.))
                        .px(px(3.)) // off-scale: a count badge, 14px, round
                        .map(crate::chrome::pill)
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(theme::color(color::BLUE_VIVID))
                        .text_scale(text::BADGE)
                        .text_color(theme::color(color::INK_ON_ACCENT))
                        .child(count.to_string()),
                )
            })
            .tooltip(chrome::tip("Filter by status, priority, due date, space, list or tag"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.filtering = !this.filtering;
                cx.notify();
            }))
    }
}

impl TicketsView {
    /// The tickets, under a heading for each status.
    /// The tickets by status; with several trackers connected, a section per tracker first, its
    /// name as the label, and the statuses inside.
    fn render_list(
        tickets: &[Ticket],
        running: &HashSet<String>,
        state_name: &'static str,
        several: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut list = div().id("tickets-list").flex_1().min_h_0().overflow_y_scroll().flex().flex_col();
        if !several {
            return Self::render_statuses(list, tickets, running, state_name, cx).into_any_element();
        }
        for (source, tickets) in tracker::by_source(tickets) {
            list = list.child(
                div()
                    .pt(len(space::SPACE_4))
                    .px(len(space::SPACE_2))
                    .text_scale(text::LABEL)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(source),
            );
            list = Self::render_statuses(list, &tickets, running, state_name, cx);
        }
        list.into_any_element()
    }

    /// `tickets` grouped by status, each group under its name and count.
    fn render_statuses(
        mut list: gpui_kit::Stateful<gpui_kit::Div>,
        tickets: &[Ticket],
        running: &HashSet<String>,
        state_name: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        for (status, group) in tracker::by_status(tickets) {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_2))
                    .pt(len(space::SPACE_3))
                    .pb(len(space::SPACE_1))
                    .px(len(space::SPACE_2))
                    .text_scale(text::MICRO)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(theme::color(color::INK_FAINT))
                    .child(status.to_uppercase())
                    .child(group.len().to_string()),
            );
            for ticket in group {
                list = list.child(Self::render_ticket(ticket, running.contains(ticket.key()), state_name, cx));
            }
        }
        list
    }
}

/// `urgent` → `Urgent`.
fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

impl Render for TicketsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(workspace) = self.workspace.upgrade() else { return div().into_any_element() };
        let state = workspace.read(cx).tracker();
        let query = self.search.read(cx).value().to_string();
        let filter = workspace.read(cx).settings().ticket_filter.clone();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0));
        let all = workspace.read(cx).tickets_here().to_vec();
        let tickets: Vec<Ticket> =
            all.iter().filter(|ticket| ticket.matches(&query) && filter.keeps(ticket, now)).cloned().collect();
        let running: HashSet<String> = workspace.read(cx).tickets_with_agents(cx);
        let state_name = state.name();
        let note = if !state.connected() {
            Some("Connect a tracker in Settings → Integrations to see the issues assigned to you here.")
        } else if state.loading {
            Some("Reading your issues…")
        } else if tickets.is_empty() && all.is_empty() {
            Some("No open issues assigned to you.")
        } else if tickets.is_empty() {
            Some(if filter.count() > 0 { "No issue matches the search and filters." } else { "No issue matches." })
        } else {
            None
        };
        let problem = state.problem().map(str::to_owned);
        let connected = state.connected();
        let list = Self::render_list(&tickets, &running, state_name, state.several(), cx);
        // Beside a simulator, the panel's tabs stand where its title was.
        let tabs = workspace.update(cx, |workspace, cx| workspace.render_right_tabs(cx));
        chrome::panel()
            .pb(len(space::SPACE_1))
            .gap(len(space::SPACE_1))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_2))
                    .h(len(chrome::CONTROL_HEIGHT))
                    .pl(len(space::SPACE_2))
                    .map(|head| match tabs {
                        Some(tabs) => head.child(div().flex_1().child(tabs)),
                        None => head.child(
                            div().flex_1().text_scale(text::LABEL).font_weight(FontWeight::MEDIUM).child("Your issues"),
                        ),
                    })
                    .when(connected, |head| {
                        head.child(self.render_filter_button(filter.count(), cx)).child(
                            chrome::icon_button("tickets-refresh", "refresh-cw", true)
                                .tooltip(chrome::tip("Read the issues again"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let _ = this.workspace.update(cx, Workspace::refresh_tickets);
                                })),
                        )
                    }),
            )
            .when(connected, |panel| {
                panel.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_2))
                        .h(len(chrome::CONTROL_HEIGHT))
                        .px(len(space::SPACE_2))
                        .rounded(theme::corner(radius::RADIUS_SM))
                        .bg(theme::fill_control())
                        .child(chrome::icon("search", icon::SM, theme::color(color::INK_FAINT)))
                        .child(div().flex_1().child(Input::new(&self.search).appearance(false))),
                )
            })
            .when(connected && self.filtering, |panel| panel.child(self.render_filters(&all, &filter, cx)))
            .children(problem.map(|problem| {
                div().px(len(space::SPACE_2)).text_scale(text::META).text_color(theme::color(color::RED)).child(problem)
            }))
            .children(note.map(|note| {
                div()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_3))
                    .p(len(space::SPACE_2))
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(note)
                    .when(!connected, |note| {
                        note.child(
                            chrome::button("tickets-connect", "Open Settings", Some("⌘,"), false)
                                .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
                        )
                    })
            }))
            .child(list)
            .into_any_element()
    }
}

/// The statuses the tickets have, in the order they come, and any chosen in the filter that none
/// has now, so it can still be unchosen.
fn statuses_of(tickets: &[Ticket], filter: &Filter) -> Vec<String> {
    let mut statuses: Vec<String> = Vec::new();
    for ticket in tickets {
        if !statuses.contains(&ticket.status) {
            statuses.push(ticket.status.clone());
        }
    }
    statuses.extend(filter.statuses.iter().filter(|status| !statuses.contains(status)).cloned().collect::<Vec<_>>());
    statuses
}
