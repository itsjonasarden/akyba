//! Where each pane's agent really works: its own checkout, or the worktree of the same repository its
//! session leads to (`akyba_core::agents::workplace`). The one answer the sidebar's Follow, the
//! pane's branch and pull request, Undo, Overlaps, Worktrees, Clean up and the phone go by.

use akyba_core::agents::workplace::{self, Place, Trail, Worktrees};

use super::*;

/// How often a working agent's session is looked at for where it works.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How long before a Codex session's file that wasn't there is looked for again: finding one walks
/// all of Codex's sessions.
const FIND_AGAIN_AFTER: Duration = Duration::from_secs(10);

/// What a pane's place was read from: another folder or session is read afresh.
#[derive(Clone, PartialEq, Eq)]
struct From {
    folder: PathBuf,
    session: Option<SessionFile>,
}

/// Where a pane's work is, as last read.
pub(super) struct Workplace {
    from: From,
    place: Place,
    /// Read since its agent last worked, so there's nothing to look for until it works again.
    settled: bool,
}

/// The panes' sessions as far as they're read, kept between looks. Away while a look uses them.
#[derive(Default)]
pub(super) struct Trails(HashMap<TabId, Followed>);

/// A pane's session being followed.
struct Followed {
    from: From,
    file: Option<PathBuf>,
    looked_for: Instant,
    trail: Trail,
}

/// A pane to look at.
struct Look {
    tab: TabId,
    from: From,
    /// Where Codex keeps the sessions of the account the pane runs on.
    codex_home: Option<PathBuf>,
    /// The place it had, when it was read from the same folder and session.
    before: Option<Place>,
    settled: bool,
}

impl Trails {
    /// Where a pane's work is now. Reads the session's new lines, and asks git only when they say
    /// something new or the checkout it had is gone. Blocks.
    fn look(&mut self, look: &Look, worktrees: &mut Worktrees) -> Place {
        let followed = look.from.session.as_ref().map(|session| {
            if self.0.get(&look.tab).is_none_or(|followed| followed.from != look.from) {
                let agent = match session {
                    SessionFile::Claude(_) => Agent::Claude,
                    SessionFile::Codex(_) => Agent::Codex,
                    SessionFile::Antigravity(_) => Agent::Antigravity,
                };
                let trail = Trail::new(agent, &look.from.folder);
                let file = find(session, look.codex_home.as_deref());
                self.0.insert(look.tab, Followed { from: look.from.clone(), file, looked_for: Instant::now(), trail });
            }
            let followed = self.0.get_mut(&look.tab).expect("inserted above when missing");
            if followed.file.is_none() && followed.looked_for.elapsed() > FIND_AGAIN_AFTER {
                followed.file = find(session, look.codex_home.as_deref());
                followed.looked_for = Instant::now();
            }
            let news = followed.file.clone().is_some_and(|file| followed.trail.read(&file));
            (news, &mut followed.trail)
        });
        let (news, trail) = followed.map_or((false, None), |(news, trail)| (news, Some(trail)));
        match &look.before {
            Some(before) if !news && before.repo.is_some() && before.checkout.is_dir() => before.clone(),
            _ => workplace::place_among(&look.from.folder, trail, worktrees),
        }
    }
}

/// The checkout a pane's branch and pull request are read from, for a work folder: its top folder,
/// or the folder itself outside a repository, as `read_checkouts` takes it.
fn read_from(folder: PathBuf) -> PathBuf {
    git::toplevel(&folder).unwrap_or(folder)
}

/// The file a session is in.
fn find(session: &SessionFile, codex_home: Option<&Path>) -> Option<PathBuf> {
    match session {
        SessionFile::Claude(path) | SessionFile::Antigravity(path) => Some(path.clone()),
        SessionFile::Codex(id) => akyba_core::agents::codex_sessions::rollout(codex_home?, id),
    }
}

impl Workspace {
    /// Looks at where the panes' agents work, once a second while they do.
    pub(super) fn follow_agents(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                if this.update_in(cx, Self::refresh_workplaces).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Reads where the panes work, off the main thread: those that moved, whose agent works, or
    /// whose work is away from their own folder (its worktree may be removed). The sidebar moves with
    /// the focused one when it follows.
    pub(super) fn refresh_workplaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // One look at a time: the next second's finds what this one missed.
        let Some(mut trails) = self.trails.take() else { return };
        let looks: Vec<Look> = self
            .terminals
            .iter()
            .filter_map(|(tab, view)| {
                let view = view.read(cx);
                // Back at the shell's prompt, the pane is where its shell is.
                let session = (view.state != AgentState::Shell).then(|| self.session_file(*tab)).flatten();
                let from = From { folder: view.cwd.clone(), session };
                let known = self.workplaces.get(tab).filter(|known| known.from == from);
                let settled = view.state != AgentState::Working;
                let away = |known: &Workplace| !from.folder.starts_with(&known.place.checkout);
                if known.is_some_and(|known| settled && known.settled && !away(known)) {
                    return None;
                }
                let account = self.accounts.get(tab).map_or(akyba_core::agents::accounts::MAIN, String::as_str);
                Some(Look {
                    tab: *tab,
                    codex_home: crate::agents::accounts::sessions_home(Agent::Codex, account, &self.settings),
                    before: known.map(|known| known.place.clone()),
                    from,
                    settled,
                })
            })
            .collect();
        trails.0.retain(|tab, _| self.terminals.contains_key(tab));
        if looks.is_empty() {
            self.trails = Some(trails);
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let (found, trails) = cx
                .background_spawn(async move {
                    // Panes of one repository share its list of worktrees.
                    let mut worktrees = Worktrees::default();
                    let found: Vec<(Look, Place)> = looks
                        .into_iter()
                        .map(|look| {
                            let place = trails.look(&look, &mut worktrees);
                            (look, place)
                        })
                        .collect();
                    (found, trails)
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.trails = Some(trails);
                let mut moved = false;
                // Branches and pull requests are read from the checkout of each pane's work folder,
                // which the first place found mostly leaves where it was (the pane's own checkout):
                // read them again only when that checkout moved.
                let mut checkout_moved = false;
                for (look, place) in found {
                    // Closed meanwhile.
                    if !this.terminals.contains_key(&look.tab) {
                        continue;
                    }
                    let before = this.workplaces.get(&look.tab).map(|before| &before.place.checkout);
                    moved |= before != Some(&place.checkout);
                    let folder = this.work_folder(look.tab, cx);
                    this.workplaces.insert(look.tab, Workplace { from: look.from, place, settled: look.settled });
                    let now = this.work_folder(look.tab, cx);
                    checkout_moved |= now != folder && now.map(read_from) != folder.map(read_from);
                }
                if moved {
                    this.sync_root(window, cx);
                }
                if checkout_moved {
                    this.refresh_checkouts(cx);
                }
            });
        })
        .detach();
    }

    /// Has every pane looked at once more, also idle ones: a folder may have become a repository.
    pub(super) fn look_again(&mut self) {
        for known in self.workplaces.values_mut() {
            known.settled = false;
        }
    }

    /// Where a pane works, when it's been read since its folder last changed.
    pub(super) fn workplace(&self, tab: TabId, cx: &gpui_kit::App) -> Option<&Place> {
        let folder = &self.terminals.get(&tab)?.read(cx).cwd;
        self.workplaces.get(&tab).filter(|known| known.from.folder == *folder).map(|known| &known.place)
    }

    /// The folder a pane's work is in: its own, or the worktree its agent went to.
    pub(super) fn work_folder(&self, tab: TabId, cx: &gpui_kit::App) -> Option<PathBuf> {
        let folder = self.terminals.get(&tab)?.read(cx).cwd.clone();
        match self.workplace(tab, cx) {
            Some(place) if !folder.starts_with(&place.checkout) => Some(place.checkout.clone()),
            _ => Some(folder),
        }
    }

    /// Every folder the panes work in: their own, where their agents went, and where the subagents
    /// of those at work are. A worktree with one of them in it stays.
    pub(super) fn pane_folders(&self, cx: &gpui_kit::App) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        for (tab, view) in &self.terminals {
            let view = view.read(cx);
            folders.push(view.cwd.clone());
            let Some(place) = self.workplace(*tab, cx) else { continue };
            folders.push(place.checkout.clone());
            if matches!(view.state, AgentState::Working | AgentState::NeedsYou) {
                folders.extend(place.helpers.iter().cloned());
            }
        }
        folders
    }

    /// The checkout the sidebar shows for a pane. One not read yet is taken to be in the repo or
    /// worktree known here that holds its folder, until the read says (a moment later).
    pub(super) fn checkout_shown(&self, tab: TabId, cx: &gpui_kit::App) -> PathBuf {
        if let Some(place) = self.workplace(tab, cx) {
            return place.checkout.clone();
        }
        let Some(view) = self.terminals.get(&tab) else { return self.project.clone() };
        let folder = &view.read(cx).cwd;
        self.projects
            .iter()
            .chain(self.roots.keys())
            .filter(|known| folder.starts_with(known))
            .max_by_key(|known| known.components().count())
            .unwrap_or(&self.project)
            .clone()
    }
}
