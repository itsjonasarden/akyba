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
    /// A linked Mac's repo's issues while one shows (Machines): its key, the repo's id there, and
    /// what its tracker said, once it has.
    linked: Option<(u64, String, Option<crate::machines::Issues>)>,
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
        Self { workspace, search, filtering, _search_events: search_events, _workspace: observed, linked: None }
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
                        .text_color(theme::word(color::BLUE))
                        .hover(|style| style.text_color(theme::color(color::INK)))
                        .cursor_pointer()
                        .child("Clear filters")
                        .on_click(
                            cx.listener(|this, _, _, cx| this.change_filter(cx, |filter| *filter = Filter::default())),
                        ),
                )
            })
    }

    fn render_ticket(
        ticket: &Ticket,
        running: bool,
        tracker: gpui_kit::SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (picked, url) = (ticket.clone(), ticket.url.clone());
        let group = gpui_kit::SharedString::from(format!("ticket-{}", ticket.id));
        // The square hangs off the title, centred on the capitals of its first line, so a title
        // that wraps keeps its square by its first words; its column stays empty for it.
        let (baseline, caps) = chrome::baseline_and_caps(text::LABEL, px(text::BODY.line_height), cx);
        let mark_top = baseline - caps / 2. - px(akyba_design::size::DOT_LARGE / 2.);
        div()
            .id(gpui_kit::SharedString::from(format!("panel-ticket-{}", ticket.id)))
            .group(group.clone())
            .flex()
            .items_start()
            // As far from its words as every list's state square (Waiting for you).
            .gap(len(space::SPACE_3))
            .px(len(space::SPACE_2))
            .pt(len(space::SPACE_2))
            // off-scale: Rajdhani leaves more room above its capitals than its words use below, so
            // the foot gets 2px more to look even, as the iPhone's rows do.
            .pb(len(space::SPACE_2) + px(2.))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .hover(|s| s.bg(theme::fill_hover()))
            .child(div().flex_none().w(px(akyba_design::size::DOT_LARGE)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(len(space::SPACE_0))
                    // The id small and faint over the title, a step under its status's heading.
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(len(space::SPACE_2))
                            .text_scale(text::MICRO)
                            .text_color(theme::color(color::INK_FAINT))
                            .child(ticket.key().to_owned())
                            .when(running, |line| {
                                line.child(
                                    div()
                                        .flex()
                                        .gap(len(space::SPACE_1))
                                        .text_color(theme::word(color::BLUE))
                                        .child(div().text_color(theme::color(color::BLUE)).child("●"))
                                        .child("agent running"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .relative()
                            .text_scale(text::LABEL)
                            .line_height(px(text::BODY.line_height))
                            .text_color(theme::color(color::INK))
                            .child(
                                div()
                                    .absolute()
                                    .top(mark_top)
                                    .right_full()
                                    .mr(len(space::SPACE_3))
                                    .child(status_dot(ticket)),
                            )
                            .child(ticket.title.clone()),
                    ),
            )
            .child(
                chrome::icon_button(gpui_kit::SharedString::from(format!("open-{}", ticket.id)), "external-link", true)
                    .self_center()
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
                // Another Mac's issue starts there, as its own panel would.
                if let Some((key, repo, _)) = &this.linked {
                    let start = akyba_core::phone::protocol::FromPhone::StartTicket {
                        repo: repo.clone(),
                        key: picked.key().to_owned(),
                        agent: Some(akyba_core::phone::protocol::agent_name(agent).to_owned()),
                        account: this
                            .workspace
                            .upgrade()
                            .and_then(|workspace| workspace.read(cx).remote_account(agent)),
                    };
                    crate::machines::tell(*key, &start, cx);
                    return;
                }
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
        state_name: &gpui_kit::SharedString,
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
        state_name: &gpui_kit::SharedString,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        for (status, group) in tracker::by_status(tickets) {
            // The status a level above its issues, as the sidebar's Groups heads its rows: its
            // name in capitals, muted and medium, its count fainter.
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
                    .text_color(theme::color(color::INK_MUTED))
                    .child(status.to_uppercase())
                    .child(div().text_color(theme::color(color::INK_FAINT)).child(group.len().to_string())),
            );
            for ticket in group {
                list = list.child(Self::render_ticket(ticket, running.contains(ticket.key()), state_name.clone(), cx));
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

impl TicketsView {
    /// What the linked Mac's tracker said about the repo showing.
    pub fn heard(&mut self, issues: &crate::machines::Issues, cx: &mut Context<Self>) {
        if let Some((_, _, said)) = &mut self.linked {
            *said = Some(issues.clone());
            cx.notify();
        }
    }

    /// Asks the linked Mac for the issues of the repo showing, when it's another than last asked.
    fn follow_remote(&mut self, remote: Option<(u64, String)>, cx: &mut Context<Self>) {
        let same = match (&self.linked, &remote) {
            (Some((key, repo, _)), Some((shown_key, shown))) => key == shown_key && repo == shown,
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.linked = remote.map(|(key, repo)| {
            let ask = akyba_core::phone::protocol::FromPhone::Tickets { repo: repo.clone() };
            crate::machines::tell(key, &ask, cx);
            (key, repo, None)
        });
    }

    /// The panel for a linked Mac's repo: the same list, from its tracker, started there. Its
    /// filters read what its list doesn't carry, so only the search is there; its tracker is chosen
    /// in its own Settings.
    fn render_linked(
        &self,
        key: u64,
        repo: &str,
        said: Option<&crate::machines::Issues>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mac = crate::machines::get(key, cx).map(|machine| machine.saved.name.clone()).unwrap_or_default();
        let query = self.search.read(cx).value().to_string();
        let all: Vec<Ticket> = said
            .map(|said| said.tickets.iter().map(akyba_core::phone::remote::TicketRow::ticket).collect())
            .unwrap_or_default();
        let tickets: Vec<Ticket> = all.iter().filter(|ticket| ticket.matches(&query)).cloned().collect();
        let running: HashSet<String> = said
            .map(|said| said.tickets.iter().filter(|row| row.pane.is_some()).map(|row| row.key.clone()).collect())
            .unwrap_or_default();
        let connected = said.is_some_and(|said| said.tracker.is_some());
        let note = match said {
            None => Some(format!("Asking {mac}…")),
            Some(said) if said.tracker.is_none() => {
                Some(format!("Connect a tracker in Settings → Integrations on {mac} to see its issues here."))
            }
            Some(said) if said.loading => Some("Reading your issues…".to_owned()),
            Some(_) if all.is_empty() => Some("No open issues assigned to you.".to_owned()),
            Some(_) if tickets.is_empty() => Some("No issue matches.".to_owned()),
            Some(_) => None,
        };
        let problem = said.and_then(|said| said.error.clone());
        let tracker: gpui_kit::SharedString = said.and_then(|said| said.tracker.clone()).unwrap_or_default().into();
        let repo = repo.to_owned();
        let list = Self::render_list(&tickets, &running, &tracker, false, cx);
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
                    .child(
                        chrome::name_with_tag("Your issues", Some(mac.into()))
                            .flex_1()
                            .text_scale(text::LABEL)
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .when(connected, |head| {
                        head.child(
                            chrome::icon_button("tickets-refresh", "refresh-cw", true)
                                .tooltip(chrome::tip("Read the issues again"))
                                .on_click(move |_, _, cx| {
                                    let ask = akyba_core::phone::protocol::FromPhone::Tickets { repo: repo.clone() };
                                    crate::machines::tell(key, &ask, cx);
                                }),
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
            .children(problem.map(|problem| chrome::problem(problem).px(len(space::SPACE_2)).text_scale(text::META)))
            .children(note.map(|note| {
                div()
                    .p(len(space::SPACE_2))
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(note)
            }))
            .child(list)
            .into_any_element()
    }
}

impl Render for TicketsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(workspace) = self.workspace.upgrade() else { return div().into_any_element() };
        let remote = workspace.read(cx).remote_repo();
        self.follow_remote(remote, cx);
        if let Some((key, repo, said)) = self.linked.clone() {
            return self.render_linked(key, &repo, said.as_ref(), cx);
        }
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
        let list = Self::render_list(&tickets, &running, &state_name.into(), state.several(), cx);
        // The panel's tabs when a simulator has one too (as the sidebar's Files | Changes), else the
        // title.
        let head = workspace.update(cx, |workspace, cx| workspace.render_right_head(Some("Your issues"), cx));
        let refresh = chrome::icon_button("tickets-refresh", "refresh-cw", true)
            .tooltip(chrome::tip("Read the issues again"))
            .on_click(cx.listener(|this, _, _, cx| {
                let _ = this.workspace.update(cx, Workspace::refresh_tickets);
            }));
        let filter_button = self.render_filter_button(filter.count(), cx);
        chrome::panel()
            // Where the tour shows your issues.
            .child(crate::tour::on_panel("issues"))
            .pb(len(space::SPACE_1))
            .gap(len(space::SPACE_1))
            .children(head)
            // The search, with the filter and refresh at its row's end.
            .when(connected, |panel| {
                panel.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(len(space::SPACE_1))
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(len(space::SPACE_2))
                                .h(len(chrome::CONTROL_HEIGHT))
                                .px(len(space::SPACE_2))
                                .rounded(theme::corner(radius::RADIUS_SM))
                                .bg(theme::fill_control())
                                .child(chrome::icon("search", icon::SM, theme::color(color::INK_FAINT)))
                                .child(div().flex_1().child(Input::new(&self.search).appearance(false))),
                        )
                        .child(filter_button)
                        .child(refresh),
                )
            })
            .when(connected && self.filtering, |panel| panel.child(self.render_filters(&all, &filter, cx)))
            .children(problem.map(|problem| chrome::problem(problem).px(len(space::SPACE_2)).text_scale(text::META)))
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
