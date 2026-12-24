//! Trackers and their tickets: connecting, refreshing and starting work on a ticket.

use super::*;

impl Workspace {
    pub fn tracker(&self) -> &TrackerState {
        &self.tracker
    }

    /// Adds `kind` to the trackers settings keep connected, or takes it out.
    pub(super) fn remember_tracker(&mut self, kind: tracker::Kind, connected: bool, cx: &mut Context<Self>) {
        self.change_settings(
            move |settings| {
                let kinds = settings.trackers.get_or_insert_with(Vec::new);
                kinds.retain(|known| *known != kind);
                if connected {
                    kinds.push(kind);
                }
            },
            cx,
        );
    }

    /// Takes a connection made off the main thread: the tracker and who it's for, or what went
    /// wrong.
    pub(super) fn connected_to(
        &mut self,
        kind: tracker::Kind,
        checked: Result<(Arc<dyn tracker::Tracker>, String), String>,
        cx: &mut Context<Self>,
    ) {
        let connection = self.tracker.entry(kind);
        connection.busy = false;
        match checked {
            Ok((tracker, account)) => {
                connection.tracker = Some(tracker);
                connection.account = Some(account);
                connection.problem = None;
                self.remember_tracker(kind, true, cx);
                self.refresh_tickets(cx);
            }
            Err(problem) => connection.problem = Some(problem),
        }
        cx.notify();
    }

    /// Connects `kind` with what was typed in: checked, then saved.
    pub fn connect_tracker(&mut self, kind: tracker::Kind, credentials: tracker::Credentials, cx: &mut Context<Self>) {
        let connection = self.tracker.entry(kind);
        connection.problem = None;
        connection.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let checked = cx.background_spawn(async move { kind.connect_with(&credentials) }).await;
            let _ = this.update(cx, |this, cx| this.connected_to(kind, checked, cx));
        })
        .detach();
    }

    /// Connects `kind` with a sign-in it keeps itself (`gh`), checked off the main thread.
    pub fn check_tracker(&mut self, kind: tracker::Kind, cx: &mut Context<Self>) {
        self.tracker.entry(kind).busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let checked = cx
                .background_spawn(async move {
                    let tracker = kind.saved().ok_or_else(|| format!("{} isn't signed in yet.", kind.name()))?;
                    let account = tracker.account()?;
                    Ok((tracker, account))
                })
                .await;
            let _ = this.update(cx, |this, cx| this.connected_to(kind, checked, cx));
        })
        .detach();
    }

    /// Disconnects `kind` and forgets what connected it; its tickets go.
    pub fn disconnect_tracker(&mut self, kind: tracker::Kind, cx: &mut Context<Self>) {
        kind.forget();
        let name = self.tracker.get(kind).map(Connection::name);
        self.tracker.connections.retain(|connection| connection.kind != kind);
        if let Some(name) = name {
            self.tracker.tickets.retain(|ticket| ticket.source != name);
            for tickets in self.tracker.by_project.values_mut() {
                tickets.retain(|ticket| ticket.source != name);
            }
        }
        self.remember_tracker(kind, false, cx);
        cx.notify();
    }

    /// Reads the open tickets again from every tracker, off the main thread: each repo's as far as
    /// its scope reaches, with one fetch for repos that reach as far, so the refresh costs no more
    /// than one repo's per tracker. What a repo's scope can keep to is read once, for Settings.
    pub fn refresh_tickets(&mut self, cx: &mut Context<Self>) {
        let trackers: Vec<(tracker::Kind, Arc<dyn tracker::Tracker>, bool)> = self
            .tracker
            .live()
            .filter_map(|connection| {
                Some((connection.kind, Arc::clone(connection.tracker.as_ref()?), connection.choices.is_none()))
            })
            .collect();
        if trackers.is_empty() {
            return;
        }
        self.tracker.loading = self.tracker.tickets.is_empty();
        let mut projects = self.projects.clone();
        if projects.is_empty() {
            projects.push(self.project.clone());
        }
        let scopes: Vec<(PathBuf, BTreeMap<tracker::Kind, Scope>)> = projects
            .into_iter()
            .map(|project| (project.clone(), self.settings.project(&project).ticket_scope))
            .collect();
        cx.spawn(async move |this, cx| {
            let fetched = cx
                .background_spawn(async move {
                    trackers
                        .into_iter()
                        .map(|(kind, tracker, want_choices)| {
                            let scopes = scopes
                                .iter()
                                .map(|(project, scopes)| {
                                    (project.clone(), scopes.get(&kind).cloned().unwrap_or_default())
                                })
                                .collect();
                            (kind, fetch_tickets(tracker.as_ref(), scopes, want_choices))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.tracker.loading = false;
                let (mut all, mut by_project): (Vec<Ticket>, HashMap<PathBuf, Vec<Ticket>>) = Default::default();
                let mut read_any = false;
                for (kind, fetched) in fetched {
                    let connection = this.tracker.entry(kind);
                    if let Some(choices) = fetched.choices {
                        connection.choices = Some(choices);
                    }
                    connection.problem = fetched.problem;
                    read_any |= !fetched.by_project.is_empty();
                    all.extend(fetched.all);
                    for (project, tickets) in fetched.by_project {
                        by_project.entry(project).or_default().extend(tickets);
                    }
                }
                if read_any {
                    this.tracker.tickets = all;
                    this.tracker.by_project = by_project;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The tickets for the repo showing, as far as its scopes reach.
    pub fn tickets_here(&self) -> &[Ticket] {
        self.tracker.tickets_for(&self.project)
    }

    /// Keeps `project`'s tickets in `kind` to `scope`, and reads them again.
    pub fn set_ticket_scope(&mut self, project: PathBuf, kind: tracker::Kind, scope: Scope, cx: &mut Context<Self>) {
        self.change_settings(
            move |settings| {
                let scopes = &mut settings.projects.entry(project).or_default().ticket_scope;
                if scope == Scope::default() {
                    scopes.remove(&kind);
                } else {
                    scopes.insert(kind, scope);
                }
            },
            cx,
        );
        self.refresh_tickets(cx);
    }

    /// Starts an agent (or, with `None`, only a shell) on `ticket` in a new pane: in its own
    /// worktree when the project asks Akyba to make one, running the project's ticket command.
    pub fn start_ticket(&mut self, ticket: &Ticket, agent: Option<Agent>, window: &mut Window, cx: &mut Context<Self>) {
        self.group_for_work(&format!("{} {}", ticket.key(), ticket.title), window, cx);
        let make_worktree = self.settings.project(&self.project).create_worktree;
        let repo = self.project.clone();
        self.start_work(&repo, (ticket.key(), &ticket.title), agent, make_worktree, window, cx);
    }

    /// Starts `agent` on the ticket `key` in `repo`, as its Tickets panel would, for a phone: the
    /// new pane goes on that repo's grid, whichever is showing. `None` when the ticket isn't among the
    /// repo's.
    pub fn start_ticket_in(
        &mut self,
        repo: &Path,
        key: &str,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let ticket = self.tracker.tickets_for(repo).iter().find(|ticket| ticket.key() == key)?.clone();
        let make_worktree = self.settings.project(repo).create_worktree;
        self.start_work(repo, (ticket.key(), &ticket.title), Some(agent), make_worktree, window, cx)
    }

    /// Opens or closes the Tickets panel, reading the tickets again as it opens. A maximised pane
    /// covers it, so the pane is restored and the panel shows.
    pub fn toggle_tickets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // On the Review page it's To send, which may be hidden for room.
        if self.toggle_review_panel(akyba_core::review::room::Side::Panel, cx) {
            return;
        }
        if self.uncover() || !self.panels.tickets {
            self.open_tickets(window, cx);
        } else {
            self.panels.tickets = false;
        }
        self.remember_panels(cx);
        cx.notify();
    }

    /// Shows the Tickets panel, made the first time, and reads the tickets again.
    pub(super) fn open_tickets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panels.tickets = true;
        if self.tickets_view.is_none() {
            let workspace = cx.weak_entity();
            self.tickets_view = Some(cx.new(|cx| TicketsView::new(workspace, window, cx)));
        }
        self.refresh_tickets(cx);
        cx.notify();
    }

    /// The tickets that have a pane working on them, by key.
    pub fn tickets_with_agents(&self, cx: &gpui_kit::App) -> HashSet<String> {
        self.all_tabs()
            .into_iter()
            .filter_map(|tab| self.ticket_of(tab, cx).map(|ticket| ticket.key().to_owned()))
            .collect()
    }

    /// The ticket a tab works on: a ticket whose key is the tab's name, its Claude session's name
    /// or its branch.
    pub fn ticket_of(&self, tab: TabId, cx: &gpui_kit::App) -> Option<&Ticket> {
        if self.tracker.tickets.is_empty() {
            return None;
        }
        let view = self.terminals.get(&tab)?.read(cx);
        let mut names: Vec<String> = Vec::new();
        names.extend(self.names.get(&tab).cloned());
        names.extend(self.session_names.get(&tab).cloned());
        names.extend(view.title.clone());
        names.extend(self.checkouts.get(&tab).map(|checkout| checkout.branch.clone()));
        // Compared as branches are named, so #12 is found on branch 12-filter-on-every-list-page.
        self.tracker.tickets.iter().find(|ticket| names.iter().any(|name| git::names_ticket(name, ticket.key())))
    }
}
