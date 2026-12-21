//! Made-up tickets, agents, groups and conversations, so spikes and screenshots never show real data.

use super::*;

impl Workspace {
    /// Made-up tickets from a made-up tracker, and the Tickets panel open (`pnpm demo`, spikes, screenshots).
    pub fn fake_tickets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0));
        let day = 24 * 60 * 60 * 1000;
        let ticket =
            |id: &str, key: &str, title: &str, status: &str, colour: &str, more: (&str, &str, &str, Option<i64>)| {
                let (list, priority, tag, due) = more;
                let space = if list == "API" { "Platform" } else { "Shop" };
                Ticket {
                    id: id.to_owned(),
                    key: key.to_owned(),
                    title: title.to_owned(),
                    status: status.to_owned(),
                    status_color: Some(colour.to_owned()),
                    source: "Made-up issues".to_owned(),
                    stage: None,
                    url: format!("https://tickets.example.com/{key}"),
                    group: Some(space.to_owned()),
                    list: Some(list.to_owned()),
                    priority: Some(priority.to_owned()),
                    tags: vec![tag.to_owned()],
                    due: due.map(|days| now + days * day),
                }
            };
        self.tracker.tickets = vec![
            ticket(
                "a1",
                "AKY-44",
                "Tour skips stops that aren't on screen",
                "in progress",
                "#5f55ee",
                ("Mac", "high", "onboarding", Some(2)),
            ),
            ticket(
                "a2",
                "AKY-47",
                "Release notes from docs/releases",
                "in progress",
                "#5f55ee",
                ("Mac", "urgent", "release", Some(-1)),
            ),
            ticket(
                "a3",
                "AKY-45",
                "Taps reach a linked Mac's simulator",
                "review",
                "#f8ae00",
                ("Mac", "normal", "other-macs", Some(5)),
            ),
            ticket(
                "a4",
                "AKY-46",
                "Dock badge counts agents that need you",
                "review",
                "#f8ae00",
                ("Mac", "normal", "mac", None),
            ),
            ticket(
                "a5",
                "AKY-41",
                "Remember the last account per repo",
                "to do",
                "#87909e",
                ("Mac", "low", "accounts", None),
            ),
            ticket(
                "a6",
                "AKY-42",
                "Pair a phone by scanning a code",
                "to do",
                "#87909e",
                ("Phone", "high", "phone", Some(12)),
            ),
            ticket(
                "a7",
                "AKY-43",
                "Download button picks the Mac's chip",
                "to do",
                "#87909e",
                ("Site", "normal", "site", None),
            ),
            ticket(
                "a8",
                "AKY-48",
                "Relay reconnects after sleep",
                "to do",
                "#87909e",
                ("Relay", "normal", "relay", None),
            ),
        ];
        // The tickets come through a tracker like any other's, so everything that shows them is
        // shown working without reaching a real one.
        let made_up = Arc::new(tracker::MadeUp(self.tracker.tickets.clone()));
        let connection = self.tracker.entry(tracker::Kind::MadeUp);
        connection.tracker = Some(made_up);
        connection.account = Some("the demo".to_owned());
        let workspace = cx.weak_entity();
        self.tickets_view = Some(cx.new(|cx| TicketsView::new(workspace, window, cx)));
        self.panels.tickets = true;
        cx.notify();
    }

    /// Made-up groups for screenshots, each with the panes named by their number
    /// (`AKYBA_FAKE_GROUPS=Onboarding:1+4,Release 0.7:2`); `AKYBA_SHOW_GROUP=Onboarding` shows one.
    /// A spike's account login, as Settings shows it (`AKYBA_FAKE_LOGIN=Work:waiting` or `Work:done`):
    /// waiting on the first pane, or just landed.
    pub fn fake_login(&mut self, cx: &mut Context<Self>) {
        let Ok(wanted) = std::env::var("AKYBA_FAKE_LOGIN") else { return };
        let Some((name, how)) = wanted.split_once(':') else { return };
        let agent = Agent::Claude;
        let Some(id) = crate::agents::accounts::of(agent, &self.settings)
            .into_iter()
            .find(|choice| choice.name == name)
            .map(|choice| choice.id)
        else {
            return;
        };
        match how {
            "waiting" => {
                if let Some(tab) = self.terminals.keys().min().copied() {
                    self.logging_in.insert((agent, id), tab);
                }
            }
            _ => self.just_logged_in = Some((agent, id)),
        }
        cx.notify();
    }

    pub fn fake_groups(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(groups) = std::env::var("AKYBA_FAKE_GROUPS") else { return };
        for entry in groups.split(',').map(str::trim).filter(|entry| !entry.is_empty()) {
            let (name, panes) = entry.split_once(':').unwrap_or((entry, ""));
            let key = self.new_group(name.trim().to_owned(), cx);
            for pane in panes.split('+').filter_map(|pane| pane.trim().parse::<u64>().ok()) {
                self.move_to_group(TabId(pane), key.clone(), window, cx);
            }
            // In rows of two, as someone would arrange four agents, not one narrow row.
            if let Some(grid) = self.pages.get_mut(&key)
                && grid.tabs().count() > 2
            {
                let tabs: Vec<TabId> = grid.tabs().collect();
                let mut rows = Layout::default();
                for (index, tab) in tabs.into_iter().enumerate() {
                    match index {
                        0 => rows.add_tab(tab, None),
                        _ if index % 2 == 1 => rows.split_right(tab, None),
                        _ => rows.split_down(tab, None),
                    }
                }
                rows.even_out();
                *grid = rows;
            }
        }
        if let Ok(shown) = std::env::var("AKYBA_SHOW_GROUP")
            && let Some(group) = self.groups.iter().find(|group| group.name == shown).map(|group| group.key.clone())
        {
            self.show_group(group, window, cx);
        }
    }

    /// Gives the panes made-up agents, so screenshots show agents in every state without running Claude.
    pub fn fake_agents(&mut self, cx: &mut Context<Self>) {
        // As agents reporting their states would, made-up ones sort the panes when that's on.
        self.sort_soon(cx);
        let samples = [
            (AgentState::Working, Some(40), "Running cargo test", None),
            (AgentState::NeedsYou, None, "Which notes go in 0.7?", Some((214, PrState::Open))),
            (AgentState::YourTurn, None, "Done: taps reach Studio's simulator", Some((216, PrState::Draft))),
            (AgentState::Working, Some(72), "Counting the panes that need you", None),
        ];
        // `AKYBA_FAKE_STATES=working,needs-you,…` sets the panes' states in order, so the frames of
        // a demo clip can show agents moving from one to the next.
        let states: Vec<Option<AgentState>> = std::env::var("AKYBA_FAKE_STATES")
            .map(|states| {
                states
                    .split(',')
                    .map(|state| match state.trim() {
                        "working" => Some(AgentState::Working),
                        "needs-you" => Some(AgentState::NeedsYou),
                        "your-turn" => Some(AgentState::YourTurn),
                        "error" => Some(AgentState::Error),
                        "idle" => Some(AgentState::Idle),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Every tab's, in every task's grid, the samples over again past the fourth.
        let mut put_aside: Vec<(&PathBuf, &Layout)> = self.pages.iter().collect();
        put_aside.sort_by_key(|(task, _)| (*task).clone());
        let tabs: Vec<TabId> =
            self.layout.tabs().chain(put_aside.into_iter().flat_map(|(_, grid)| grid.tabs())).collect();
        // `shell` leaves that pane a plain terminal, as a dev server's would be.
        let shells: Vec<bool> = std::env::var("AKYBA_FAKE_STATES")
            .map(|states| states.split(',').map(|state| state.trim() == "shell").collect())
            .unwrap_or_default();
        let mut pull_requests = 0;
        for (index, (tab, (state, progress, message, pull_request))) in
            tabs.into_iter().zip(samples.into_iter().cycle()).enumerate()
        {
            if shells.get(index).copied().unwrap_or(false) {
                continue;
            }
            let state = states.get(index).copied().flatten().unwrap_or(state);
            if let Some((number, state)) = pull_request {
                let number = number + 10 * (index as u64 / 4);
                let url = format!("https://github.com/akyba-demo/akyba/pull/{number}");
                let title = FAKE_SESSIONS[index % FAKE_SESSIONS.len()].to_owned();
                // Made-up checks too: one pane's failed, one's running, the rest passed.
                pull_requests += 1;
                let checks = match pull_requests {
                    1 => pull_request::Checks {
                        passed: 3,
                        running: Vec::new(),
                        failed: vec![pull_request::Check { name: "test".to_owned(), url: None }],
                    },
                    2 => pull_request::Checks { passed: 2, running: vec!["e2e".to_owned()], failed: Vec::new() },
                    _ => pull_request::Checks { passed: 4, ..Default::default() },
                };
                let preview = (pull_requests == 2).then(|| pull_request::Preview {
                    url: Some(format!("https://pr-{number}.akyba-demo.dev")),
                    name: format!("pr-{number}"),
                    ready: true,
                });
                self.pull_requests.insert(tab, PullRequest { number, title, url, state, checks, head: None, preview });
                if pull_requests == 2 {
                    let thread = |path: &str, line, said: &str| pull_request::Thread {
                        path: path.to_owned(),
                        line: Some(line),
                        comments: vec![("reviewer".to_owned(), said.to_owned())],
                    };
                    self.review_notes.insert(
                        tab,
                        ReviewNotes {
                            threads: vec![
                                thread("crates/akyba/src/simulator.rs", 112, "Scale the tap to the screen's points."),
                                thread("crates/akyba/src/simulator.rs", 140, "Add a test for a rotated screen."),
                            ],
                            changes_requested: Vec::new(),
                        },
                    );
                }
            }
            // Each its own made-up session name, as Claude Code titles its terminal; another Mac's
            // spike starts further down the list (`AKYBA_FAKE_SESSIONS_FROM=5`).
            let from =
                std::env::var("AKYBA_FAKE_SESSIONS_FROM").ok().and_then(|from| from.parse::<usize>().ok()).unwrap_or(0);
            let session = FAKE_SESSIONS[(index + from) % FAKE_SESSIONS.len()];
            if let Some(view) = self.terminals.get(&tab) {
                view.update(cx, |view, _| {
                    view.title = Some(format!("✳ {session}"));
                    view.set_reported(state);
                    view.progress = progress;
                    view.message = Some(message.to_owned());
                });
            }
            self.fake_conversation(tab, index, state, cx);
            // Not looked at yet, so the panes ring as they would.
            if matches!(state, AgentState::NeedsYou | AgentState::YourTurn) {
                self.unseen.insert(tab);
            }
        }
        cx.notify();
    }

    /// A spike's made-up session for a pane (`AKYBA_FAKE_CONVERSATION`), and what it asks.
    pub(super) fn fake_conversation(&mut self, tab: TabId, index: usize, state: AgentState, cx: &mut Context<Self>) {
        // `AKYBA_FAKE_CONVERSATION=<transcript.jsonl>` gives each a made-up Claude session, for
        // conversation mode's pictures; one that needs you asks to run the tests.
        // Several, comma-separated, go to the panes in turn. `codex:<rollout>` makes one a Codex
        // session (its rollout under the Codex home, `rollout-<id>.jsonl`), `antigravity:<transcript>`
        // an Antigravity one. `AKYBA_FAKE_PROMPT` is typed into those that need you, to draw what
        // they ask (an agent's menu, say).
        if let Ok(transcripts) = std::env::var("AKYBA_FAKE_CONVERSATION") {
            let transcripts: Vec<&str> = transcripts.split(',').collect();
            let transcript = transcripts[index % transcripts.len()];
            if let Some(rollout) = transcript.strip_prefix("codex:") {
                let id = Path::new(rollout)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .and_then(|stem| stem.strip_prefix("rollout-"))
                    .unwrap_or(rollout)
                    .to_owned();
                self.sessions.insert(tab, (Agent::Codex, id));
            } else if let Some(path) = transcript.strip_prefix("antigravity:") {
                self.sessions.insert(tab, (Agent::Antigravity, format!("fake-{index}")));
                self.transcripts.insert(tab, PathBuf::from(path));
            } else {
                self.sessions.insert(tab, (Agent::Claude, format!("fake-{index}")));
                self.transcripts.insert(tab, PathBuf::from(transcript));
            }
            if state == AgentState::NeedsYou
                && let Ok(prompt) = std::env::var("AKYBA_FAKE_PROMPT")
                && let Some(view) = self.terminals.get(&tab)
            {
                view.update(cx, |view, _| view.write(format!("{prompt}\r").into_bytes()));
            }
            // `AKYBA_FAKE_ASKS=terminal`: it waits on something only its terminal shows.
            if state == AgentState::NeedsYou && std::env::var("AKYBA_FAKE_ASKS").as_deref() != Ok("terminal") {
                let detail = "pnpm test src/login".to_owned();
                self.waits.insert(tab, Waiting::Permission { tool: "Bash".to_owned(), detail });
            }
        }
    }

    /// For a spike (the `sidebar` step): the folder the sidebar shows, its header's branch, whether
    /// it follows, and the files Changes lists.
    pub fn spike_sidebar(&self, cx: &gpui_kit::App) -> String {
        let views = self.current_root();
        format!(
            "sidebar: {} on {}, follow {}, changes: {}",
            self.root.file_name().map(|name| name.to_string_lossy()).unwrap_or_default(),
            views.branch.as_deref().unwrap_or("no branch"),
            if self.follow_pane { "on" } else { "off" },
            views.changes.read(cx).paths().join(" "),
        )
    }

    /// For a spike: draws marks (`tap:x,y;swipe:x,y,x2,y2`) on the simulator shown, as an
    /// agent's touches would.
    pub fn spike_marks(&mut self, marks: &str, cx: &mut Context<Self>) {
        use akyba_core::machines::simulator::Mark;
        let Some(udid) = self.sidebar_simulator.view.as_ref().and_then(|view| view.read(cx).udid().map(str::to_owned))
        else {
            return;
        };
        for mark in marks.split(';') {
            let (kind, numbers) = mark.split_once(':').unwrap_or_default();
            let n: Vec<f64> = numbers.split(',').filter_map(|number| number.trim().parse().ok()).collect();
            let mark = match (kind, n.as_slice()) {
                ("tap", [x, y]) => Mark::Tap { x: *x, y: *y },
                ("swipe", [x, y, x2, y2]) => Mark::Swipe { x: *x, y: *y, x2: *x2, y2: *y2 },
                _ => continue,
            };
            self.simulator_marked(&udid, mark, cx);
        }
    }
}
