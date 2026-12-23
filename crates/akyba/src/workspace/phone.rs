//! What the phone and the Akyba tools ask of the workspace, and how it answers.

use super::*;

impl Workspace {
    /// A repo's groups for a phone, in the sidebar's order, without its Ungrouped: each one's key
    /// and name.
    pub fn phone_groups(&self, repo: &Path) -> Vec<(PathBuf, String)> {
        self.groups
            .iter()
            .filter(|group| group.repo == repo)
            .map(|group| (group.key.clone(), group.name.clone()))
            .collect()
    }

    /// The group `tab` is in for a phone: none in its repo's Ungrouped.
    pub fn phone_group_of(&self, tab: TabId) -> Option<PathBuf> {
        self.group_of(tab).filter(|group| self.groups.iter().any(|known| known.key == *group))
    }

    /// A repo's tickets for a phone, filtered as its Tickets panel is (without the panel's search),
    /// each with the tab already working on it.
    pub fn phone_tickets(&self, repo: &Path, cx: &gpui_kit::App) -> PhoneTickets {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0));
        let working: Vec<(String, TabId)> = self
            .all_tabs()
            .into_iter()
            .filter_map(|tab| Some((self.ticket_of(tab, cx)?.key().to_owned(), tab)))
            .collect();
        let tickets = self
            .tracker
            .tickets_for(repo)
            .iter()
            .filter(|ticket| self.settings.ticket_filter.keeps(ticket, now))
            .map(|ticket| {
                let tab = working.iter().find(|(key, _)| key == ticket.key()).map(|(_, tab)| *tab);
                (ticket.clone(), tab)
            })
            .collect();
        PhoneTickets {
            tracker: self.tracker.connected().then(|| self.tracker.name().to_owned()),
            tickets,
            problem: self.tracker.problem().map(str::to_owned),
            loading: self.tracker.loading,
        }
    }

    /// Takes the bridge's calls as they come: agents' hooks, and their simulator tools' calls.
    pub(super) fn listen(calls: async_channel::Receiver<HookCall>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Ok(call) = calls.recv().await {
                let handled =
                    this.update(
                        cx,
                        |this, cx| {
                            if call.tool { this.handle_tool(call, cx) } else { this.handle_hook(call, cx) }
                        },
                    );
                if handled.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// A call from an agent's simulator tools (Akyba's MCP server, `akyba-mcp`): the list of tools,
    /// or one used on the simulator the person chose for the agent's pane, off the main thread. A
    /// pane without one gets told where to choose it; nothing else is ever touched.
    pub(super) fn handle_tool(&mut self, call: HookCall, cx: &mut Context<Self>) {
        use akyba_core::machines::simulator as tools;
        let method = call.input.get("method").and_then(serde_json::Value::as_str).unwrap_or_default();
        if method == "tools/list" {
            return call.answer(&tools::tools());
        }
        let params = call.input.get("params").cloned().unwrap_or_default();
        let name = params.get("name").and_then(serde_json::Value::as_str).unwrap_or_default();
        let arguments = params.get("arguments").cloned().unwrap_or_else(|| serde_json::json!({}));
        let tool = match tools::parse(name, &arguments) {
            Ok(tool) => tool,
            Err(why) => return call.answer(&tools::said(&why, true)),
        };
        let Some(tab) = call.pane.parse().ok().map(TabId) else {
            return call.answer(&tools::said("This session isn't in an Akyba pane.", true));
        };
        let Some((udid, _)) = self.simulators.get(&tab).cloned() else {
            return call.answer(&tools::said(
                "No simulator is chosen for this pane. Ask the person to choose one in the pane's ⋯ menu, under Simulator.",
                true,
            ));
        };
        if let Some((machine, _)) =
            crate::machines::simulators_there(cx).into_iter().find(|(_, simulator)| simulator.udid == udid)
        {
            return call.answer(&tools::said(
                &format!("This pane's simulator is on {machine}: only agents on {machine} can use it. Ask the person to choose one on this Mac."),
                true,
            ));
        }
        let folder = self.terminals.get(&tab).map_or_else(|| self.root.clone(), |view| view.read(cx).cwd.clone());
        *self.simulator_busy.entry(tab).or_default() += 1;
        cx.notify();
        let used = cx.background_spawn({
            let udid = udid.clone();
            async move { crate::machines::simulator::use_tool(&udid, &tool, &folder) }
        });
        cx.spawn(async move |this, cx| {
            let (answer, mark) = used.await;
            call.answer(&answer);
            if let Some(mark) = mark {
                let _ = this.update(cx, |this, cx| this.simulator_marked(&udid, mark, cx));
            }
            // Blue a moment longer, so a quick tap is seen too.
            cx.background_executor().timer(Duration::from_millis(600)).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(count) = this.simulator_busy.get_mut(&tab) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        this.simulator_busy.remove(&tab);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Every pane in this window, repo by repo in the sidebar's order.
    /// A pane's agent state alone, for a phone's message on its way: cheaper than `phone_panes`,
    /// which reads every pane's chips.
    pub fn phone_state(&self, tab: TabId, cx: &gpui_kit::App) -> Option<AgentState> {
        self.terminals.get(&tab).map(|view| view.read(cx).state)
    }

    /// What a phone reads about a pane besides its terminal: the folder its work is in (the worktree
    /// its agent went to, as Follow shows it), and its agent's session.
    pub fn phone_reading(&self, tab: TabId, cx: &gpui_kit::App) -> (Option<PathBuf>, Option<SessionFile>) {
        (self.work_folder(tab, cx), self.session_file(tab))
    }

    /// Where a pane's agent keeps its session.
    pub(super) fn session_file(&self, tab: TabId) -> Option<SessionFile> {
        match self.sessions.get(&tab) {
            Some((Agent::Codex, id)) => Some(SessionFile::Codex(id.clone())),
            Some((Agent::Antigravity, _)) => self.transcripts.get(&tab).cloned().map(SessionFile::Antigravity),
            _ => self.transcripts.get(&tab).cloned().map(SessionFile::Claude),
        }
    }

    /// The panes drawn on screen now, which the person sees while they're at the Mac: none while a
    /// linked Mac's repo shows, which hides this Mac's panes.
    pub fn phone_shown_tabs(&self) -> Vec<TabId> {
        if self.remote.is_some() {
            return Vec::new();
        }
        self.layout.visible_tabs()
    }

    pub fn phone_panes(&self, cx: &gpui_kit::App) -> Vec<PhonePane> {
        let mut panes = Vec::new();
        for (task, layout) in self.group_grids() {
            let repo = &self.repo_of_group(&task);
            for tab in layout.tabs() {
                let Some(view) = self.terminals.get(&tab) else { continue };
                panes.push(PhonePane {
                    tab,
                    repo: repo.clone(),
                    name: self.tab_name(tab, cx),
                    state: self.tab_state(tab, cx),
                    agent: self.agent_in(tab),
                    waiting: self.waits.get(&tab).cloned(),
                    details: self.phone_details(tab, cx),
                    view: view.clone(),
                });
            }
        }
        panes
    }

    /// What a pane's header shows, for phones: the same as the Mac's chips.
    pub(super) fn phone_details(&self, tab: TabId, cx: &gpui_kit::App) -> akyba_core::phone::protocol::Details {
        use akyba_core::phone::protocol;
        let checks = self
            .checkouts
            .get(&tab)
            .and_then(|checkout| self.check_runs.get(&checkout.root))
            .map(|runs| {
                // As the pane's header shows them: while they're news.
                runs.iter()
                    .rev()
                    .filter(|run| run.shown)
                    .map(|run| protocol::CheckRun {
                        name: run.name.clone(),
                        state: match &run.outcome {
                            None => "running",
                            Some(outcome) if outcome.passed() => "passed",
                            Some(_) => "failed",
                        },
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut offer = self.limit_offer(tab, cx);
        protocol::Details {
            ticket: self.ticket_of(tab, cx).map(protocol::Ticket::of),
            pull_request: self.pull_request_of(tab).map(protocol::PullRequest::of),
            checks,
            review_comments: self.review_notes.get(&tab).map_or(0, ReviewNotes::count),
            limit: self
                .move_for_phone(tab)
                .or_else(|| offer.take_if(|offer| offer.used.is_none()).map(LimitOffer::for_phone)),
            near_limit: offer.map(LimitOffer::for_phone),
        }
    }

    /// Does what a phone asked of a pane, as its header's buttons would; false when there's
    /// nothing to do it with (no failed checks, no comments, no such check).
    pub fn phone_action(
        &mut self,
        tab: TabId,
        action: PhoneAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match action {
            PhoneAction::ContinueOn(account) => {
                let offered = self.limit_offer(tab, cx).is_some_and(|offer| offer.to.iter().any(|to| to.id == account));
                if offered {
                    self.continue_on(tab, &account, window, cx);
                }
                offered
            }
            PhoneAction::LimitNotNow => self.put_off_limit(tab, cx),
            PhoneAction::FixCi => {
                let failed = self.pull_request_of(tab).is_some_and(|pr| pr.checks.state() == Some(ChecksState::Failed));
                if failed {
                    self.fix_ci(tab, window, cx);
                }
                failed
            }
            PhoneAction::ResolveConflicts(message) => {
                let Some(folder) = self.work_folder(tab, cx) else { return false };
                self.send_to_agent(&folder, &message, window, cx);
                true
            }
            PhoneAction::SendReviewComments => {
                let any = self.review_notes.get(&tab).is_some_and(|notes| notes.count() > 0);
                if any {
                    self.send_review_notes(tab, window, cx);
                }
                any
            }
            PhoneAction::SendCheckFailure(name) => {
                let failed = self
                    .checkouts
                    .get(&tab)
                    .and_then(|checkout| self.check_runs.get(&checkout.root))
                    .and_then(|runs| runs.iter().find(|run| run.name == name))
                    .and_then(|run| run.outcome.as_ref())
                    .is_some_and(|outcome| !outcome.passed());
                if failed {
                    self.send_check_failure(tab, &name, window, cx);
                }
                failed
            }
            PhoneAction::RunCheck(name) => {
                let Some(checkout) = self.checkouts.get(&tab).map(|checkout| checkout.root.clone()) else {
                    return false;
                };
                let Ok((recipe, _)) = recipe::for_checkout(&checkout) else { return false };
                let picked: Vec<(String, String)> = recipe
                    .checks
                    .into_iter()
                    .filter(|(check, _)| name.as_ref().is_none_or(|name| name == check))
                    .collect();
                for (check, command) in &picked {
                    self.run_check(&checkout, check.clone(), command.clone(), cx);
                }
                !picked.is_empty()
            }
        }
    }

    /// While a phone has the pane open in front, at its own size: a phone mark, so a narrow pane
    /// never looks broken, saying why when pointed at. Not a button: the phone has the pane until
    /// it lets go.
    pub(super) fn render_phone_size(&self, cell: &Cell, cx: &Context<Self>) -> Option<AnyElement> {
        self.terminals.get(&cell.active)?.read(cx).pinned()?;
        Some(
            div()
                .id(("phone-size", cell.id.key()))
                .flex()
                .flex_none()
                .items_center()
                .h(len(TAB_HEIGHT))
                .px(len(space::SPACE_2))
                .child(chrome::icon("smartphone", icon::SM, theme::color(color::INK_MUTED)))
                .tooltip(chrome::tip("Sized for a phone that has this pane open"))
                .into_any_element(),
        )
    }
}
