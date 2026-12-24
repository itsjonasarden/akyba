//! Worktrees and what they share: setting one up, its servers, links and overlaps with others.

use super::*;

impl Workspace {
    /// The window's other repos, for work started in them too (`AKYBA_ALSO_IN`).
    pub fn other_repos(&self) -> Vec<PathBuf> {
        self.projects.iter().filter(|repo| **repo != self.project).cloned().collect()
    }

    pub fn clear_also_in(&mut self, cx: &mut Context<Self>) {
        self.also_in.clear();
        cx.notify();
    }

    pub fn toggle_also_in(&mut self, repo: &Path, cx: &mut Context<Self>) {
        if let Some(index) = self.also_in.iter().position(|picked| picked == repo) {
            self.also_in.remove(index);
        } else {
            self.also_in.push(repo.to_owned());
        }
        cx.notify();
    }

    /// Makes the work's worktree in each repo picked in "Also in", for the agent in `tab` to reach,
    /// and says in the pane what it reaches. The pick is used up.
    pub(super) fn also_in_worktrees(&mut self, key: &str, tab: TabId, cx: &mut Context<Self>) -> Vec<PathBuf> {
        let repos: Vec<PathBuf> =
            std::mem::take(&mut self.also_in).into_iter().filter(|repo| self.projects.contains(repo)).collect();
        let mut folders = Vec::new();
        for repo in repos {
            match git::work_worktree(&repo, key) {
                Ok((dir, made)) => {
                    self.furnish_worktree(&dir, made);
                    folders.push(dir);
                }
                Err(why) => {
                    let name = repo.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    self.note(tab, &format!("No worktree for {key} in {name}: {why}"), cx);
                }
            }
        }
        if !folders.is_empty() {
            let names: Vec<String> = folders.iter().map(|dir| dir.display().to_string()).collect();
            self.note(tab, &format!("The agent also works in {}.", names.join(", ")), cx);
        }
        folders
    }

    /// Finds, for each pane in a worktree, the same work in the window's other repos, off the main
    /// thread.
    pub(super) fn refresh_links(&mut self, cx: &mut Context<Self>) {
        if self.projects.len() < 2 {
            if !self.links.is_empty() {
                self.links.clear();
                cx.notify();
            }
            return;
        }
        let repos = self.projects.clone();
        let checkouts: Vec<(TabId, PathBuf, String)> = self
            .checkouts
            .iter()
            .map(|(tab, checkout)| (*tab, checkout.root.clone(), checkout.branch.clone()))
            .collect();
        cx.spawn(async move |this, cx| {
            let links = cx
                .background_spawn(async move {
                    checkouts
                        .into_iter()
                        .filter(|(_, root, _)| git::main_worktree(root).is_some_and(|main| main != *root))
                        .filter_map(|(tab, root, branch)| {
                            let found: Vec<(PathBuf, String)> = multi_repo::linked(&branch, &repos, &root)
                                .into_iter()
                                .map(|dir| {
                                    let repo = git::main_worktree(&dir).unwrap_or_else(|| dir.clone());
                                    let name = repo.file_name().map(|name| name.to_string_lossy().into_owned());
                                    (dir, name.unwrap_or_default())
                                })
                                .collect();
                            (!found.is_empty()).then_some((tab, found))
                        })
                        .collect::<HashMap<_, _>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.links != links {
                    this.links = links;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Goes to a pane working in `folder`, or opens one there.
    pub(super) fn go_to_folder(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self.attempt_panes(&[folder.to_owned()], cx).into_iter().flatten().next();
        if let Some((tab, _)) = existing {
            self.go_to_tab(tab, window, cx);
            return;
        }
        if let Some(tab) = self.spawn_terminal(folder, window, cx) {
            self.place_new(tab);
            self.after_layout_change(window, cx);
        }
    }

    /// Brings into a worktree what git leaves out, before an agent starts there: the shared env
    /// files, and (once, when it was just made) what `.worktreeinclude` lists.
    pub(super) fn furnish_worktree(&mut self, dir: &Path, made: bool) {
        if self.settings.share_env_files {
            shared_env::share(dir);
            self.env_shared.insert(dir.to_owned());
        }
        // After the links just made, so it copies around them.
        if made {
            worktree_include::copy_into(dir);
        }
    }

    /// The repo or worktree the focused pane works in.
    pub(super) fn focused_checkout(&self, cx: &gpui_kit::App) -> PathBuf {
        let Some(tab) = self.focused_tab() else { return self.project.clone() };
        self.checkouts
            .get(&tab)
            .map(|checkout| checkout.root.clone())
            .or_else(|| self.workplace(tab, cx).map(|place| place.checkout.clone()))
            .unwrap_or_else(|| self.project.clone())
    }

    /// A new tab in the focused pane, at the top of `checkout`, named `name`.
    pub(super) fn recipe_tab(
        &mut self,
        checkout: &Path,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TabId> {
        let tab = self.spawn_terminal(checkout, window, cx)?;
        self.names.insert(tab, name.to_owned());
        self.layout.add_tab(tab, None);
        self.after_layout_change(window, cx);
        Some(tab)
    }

    /// Runs the recipe's setup in the focused pane's checkout, in a tab of its own. Safe to run again:
    /// for a worktree made some other way, or after the recipe changed.
    pub(super) fn set_up_worktree(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checkout = self.focused_checkout(cx);
        worktree_include::copy_into(&checkout);
        let Some(tab) = self.recipe_tab(&checkout, "Setup", window, cx) else { return };
        match recipe::for_checkout(&checkout) {
            Ok((recipe, source)) => match (recipe.setup_command(), source) {
                (Some(setup), source) => {
                    if source == Source::Guessed {
                        self.note(tab, &guessed(), cx);
                    }
                    self.type_into(tab, &setup, cx);
                }
                (None, Source::File) => self.note(tab, &format!("{} has no \"setup\" steps.", recipe::FILE), cx),
                (None, Source::Guessed) => self.note(tab, &no_recipe(), cx),
            },
            Err(problem) => self.note(tab, &problem, cx),
        }
    }

    /// Starts each of the recipe's `run` commands in a tab of its own, named after it.
    pub(super) fn start_app(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checkout = self.focused_checkout(cx);
        let note = match recipe::for_checkout(&checkout) {
            Ok((recipe, source)) if !recipe.run.is_empty() => {
                for (index, (name, command)) in recipe.run.into_iter().enumerate() {
                    let Some(tab) = self.recipe_tab(&checkout, &name, window, cx) else { continue };
                    if index == 0 && source == Source::Guessed {
                        self.note(tab, &guessed(), cx);
                    }
                    self.type_into(tab, &command, cx);
                }
                return;
            }
            Ok((_, Source::File)) => format!("{} has no \"run\" commands.", recipe::FILE),
            Ok((_, Source::Guessed)) => no_recipe(),
            Err(problem) => problem,
        };
        if let Some(tab) = self.recipe_tab(&checkout, "Start", window, cx) {
            self.note(tab, &note, cx);
        }
    }

    /// Lists the selected repo's worktrees, to see what's finished and remove it.
    pub(super) fn show_worktrees(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        let pane_folders = self.pane_folders(cx);
        crate::git::worktrees_view::open(cx.weak_entity(), repo, pane_folders, window, cx);
    }

    /// Opens Clean up worktrees for this repository: the finished ones, to remove together.
    pub fn clean_up_worktrees(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let repo = git::main_worktree(&self.project).unwrap_or_else(|| self.project.clone());
        let pane_folders = self.pane_folders(cx);
        crate::git::cleanup_view::open(cx.weak_entity(), repo, pane_folders, window, cx);
    }

    /// Writes the focused checkout's guessed recipe to `.akyba/worktree.json`, to adjust and commit,
    /// and opens it. A recipe that's already there just opens.
    pub(super) fn create_recipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let checkout = self.focused_checkout(cx);
        let path = checkout.join(recipe::FILE);
        if !path.exists() {
            let text = recipe::guess(&checkout).to_json();
            let written =
                path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&path, text));
            if let Err(error) = written {
                if let Some(tab) = self.recipe_tab(&checkout, "Recipe", window, cx) {
                    self.note(tab, &format!("Couldn't write {}: {error}", path.display()), cx);
                }
                return;
            }
        }
        self.open_file(&path, window, cx);
    }

    /// Reads the branch each tab is on and the pull request each tab works on, off the main thread.
    pub fn refresh_checkouts(&mut self, cx: &mut Context<Self>) {
        if self.checkout_refresh != Refresh::Idle {
            self.checkout_refresh = Refresh::RunningStale;
            return;
        }
        self.checkout_refresh = Refresh::Running;
        cx.spawn(async move |this, cx| {
            // Panes opened together (at start, a restored session) each ask as they open. The tabs
            // are read once the main thread is done opening them, so one pass covers them all
            // instead of a pass for the first and another for the rest.
            let Ok(tabs) = this.update(cx, |this, cx| {
                this.checkout_refresh = Refresh::Running;
                this.tab_sources(cx)
            }) else {
                return;
            };
            let (checkouts, pull_requests, notes) = cx
                .background_spawn(async move {
                    // Whether gh is signed in, asked once, so the Pull requests tab knows to show.
                    crate::git::github::ready();
                    let read = read_checkouts(tabs);
                    // Uploads from the phone went into the worktree once; they live in Akyba's
                    // cache now, so any left there go.
                    for checkout in read.0.values() {
                        crate::phone::upload::remove_old_folder(&checkout.root);
                    }
                    read
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let stale = this.checkout_refresh == Refresh::RunningStale;
                this.checkout_refresh = Refresh::Idle;
                this.checkouts = checkouts;
                this.read_review_lines(cx);
                this.share_env_files(cx);
                this.refresh_overlaps(cx);
                this.refresh_links(cx);
                // Made-up agents keep their made-up pull requests.
                if std::env::var_os("AKYBA_FAKE_AGENTS").is_none() {
                    this.pull_requests = pull_requests;
                    this.review_notes = notes;
                }
                cx.notify();
                if stale {
                    this.refresh_checkouts(cx);
                }
            });
        })
        .detach();
    }

    /// What each tab's branch and pull request are found from.
    fn tab_sources(&self, cx: &gpui_kit::App) -> Vec<TabSources> {
        self.terminals
            .iter()
            .map(|(tab, view)| {
                let view = view.read(cx);
                let names = [self.names.get(tab), self.session_names.get(tab), view.title.as_ref()];
                TabSources {
                    tab: *tab,
                    dir: self.work_folder(*tab, cx).unwrap_or_else(|| view.cwd.clone()),
                    link: view.pull_request_link.clone(),
                    ticket: names.into_iter().flatten().find_map(|name| pull_request::ticket_in(name)),
                    number: names.into_iter().flatten().find_map(|name| pull_request::number_in(name)),
                }
            })
            .collect()
    }

    /// Reads the servers each tab runs and the repos' Docker services, off the main thread.
    pub(super) fn refresh_servers(&mut self, cx: &mut Context<Self>) {
        if self.reading_servers {
            return;
        }
        self.reading_servers = true;
        let shells: Vec<(TabId, u32, Option<PathBuf>)> = self
            .terminals
            .iter()
            .filter_map(|(tab, view)| {
                let shell = view.read(cx).shell_pid()?;
                Some((*tab, shell, self.checkouts.get(tab).map(|checkout| checkout.root.clone())))
            })
            .collect();
        let projects = self.projects.clone();
        cx.spawn(async move |this, cx| {
            let (servers, services) = cx
                .background_spawn(async move {
                    let by_shell = servers::read(
                        &shells.iter().map(|(_, shell, root)| (*shell, root.clone())).collect::<Vec<_>>(),
                    );
                    let servers: HashMap<TabId, Vec<Server>> = shells
                        .iter()
                        .filter_map(|(tab, shell, _)| Some((*tab, by_shell.get(shell)?.clone())))
                        .collect();
                    // Only this window's repos' services, run from the repo or one of its worktrees.
                    let services: Vec<Service> = servers::docker_services()
                        .into_iter()
                        .filter(|service| {
                            projects.contains(&service.folder)
                                || git::main_worktree(&service.folder).is_some_and(|main| projects.contains(&main))
                        })
                        .collect();
                    (servers, services)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.reading_servers = false;
                if this.servers != servers || this.services != services {
                    this.servers = servers;
                    this.services = services;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Writes each pane's session's share of the 5-hour limit, estimated from its part of what all
    /// the panes' sessions used (or its tokens when the plan has no limits to share), for Akyba's
    /// status line to show under Claude's prompt. Off the main thread.
    pub(super) fn write_shares(&self, cx: &mut Context<Self>) {
        let Some(path) = crate::agents::status_line::shares_path() else { return };
        let all: u64 = self.spent.values().map(Tokens::counted).sum();
        let percent = crate::agents::usage::session_percent(cx);
        let shares: Vec<(String, String)> = self
            .spent
            .iter()
            .filter(|(_, tokens)| tokens.counted() > 0)
            .filter_map(|(tab, tokens)| {
                // Only Claude Code runs Akyba's status line.
                let session = self.sessions.get(tab).filter(|(agent, _)| *agent == Agent::Claude)?.1.clone();
                #[expect(clippy::cast_precision_loss, reason = "a share shown as a whole percentage")]
                let share = tokens.counted() as f64 / all.max(1) as f64;
                let label = match percent {
                    Some(percent) => format!("≈{:.0}%", (share * percent).max(1.)),
                    None => format!("{} tokens", session_usage::short(tokens.counted())),
                };
                Some((session, label))
            })
            .collect();
        let now = crate::git::worktrees_view::now();
        cx.background_spawn(async move {
            let _ = std::fs::write(path, akyba_core::grid::status_line::shares_file(&shares, now));
        })
        .detach();
    }

    /// Finds the panes' checkouts that change the same files as another of their repository's, off the
    /// main thread: after the branches are read, and when an agent finishes a turn.
    pub(super) fn refresh_overlaps(&mut self, cx: &mut Context<Self>) {
        if self.reading_overlaps {
            return;
        }
        let roots: std::collections::BTreeSet<PathBuf> =
            self.checkouts.values().map(|checkout| checkout.root.clone()).collect();
        if roots.len() < 2 {
            if !self.overlaps.is_empty() {
                self.overlaps.clear();
                cx.notify();
            }
            return;
        }
        self.reading_overlaps = true;
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    let changed = overlap::comparable(roots, git::main_worktree)
                        .into_iter()
                        .map(|root| (root.clone(), overlap::changed_files(&root)))
                        .collect();
                    overlap::overlaps(&changed, git::main_worktree)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.reading_overlaps = false;
                if this.overlaps != found {
                    this.overlaps = found;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The repos' Docker Compose services running with ports, for the bottom bar.
    pub fn services(&self) -> &[Service] {
        &self.services
    }

    /// Links the main checkout's env files into each worktree a tab is in, once a session, also
    /// worktrees an agent or a script made.
    pub(super) fn share_env_files(&mut self, cx: &mut Context<Self>) {
        if !self.settings.share_env_files {
            return;
        }
        let new: Vec<PathBuf> = self
            .checkouts
            .values()
            .map(|checkout| checkout.root.clone())
            .filter(|root| self.env_shared.insert(root.clone()))
            .collect();
        if !new.is_empty() {
            cx.background_spawn(async move {
                for root in new {
                    shared_env::share(&root);
                }
            })
            .detach();
        }
    }

    /// The focused pane's servers, else those of another pane in its checkout.
    pub(super) fn focused_servers(&self, cx: &gpui_kit::App) -> Vec<Server> {
        let checkout = self.focused_checkout(cx);
        let tab = self.layout.focused_tab();
        tab.and_then(|tab| self.servers.get(&tab).cloned())
            .filter(|servers| !servers.is_empty())
            .or_else(|| {
                self.servers
                    .iter()
                    .find(|(tab, servers)| {
                        !servers.is_empty() && self.checkouts.get(tab).is_some_and(|other| other.root == checkout)
                    })
                    .map(|(_, servers)| servers.clone())
            })
            .unwrap_or_default()
    }

    /// The focused pane's running app, in the editor panel's Preview tab.
    pub fn show_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let servers = self.focused_servers(cx);
        self.editor.update(cx, |editor, cx| editor.show_preview(servers, window, cx));
        self.show_editor();
        cx.notify();
    }
}
