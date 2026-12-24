//! Panes and their terminals: opening, restoring, closing and naming them, and what their agents report.

use super::*;

impl Workspace {
    /// Types `command` into a new tab's shell and runs it, once the shell has drawn its prompt.
    pub(super) fn type_into(&mut self, tab: TabId, command: &str, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.get(&tab).cloned() else { return };
        // The agent it starts, after any setup that runs first (`setup && codex '…'`), read before
        // it's started with the person's own command, which Akyba may not recognise.
        let agent = command.rsplit("&& ").next().and_then(Agent::of_command);
        let mut command = crate::agents::agent_choice::as_typed(command, cx);
        let mut furnish = None;
        if let Some(agent) = agent {
            self.started.insert(tab, agent);
            self.started_at.insert(tab, crate::git::worktrees_view::now());
            // On the account the pane was opened for, already in its shell's environment; in a
            // pane Akyba didn't open for it, on the account New agent picked or the agent's
            // default, set for this command alone. The folder is made ready first, off the main
            // thread.
            let opened_for =
                self.pane_accounts.get(&tab).filter(|(opened, _)| *opened == agent).map(|(_, id)| id.clone());
            let account = crate::agents::accounts::starts_on(
                agent,
                opened_for.as_deref(),
                &mut self.next_account,
                &self.settings,
            );
            command = crate::agents::accounts::profiled(&command, agent, &account, &self.settings);
            let (typed, ready) = crate::agents::accounts::prepare(&command, agent, &account, &self.settings);
            if opened_for.is_none() {
                command = typed;
            }
            furnish = ready;
            self.accounts.insert(tab, account);
            self.limit_offers.dismissed.remove(&tab);
        }
        cx.spawn(async move |_, cx| {
            if let Some(furnish) = furnish {
                cx.background_spawn(async move { furnish() }).await;
            }
            cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
            let () = view.update(cx, |view, _| view.write(format!("{command}\r").into_bytes()));
        })
        .detach();
    }

    /// Shows a faint line from Akyba in the pane in front, or under a linked Mac's.
    pub fn note_in_front(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.remote.is_some() {
            self.say_on_linked(text.to_owned(), cx);
            return;
        }
        if let Some(tab) = self.focused_tab() {
            self.note(tab, text, cx);
        }
    }

    /// Shows a faint line from Akyba in a tab.
    pub(super) fn note(&self, tab: TabId, text: &str, cx: &mut Context<Self>) {
        if let Some(view) = self.terminals.get(&tab) {
            view.update(cx, |view, cx| view.note(text, cx));
        }
    }

    /// Saves the files when a tab's agent starts a turn and when it ends it, so the turn can be undone.
    /// Asking for a permission is part of a turn; it ends when the agent is done or idle.
    pub(super) fn follow_turn(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(state) = self.terminals.get(&tab).map(|view| view.read(cx).state) else { return };
        let in_turn = self.turns.get(&tab).is_some_and(|turn| turn.after.is_none());
        let starts = state == AgentState::Working && !in_turn;
        let ends =
            in_turn && matches!(state, AgentState::YourTurn | AgentState::Idle | AgentState::Error | AgentState::Shell);
        if !starts && !ends {
            return;
        }
        let checkout = if starts {
            // Outside a repository there's nothing to put back from.
            self.workplace(tab, cx)
                .filter(|place| place.repo.is_some())
                .map(|place| place.checkout.clone())
                .or_else(|| self.checkouts.get(&tab).map(|checkout| checkout.root.clone()))
        } else {
            self.turns.get(&tab).map(|turn| turn.checkout.clone())
        };
        let Some(checkout) = checkout else { return };
        if starts {
            self.turns.insert(
                tab,
                Turn {
                    checkout: checkout.clone(),
                    before: None,
                    after: None,
                    files: Vec::new(),
                    undone: false,
                    busy: false,
                    said: None,
                },
            );
        }
        let name = format!("turns/{}/{}", tab.0, if starts { "before" } else { "after" });
        // A turn that ends is also kept, numbered on its branch, for the review.
        let review = if starts {
            None
        } else {
            self.turns.get(&tab).and_then(|turn| turn.before.clone()).zip(self.agent_in(tab))
        };
        // What the turn was asked: the last thing said in the agent's conversation, read with it.
        let session = review.as_ref().and_then(|_| self.session_file(tab));
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_spawn({
                    let checkout = checkout.clone();
                    async move {
                        let saved = snapshot::take(&checkout, &name).ok();
                        if let (Some((before, agent)), Some(after), Some(branch)) =
                            (review, &saved, akyba_core::git::branch(&checkout))
                        {
                            let ended = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_or(0, |since| i64::try_from(since.as_secs()).unwrap_or(i64::MAX));
                            let asked = session
                                .as_ref()
                                .and_then(crate::phone::data::conversation_file)
                                .and_then(|(path, agent)| akyba_core::review::asked::in_conversation(&path, agent));
                            let _ = akyba_core::review::turns::record(
                                &checkout, &branch, agent, asked, &before, after, ended,
                            );
                        }
                        saved
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(turn) = this.turns.get_mut(&tab) else { return };
                let mut recount = false;
                if starts {
                    turn.before = saved;
                } else {
                    turn.files = match (&turn.before, &saved) {
                        (Some(before), Some(after)) => snapshot::changed_between(&turn.checkout, before, after),
                        _ => Vec::new(),
                    };
                    // A turn that ends without its start saved has nothing to go back to.
                    turn.after = saved.or_else(|| Some(Snapshot { commit: String::new(), tree: String::new() }));
                    // The agent changed files: the checks run before say nothing about them now.
                    let changed = (!turn.files.is_empty()).then(|| turn.checkout.clone());
                    recount = changed.is_some();
                    if let Some(runs) = changed.and_then(|checkout| this.check_runs.get_mut(&checkout)) {
                        for run in runs.iter_mut() {
                            run.shown = false;
                        }
                    }
                }
                // The branch has more to read: the panes' Review chips count again.
                if recount {
                    this.read_review_lines(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Puts the files of a tab's agent's last turn back as they were before it (or, once undone, as
    /// it left them). Refused when any of them changed since, so no later work is lost.
    pub fn undo_turn(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(turn) = self.turns.get_mut(&tab) else { return };
        let (Some(before), Some(after)) = (turn.before.clone(), turn.after.clone()) else { return };
        if turn.busy || turn.files.is_empty() {
            return;
        }
        turn.busy = true;
        let (checkout, files, undoing) = (turn.checkout.clone(), turn.files.clone(), !turn.undone);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    // Where the files should be now: as the turn left them, or as the undo did.
                    let (expected, target) = if undoing { (&after, &before) } else { (&before, &after) };
                    let now = snapshot::take(&checkout, &format!("turns/{}/now", tab.0))?;
                    let moved: Vec<String> = snapshot::changed_between(&checkout, expected, &now)
                        .into_iter()
                        .filter(|file| files.contains(file))
                        .collect();
                    if !moved.is_empty() {
                        // What matters first: there's room for little more in the pane's header.
                        let name = |path: &String| path.rsplit('/').next().unwrap_or(path).to_owned();
                        let names: Vec<String> = moved.iter().map(name).collect();
                        return Err(format!("Nothing put back: {} changed since", names.join(", ")));
                    }
                    snapshot::put_back(&checkout, expected, target)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(turn) = this.turns.get_mut(&tab) else { return };
                turn.busy = false;
                turn.said = Some(match &done {
                    Ok(count) if undoing => {
                        Ok(format!("Undid the last turn: {count} file{} as before", if *count == 1 { "" } else { "s" }))
                    }
                    Ok(_) => Ok("Redid the last turn".to_owned()),
                    Err(problem) => Err(problem.clone()),
                });
                if done.is_ok() {
                    turn.undone = undoing;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A hook from an agent's session in one of the panes: Claude Code's, or the end of a Codex turn
    /// (its `notify`), read as Claude Code's `Stop`.
    pub(super) fn handle_hook(&mut self, mut call: HookCall, cx: &mut Context<Self>) {
        if Agent::of_program(&call.agent) == Some(Agent::Codex) {
            match akyba_core::agents::codex_turn_as_hook(&call.input) {
                Some(input) => call.input = input,
                None => return call.done(),
            }
        }
        if Agent::of_program(&call.agent) == Some(Agent::Antigravity) {
            let field = |name: &str| call.input.get(name).and_then(serde_json::Value::as_str).unwrap_or_default();
            let (conversation, folder) = (field("conversation_id").to_owned(), field("cwd").to_owned());
            if !conversation.is_empty() && !folder.is_empty() {
                // Off the main thread: a small file, but a file.
                cx.background_spawn(async move {
                    crate::agents::sessions_view::remember_antigravity_folder(&conversation, Path::new(&folder));
                })
                .detach();
            }
            let home = Agent::Antigravity.home();
            match akyba_core::agents::antigravity_state_as_hook(&call.input, home.as_deref()) {
                Some(input) => call.input = input,
                None => return call.done(),
            }
        }
        let Some(tab) = call.pane.parse().ok().map(TabId) else { return call.done() };
        let Some(view) = self.terminals.get(&tab).cloned() else { return call.done() };
        let session_before = self.sessions.get(&tab).cloned();
        match (call.event(), call.field("session_id")) {
            ("SessionEnd", _) => {
                self.sessions.remove(&tab);
            }
            (_, Some(session)) => {
                self.sessions
                    .insert(tab, (Agent::of_program(&call.agent).unwrap_or(Agent::Claude), session.to_owned()));
                if let Some((routine, due, tied, _)) = self.routine_tabs.get_mut(&tab)
                    && !*tied
                {
                    *tied = true;
                    crate::agents::routines_view::tie_session(routine.clone(), *due, session.to_owned(), cx);
                }
            }
            _ => {}
        }
        if self.sessions.get(&tab) != session_before.as_ref() {
            self.save_session(cx);
            self.remember_session_account(tab, cx);
        }
        match waiting::from_hook(call.event(), &call.input) {
            Some(Some(waiting)) => {
                let blocked = view.read(cx).state == AgentState::NeedsYou;
                if waiting::replaces(self.waits.get(&tab), &waiting, blocked) {
                    self.waits.insert(tab, waiting);
                }
            }
            Some(None) => {
                self.waits.remove(&tab);
            }
            None => {}
        }
        if let Some(path) = call.field("transcript_path").filter(|path| !path.is_empty()) {
            self.transcripts.insert(tab, PathBuf::from(path));
        }
        if call.event() == "Stop" {
            // A turn used some of the plan.
            crate::agents::usage::refresh(false, cx);
            self.refresh_spent(cx);
        }
        log_hook(&call);
        let state = match call.event() {
            "UserPromptSubmit" | "PostToolUse" => Some(AgentState::Working),
            // Antigravity's session before its first turn (Claude Code says so itself).
            "SessionStart" => Some(AgentState::Idle),
            "PermissionRequest" => Some(AgentState::NeedsYou),
            "Stop" => Some(AgentState::YourTurn),
            "StopFailure" => Some(AgentState::Error),
            "SessionEnd" => Some(AgentState::Shell),
            "Notification" if call.field("notification_type") == Some("idle_prompt") => Some(AgentState::YourTurn),
            _ => None,
        };
        if let Some(state) = state {
            view.update(cx, |view, cx| view.hook_state(state, cx));
        }
        self.hook_of_limit(tab, &call, cx);
        if call.event() == "CwdChanged"
            && let Some(cwd) = call.field("new_cwd").map(PathBuf::from)
        {
            view.update(cx, |view, _| view.cwd = cwd);
        }
        if call.event() == "UserPromptSubmit" && self.settings.rename_sessions_from_commands {
            let current = call.field("session_title");
            if let Some(name) = rename_for_prompt(
                call.field("prompt").unwrap_or_default(),
                current,
                self.session_names.get(&tab).map(String::as_str),
            ) {
                self.session_names.insert(tab, name.clone());
                return call.answer(&serde_json::json!({
                    "hookSpecificOutput": { "hookEventName": "UserPromptSubmit", "sessionTitle": name }
                }));
            }
        }
        call.done();
    }

    /// Starts a shell, in the focused terminal's folder or the project's, and places its tab.
    #[profiling::function]
    pub fn open_terminal(
        &mut self,
        placement: Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        // In the focused pane's folder when it's in the repo the sidebar shows, else at that repo's top.
        let pane_folder = self
            .layout
            .focused_tab()
            .and_then(|focused| self.terminals.get(&focused))
            .map(|view| view.read(cx).cwd.clone());
        let cwd = pane_folder.filter(|folder| folder.starts_with(&self.root)).unwrap_or_else(|| self.root.clone());
        let tab = self.spawn_terminal(&cwd, window, cx)?;
        match placement {
            Placement::New => self.layout.add_tab(tab, None),
            Placement::Right => self.layout.split_right(tab, None),
            Placement::Down => self.layout.split_down(tab, None),
        }
        self.after_layout_change(window, cx);
        Some(tab)
    }

    /// Starts a shell in `cwd` in a new tab that is not in the grid yet.
    pub(super) fn spawn_terminal(&mut self, cwd: &Path, window: &mut Window, cx: &mut Context<Self>) -> Option<TabId> {
        self.next_tab += 1;
        let tab = TabId(self.next_tab);
        let opening = self.opening_for.take();
        let mut env: Vec<(String, String)> = vec![
            ("TERM".into(), "xterm-256color".into()),
            ("COLORTERM".into(), "truecolor".into()),
            ("TERM_PROGRAM".into(), "Akyba".into()),
            // Programs don't know Akyba by name; this tells them it can open links they mark
            // (OSC 8), so Claude Code's links work even where the text wraps or hides the address.
            ("FORCE_HYPERLINK".into(), "1".into()),
            ("AKYBA_PANE_ID".into(), tab.0.to_string()),
            // The oldest way to tell programs whether the background is light or dark ("text;
            // background" as ANSI colours); they ask the terminal itself for anything newer.
            ("COLORFGBG".into(), if akyba_terminal::palette::is_dark() { "15;0" } else { "0;15" }.into()),
        ];
        // The checkout's own block of ports, the same in every terminal of it and across restarts.
        let checkout = git::toplevel(cwd).unwrap_or_else(|| cwd.to_owned());
        if let Some(port) = settings::data_dir().and_then(|dir| ports::block_for(&dir.join("ports.json"), &checkout)) {
            env.push(("AKYBA_PORT".into(), port.to_string()));
            // Its name before Akyba, for repositories that already read it.
            env.push(("SATURN_PORT".into(), port.to_string()));
            self.ports.insert(checkout, port);
        }
        // A pane opened for an agent on an added account has the account's folder in its shell's
        // environment, so the agent finds its login there without anything typed.
        if let Some((agent, account)) = opening {
            // An account removed since (an automation's, a restored pane's) starts on the default.
            let account =
                crate::agents::accounts::starts_on(agent, account.as_deref(), &mut self.next_account, &self.settings);
            if let (Some(folder), Some(variable)) = (
                crate::agents::accounts::folder(agent, &account, &self.settings),
                akyba_core::agents::accounts::variable(agent),
            ) {
                env.push((variable.into(), folder.display().to_string()));
            }
            self.pane_accounts.insert(tab, (agent, account));
        }
        // Claude sessions in this pane load the Akyba plugin and report to this window only.
        if let (Some(bridge), Some(plugin)) = (&self.bridge, plugin_dir()) {
            env.push(("AKYBA_SOCKET".into(), bridge.path().display().to_string()));
            let plugin = plugin.display().to_string();
            let dirs =
                std::env::var("CLAUDE_CODE_PLUGIN_DIRS").map_or(plugin.clone(), |dirs| format!("{dirs}:{plugin}"));
            env.push(("CLAUDE_CODE_PLUGIN_DIRS".into(), dirs));
        }
        // The plugin's simulator tools start Akyba's MCP server from here (plugin/bin/simulator).
        if let Some(mcp) = crate::machines::simulator::mcp_path() {
            env.push(("AKYBA_MCP".into(), mcp.display().to_string()));
        }
        let env: Vec<(&str, &str)> = env.iter().map(|(key, value)| (key.as_str(), value.as_str())).collect();
        let (terminal, output) = match TerminalView::spawn(cwd, &env) {
            Ok(started) => started,
            Err(error) => {
                eprintln!("akyba: could not start a shell in {}: {error:#}", cwd.display());
                return None;
            }
        };
        let view = cx.new(|cx| TerminalView::new(terminal, output, cwd, cx));
        cx.subscribe_in(&view, window, move |this, _view, event, window, cx| {
            this.terminal_event(tab, event, window, cx);
        })
        .detach();
        self.terminals.insert(tab, view);
        self.refresh_checkouts(cx);
        Some(tab)
    }

    /// Opens the grid as it was: each tab in its folder, with its name, and a Claude session's
    /// agent's session resumed where one was running. False when nothing was saved.
    #[profiling::function]
    pub fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(saved) = session::load(&self.project) else { return false };
        for project in &saved.projects {
            if project.is_dir() && !self.projects.contains(project) {
                self.projects.push(project.clone());
                let views = Self::root_views(project, window, cx);
                self.roots.insert(project.clone(), views);
            }
        }
        let home = self.project.clone();
        let tabs = self.restore_tabs(&saved.tabs, &home, window, cx);
        let mut restored = !tabs.is_empty();
        if restored {
            self.layout = Layout::from_shape(&saved.shape, &tabs);
        }
        // The groups made here, of the repos still here.
        for group in &saved.groups {
            if self.projects.contains(&group.repo) && !self.groups.iter().any(|known| known.key == group.key) {
                self.groups.push(Group { key: group.key.clone(), repo: group.repo.clone(), name: group.name.clone() });
            }
        }
        for page in &saved.pages {
            // A repo's grid, or one of its groups'.
            if !self.projects.contains(&page.project) && !self.groups.iter().any(|known| known.key == page.project) {
                continue;
            }
            let tabs = self.restore_tabs(&page.tabs, &page.project, window, cx);
            if !tabs.is_empty() {
                restored = true;
                self.pages.insert(page.project.clone(), Layout::from_shape(&page.shape, &tabs));
            }
        }
        if !restored {
            return false;
        }
        if let Some(shown) = saved
            .shown
            .filter(|shown| self.projects.contains(shown) || self.groups.iter().any(|known| known.key == *shown))
        {
            self.show_group(shown, window, cx);
        }
        self.after_layout_change(window, cx);
        true
    }

    /// Starts a grid's saved tabs again, each in its folder (or `fallback`, when that's gone).
    pub(super) fn restore_tabs(
        &mut self,
        saved: &[SavedTab],
        fallback: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<TabId> {
        let mut tabs = Vec::new();
        for saved_tab in saved {
            let cwd = if saved_tab.cwd.is_dir() { saved_tab.cwd.clone() } else { fallback.to_owned() };
            // A session to resume resumes on the account it ran on.
            let agent = saved_tab.agent.unwrap_or(Agent::Claude);
            if saved_tab.session.is_some() {
                let account =
                    saved_tab.account.clone().unwrap_or_else(|| akyba_core::agents::accounts::MAIN.to_owned());
                self.opening_for = Some((agent, Some(account)));
            }
            let Some(tab) = self.spawn_terminal(&cwd, window, cx) else { continue };
            if let Some(name) = &saved_tab.name {
                self.names.insert(tab, name.clone());
            }
            // The session stays the tab's until another starts there, so a tab not resumed this
            // time still offers it after the next start.
            if let Some(id) = saved_tab.session.clone() {
                self.sessions.insert(tab, (agent, id));
            }
            // The agent picks up where it was, as the person left it, with their own command.
            if let Some(command) = saved_tab.session.as_deref().and_then(|id| session::resume_command(agent, id)) {
                self.type_into(tab, &command, cx);
            }
            tabs.push(tab);
        }
        tabs
    }

    /// Remembers every repo's grid for the next start, and which one showed.
    pub(super) fn save_session(&self, cx: &gpui_kit::App) {
        let home = &self.projects[0];
        let empty = Layout::default();
        let home_grid = if self.page == *home { &self.layout } else { self.pages.get(home).unwrap_or(&empty) };
        // Every other group's grid, the other repos' Ungrouped included.
        let pages: Vec<SavedPage> = self
            .group_grids()
            .into_iter()
            .filter(|(group, grid)| group != home && !grid.is_empty())
            .map(|(group, grid)| SavedPage {
                shape: grid.shape(),
                tabs: self.saved_tabs(grid, &self.repo_of_group(&group), cx),
                project: group,
            })
            .collect();
        let groups: Vec<SavedGroup> = self
            .groups
            .iter()
            .map(|group| SavedGroup { key: group.key.clone(), repo: group.repo.clone(), name: group.name.clone() })
            .collect();
        let grid = (!home_grid.is_empty() || !pages.is_empty() || !groups.is_empty()).then(|| SavedGrid {
            projects: self.projects[1..].to_vec(),
            shape: home_grid.shape(),
            tabs: self.saved_tabs(home_grid, home, cx),
            pages,
            shown: (self.page != *home).then(|| self.page.clone()),
            groups,
        });
        session::save(home, grid);
    }

    pub(super) fn saved_tabs(&self, grid: &Layout, project: &Path, cx: &gpui_kit::App) -> Vec<SavedTab> {
        grid.tabs()
            .map(|tab| SavedTab {
                cwd: self.terminals.get(&tab).map_or_else(|| project.to_owned(), |view| view.read(cx).cwd.clone()),
                name: self.names.get(&tab).cloned(),
                session: self.sessions.get(&tab).map(|(_, id)| id.clone()),
                agent: self.sessions.get(&tab).map(|(agent, _)| *agent),
                account: self.accounts.get(&tab).cloned(),
            })
            .collect()
    }

    pub fn terminal(&self, tab: TabId) -> Option<&Entity<TerminalView>> {
        self.terminals.get(&tab)
    }

    /// Whether the keyboard is in `tab`'s terminal, in the window in front: the pane in front of a
    /// repo out of sight, or one left while you read a file, isn't looked at.
    #[profiling::function]
    pub(super) fn is_looking_at(&self, tab: TabId, window: &Window, cx: &gpui_kit::App) -> bool {
        (window.is_window_active() || crate::spike::in_front())
            && self.layout.focused_tab() == Some(tab)
            && (self.terminals.get(&tab).is_some_and(|view| view.focus_handle(cx).contains_focused(window, cx))
                || self.conversations.get(&tab).is_some_and(|view| view.read(cx).holds_focus(window, cx)))
    }

    pub(super) fn terminal_event(
        &mut self,
        tab: TabId,
        event: &TerminalViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TerminalViewEvent::Exited => self.forget(tab, window, cx),
            TerminalViewEvent::StateChanged => {
                // An automation's run: how its agent is doing, for Automations and its title-bar
                // button. Its notifications are the pane's own, below; this adds none.
                if let (Some((routine, due, ..)), Some(view)) = (self.routine_tabs.get(&tab), self.terminals.get(&tab))
                {
                    let (routine, due, state) = (routine.clone(), *due, view.read(cx).state);
                    crate::agents::routines_view::note_run(routine, due, state, cx);
                }
                if self.heard_of_limit(tab, cx) {
                    return cx.notify();
                }
                // A turn that ends in the pane you're looking at (Akyba in front, the pane focused)
                // is seen as it ends: grey at once. Seeing it says so again, as idle.
                if self.tab_state(tab, cx) == AgentState::YourTurn
                    && self.is_looking_at(tab, window, cx)
                    && let Some(view) = self.terminals.get(&tab)
                {
                    view.update(cx, akyba_terminal::view::TerminalView::look);
                    return;
                }
                let shown = self.terminals.get(&tab).map(|view| view.read(cx).state);
                let asks = shown.is_some_and(AgentState::asks_for_you);
                // Once per change: Claude repeats its report while it waits, and a notification
                // posted again pops back in, so banners would jump with every report.
                let fresh = shown.is_some_and(|state| self.called.entry(tab).or_default().heard(state));
                if fresh && !window.is_window_active() && shown.is_some_and(|state| self.settings.notifies(state)) {
                    self.notify_about(tab, cx);
                }
                // The sound chosen in Settings → General, when an agent starts waiting for you.
                if fresh
                    && self.tab_state(tab, cx) == AgentState::NeedsYou
                    && !self.is_looking_at(tab, window, cx)
                    && let Some(sound) = &self.settings.needs_you_sound
                {
                    crate::settings::view::play_sound(sound);
                }
                if asks && !self.is_looking_at(tab, window, cx) {
                    self.unseen.insert(tab);
                } else if !asks {
                    self.unseen.remove(&tab);
                }
                // A turn just ended: its files may now meet another worktree's.
                if asks {
                    self.refresh_overlaps(cx);
                }
                self.follow_turn(tab, cx);
                self.report_attention(window, cx);
                self.sort_soon(cx);
                cx.notify();
            }
            TerminalViewEvent::Bell => {
                if !self.is_looking_at(tab, window, cx) {
                    self.unseen.insert(tab);
                }
                self.report_attention(window, cx);
                cx.notify();
            }
            TerminalViewEvent::TitleChanged => {
                self.read_codex_title(tab, cx);
                cx.notify();
            }
            TerminalViewEvent::Notified(text) => {
                // Codex says what it waits for this way (with Akyba's profile).
                if self.agent_in(tab) == Some(Agent::Codex) {
                    self.waits.insert(tab, akyba_core::agents::waiting::from_codex_notification(text));
                    cx.notify();
                }
            }
            TerminalViewEvent::PromptShown => {
                self.limit_is_over(tab, cx);
                self.started.remove(&tab);
                self.program_checked.remove(&tab);
            }
            // Coming back to the window isn't looking at the pane in front (your eyes may go to
            // another one); typing or clicking in it is.
            TerminalViewEvent::Used => {
                self.saw_move(tab, cx);
                // A finished turn is seen now: it turns grey, as the ring goes.
                if let Some(view) = self.terminals.get(&tab) {
                    view.update(cx, akyba_terminal::view::TerminalView::look);
                }
                if self.unseen.remove(&tab) {
                    self.report_attention(window, cx);
                    cx.notify();
                }
                // A check that passed has been seen once you carry on in its pane.
                let runs = self.checkouts.get(&tab).and_then(|checkout| self.check_runs.get_mut(&checkout.root));
                for run in runs.into_iter().flatten() {
                    if run.shown && run.outcome.as_ref().is_some_and(checks::Outcome::passed) {
                        run.shown = false;
                        cx.notify();
                    }
                }
            }
            TerminalViewEvent::PullRequestLinked => self.refresh_checkouts(cx),
            // Only a linked Mac's terminal hands them over; `machines` sends them.
            TerminalViewEvent::Files(_) => {}
            TerminalViewEvent::CwdChanged => {
                if self.layout.focused_tab() == Some(tab) {
                    self.sync_root(window, cx);
                }
                self.refresh_workplaces(window, cx);
                self.refresh_checkouts(cx);
                self.save_session(cx);
            }
        }
    }

    /// Codex says what it's doing only in its title; a tab running it takes its state from there.
    /// A `codex` typed by hand is found by the tab's foreground program, looked up now and then.
    pub(super) fn read_codex_title(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.get(&tab).cloned() else { return };
        match self.agent_in(tab) {
            Some(Agent::Codex) => {
                if view.update(cx, TerminalView::codex_title_state) {
                    self.started.remove(&tab);
                    self.program_checked.remove(&tab);
                }
                // Working again (an approval answered, a new turn): it waits for nothing.
                if view.read(cx).state == AgentState::Working && self.waits.remove(&tab).is_some() {
                    cx.notify();
                }
                self.find_codex_session(tab, cx);
            }
            // Claude Code reports its state itself, Antigravity through its title command.
            Some(Agent::Claude | Agent::Antigravity) => {}
            None => {
                let recently = self.program_checked.get(&tab).is_some_and(|at| at.elapsed() < Duration::from_secs(3));
                let Some(pid) = view.read(cx).foreground_pid().filter(|_| !recently) else { return };
                self.program_checked.insert(tab, Instant::now());
                cx.spawn(async move |this, cx| {
                    let program = cx.background_spawn(async move { process_name(pid) }).await;
                    let _ = this.update(cx, |this, cx| {
                        if let Some(agent) = program.as_deref().and_then(Agent::of_program) {
                            this.started.insert(tab, agent);
                            // Typed by hand a moment ago, at most.
                            this.started_at.insert(tab, crate::git::worktrees_view::now() - 60);
                            this.read_codex_title(tab, cx);
                        }
                    });
                })
                .detach();
            }
        }
    }

    /// A Codex pane's session, before Codex has said it as a turn ends: the newest Codex session
    /// that began in the pane's folder since Codex started there. So a pane quit mid-turn still
    /// resumes. Looked for once, off the main thread.
    pub(super) fn find_codex_session(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.sessions.contains_key(&tab) {
            return;
        }
        let Some(since) = self.started_at.remove(&tab) else { return };
        // On an account with sessions of its own, they're in its folder.
        let account = self.accounts.get(&tab).cloned().unwrap_or_else(|| akyba_core::agents::accounts::MAIN.to_owned());
        let Some(home) = crate::agents::accounts::sessions_home(Agent::Codex, &account, &self.settings) else { return };
        let Some(folder) = self.terminals.get(&tab).map(|view| view.read(cx).cwd.clone()) else { return };
        cx.spawn(async move |this, cx| {
            // Codex writes the session's first line as it starts; give it a moment.
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let found = cx
                .background_spawn(async move { akyba_core::agents::codex_sessions::session_in(&home, &folder, since) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(id) = found
                    && !this.sessions.contains_key(&tab)
                {
                    if let Some(account) = this.accounts.get(&tab).cloned() {
                        crate::agents::accounts::remember_session(id.clone(), account, cx);
                    }
                    this.sessions.insert(tab, (Agent::Codex, id));
                    this.save_session(cx);
                }
            });
        })
        .detach();
    }

    /// A macOS notification about a tab that needs you or finished, while Akyba is in the background.
    pub(super) fn notify_about(&mut self, tab: TabId, cx: &Context<Self>) {
        let Some(view) = self.terminals.get(&tab) else { return };
        let (state, message) = {
            let view = view.read(cx);
            (view.state, view.message.clone())
        };
        let name = self.tab_name(tab, cx);
        let (title, fallback, sound) = match state {
            AgentState::NeedsYou => (format!("{name} needs you"), "Waiting for your answer", true),
            AgentState::Error => (format!("{name} stopped"), "The turn failed", true),
            _ => (format!("{name} is done"), "Your turn", false),
        };
        let body = message.filter(|message| !message.is_empty()).unwrap_or_else(|| fallback.to_owned());
        notify::post(&format!("tab-{}", tab.0), &title, &body, sound);
    }

    /// Tells the Dock and the menu bar how many agents wait for you. Called when states change,
    /// not only on redraw: macOS doesn't redraw a hidden window, which is when these matter.
    #[profiling::function]
    pub(super) fn report_attention(&mut self, window: &Window, cx: &gpui_kit::App) {
        // The Dock's number, unless Settings → General turned it off.
        let badge = if self.settings.dock_badge { self.unseen.len() } else { 0 };
        if badge != self.badge {
            self.badge = badge;
            dock::set_badge(self.badge);
        }
        // Agents at work: quitting asks first while there are any, and the Mac stays awake if asked.
        let working = self.terminals.values().filter(|view| view.read(cx).state == AgentState::Working).count();
        WORKING.with_borrow_mut(|working_in| working_in.insert(window.window_handle().window_id(), working));
        self.keep_awake(working > 0 && self.settings.keep_awake);
        let waiting = self.terminals.values().filter(|view| view.read(cx).state.asks_for_you()).count();
        if waiting != self.waiting {
            self.waiting = waiting;
            menu_bar::set_waiting(window.window_handle().window_id().as_u64(), waiting);
        }
    }

    /// Keeps the Mac from sleeping while `on` (an agent works, and Settings → General asks), with
    /// macOS's own `caffeinate`, which ends with Akyba too.
    pub(super) fn keep_awake(&mut self, on: bool) {
        if on == self.awake.is_some() {
            return;
        }
        if on {
            self.awake = std::process::Command::new("caffeinate")
                .args(["-i", "-w", &std::process::id().to_string()])
                .spawn()
                .ok();
        } else if let Some(mut awake) = self.awake.take() {
            let _ = awake.kill();
            let _ = awake.wait();
        }
    }

    /// Keeps an agent's steps (from its task list) and context (from its transcript) current.
    pub(super) fn forget(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        // What a phone sent to the pane goes with it.
        let pane = crate::phone::pane_id(window.window_handle(), tab);
        cx.background_spawn(async move { crate::phone::upload::remove_pane(&pane) }).detach();
        self.called.remove(&tab);
        self.forget_limit(tab);
        self.terminals.remove(&tab);
        self.accounts.remove(&tab);
        self.pane_accounts.remove(&tab);
        if self.sidebar_simulator.tab == Some(tab) {
            self.sidebar_simulator.tab = None;
            self.sidebar_simulator.view = None;
        }
        // A simulator Akyba made for the pane goes with it; one the person chose stays.
        if let Some((udid, _)) = self.simulators.remove(&tab)
            && self.made_simulators.remove(&udid)
        {
            cx.background_spawn(async move { crate::machines::simulator::delete_owned(&udid) }).detach();
        }
        self.unseen.remove(&tab);
        self.names.remove(&tab);
        self.checkouts.remove(&tab);
        self.workplaces.remove(&tab);
        // What the tab's agent was goes with it: a closed pane's session is no longer open in a
        // pane (Search sessions offers to resume it), and its waits, servers and links are over.
        self.sessions.remove(&tab);
        self.session_names.remove(&tab);
        self.started.remove(&tab);
        self.started_at.remove(&tab);
        self.program_checked.remove(&tab);
        if let Some((routine, due, _, fresh)) = self.routine_tabs.remove(&tab) {
            // A run whose pane closes while its agent works or waits is closed, not finished.
            crate::agents::routines_view::run_closed(routine, due, cx);
            if let Some((dir, base)) = fresh {
                crate::agents::routines_view::tidy(dir, base, cx);
            }
        }
        self.links.remove(&tab);
        self.pull_requests.remove(&tab);
        self.servers.remove(&tab);
        self.turns.remove(&tab);
        self.transcripts.remove(&tab);
        self.spent.remove(&tab);
        self.waits.remove(&tab);
        self.review_notes.remove(&tab);
        self.layout.remove_tab(tab);
        for grid in self.pages.values_mut() {
            grid.remove_tab(tab);
        }
        self.pages.retain(|_, grid| !grid.is_empty());
        self.report_attention(window, cx);
        self.after_layout_change(window, cx);
    }

    /// Closes a tab, asking first when something other than the shell runs in it. The tab goes
    /// when its shell reports the exit.
    pub(super) fn close_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.get(&tab).cloned() else { return };
        let running =
            view.read(cx).foreground_pid().and_then(process_name).filter(|name| !SHELLS.contains(&name.as_str()));
        let Some(program) = running else {
            view.update(cx, |view, _| view.kill());
            return;
        };
        self.confirm_close(tab, &program, window, cx);
    }

    /// Asks before closing a pane where something runs, with the iPhone's words: its ticket (the
    /// session's title reads oddly as a question), and that its agent stops but its worktree stays.
    pub(super) fn confirm_close(&self, tab: TabId, program: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.terminals.get(&tab).cloned() else { return };
        let title = match self.ticket_of(tab, cx) {
            Some(ticket) => format!("Close {}?", ticket.key()),
            None => "Close this pane?".to_owned(),
        };
        let who = if self.agent_in(tab).is_some() { "Its agent".to_owned() } else { program.to_owned() };
        // A worktree of its own stays; the repo's own checkout just keeps its files.
        let in_worktree = self.checkouts.get(&tab).is_some_and(|checkout| !self.projects.contains(&checkout.root));
        let cost = if in_worktree {
            format!("{who} stops. The worktree stays on this Mac.")
        } else {
            format!("{who} stops. Its files stay as they are.")
        };
        chrome::confirm(title, cost, "Close pane", move |_, cx| view.update(cx, |view, _| view.kill()), window, cx);
    }

    /// Asks before undoing an agent's last turn, saying which files go back. Redoing it asks
    /// nothing: it only puts back what the agent did.
    pub(super) fn confirm_undo(&self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(turn) = self.turns.get(&tab) else { return };
        let count = turn.files.len();
        let s = if count == 1 { "" } else { "s" };
        let shown = turn.files.iter().take(4).cloned().collect::<Vec<_>>().join(", ");
        let more = if count > 4 { format!(" and {} more", count - 4) } else { String::new() };
        let cost = format!(
            "{count} file{s} go back to how they were before it ({shown}{more}). The agent isn't told; tell it, so it doesn't count on them."
        );
        let workspace = cx.weak_entity();
        chrome::confirm(
            "Undo the last turn?",
            cost,
            "Undo",
            move |_, cx| {
                let _ = workspace.update(cx, |this, cx| this.undo_turn(tab, cx));
            },
            window,
            cx,
        );
    }

    /// For a spike: opens a confirmation on the focused pane (`close` or `undo`), as its button would.
    pub fn spike_confirm(&mut self, which: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.focused_tab() else { return };
        match which {
            "undo" => self.confirm_undo(tab, window, cx),
            _ => self.confirm_close(tab, "zsh", window, cx),
        }
    }

    /// A name typed by hand, else (when the setting is on) the session's or terminal's title,
    /// else the folder the terminal is in. Two panes would often read the same (two agents in one
    /// repo, before their sessions are named), and To send, a phone and notifications name panes
    /// by it: a later pane with a name an earlier one has is numbered, `acme-web 2`.
    pub(super) fn tab_name(&self, tab: TabId, cx: &gpui_kit::App) -> String {
        if let Some(name) = self.names.get(&tab) {
            return name.clone();
        }
        let name = self.automatic_name(tab, cx);
        let earlier = self
            .all_tabs()
            .into_iter()
            .filter(|other| other.0 < tab.0 && !self.names.contains_key(other))
            .filter(|other| self.automatic_name(*other, cx) == name)
            .count();
        if earlier == 0 { name } else { format!("{name} {}", earlier + 1) }
    }

    /// A pane's name when none was typed: see [`Self::tab_name`].
    fn automatic_name(&self, tab: TabId, cx: &gpui_kit::App) -> String {
        let Some(view) = self.terminals.get(&tab).map(|view| view.read(cx)) else { return "zsh".to_owned() };
        let codex = self.agent_in(tab) == Some(Agent::Codex);
        let title = self
            .settings
            .name_tabs_after_sessions
            .then(|| view.title.as_deref().and_then(|title| tab_title(title, codex)))
            .flatten();
        title.unwrap_or_else(|| {
            view.cwd.file_name().map_or_else(|| "zsh".to_owned(), |folder| folder.to_string_lossy().into_owned())
        })
    }

    /// Opens a pane in `repo` for a phone, at the repo's top, with `agent` started in it or a plain
    /// shell. Its tab goes into that repo's grid whether or not it's the one showing, so the
    /// person at the Mac isn't moved.
    pub fn new_pane_in(
        &mut self,
        repo: &Path,
        agent: Option<Agent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        if !self.projects.iter().any(|project| project == repo) {
            return None;
        }
        self.opening_for = agent.map(|agent| (agent, None));
        let tab = self.spawn_terminal(repo, window, cx)?;
        if repo == self.page {
            self.layout.add_tab(tab, None);
        } else {
            self.pages.entry(repo.to_owned()).or_default().add_tab(tab, None);
        }
        if let Some(agent) = agent {
            self.type_into(tab, &agent.start(None, settings::shell_quote), cx);
        }
        self.after_layout_change(window, cx);
        Some(tab)
    }

    pub fn tab_state(&self, tab: TabId, cx: &gpui_kit::App) -> AgentState {
        self.terminals.get(&tab).map_or(AgentState::Shell, |view| view.read(cx).state)
    }

    pub(super) fn start_rename(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.tab_name(tab, cx);
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        cx.subscribe_in(&input, window, move |this, input, event, window, cx| match event {
            InputEvent::PressEnter { .. } | InputEvent::Blur => {
                let name = input.read(cx).value().trim().to_owned();
                this.finish_rename(tab, Some(name), window, cx);
            }
            _ => {}
        })
        .detach();
        input.update(cx, |input, cx| input.focus(window, cx));
        self.renaming = Some((tab, input));
        cx.notify();
    }

    /// Saves (or with `None`, drops) a typed name; an empty name goes back to the terminal title.
    pub(super) fn finish_rename(
        &mut self,
        tab: TabId,
        name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.renaming.as_ref().is_none_or(|(renaming, _)| *renaming != tab) {
            return;
        }
        self.renaming = None;
        match name {
            Some(name) if !name.is_empty() => {
                self.names.insert(tab, name);
            }
            Some(_) => {
                self.names.remove(&tab);
            }
            None => {}
        }
        self.after_layout_change(window, cx);
    }

    #[profiling::function]
    pub(super) fn render_tab(&self, cell: &Cell, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let tab = cell.tabs[index];
        let cell_id = cell.id;
        let selected = tab == cell.active;
        let state = self.tab_state(tab, cx);
        let name = self.tab_name(tab, cx);
        // A tab hidden behind another that needs you rings orange, as its pane does, so the pane's
        // glow says which tab it's for. A fill hid the tab's own orange dot and read as a button.
        let calling = !selected && state == AgentState::NeedsYou && self.unseen.contains(&tab);
        let foreground = if selected { theme::color(color::INK) } else { theme::color(color::INK_MUTED) };
        let renaming = self.renaming.as_ref().filter(|(renaming, _)| *renaming == tab).map(|(_, input)| input.clone());

        // The pane's title: its state and its name as plain text, the whole name while there's
        // room. It's what a pane is dragged by, and a double click renames it.
        div()
            .id(("tab", tab.0))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(len(6.))
            .h(len(TAB_HEIGHT))
            .pl(len(space::SPACE_2))
            .when(calling, |tab| tab.shadow(theme::layers(&shadow::GLOW_NEEDS_YOU.get()[..1])))
            .text_color(foreground)
            .text_scale(text::LABEL)
            .font_weight(theme::weight(text::LABEL))
            // The square is where the first hint that an agent needs you points.
            .child(div().relative().child(status_dot(state)).when(selected && state == AgentState::NeedsYou, |mark| {
                mark.child(crate::shell::tour::target("needs-you"))
            }))
            .map(|tab_element| match renaming {
                Some(input) => tab_element.child(div().w(px(140.)).child(Input::new(&input).appearance(false))),
                None => tab_element.child(div().min_w_0().truncate().child(name.clone())),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.update_layout(window, cx, |layout| layout.activate_tab(tab));
                }),
            )
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, window, cx| this.close_tab(tab, window, cx)))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    this.start_rename(tab, window, cx);
                }
            }))
            .on_drag(DraggedTab { tab, name }, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .drag_over::<DraggedTab>(|style, _, _, _| style.border_l_2().border_color(theme::color(color::BLUE)))
            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                this.drop_tab(dragged.tab, cell_id, window, cx);
            }))
            .into_any_element()
    }

    /// Undo (or redo) the last turn of the pane's agent, once it changed files.
    pub(super) fn render_turn(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = cell.active;
        let turn = self.turns.get(&tab).filter(|turn| turn.after.is_some() && !turn.files.is_empty())?;
        let count = turn.files.len();
        let files = turn.files.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        let more = if count > 6 { format!(" and {} more", count - 6) } else { String::new() };
        let (icon, tip) = if turn.undone {
            ("redo-2", format!("Redo the agent's last turn: {files}{more} as it left them."))
        } else {
            (
                "undo-2",
                format!(
                    "Undo the agent's last turn: {files}{more} back as they were before it, however they were changed. Tell the agent, so it doesn't count on them."
                ),
            )
        };
        let said = turn.said.clone();
        Some(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(len(space::SPACE_1))
                .children(said.map(|said| {
                    match said {
                        Ok(said) => div()
                            .max_w(px(260.))
                            .truncate()
                            .text_scale(text::META)
                            .text_color(theme::color(color::INK_MUTED))
                            .child(said)
                            .into_any_element(),
                        Err(problem) => div()
                            .id(("undo-problem", cell.id.key()))
                            .max_w(px(320.))
                            .tooltip(chrome::tip_saying(problem.clone()))
                            .child(chrome::problem_line(problem).text_scale(text::META))
                            .into_any_element(),
                    }
                }))
                .child(
                    chrome::icon_button(("undo-turn", cell.id.key()), icon, true)
                        .when(turn.busy, |button| button.opacity(0.4))
                        .tooltip(crate::chrome::tip_saying(tip))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            let undone = this.turns.get(&tab).is_some_and(|turn| turn.undone);
                            if undone { this.undo_turn(tab, cx) } else { this.confirm_undo(tab, window, cx) }
                        })),
                )
                .into_any_element(),
        )
    }

    /// The right of a pane's title: its ticket and pull request, then the pane's menu, which also
    /// opens new terminals and splits. In a narrow pane the chips are cut off, never the buttons:
    /// the menu is where the pane's other features are found.
    #[profiling::function]
    pub(super) fn render_pane_actions(
        &self,
        cell: &Cell,
        tour_pane: Option<CellId>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cell_id: CellId = cell.id;

        // The work's chips (its ticket, pull request, checks) show while an agent runs in the pane.
        // A pane reopened after a restart holds only a shell with `claude --resume` typed in it, and
        // you may start something else there instead.
        let working = self.tab_state(cell.active, cx) != AgentState::Shell;
        let chips = div().flex().flex_shrink(1.).min_w_0().overflow_hidden().items_center().gap(len(space::SPACE_1));
        let chips = if working { self.work_chips(chips, cell, cx) } else { chips };
        // Whatever runs in it: a phone can size a plain shell too, and an agent started later uses
        // the simulator chosen before.
        // Checks run in its checkout whatever runs in it, an agent or a shell.
        let chips = chips
            .children(self.render_check_chip(cell, cx))
            .children(self.render_simulator_chip(cell, cx))
            .children(self.render_phone_size(cell, cx));
        // The Simulator menu hangs from the ⋯ too, where Simulator is chosen.
        let pane_button = self.with_menu(
            OpenMenu::Pane(cell_id),
            chrome::icon_button(("pane-menu", cell_id.key()), "ellipsis", true)
                .when(self.open_menu == Some(OpenMenu::Pane(cell_id)), |button| {
                    button.bg(theme::fill_pressed())
                })
                .tooltip(chrome::tip(
                    "This pane: new terminals, splits and maximise, its app, checks, pull request and what its agent is told",
                ))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(OpenMenu::Pane(cell_id), cx))),
            cx,
        )
        .into_any_element();
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .child(
                div()
                    .relative()
                    .child(self.with_menu(OpenMenu::Simulator(cell_id), pane_button, cx))
                    // The tour's simulator stop points at the ⋯ of the pane it shows: an agent's, or
                    // the first pane's when none has one yet.
                    .when(
                        tour_pane.or_else(|| self.layout.rows.first()?.cells.first().map(|cell| cell.id))
                            == Some(cell_id),
                        |button| button.child(crate::shell::tour::target("pane-menu")),
                    ),
            )
            .child({
                let tab = cell.active;
                chrome::corner_button(("close-pane", cell_id.key()), "x", false)
                    .tooltip(chrome::tip_for("Close this terminal", CloseTab))
                    .on_click(cx.listener(move |this, _, window, cx| this.close_tab(tab, window, cx)))
            });
        div().flex().flex_shrink(1.).min_w_0().items_center().gap(len(space::SPACE_1)).child(chips).child(buttons)
    }

    /// The work's chips, as on the iPhone: its ticket on the left, then its last turn and the marks
    /// that need you (shared files), then the pull request, the preview and the
    /// review comments. Everything else about the work is in the pane's ⋯.
    pub(super) fn work_chips(&self, chips: gpui_kit::Div, cell: &Cell, cx: &mut Context<Self>) -> gpui_kit::Div {
        let cell_id = cell.id;
        let tab = cell.active;
        let ticket = self.ticket_of(tab, cx).map(|ticket| ticket_chip(cell_id, ticket));
        chips
            .children(ticket.map(|chip| div().flex_none().mr(len(space::SPACE_3)).child(chip)))
            .children(self.render_turn(cell, cx))
            .children(
                self.checkouts
                    .get(&tab)
                    .and_then(|checkout| self.overlaps.get(&checkout.root))
                    .map(|others| overlap_chip(cell_id, others)),
            )
            .children(self.pull_request_of(tab).map(|pr| {
                let which = OpenMenu::PullRequest(cell_id);
                let chip = pull_request_chip(cell_id, pr, self.open_menu == Some(which))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, _, _, cx| this.toggle_menu(which, cx)));
                self.with_menu(which, chip, cx)
            }))
            .children(self.pull_request_of(tab).and_then(|pr| fix_checks_button(cell_id, tab, pr, cx)))
            .children(self.pull_request_of(tab).and_then(|pr| preview_chip(cell_id, pr)))
            .children(self.render_review_notes(cell, cx))
            .children(self.render_review_chip(cell, cx))
    }
}
