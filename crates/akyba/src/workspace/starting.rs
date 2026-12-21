//! Starting agents: where a new one goes, its first prompt, and several attempts at once.

use super::*;

impl Workspace {
    /// Starts `agent` in a new pane with no task and no worktree, where new terminals open; with
    /// `None`, the pane is a plain terminal.
    pub fn start_here(&mut self, agent: Option<Agent>, window: &mut Window, cx: &mut Context<Self>) {
        if self.start_on_remote(None, agent, cx) {
            return;
        }
        self.group_for_work("", window, cx);
        self.opening_for = agent.map(|agent| (agent, None));
        if let Some(tab) = self.open_terminal(Placement::New, window, cx)
            && let Some(agent) = agent
        {
            self.type_into(tab, &agent.start(None, settings::shell_quote), cx);
        }
    }

    /// Starts `agent` on work named by hand in `repo`, for another Mac or a phone: the new pane
    /// goes on that repo's grid, whichever is showing.
    pub fn start_named_in(
        &mut self,
        repo: &Path,
        name: &str,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        self.start_work(repo, (name, name), Some(agent), true, window, cx)
    }

    /// Starts an agent (or only a shell) on work named by hand (`fix-login`), with no tracker:
    /// always in a worktree of its own, which is the point of naming it. On a linked Mac's repo,
    /// it starts there.
    pub fn start_named(&mut self, name: &str, agent: Option<Agent>, window: &mut Window, cx: &mut Context<Self>) {
        if self.start_on_remote(Some(name), agent, cx) {
            return;
        }
        self.group_for_work(name, window, cx);
        let repo = self.project.clone();
        self.start_work(&repo, (name, name), agent, true, window, cx);
    }

    /// Starts `agent` on a piece of work, `key` (a ticket's id or a name) with its `title`, in a new
    /// pane: in a worktree of its own when `make_worktree`, set up by the repo's recipe, running the
    /// project's command for that agent. With no agent, the pane is a shell there once set up.
    pub(super) fn start_work(
        &mut self,
        repo: &Path,
        (key, title): (&str, &str),
        agent: Option<Agent>,
        make_worktree: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let project = self.settings.project(repo);
        let mut problem = None;
        // A number-only key (GitHub's #12) names its branch with its title too.
        let work = git::ticket_work(key, title);
        let (cwd, made) = if make_worktree {
            match git::work_worktree(repo, &work) {
                Ok((dir, made)) => {
                    self.furnish_worktree(&dir, made);
                    (dir, made)
                }
                Err(why) => {
                    problem =
                        Some(format!("No worktree for {key}, so the agent works in the repository itself: {why}"));
                    (repo.to_owned(), false)
                }
            }
        } else {
            (repo.to_owned(), false)
        };
        self.opening_for = agent.map(|agent| (agent, None));
        let tab = self.spawn_terminal(&cwd, window, cx)?;
        // In the group showing, as the Tickets panel starts it; a phone's start in another repo goes
        // in that repo's Ungrouped.
        let layout =
            if repo == self.project { &mut self.layout } else { self.pages.entry(repo.to_owned()).or_default() };
        if layout.is_empty() {
            layout.add_tab(tab, None);
        } else {
            layout.split_right(tab, None);
        }
        if let Some(problem) = problem {
            self.note(tab, &problem, cx);
        }
        let Some(agent) = agent else {
            if made && let Some(setup) = self.setup_for(tab, &cwd, cx) {
                self.type_into(tab, &setup, cx);
            }
            self.after_layout_change(window, cx);
            return Some(tab);
        };
        let mut command = project.command_for(agent, key, title);
        if make_worktree && cwd != repo {
            let folders = self.also_in_worktrees(&work, tab, cx);
            command = multi_repo::with_folders(&command, &folders, settings::shell_quote);
        }
        // A worktree made just now has the code and nothing else: the recipe's setup runs first,
        // and the agent starts only once it has worked.
        if made && let Some(setup) = self.setup_for(tab, &cwd, cx) {
            command = format!("{setup} && {command}");
        }
        self.type_into(tab, &command, cx);
        self.after_layout_change(window, cx);
        Some(tab)
    }

    /// The pane an automation's run (by its id and time) is still open in.
    pub fn pane_of_run(&self, routine: &str, due: i64) -> Option<TabId> {
        self.routine_tabs.iter().find(|(_, run)| run.0 == routine && run.1 == due).map(|(tab, _)| *tab)
    }

    /// Starts a routine for its time `due`: a pane in its folder, named after it, where its agent
    /// starts with its prompt. Its session is tied to the run once a hook tells it.
    pub fn start_routine(
        &mut self,
        routine: &Routine,
        due: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let there = routine.folder.is_dir();
        let folder = if there { routine.folder.clone() } else { self.project.clone() };
        // A fresh worktree for the run, when the automation asks for one, as a ticket gets.
        let mut problem = None;
        let fresh = (there && routine.fresh_worktree)
            .then(|| {
                let base = git::head(&folder)?;
                match git::work_worktree(&folder, &akyba_core::agents::routines::fresh_work(&routine.name, due)) {
                    Ok((dir, made)) => {
                        self.furnish_worktree(&dir, made);
                        Some((dir, made, base))
                    }
                    Err(why) => {
                        problem = Some(format!("No fresh worktree, so it runs in the repository itself: {why}"));
                        None
                    }
                }
            })
            .flatten();
        let cwd = fresh.as_ref().map_or_else(|| folder.clone(), |(dir, _, _)| dir.clone());
        self.opening_for = Some(crate::agents::accounts::for_automation(routine, &self.settings));
        let tab = self.spawn_terminal(&cwd, window, cx)?;
        self.place_new(tab);
        self.names.insert(tab, routine.name.clone());
        if let Some(problem) = problem {
            self.note(tab, &problem, cx);
        }
        if there {
            let mut fresh_at = None;
            let mut command =
                routine.agent.start_on(routine.model.as_deref(), Some(&routine.prompt), settings::shell_quote);
            if let Some((dir, made, base)) = fresh {
                // A worktree made just now is set up first, as a ticket's is.
                if made && let Some(setup) = self.setup_for(tab, &dir, cx) {
                    command = format!("{setup} && {command}");
                }
                crate::agents::routines_view::ran_in(routine.id.clone(), due, dir.clone(), cx);
                fresh_at = Some((dir, base));
            }
            self.routine_tabs.insert(tab, (routine.id.clone(), due, false, fresh_at));
            self.type_into(tab, &command, cx);
            notify::post(&routine.id, &routine.name, "The automation started.", false);
        } else {
            let gone = routine.folder.display();
            self.note(tab, &format!("{} didn't start: {gone} isn't there any more.", routine.name), cx);
        }
        self.after_layout_change(window, cx);
        Some(tab)
    }

    /// Resumes an agent's session in a new pane in the folder it ran in.
    pub fn resume_session(
        &mut self,
        folder: &Path,
        agent: Agent,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A session Akyba didn't see start on an added account ran on the main one.
        let account = crate::agents::accounts::account_of_session(id)
            .unwrap_or_else(|| akyba_core::agents::accounts::MAIN.to_owned());
        self.resume_session_on(folder, agent, id, Some(account), window, cx);
    }

    /// Resumes a session as [`Self::resume_session`] does, on `account` when it's known (Search
    /// sessions found it in that account's folder), else the agent's default.
    pub fn resume_session_on(
        &mut self,
        folder: &Path,
        agent: Agent,
        id: &str,
        account: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(command) = crate::shell::session::resume_command(agent, id) else { return };
        // Resumed on this Mac: its repo shows, not the linked Mac's over it.
        self.leave_remote(cx);
        self.opening_for = Some((agent, account));
        let Some(tab) = self.spawn_terminal(folder, window, cx) else { return };
        self.place_new(tab);
        self.type_into(tab, &command, cx);
        self.after_layout_change(window, cx);
    }

    /// Best of N: makes a worktree for each of `count` attempts at `task` (off the main thread),
    /// then opens a pane in each that sets it up and starts Claude with the task.
    pub fn start_attempts(&mut self, task: String, agents: Vec<Agent>, window: &mut Window, cx: &mut Context<Self>) {
        // On a linked Mac's repo, they start there, each in a worktree there.
        if let Some((key, repo)) = self.remote.clone() {
            let agents =
                agents.into_iter().map(|agent| akyba_core::phone::protocol::agent_name(agent).to_owned()).collect();
            crate::machines::tell(
                key,
                &akyba_core::phone::protocol::FromPhone::StartAttempts { repo, task, agents },
                cx,
            );
            return;
        }
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        Self::start_attempts_in(repo, task, agents, window, cx);
    }

    /// Best of N in `repo` (its main checkout), whichever repo shows: a phone's or a linked Mac's.
    pub fn start_attempts_in(
        repo: PathBuf,
        task: String,
        agents: Vec<Agent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let names = best_of::work_names(&task, agents.len());
        let placed = repo.clone();
        cx.spawn_in(window, async move |this, cx| {
            let made = cx
                .background_spawn(async move {
                    names.iter().map(|name| git::work_worktree(&repo, name)).collect::<Vec<_>>()
                })
                .await;
            let _ =
                this.update_in(cx, |this, window, cx| this.open_attempts(&placed, &task, &agents, made, window, cx));
        })
        .detach();
    }

    pub(super) fn open_attempts(
        &mut self,
        repo: &Path,
        task: &str,
        agents: &[Agent],
        made: Vec<Result<(PathBuf, bool), String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (number, attempt) in made.into_iter().enumerate() {
            let (dir, fresh, problem) = match attempt {
                Ok((dir, fresh)) => (dir, fresh, None),
                Err(why) => (self.project.clone(), false, Some(why)),
            };
            if problem.is_some() {
                // Without its own worktree an attempt would trample the others' work.
                if let Some(tab) = self.spawn_terminal(&dir, window, cx) {
                    self.place_new_in(repo, tab);
                    let why = problem.unwrap_or_default();
                    self.note(tab, &format!("Attempt {} has no worktree, so it didn't start: {why}", number + 1), cx);
                }
                continue;
            }
            self.furnish_worktree(&dir, fresh);
            let agent = agents.get(number).copied().unwrap_or(Agent::Claude);
            self.opening_for = Some((agent, None));
            let Some(tab) = self.spawn_terminal(&dir, window, cx) else { continue };
            self.place_new_in(repo, tab);
            let mut command = agent.start(Some(task), settings::shell_quote);
            if fresh && let Some(setup) = self.setup_for(tab, &dir, cx) {
                command = format!("{setup} && {command}");
            }
            self.type_into(tab, &command, cx);
        }
        self.after_layout_change(window, cx);
    }

    /// Puts a new pane into `repo`'s grid: the one showing, to the right of the focused pane, when
    /// it's that repo's (or a checkout of it); else that repo's Ungrouped.
    pub(super) fn place_new_in(&mut self, repo: &Path, tab: TabId) {
        let showing = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        if repo == self.project || repo == showing {
            self.place_new(tab);
            return;
        }
        let layout = self.pages.entry(repo.to_owned()).or_default();
        if layout.is_empty() {
            layout.add_tab(tab, None);
        } else {
            layout.split_right(tab, None);
        }
    }

    /// Puts a new pane into the grid, to the right of the focused one.
    pub(super) fn place_new(&mut self, tab: TabId) {
        if self.layout.is_empty() {
            self.layout.add_tab(tab, None);
        } else {
            self.layout.split_right(tab, None);
        }
    }

    /// Where each attempt's agent is: its pane (the first working in its folder) and that pane's state.
    /// The prompts typed in a tab's agent session, in order: from Claude Code's transcript, or
    /// Codex's rollout.
    pub(super) fn typed_prompts(&self, tab: TabId) -> Vec<String> {
        match self.sessions.get(&tab) {
            Some((Agent::Codex, id)) => Agent::Codex
                .home()
                .map(|home| akyba_core::agents::codex_sessions::typed_prompts(&home, id))
                .unwrap_or_default(),
            _ => self
                .transcripts
                .get(&tab)
                .and_then(|path| std::fs::File::open(path).ok())
                .map(|file| {
                    akyba_core::agents::prompts::typed_prompts(
                        std::io::BufRead::lines(std::io::BufReader::new(file)).map_while(Result::ok),
                    )
                    .into_iter()
                    .map(|asked| asked.prompt)
                    .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The agent a tab runs, as its session's hooks say, else as Akyba started it.
    pub fn agent_in(&self, tab: TabId) -> Option<Agent> {
        self.sessions.get(&tab).map(|(agent, _)| *agent).or_else(|| self.started.get(&tab).copied())
    }

    pub fn attempt_panes(&self, folders: &[PathBuf], cx: &gpui_kit::App) -> Vec<Option<(TabId, AgentState)>> {
        folders
            .iter()
            .map(|folder| {
                let folder = folder.canonicalize().unwrap_or_else(|_| folder.clone());
                self.all_tabs().into_iter().find_map(|tab| {
                    let view = self.terminals.get(&tab)?.read(cx);
                    let cwd = view.cwd.canonicalize().unwrap_or_else(|_| view.cwd.clone());
                    cwd.starts_with(&folder).then_some((tab, view.state))
                })
            })
            .collect()
    }

    /// Keeps one attempt: closes the panes working in the others and archives their worktrees, so
    /// any of them can still be restored from Worktrees.
    pub fn keep_attempt(&mut self, others: Vec<Worktree>, cx: &mut Context<Self>) {
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        self.keep_attempt_in(repo, others, cx);
    }

    /// Keeps an attempt in `repo`: its group's `others` stop and are archived.
    pub fn keep_attempt_in(&mut self, repo: PathBuf, others: Vec<Worktree>, cx: &mut Context<Self>) {
        let folders: Vec<PathBuf> = others.iter().map(|worktree| worktree.path.clone()).collect();
        for (tab, _) in self.attempt_panes(&folders, cx).into_iter().flatten() {
            if let Some(view) = self.terminals.get(&tab) {
                view.update(cx, |view, _| view.kill());
            }
        }
        cx.background_spawn(async move {
            for worktree in &others {
                let _ = crate::git::worktrees_view::archive_now(&repo, worktree);
            }
        })
        .detach();
    }

    /// Gives `message` to the agent working in `checkout`: the focused pane when its agent works there,
    /// else another pane whose does. Only a pane running an agent: pasted into a shell, the message
    /// (and any code quoted in it) would run as commands. With none, a new pane starts Claude with the
    /// message as its first. The pane comes to the front, so you see it land.
    pub fn send_to_agent(&mut self, checkout: &Path, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        let checkout = checkout.canonicalize().unwrap_or_else(|_| checkout.to_owned());
        // In the pane's own folder, or in the worktree its agent went to.
        let works_there = |tab: TabId, view: &Entity<TerminalView>, cx: &gpui_kit::App| {
            let cwd = view.read(cx).cwd.canonicalize().unwrap_or_else(|_| view.read(cx).cwd.clone());
            cwd.starts_with(&checkout) || self.workplace(tab, cx).is_some_and(|place| place.checkout == checkout)
        };
        let runs_an_agent = |view: &Entity<TerminalView>, cx: &gpui_kit::App| {
            view.read(cx).foreground_pid().and_then(process_name).is_some_and(|name| AGENTS.contains(&name.as_str()))
        };
        let agents: Vec<TabId> = self
            .all_tabs()
            .into_iter()
            .filter(|tab| {
                self.terminals.get(tab).is_some_and(|view| works_there(*tab, view, cx) && runs_an_agent(view, cx))
            })
            .collect();
        let target = self.layout.focused_tab().filter(|tab| agents.contains(tab)).or_else(|| agents.first().copied());
        if let Some(tab) = target {
            if let Some(view) = self.terminals.get(&tab) {
                view.update(cx, |view, _| {
                    view.paste(message);
                    view.write(b"\r".to_vec());
                });
            }
            self.go_to_tab(tab, window, cx);
        } else {
            let agent = crate::agents::agent_choice::current(cx);
            self.opening_for = Some((agent, None));
            let Some(tab) = self.spawn_terminal(&checkout, window, cx) else { return };
            if self.layout.is_empty() {
                self.layout.add_tab(tab, None);
            } else {
                self.layout.split_right(tab, None);
            }
            self.type_into(tab, &agent.start(Some(message), settings::shell_quote), cx);
            self.after_layout_change(window, cx);
        }
    }

    /// The recipe's setup for `checkout`, saying in `tab` when it was guessed or the recipe is wrong.
    pub(super) fn setup_for(&self, tab: TabId, checkout: &Path, cx: &mut Context<Self>) -> Option<String> {
        match recipe::for_checkout(checkout) {
            Ok((recipe, source)) => {
                let setup = recipe.setup_command()?;
                if source == Source::Guessed {
                    self.note(tab, &guessed(), cx);
                }
                Some(setup)
            }
            Err(problem) => {
                self.note(tab, &format!("The worktree recipe wasn't run: {problem}"), cx);
                None
            }
        }
    }

    /// Opens a pane in a worktree just restored from the archive: its shared files back in place, and
    /// its setup run, since what git ignores (`node_modules`) wasn't kept.
    pub fn open_restored(&mut self, checkout: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.share_env_files {
            shared_env::share(checkout);
            self.env_shared.insert(checkout.to_owned());
        }
        worktree_include::copy_into(checkout);
        let Some(tab) = self.spawn_terminal(checkout, window, cx) else { return };
        if self.layout.is_empty() {
            self.layout.add_tab(tab, None);
        } else {
            self.layout.split_right(tab, None);
        }
        if let Some(setup) = self.setup_for(tab, checkout, cx) {
            self.type_into(tab, &setup, cx);
        }
        self.after_layout_change(window, cx);
    }

    /// A new file or folder in the sidebar's tree, beside what's selected there.
    /// Undoes (`redo`: redoes) the last change made from the tree of the repository that shows.
    pub(super) fn undo_file_change(&mut self, redo: bool, cx: &mut Context<Self>) {
        if let Some(views) = self.roots.get(&self.root) {
            views.files.update(cx, |files, cx| files.undo_or_redo(redo, cx));
        }
    }

    pub(super) fn ask_new(&mut self, is_dir: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(linked) = &self.linked {
            linked.files.clone().update(cx, |files, cx| files.ask_new(None, is_dir, window, cx));
            return;
        }
        if let Some(views) = self.roots.get(&self.root) {
            views.files.update(cx, |files, cx| files.ask_new(None, is_dir, window, cx));
        }
    }
}
