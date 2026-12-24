//! Linked Macs: their groups and panes shown here, and acting on them from this Mac.

use super::*;

impl Workspace {
    /// The linked Mac's repo showing, by the machine's key and the repo's id there.
    pub fn remote_repo(&self) -> Option<(u64, String)> {
        self.remote.clone()
    }

    /// Asks for a new group's name on the linked Mac (`suggested` filled in), makes it there, and
    /// once that Mac lists it, starts an agent on `pr` in it and shows it.
    pub fn start_pull_request_in_new_remote_group(
        pr: akyba_core::git::open_pull_requests::OpenPullRequest,
        agent: Agent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let suggested = format!("#{} {}", pr.number, pr.title);
        let weak = cx.weak_entity();
        crate::editor::files_view::ask_name(
            "New group",
            String::new(),
            suggested,
            "Create group",
            window,
            cx,
            move |typed, _, cx| {
                let name = akyba_core::grid::groups::name(&typed).ok_or("Give the group a name.")?;
                let pr = pr.clone();
                let _ = weak.update(cx, |this, cx| this.start_in_new_remote_group(pr, agent, name, cx));
                Ok(())
            },
        );
    }

    /// Makes the group `name` on the linked Mac showing and, once that Mac lists it (a new group by
    /// that name, within ten seconds), starts an agent on `pr` in it and shows it.
    pub fn start_in_new_remote_group(
        &mut self,
        pr: akyba_core::git::open_pull_requests::OpenPullRequest,
        agent: Agent,
        name: String,
        cx: &mut Context<Self>,
    ) {
        let Some((key, repo)) = self.remote.clone() else { return };
        let known: Vec<String> = Self::remote_groups(key, &repo, cx).into_iter().map(|(id, _)| id).collect();
        let new_group =
            akyba_core::phone::protocol::FromPhone::NewGroup { repo: repo.clone(), name: name.clone(), pane: None };
        crate::machines::tell(key, &new_group, cx);
        cx.spawn(async move |this, cx| {
            for _ in 0..40 {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let found = cx.update(|cx| {
                    Self::remote_groups(key, &repo, cx)
                        .into_iter()
                        .find(|(id, named)| *named == name && !known.contains(id))
                        .map(|(id, _)| id)
                });
                if let Some(group) = found {
                    let _ = this.update(cx, |this, cx| {
                        this.remote_group = Some(group);
                        this.start_pull_request_anywhere_now(&pr, agent, cx);
                        cx.notify();
                    });
                    return;
                }
            }
        })
        .detach();
    }

    /// A linked Mac's repo's groups, by id and name.
    pub(super) fn remote_groups(key: u64, repo: &str, cx: &gpui_kit::App) -> Vec<(String, String)> {
        crate::machines::get(key, cx)
            .and_then(|machine| machine.repos.iter().find(|known| known.id == repo))
            .map(|known| known.groups.iter().map(|group| (group.id.clone(), group.name.clone())).collect())
            .unwrap_or_default()
    }

    /// Shows a linked Mac's pane wherever it is: its repository's tab, its group, the keyboard.
    pub fn show_remote_pane(&mut self, key: u64, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        let repo = crate::machines::get(key, cx)
            .and_then(|machine| machine.panes.iter().find(|known| known.id == pane))
            .map(|known| known.repo.clone());
        let Some(repo) = repo else { return };
        self.select_remote(key, repo, window, cx);
        self.focus_remote_pane(pane, window, cx);
    }

    /// Shows one of the linked Mac's panes, in its group, with the keyboard.
    pub fn focus_remote_pane(&mut self, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, _)) = self.remote.clone() else { return };
        let group = crate::machines::get(key, cx)
            .and_then(|machine| machine.panes.iter().find(|known| known.id == pane))
            .map(|known| known.group.clone());
        if let Some(group) = group {
            self.remote_group = group;
        }
        self.focus_remote(key, pane, window, cx);
    }

    /// The linked Mac whose repo shows, by name: New agent starts there then.
    pub fn remote_machine_name(&self, cx: &gpui_kit::App) -> Option<String> {
        let (key, _) = self.remote.as_ref()?;
        crate::machines::get(*key, cx).map(|machine| machine.saved.name.clone())
    }

    /// Starts an agent on the linked Mac whose repo shows: on named work, or on its own.
    pub(super) fn start_on_remote(&self, name: Option<&str>, agent: Option<Agent>, cx: &mut Context<Self>) -> bool {
        let Some((key, repo)) = self.remote.clone() else { return false };
        let account = agent.and_then(|agent| self.remote_account(agent));
        let agent = agent.map(|agent| akyba_core::phone::protocol::agent_name(agent).to_owned());
        let message = match name {
            Some(name) => {
                akyba_core::phone::protocol::FromPhone::StartNamed { repo, name: name.to_owned(), agent, account }
            }
            None => akyba_core::phone::protocol::FromPhone::NewPane { repo, agent, group: None, account },
        };
        crate::machines::tell(key, &message, cx);
        true
    }

    /// The account on the linked Mac showing the next start of `agent` there is on: the one picked,
    /// else none, its default there.
    pub fn remote_account(&self, agent: Agent) -> Option<String> {
        self.remote_account.as_ref().filter(|(picked, _)| *picked == agent).map(|(_, account)| account.clone())
    }

    /// Picks the account on the linked Mac showing the next start of `agent` there is on.
    pub fn pick_remote_account(&mut self, pick: Option<(Agent, String)>, cx: &mut Context<Self>) {
        self.remote_account = pick;
        cx.notify();
    }

    /// Makes a conversation view for each of the showing linked Mac's panes whose agent runs, in
    /// conversation mode, and lets go of the rest (which stops following them).
    #[profiling::function]
    pub(super) fn sync_remote_conversations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let showing: Vec<(u64, String)> = match &self.remote {
            Some((key, repo)) if self.settings.pane_view == PaneView::Conversation => crate::machines::get(*key, cx)
                .map_or_else(Vec::new, |machine| {
                    machine
                        .panes
                        .iter()
                        .filter(|pane| pane.repo == *repo && pane.group == self.remote_group)
                        .filter(|pane| pane.agent.is_some() && pane.state() != AgentState::Shell)
                        .map(|pane| (*key, pane.id.clone()))
                        .collect()
                }),
            _ => Vec::new(),
        };
        self.remote_conversations.retain(|shown, _| showing.contains(shown));
        for (key, pane) in showing {
            if !self.remote_conversations.contains_key(&(key, pane.clone())) {
                let workspace = cx.weak_entity();
                let id = pane.clone();
                let view = cx.new(|cx| {
                    crate::agents::conversation_view::ConversationView::linked(key, id, workspace, window, cx)
                });
                self.remote_conversations.insert((key, pane), view);
            }
        }
    }

    /// Each linked Mac's repos after this Mac's, as a group of their own: a divider, the Mac's
    /// name under its mark, then its repos as tabs like these (Machines).
    pub(super) fn render_machine_tabs(&self, tabs: &mut RepoTabs, cx: &mut Context<Self>) {
        let Some(machines) = cx.try_global::<crate::machines::Machines>() else { return };
        let groups: Vec<(u64, String, Vec<RemoteTab>)> = machines
            .list
            .iter()
            .map(|machine| {
                let repos = machine
                    .repos
                    .iter()
                    .map(|repo| {
                        let states: Vec<AgentState> = machine
                            .panes
                            .iter()
                            .filter(|pane| pane.repo == repo.id)
                            .map(akyba_core::phone::remote::Pane::state)
                            .collect();
                        let waiting = [AgentState::NeedsYou, AgentState::YourTurn]
                            .into_iter()
                            .find(|state| states.contains(state));
                        RemoteTab { id: repo.id.clone(), name: repo.name.clone(), waiting, away: false }
                    })
                    .collect::<Vec<_>>();
                // The repo showing, while its Mac is away and lists nothing: kept, marked as away,
                // until that Mac is back or you leave it.
                let mut repos = repos;
                if let Some((_, id)) = self.remote.as_ref().filter(|(key, _)| *key == machine.key)
                    && !repos.iter().any(|repo| repo.id == *id)
                {
                    let name = id.trim_end_matches('/').rsplit('/').next().unwrap_or(id).to_owned();
                    repos.push(RemoteTab { id: id.clone(), name, waiting: None, away: true });
                }
                (machine.key, machine.saved.name.clone(), repos)
            })
            .collect();
        for (key, name, repos) in groups {
            if repos.is_empty() {
                continue;
            }
            // The Mac's name is a label, not a control: nothing happens on it, so no hover.
            tabs.add(20., false, div().flex_none().ml(len(space::SPACE_2)).child(chrome::track_separator()));
            tabs.add(
                akyba_core::grid::titlebar::tab_width(&name, true),
                false,
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(len(space::SPACE_1))
                    .h(len(titlebar_control()))
                    .pl(len(space::SPACE_2))
                    .pr(len(space::SPACE_1))
                    .text_scale(text::META)
                    .text_color(theme::color(color::INK_FAINT))
                    .child(chrome::icon("monitor", icon::XS, theme::color(color::INK_FAINT)))
                    .child(name.clone()),
            );
            for (index, RemoteTab { id, name: repo_name, waiting, away }) in repos.into_iter().enumerate() {
                let selected = self.remote.as_ref().is_some_and(|(machine, repo)| *machine == key && *repo == id);
                let tip = if away {
                    format!("{repo_name} on {name}, which is away")
                } else {
                    format!("{repo_name} on {name}")
                };
                tabs.add(
                    akyba_core::grid::titlebar::tab_width(&repo_name, waiting.is_some() || away),
                    selected,
                    chrome::tab(("machine-repo", key * 1000 + index as u64), selected)
                        .h(len(titlebar_control()))
                        .px(len(space::SPACE_3))
                        .text_color(theme::color(if away {
                            color::INK_FAINT
                        } else if selected {
                            color::INK
                        } else {
                            color::INK_MUTED
                        }))
                        .when_some(waiting, |item, state| item.child(status_dot(state)))
                        .when(away, |item| {
                            item.gap(len(space::SPACE_1)).child(chrome::icon(
                                "moon",
                                icon::XS,
                                theme::color(color::INK_FAINT),
                            ))
                        })
                        .child(repo_name)
                        .tooltip(crate::chrome::tip_saying(tip))
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.select_remote(key, id.clone(), window, cx)),
                        ),
                );
            }
        }
    }

    /// A linked Mac's repo where this Mac's grid would be: its panes in rows of up to three, each
    /// live, its header saying which Mac it runs on (Machines).
    pub(super) fn render_remote_grid(&self, key: u64, repo: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(machine) = crate::machines::get(key, cx) else {
            return remote_note("That Mac isn't linked any more.");
        };
        let name = machine.saved.name.clone();
        let mut panes: Vec<(akyba_core::phone::remote::Pane, Option<Entity<TerminalView>>)> = machine
            .panes
            .iter()
            .filter(|pane| pane.repo == repo && pane.group == self.remote_group)
            .map(|pane| (pane.clone(), machine.terminal(&pane.id)))
            .collect();
        // Under the pane in front, else the first.
        let mut words = self.linked_words.as_ref().map(|(words, _)| words.clone());
        if panes.is_empty() {
            if let Some(words) = words {
                return remote_note(&words);
            }
            return remote_note(&match &machine.standing {
                akyba_core::machines::Standing::Linked => format!("No terminals open in this group on {name}."),
                standing => crate::machines::standing_words(&name, standing),
            });
        }
        if let Some(alone) = &self.remote_maximized
            && panes.iter().any(|(pane, _)| pane.id == *alone)
        {
            panes.retain(|(pane, _)| pane.id == *alone);
        }
        let front = self.remote_keyboard.clone().or_else(|| self.remote_clicked(cx));
        let front = front.filter(|front| panes.iter().any(|(pane, _)| pane.id == *front));
        let front = front.unwrap_or_else(|| panes[0].0.id.clone());
        let gap = len(chrome::pane_gap());
        let mut grid = div().size_full().flex().flex_col().gap(gap);
        let mut panes = panes.into_iter().peekable();
        while panes.peek().is_some() {
            let mut cells = div().flex().flex_1().min_h_0().gap(gap);
            for (pane, terminal) in panes.by_ref().take(REMOTE_ACROSS) {
                let said = if pane.id == front { words.take() } else { None };
                cells = cells.child(self.render_remote_pane(key, &name, &pane, terminal, said, cx));
            }
            grid = grid.child(cells);
        }
        grid.into_any_element()
    }

    /// One of a linked Mac's panes: its state and name, the Mac's mark and name, its ⋯ and ×, then
    /// its terminal.
    pub(super) fn render_remote_pane(
        &self,
        key: u64,
        machine: &str,
        pane: &akyba_core::phone::remote::Pane,
        terminal: Option<Entity<TerminalView>>,
        words: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = pane.state();
        let keyboard = self.remote_keyboard.as_ref() == Some(&pane.id);
        let ring = match state {
            AgentState::NeedsYou | AgentState::Error => chrome::glow_color(shadow::GLOW_NEEDS_YOU),
            AgentState::YourTurn => chrome::glow_color(shadow::GLOW_YOUR_TURN),
            _ if keyboard => Some(chrome::keyboard_ring()),
            AgentState::Working => chrome::glow_color(shadow::GLOW_WORKING),
            _ => None,
        };
        // Its conversation, unless that Mac's Akyba sends none: then its terminal, as before.
        let conversation =
            self.remote_conversations.get(&(key, pane.id.clone())).filter(|view| !view.read(cx).unsupported()).cloned();
        let typed_in = terminal.clone().filter(|_| keyboard && conversation.is_none());
        let which = OpenMenu::RemotePane(remote_menu_id(&pane.id));
        let permission = pane.waiting.as_ref().is_some_and(|waiting| waiting.kind == "permission");
        let id = pane.id.clone();
        let (for_menu, for_close, for_click) = (pane.id.clone(), pane.id.clone(), pane.id.clone());
        let id_key = remote_menu_id(&id);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .h(len(TAB_HEIGHT))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(len(6.))
                    .pl(len(space::SPACE_2))
                    .text_scale(text::LABEL)
                    .font_weight(theme::weight(text::LABEL))
                    .text_color(theme::color(color::INK))
                    .child(status_dot(state))
                    .child(div().min_w_0().truncate().child(pane.name.clone()))
                    // The Mac it runs on, as a tag after its name, with the Mac's mark.
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(len(space::SPACE_1))
                            .child(chrome::icon("monitor", icon::XS, theme::color(color::INK_FAINT)))
                            .child(chrome::tag(machine.to_owned())),
                    ),
            )
            .child(
                self.with_menu(
                    which,
                    chrome::icon_button(("remote-pane-menu", id_key), "ellipsis", true)
                        .when(self.open_menu == Some(which), |button| button.bg(theme::fill_pressed()))
                        .tooltip(chrome::tip("This pane: answer its agent, maximise it, close it"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remote_pane = Some((for_menu.clone(), permission));
                            this.toggle_menu(which, cx);
                        })),
                    cx,
                ),
            )
            .child(
                chrome::corner_button(("remote-close-pane", id_key), "x", false)
                    .tooltip(chrome::tip("Close this terminal"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remote_pane = Some((for_close.clone(), permission));
                        this.close_remote(&for_close, window, cx);
                    })),
            );
        chrome::ringed_panel(ring)
            .flex_1()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.remote_pane = Some((for_click.clone(), permission));
                    cx.notify();
                }),
            )
            .child(header)
            .child(match conversation {
                // Conversation mode, from what that Mac sends: one inset from every wall.
                Some(conversation) => chrome::well().p(len(space::SPACE_3)).child(conversation),
                None => chrome::well()
                    .pt(len(space::SPACE_3))
                    .pl(len(space::SPACE_4))
                    .pr(len(space::SPACE_2))
                    .pb(len(space::SPACE_1))
                    .children(terminal),
            })
            .children(render_transfer(key, &pane.id, cx))
            .children(words.map(|words| {
                let put_away = cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.linked_words = None;
                    cx.notify();
                });
                strip("linked-words", div().child(words), "Dismiss", put_away)
            }))
            .child(crate::assistants::corner::watch_pane(keyboard, typed_in))
            .into_any_element()
    }

    /// A linked Mac's repo's header, as this Mac's: its name with the Mac's after it, faint, its
    /// branch, and its ⋯ with what applies there.
    pub(super) fn render_remote_header(&self, key: u64, repo: &str, cx: &mut Context<Self>) -> AnyElement {
        let machine = crate::machines::get(key, cx);
        let mac = machine.as_ref().map(|machine| machine.saved.name.clone()).unwrap_or_default();
        let name = machine
            .as_ref()
            .and_then(|machine| machine.repos.iter().find(|known| known.id == repo).map(|known| known.name.clone()))
            // That Mac is away: its folder's name.
            .unwrap_or_else(|| repo.rsplit('/').next().unwrap_or(repo).to_owned());
        let more = self.with_menu(
            OpenMenu::Repo,
            chrome::corner_button("repo-menu", "ellipsis", self.open_menu == Some(OpenMenu::Repo))
                .tooltip(chrome::tip("This repository: new files, terminals and groups"))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(OpenMenu::Repo, cx))),
            cx,
        );
        // Its branch below, as this Mac's; where it is on that Mac over the name.
        let branch = self.linked.as_ref().and_then(|linked| linked.branch.clone()).unwrap_or_default();
        let tip = format!("{repo} on {mac}");
        chrome::sidebar_header_tagged(&name, Some(&mac), &branch, Some(tip), div().flex().items_center().child(more))
            .into_any_element()
    }

    /// Asks for a new name for a linked Mac's group, and has that Mac rename it.
    pub(super) fn ask_rename_remote_group(
        key: u64,
        group: String,
        old: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::editor::files_view::ask_name(
            "Rename group",
            String::new(),
            old,
            "Rename",
            window,
            cx,
            move |typed, _, cx| {
                let name = akyba_core::grid::groups::name(&typed).ok_or("Give the group a name.")?;
                crate::machines::tell(
                    key,
                    &akyba_core::phone::protocol::FromPhone::RenameGroup { group: group.clone(), name },
                    cx,
                );
                Ok(())
            },
        );
    }

    /// A group's ⋯, the `index`th line of the list, over its marks under the pointer and while its
    /// menu is open: Rename and Delete, and on this Mac Sort panes by state (Ungrouped's has only that).
    pub(super) fn group_more(
        &self,
        index: usize,
        (hover, selected): (&gpui_kit::SharedString, bool),
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let which = OpenMenu::Group(index);
        let open = self.open_menu == Some(which);
        let button = chrome::icon_button(("group-menu", index), "ellipsis", true)
            .tooltip(chrome::tip(if index == 0 { "Sort panes by state" } else { "This group: rename, sort or delete" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(which, cx);
            }));
        chrome::group_row_end(hover.clone(), selected)
            .when(open, gpui_kit::Styled::visible)
            .child(self.with_menu(which, button, cx))
    }

    /// A line of the Groups list, the `index`th, taking groups dragged onto it: a group dragged
    /// there takes its place, a line showing on the side it goes. A group's own line can be dragged
    /// (Ungrouped's can't: it stays first); a group dropped on Ungrouped goes first after it.
    pub(super) fn draggable_group(
        &self,
        row: gpui_kit::Stateful<gpui_kit::Div>,
        index: usize,
        name: &str,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        if !self.groups_reorder(cx) {
            return row;
        }
        let row = row
            .drag_over::<DraggedGroup>(move |style, dragged, _, _| {
                // Ink, as the keyboard's ring: blue means an agent at work.
                let line = theme::color(color::INK);
                // Down the list it lands under this line; up the list, over it.
                if index == 0 || dragged.index < index {
                    style.border_b_2().border_color(line)
                } else if dragged.index > index {
                    style.border_t_2().border_color(line)
                } else {
                    style
                }
            })
            .on_drop(cx.listener(move |this, dragged: &DraggedGroup, _, cx| {
                let to = index.saturating_sub(1);
                if let Some(from) = dragged.index.checked_sub(1) {
                    this.move_listed_group_to(from, to, cx);
                }
            }));
        if index == 0 {
            return row;
        }
        let dragged = DraggedGroup { index, name: name.to_owned() };
        row.on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
    }

    /// A linked Mac's repo's groups, as this Mac's are drawn: Ungrouped and each group, the agents'
    /// states and how many panes; a click shows the group's panes. New, Rename and Delete change
    /// them there.
    pub(super) fn render_remote_groups(
        &self,
        key: u64,
        repo: &str,
        most: Option<Pixels>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(machine) = crate::machines::get(key, cx) else { return div().into_any_element() };
        let panes: Vec<akyba_core::phone::remote::Pane> =
            machine.panes.iter().filter(|pane| pane.repo == repo).cloned().collect();
        let known = machine.repos.iter().find(|known| known.id == repo).cloned();
        let mut groups: Vec<(Option<String>, String)> = vec![(None, "Ungrouped".to_owned())];
        groups.extend(
            known.into_iter().flat_map(|known| known.groups.into_iter()).map(|group| (Some(group.id), group.name)),
        );
        let mut rows = Vec::new();
        let groups: Vec<(Option<String>, String, Vec<AgentState>)> = groups
            .into_iter()
            .map(|(group, name)| {
                let states = panes
                    .iter()
                    .filter(|pane| pane.group == group)
                    .map(akyba_core::phone::remote::Pane::state)
                    .collect();
                (group, name, states)
            })
            .collect();
        let digits = akyba_core::agents::state::count_digits(groups.iter().map(|(_, _, states)| states.as_slice()));
        for (index, (group, name, states)) in groups.into_iter().enumerate() {
            let ungrouped = group.is_none();
            let selected = self.remote_group == group;
            let hover = gpui_kit::SharedString::from(format!("remote-group-{index}"));
            let open = self.open_menu == Some(OpenMenu::Group(index));
            let actions = group.as_ref().map(|_| self.group_more(index, (&hover, selected), cx));
            let picked = group.clone();
            let row = chrome::group_row(("remote-group", index), selected);
            rows.push(
                self.draggable_group(row, index, &name, cx)
                    // Its menu open, it stays lit as under the pointer.
                    .when(open && !selected, |row| row.bg(theme::fill_hover()))
                    .group(hover.clone())
                    .child(chrome::icon(
                        if ungrouped { "inbox" } else { "layers" },
                        icon::SM,
                        theme::color(color::INK_MUTED),
                    ))
                    .relative()
                    .child(chrome::row_words(div().flex_1().min_w_0().truncate()).child(name))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .when(!ungrouped, |column| column.group_hover(hover.clone(), gpui_kit::Styled::invisible))
                            .when(open, gpui_kit::Styled::invisible)
                            .child(chrome::state_counts(&states, digits, cx)),
                    )
                    .children(actions)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_remote_group(picked.clone(), window, cx);
                    })),
            );
        }
        let open = self.section_open("groups");
        let add = chrome::icon_button("new-remote-group", "plus", true).tooltip(chrome::tip("New group")).on_click(
            cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.ask_remote_group(window, cx);
            }),
        );
        let header =
            chrome::section_header("groups-header", open, "Groups", theme::color(color::INK_MUTED), Some(rows.len()))
                .child(div().flex_1())
                .child(add)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_section("groups", cx)));
        let probe = self.sidebar_room.probe(sidebar_room::Section::Groups);
        chrome::group_list(header, open.then_some(rows), most, probe).into_any_element()
    }

    /// For a spike: gives the linked repo's first pane the keyboard (`focus`), or opens its ⋯.
    pub fn spike_remote_pane(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, repo)) = self.remote.clone() else { return };
        let first = crate::machines::get(key, cx).and_then(|machine| {
            machine.panes.iter().find(|pane| pane.repo == repo).map(|pane| {
                (pane.id.clone(), pane.waiting.as_ref().is_some_and(|waiting| waiting.kind == "permission"))
            })
        });
        let Some((pane, permission)) = first else { return };
        if what == "close" {
            self.close_remote(&pane, window, cx);
            return;
        }
        if what == "new-agent" {
            crate::tracker::ticket_picker::open(cx.weak_entity(), false, window, cx);
            return;
        }
        if let Some(name) = what.strip_prefix("start:") {
            self.start_named(name, Some(crate::agents::agent_choice::current(cx)), window, cx);
            return;
        }
        // `open:src/index.ts` opens one of its files; `changes` shows Changes and reviews the first.
        if let Some(path) = what.strip_prefix("open:") {
            let read = akyba_core::phone::protocol::FromPhone::ReadFile { root: repo, path: path.to_owned() };
            crate::machines::tell(key, &read, cx);
        } else if what == "changes" {
            self.review_first_change(cx);
        } else if what == "waiting" {
            crate::agents::queue_view::open(cx.weak_entity(), window, cx);
        } else if what == "issues" {
            self.open_tickets(window, cx);
        } else if what == "repo-menu" {
            self.open_menu = Some(OpenMenu::Repo);
            cx.notify();
        } else if what == "menu" {
            self.remote_pane = Some((pane.clone(), permission));
            self.open_menu = Some(OpenMenu::RemotePane(remote_menu_id(&pane)));
            cx.notify();
        } else {
            self.focus_remote(key, &pane, window, cx);
        }
    }

    /// Gives one of a linked Mac's panes the keyboard.
    pub(super) fn focus_remote(&mut self, key: u64, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(terminal) = crate::machines::get(key, cx).and_then(|machine| machine.terminal(pane)) else { return };
        self.remember_remote_pane(pane, cx);
        window.focus(&terminal.focus_handle(cx), cx);
        cx.notify();
    }

    /// Makes one of the linked Mac's panes the one clicked last, which its menu's actions are for.
    pub(super) fn remember_remote_pane(&mut self, pane: &str, cx: &gpui_kit::App) {
        let permission = self
            .remote
            .as_ref()
            .and_then(|(key, _)| crate::machines::get(*key, cx))
            .and_then(|machine| machine.panes.iter().find(|known| known.id == pane))
            .is_some_and(|known| known.waiting.as_ref().is_some_and(|waiting| waiting.kind == "permission"));
        self.remote_pane = Some((pane.to_owned(), permission));
    }

    /// The linked Mac's pane on screen whose terminal has the keyboard.
    #[profiling::function]
    pub(super) fn remote_with_keyboard(&self, window: &Window, cx: &gpui_kit::App) -> Option<String> {
        let (key, _) = self.remote.as_ref()?;
        let machine = crate::machines::get(*key, cx)?;
        self.remote_shown(cx)
            .into_iter()
            .find(|pane| machine.terminal(pane).is_some_and(|view| view.focus_handle(cx).contains_focused(window, cx)))
    }

    /// A linked Mac's pane's ⋯: what can be done to it from here.
    pub(super) fn menu_for_remote_pane(&self) -> Vec<menu::Item> {
        let permission = self.remote_pane.as_ref().is_some_and(|(_, permission)| *permission);
        let maximized = self.remote_pane.as_ref().is_some_and(|(pane, _)| self.remote_maximized.as_ref() == Some(pane));
        let mut items: Vec<menu::Item> = Vec::new();
        if permission {
            items.push(Some(("square-check", "Allow", Box::new(RemoteAllow))));
            items.push(Some(("square-x", "Don't allow", Box::new(RemoteDeny))));
            items.push(None);
        }
        items.push(Some((
            if maximized { "minimize-2" } else { "maximize-2" },
            if maximized { "Show every pane" } else { "Maximise the pane" },
            Box::new(RemoteMaximize),
        )));
        items.push(None);
        items.push(Some(("x", "Close the terminal", Box::new(RemoteClose))));
        items
    }

    /// What a linked Mac's pane's ⋯ does.
    pub(super) fn remote_actions(root: gpui_kit::Div, linked: bool, cx: &mut Context<Self>) -> gpui_kit::Div {
        root.offer(linked, cx.listener(|this, _: &RemoteAllow, _, cx| this.answer_remote(true, cx)))
            .offer(linked, cx.listener(|this, _: &RemoteDeny, _, cx| this.answer_remote(false, cx)))
            .offer(linked, cx.listener(|this, _: &RemoteMaximize, _, cx| this.toggle_remote_maximized(cx)))
            .offer(
                linked,
                cx.listener(|this, _: &RemoteClose, window, cx| {
                    if let Some((pane, _)) = this.remote_pane.clone() {
                        this.close_remote(&pane, window, cx);
                    }
                }),
            )
            .offer(linked, cx.listener(|this, _: &RemoteNewGroup, window, cx| this.ask_remote_group(window, cx)))
            .offer(linked, cx.listener(|this, _: &RemoteNewTerminal, _, cx| this.new_remote_terminal(cx)))
    }

    /// A new terminal in the linked Mac's repo, in the group showing.
    pub(super) fn new_remote_terminal(&self, cx: &gpui_kit::App) {
        let Some((key, repo)) = self.remote.clone() else { return };
        let group = self.remote_group.clone();
        let new = akyba_core::phone::protocol::FromPhone::NewPane { repo, agent: None, group, account: None };
        crate::machines::tell(key, &new, cx);
    }

    /// Asks for a new group's name in the linked Mac's repo showing, and makes it there.
    pub(super) fn ask_remote_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, repo)) = self.remote.clone() else { return };
        crate::editor::files_view::ask_name(
            "New group",
            String::new(),
            String::new(),
            "Create group",
            window,
            cx,
            move |typed, _, cx| {
                let name = akyba_core::grid::groups::name(&typed).ok_or("Give the group a name.")?;
                crate::machines::tell(
                    key,
                    &akyba_core::phone::protocol::FromPhone::NewGroup { repo: repo.clone(), name, pane: None },
                    cx,
                );
                Ok(())
            },
        );
    }

    /// Allows or refuses what the linked Mac's pane's agent asks.
    pub(super) fn answer_remote(&mut self, allow: bool, cx: &mut Context<Self>) {
        let (Some((key, _)), Some((pane, _))) = (&self.remote, &self.remote_pane) else { return };
        crate::machines::tell(*key, &akyba_core::phone::protocol::FromPhone::Answer { pane: pane.clone(), allow }, cx);
    }

    pub(super) fn toggle_remote_maximized(&mut self, cx: &mut Context<Self>) {
        let Some((pane, _)) = &self.remote_pane else { return };
        self.remote_maximized = if self.remote_maximized.as_ref() == Some(pane) { None } else { Some(pane.clone()) };
        cx.notify();
    }

    /// Closes the linked Mac's pane once the person says yes: its agent stops over there.
    pub(super) fn close_remote(&mut self, pane: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((key, _)), pane) = (self.remote.clone(), pane.to_owned()) else { return };
        let Some(machine) = crate::machines::get(key, cx) else { return };
        let name = machine.saved.name.clone();
        let title = match machine.panes.iter().find(|known| known.id == pane) {
            Some(known) if known.agent.is_some() => format!("Close {}?", known.name),
            _ => "Close this pane?".to_owned(),
        };
        chrome::confirm(
            title,
            format!("What runs in it stops on {name}. Its files stay."),
            "Close",
            move |_, cx| {
                crate::machines::tell(
                    key,
                    &akyba_core::phone::protocol::FromPhone::ClosePane { pane: pane.clone() },
                    cx,
                );
            },
            window,
            cx,
        );
    }

    /// Shows a linked Mac's repo: its panes open here, sized for this Mac.
    pub fn select_remote(&mut self, machine: u64, repo: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote.as_ref().is_some_and(|(key, id)| *key == machine && *id == repo) {
            return;
        }
        self.leave_remote(cx);
        // The pane that had the keyboard isn't drawn now: the window's own focus takes it, so the
        // menu bar's and the shortcuts' actions still reach the workspace.
        window.focus(&self.focus, cx);
        crate::machines::show(machine, &repo, true, cx);
        let aside = self.linked_aside.iter().position(|linked| linked.machine == machine && linked.root == repo);
        self.linked = Some(match aside {
            Some(index) => self.linked_aside.swap_remove(index),
            None => Self::linked_root(machine, &repo, window, cx),
        });
        // Ungrouped, unless all its terminals are in groups: then the first one's.
        self.remote_group = crate::machines::get(machine, cx).and_then(|known| {
            let panes = || known.panes.iter().filter(|pane| pane.repo == repo);
            if panes().any(|pane| pane.group.is_none()) { None } else { panes().next()?.group.clone() }
        });
        self.remote = Some((machine, repo));
        // The pane clicked last was another repo's.
        self.remote_pane = None;
        self.remote_maximized = None;
        cx.notify();
    }

    /// The tree, changes and editor of a linked Mac's repo. A file picked in the tree is read
    /// there and opens in its editor; what that Mac says about the root reaches each view.
    pub(super) fn linked_root(machine: u64, root: &str, window: &mut Window, cx: &mut Context<Self>) -> LinkedRoot {
        let files = cx.new(|cx| FilesView::linked(machine, root, cx));
        let changes = cx.new(|cx| ChangesView::linked(machine, root, cx));
        let editor = cx.new(|_| {
            let mut editor = EditorView::default();
            editor.link_to(machine, root);
            editor
        });
        let files_events = {
            let (editor, root) = (editor.clone(), root.to_owned());
            cx.subscribe_in(&files, window, move |this, _, event: &FilesEvent, window, cx| match event {
                FilesEvent::Open(path) => {
                    let path = path.strip_prefix(&root).unwrap_or(path).to_string_lossy().into_owned();
                    crate::machines::tell(
                        machine,
                        &akyba_core::phone::protocol::FromPhone::ReadFile { root: root.clone(), path },
                        cx,
                    );
                    this.show_editor();
                }
                FilesEvent::Changed(paths) => editor.update(cx, |editor, cx| editor.files_changed(paths, window, cx)),
                FilesEvent::GitChanged => {}
            })
        };
        let changes_events = {
            let editor = editor.clone();
            cx.subscribe_in(&changes, window, move |this, changes, event: &ChangesEvent, window, cx| match event {
                ChangesEvent::Open { files, scope, path } => {
                    let repo = changes.read(cx).repo().to_owned();
                    editor.update(cx, |editor, cx| editor.review(files.clone(), *scope, path, &repo, cx));
                    this.show_editor();
                    cx.notify();
                }
                ChangesEvent::Updated { files, scope } => {
                    editor.update(cx, |editor, cx| editor.refresh_review(files.clone(), *scope, cx));
                }
                // Another Mac's branch is reviewed in the editor (`review_branch`), never this way.
                ChangesEvent::Review => {}
                // The agent working in the repo there resolves them: the pane clicked last, else its first.
                ChangesEvent::Resolve { .. } => {
                    if let Some(pane) = this.remote_target_pane(cx) {
                        crate::machines::tell(
                            machine,
                            &akyba_core::phone::protocol::FromPhone::ResolveConflicts { pane },
                            cx,
                        );
                    }
                    let _ = window;
                }
            })
        };
        // Review comments go to the agent working in the repo there, as a message.
        let editor_events = cx.subscribe_in(&editor, window, move |this, _, event: &SendToAgent, _, cx| {
            if let Some(pane) = this.remote_target_pane(cx) {
                let paste = akyba_core::phone::protocol::FromPhone::Paste {
                    pane,
                    text: event.message.clone(),
                    submit: true,
                    uploads: Vec::new(),
                    id: None,
                };
                crate::machines::tell(machine, &paste, cx);
            }
        });
        let closes = cx.subscribe_in(&editor, window, |this, editor, event: &CloseFiles, window, cx| {
            this.close_files(editor, event.0.clone(), window, cx);
        });
        let counted = cx.observe_in(&editor, window, |this, _, window, cx| this.count_unsaved(window, cx));
        let workspace = cx.weak_entity();
        let pull_requests =
            cx.new(|cx| crate::git::pull_requests_view::PullRequestsView::linked(workspace, machine, root, cx));
        let heard = crate::machines::listen(machine, root, cx);
        let of = root.to_owned();
        let news = cx.spawn_in(window, async move |this, cx| {
            while let Ok(news) = heard.recv().await {
                let handled = this.update_in(cx, |this, window, cx| this.linked_news(machine, &of, &news, window, cx));
                if handled.is_err() {
                    break;
                }
            }
        });
        LinkedRoot {
            machine,
            root: root.to_owned(),
            files,
            changes,
            editor,
            pull_requests,
            branch: None,
            _events: [files_events, changes_events, editor_events, closes, counted],
            _news: news,
        }
    }

    /// What a linked Mac said about a repo, the one showing or one put aside with unsaved changes,
    /// handed to the view it's for.
    pub(super) fn linked_news(
        &mut self,
        machine: u64,
        root: &str,
        news: &crate::machines::RootNews,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::machines::RootNews;
        let is_it = |linked: &LinkedRoot| linked.machine == machine && linked.root == root;
        let shows = self.linked.as_ref().is_some_and(is_it);
        let known = self.linked.iter_mut().chain(&mut self.linked_aside);
        let Some(linked) = known.into_iter().find(|linked| is_it(linked)) else { return };
        let (files, changes, editor) = (linked.files.clone(), linked.changes.clone(), linked.editor.clone());
        let pull_requests = linked.pull_requests.clone();
        match news {
            RootNews::Listed { .. } | RootNews::Changed(_) => files.update(cx, |files, cx| files.heard(news, cx)),
            RootNews::Git(state) => {
                linked.branch.clone_from(&state.branch);
                changes.update(cx, |changes, cx| changes.heard(news, cx));
                editor.update(cx, |editor, cx| editor.linked_git(state, cx));
            }
            RootNews::Text { path, text, version } => {
                editor.update(cx, |editor, cx| {
                    editor.open_linked(machine, root, path, text.clone(), version.clone(), window, cx);
                });
                if shows {
                    self.show_editor();
                }
            }
            RootNews::Written { path, version, text } => editor.update(cx, |editor, cx| {
                editor.written_linked(root, path, version.clone(), text.clone(), window, cx);
            }),
            RootNews::Tickets(issues) => {
                if let Some(view) = self.tickets_view.clone().filter(|_| shows) {
                    view.update(cx, |view, cx| view.heard(issues, cx));
                }
            }
            RootNews::PullRequests(items, error) => {
                pull_requests.update(cx, |view, cx| view.heard(items, error.as_deref(), cx));
            }
            RootNews::Failed(message) => {
                editor.update(cx, |editor, cx| editor.linked_failed(message, cx));
                changes.update(cx, |changes, cx| changes.heard(news, cx));
            }
        }
        cx.notify();
    }

    /// The linked Mac's pane things for the repo go to: the one clicked last, else the repo's
    /// first in the group showing.
    pub(super) fn remote_target_pane(&self, cx: &gpui_kit::App) -> Option<String> {
        if let Some((pane, _)) = &self.remote_pane {
            return Some(pane.clone());
        }
        let (key, repo) = self.remote.as_ref()?;
        let machine = crate::machines::get(*key, cx)?;
        machine.panes.iter().find(|pane| pane.repo == *repo).map(|pane| pane.id.clone())
    }

    /// Back to this Mac's repos: the other Mac's panes close here and are its own size again.
    pub(super) fn leave_remote(&mut self, cx: &mut Context<Self>) {
        if let Some(linked) = self.linked.take() {
            if linked.editor.read(cx).unsaved(cx).is_empty() {
                let (machine, root) = (linked.machine, linked.root.clone());
                drop(linked);
                crate::machines::unlisten(machine, &root, cx);
            } else {
                // Its files wait there with their changes, and are asked about before Akyba quits.
                self.linked_aside.push(linked);
            }
        }
        if let Some((machine, repo)) = self.remote.take() {
            crate::machines::show(machine, &repo, false, cx);
            cx.notify();
        }
    }

    /// The linked Mac's panes in the group showing, in their order; none while this Mac's repos show.
    pub(super) fn remote_panes(&self, cx: &gpui_kit::App) -> Vec<String> {
        let Some((key, repo)) = &self.remote else { return Vec::new() };
        let Some(machine) = crate::machines::get(*key, cx) else { return Vec::new() };
        let showing = |pane: &&akyba_core::phone::remote::Pane| pane.repo == *repo && pane.group == self.remote_group;
        machine.panes.iter().filter(showing).map(|pane| pane.id.clone()).collect()
    }

    /// Those on screen: all of the group's, or the one maximised.
    pub(super) fn remote_shown(&self, cx: &gpui_kit::App) -> Vec<String> {
        let mut panes = self.remote_panes(cx);
        if let Some(alone) = self.remote_maximized.as_ref().filter(|alone| panes.contains(alone)) {
            panes.retain(|pane| pane == alone);
        }
        panes
    }

    /// The linked Mac's pane in front: the one with the keyboard, else the one clicked last, while
    /// it's on screen.
    pub(super) fn remote_front(&self, window: &Window, cx: &gpui_kit::App) -> Option<String> {
        self.remote_with_keyboard(window, cx).or_else(|| self.remote_clicked(cx))
    }

    pub(super) fn remote_clicked(&self, cx: &gpui_kit::App) -> Option<String> {
        let (clicked, _) = self.remote_pane.as_ref()?;
        self.remote_shown(cx).into_iter().find(|pane| pane == clicked)
    }

    /// Shows one of the linked Mac's groups (none: its Ungrouped), its first pane in front.
    pub(super) fn show_remote_group(&mut self, group: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.remote_group = group;
        self.remote_maximized = None;
        // The keyboard leaves the pane put out of sight, also when the group has none to take it.
        window.focus(&self.focus, cx);
        if let (Some((key, _)), Some(first)) = (self.remote.clone(), self.remote_panes(cx).first()) {
            self.focus_remote(key, first, window, cx);
        }
        cx.notify();
    }

    /// Says something under the linked Mac's pane in front for a few seconds.
    pub(super) fn say_on_linked(&mut self, words: String, cx: &mut Context<Self>) {
        let hide = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = this.update(cx, |this, cx| {
                this.linked_words = None;
                cx.notify();
            });
        });
        self.linked_words = Some((words, hide));
        cx.notify();
    }
}
