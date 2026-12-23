//! Answering agents that wait: the waiting rows, permissions, choices, broadcasts and the conversation view.

use super::*;

impl Workspace {
    /// The agents waiting for you, for the list: what each waits for, where it works.
    pub fn waiting_rows(&self, cx: &gpui_kit::App) -> Vec<crate::agents::queue_view::Row> {
        let mut rows: Vec<crate::agents::queue_view::Row> = self
            .all_tabs()
            .into_iter()
            .filter_map(|tab| {
                let view = self.terminals.get(&tab)?.read(cx);
                if !view.state.asks_for_you() {
                    return None;
                }
                // The answers the agent offers, read off its screen, while it waits for one.
                let choices = if view.state == AgentState::NeedsYou {
                    akyba_core::agents::choices::choices(&view.terminal().screen_text())
                } else {
                    Vec::new()
                };
                Some(crate::agents::queue_view::Row {
                    at: crate::agents::queue_view::At::Here(tab),
                    name: self.tab_name(tab, cx),
                    place: self.place(tab, cx),
                    state: view.state,
                    waiting: self.waits.get(&tab).cloned(),
                    choices,
                })
            })
            .collect();
        rows.extend(Self::waiting_rows_there(cx));
        rows
    }

    /// Every linked Mac's agents that wait for you, after this Mac's in the list.
    pub(super) fn waiting_rows_there(cx: &gpui_kit::App) -> Vec<crate::agents::queue_view::Row> {
        let Some(machines) = cx.try_global::<crate::machines::Machines>() else { return Vec::new() };
        machines
            .list
            .iter()
            .flat_map(|machine| {
                machine.panes.iter().filter(|pane| pane.state().asks_for_you()).map(|pane| {
                    let repo =
                        machine.repos.iter().find(|repo| repo.id == pane.repo).map_or("", |repo| repo.name.as_str());
                    let choices = pane
                        .waiting
                        .as_ref()
                        .map(|waiting| {
                            waiting
                                .choices
                                .iter()
                                .map(|choice| akyba_core::agents::choices::Choice {
                                    key: choice.key.clone(),
                                    label: choice.label.clone(),
                                    moves: None,
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    crate::agents::queue_view::Row {
                        at: crate::agents::queue_view::At::There(machine.key, pane.id.clone()),
                        name: pane.name.clone(),
                        place: format!("{repo} on {}", machine.saved.name),
                        state: pane.state(),
                        waiting: pane.waiting.as_ref().map(akyba_core::phone::remote::Waiting::read),
                        choices,
                    }
                })
            })
            .collect()
    }

    /// Answers a waiting agent's permission, here or on a linked Mac.
    pub fn answer_at(&mut self, at: &crate::agents::queue_view::At, allow: bool, cx: &mut Context<Self>) {
        match at {
            crate::agents::queue_view::At::Here(tab) => {
                let _ = self.answer_permission(*tab, allow, cx);
            }
            crate::agents::queue_view::At::There(key, pane) => {
                crate::machines::tell(
                    *key,
                    &akyba_core::phone::protocol::FromPhone::Answer { pane: pane.clone(), allow },
                    cx,
                );
            }
        }
    }

    /// Picks one of a waiting agent's answers, here or on a linked Mac.
    pub fn choose_at(&mut self, at: &crate::agents::queue_view::At, key: &str, cx: &mut Context<Self>) {
        match at {
            crate::agents::queue_view::At::Here(tab) => {
                let _ = self.choose(*tab, key, cx);
            }
            crate::agents::queue_view::At::There(machine, pane) => {
                let choose = akyba_core::phone::protocol::FromPhone::Choose { pane: pane.clone(), key: key.to_owned() };
                crate::machines::tell(*machine, &choose, cx);
            }
        }
    }

    /// Shows a waiting agent's pane, here or on a linked Mac.
    pub fn go_to(&mut self, at: &crate::agents::queue_view::At, window: &mut Window, cx: &mut Context<Self>) {
        match at {
            crate::agents::queue_view::At::Here(tab) => {
                self.go_to_tab(*tab, window, cx);
            }
            crate::agents::queue_view::At::There(key, pane) => self.show_remote_pane(*key, pane, window, cx),
        }
    }

    /// Every pane, for Send to several agents: where it works, and what a message would do there.
    pub fn broadcast_panes(&self, cx: &gpui_kit::App) -> Vec<crate::agents::broadcast_view::Pane> {
        use crate::agents::broadcast_view::{Pane, Reach};
        self.all_tabs()
            .into_iter()
            .filter_map(|tab| {
                let view = self.terminals.get(&tab)?.read(cx);
                let program = view.foreground_pid().and_then(process_name)?;
                // A login shell is named with a dash in front, `-zsh`.
                let program = program.trim_start_matches('-');
                let agent = AGENTS
                    .contains(&program)
                    .then(|| akyba_core::agents::Agent::of_program(program).or_else(|| self.agent_in(tab)))
                    .flatten();
                let reach = if AGENTS.contains(&program) {
                    Reach::Agent
                } else if SHELLS.contains(&program) {
                    Reach::Shell
                } else {
                    Reach::Busy(program.to_owned())
                };
                Some(Pane {
                    at: crate::agents::queue_view::At::Here(tab),
                    name: self.tab_name(tab, cx),
                    place: self.place(tab, cx),
                    reach,
                    agent,
                })
            })
            .chain(Self::broadcast_panes_there(cx))
            .collect()
    }

    /// Each linked Mac's panes, after this Mac's: an agent's reads the message as typed, a shell's
    /// starts the agent with it.
    pub(super) fn broadcast_panes_there(cx: &gpui_kit::App) -> Vec<crate::agents::broadcast_view::Pane> {
        use crate::agents::broadcast_view::{Pane, Reach};
        let Some(machines) = cx.try_global::<crate::machines::Machines>() else { return Vec::new() };
        machines
            .list
            .iter()
            .flat_map(|machine| {
                machine.panes.iter().map(|pane| {
                    let repo =
                        machine.repos.iter().find(|repo| repo.id == pane.repo).map_or("", |repo| repo.name.as_str());
                    Pane {
                        at: crate::agents::queue_view::At::There(machine.key, pane.id.clone()),
                        name: pane.name.clone(),
                        place: format!("{repo} on {}", machine.saved.name),
                        reach: if pane.agent.is_some() { Reach::Agent } else { Reach::Shell },
                        // The linked Mac names its agent by name or program.
                        agent: pane.agent.as_deref().and_then(|named| {
                            akyba_core::agents::Agent::ALL
                                .into_iter()
                                .find(|agent| agent.name() == named || agent.program() == named)
                        }),
                    }
                })
            })
            .collect()
    }

    /// Sends one message to several panes, read again now in case one changed: typed into the
    /// agent, or starting Claude with it where there's only a shell. Busy panes are left alone.
    pub fn send_to_panes(&mut self, tabs: &[crate::agents::queue_view::At], message: &str, cx: &mut Context<Self>) {
        use crate::agents::broadcast_view::Reach;
        for pane in self.broadcast_panes(cx) {
            if !tabs.contains(&pane.at) {
                continue;
            }
            // A linked Mac's pane gets it as typed there, or the agent's start with it.
            if let crate::agents::queue_view::At::There(key, id) = &pane.at {
                let text = match pane.reach {
                    Reach::Agent => message.to_owned(),
                    Reach::Shell => {
                        let command =
                            crate::agents::agent_choice::current(cx).start(Some(message), settings::shell_quote);
                        crate::agents::agent_choice::as_typed(&command, cx)
                    }
                    Reach::Busy(_) => continue,
                };
                crate::machines::message(*key, id, text, cx);
                continue;
            }
            let crate::agents::queue_view::At::Here(tab) = pane.at else { continue };
            let Some(view) = self.terminals.get(&tab) else { continue };
            match pane.reach {
                Reach::Agent => view.update(cx, |view, _| {
                    view.paste(message);
                    view.write(b"\r".to_vec());
                }),
                Reach::Shell => {
                    let command = crate::agents::agent_choice::current(cx).start(Some(message), settings::shell_quote);
                    let command = format!("{}\r", crate::agents::agent_choice::as_typed(&command, cx));
                    view.update(cx, |view, _| view.write(command.into_bytes()));
                }
                Reach::Busy(_) => {}
            }
        }
        cx.notify();
    }

    /// Where a tab works, for lists: its folder, and its branch when known.
    pub(super) fn place(&self, tab: TabId, cx: &gpui_kit::App) -> String {
        let folder = self
            .work_folder(tab, cx)
            .and_then(|folder| folder.file_name().map(|name| name.to_string_lossy().into_owned()))
            .unwrap_or_default();
        match self.checkouts.get(&tab) {
            Some(checkout) => format!("{folder} · {}", checkout.branch),
            None => folder,
        }
    }

    /// Answers the permission a tab's agent asks for, by pressing what you would in the pane:
    /// Return for Claude's highlighted "Yes", Escape for "No". Only while it really asks.
    pub fn answer_permission(&mut self, tab: TabId, allow: bool, cx: &mut Context<Self>) -> bool {
        let asks = matches!(self.waits.get(&tab), Some(Waiting::Permission { .. }));
        let Some(view) = self.terminals.get(&tab).cloned() else { return false };
        let program = view.read(cx).foreground_pid().and_then(process_name);
        // Claude Code and Codex answer with their own keys; another agent isn't pressed for.
        let Some(agent) = program.as_deref().and_then(Agent::of_program) else { return false };
        if !asks || view.read(cx).state != AgentState::NeedsYou {
            return false;
        }
        view.update(cx, |view, _| view.write(agent.answer_keys(allow).to_vec()));
        self.waits.remove(&tab);
        cx.notify();
        true
    }

    /// Picks one of the answers the tab's agent shows on its screen, by its key, while it waits for
    /// you: what typing it there would do. False when the answer isn't on the screen any more.
    pub fn choose(&mut self, tab: TabId, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(view) = self.terminals.get(&tab).cloned() else { return false };
        let waiting = view.read(cx).state == AgentState::NeedsYou;
        let screen = view.read(cx).terminal().screen_text();
        let Some(choice) = akyba_core::agents::choices::offered(&screen, waiting, key) else { return false };
        view.update(cx, |view, _| view.write(choice.bytes()));
        self.waits.remove(&tab);
        cx.notify();
        true
    }

    /// Whether a tab shows its agent's conversation: in conversation mode, or switched to it by hand,
    /// while an agent runs there. A shell, or a pane whose agent has ended, shows its terminal.
    pub fn shows_conversation(&self, tab: TabId, cx: &gpui_kit::App) -> bool {
        let agent = self.agent_in(tab).is_some()
            && self.terminals.get(&tab).is_some_and(|view| view.read(cx).state != AgentState::Shell);
        self.settings.pane_view.shown(self.switched.contains(&tab), agent) == PaneView::Conversation
    }

    /// What a pane in conversation mode asks of you under its conversation, as phones see it.
    pub fn conversation_ask(&self, tab: TabId, cx: &gpui_kit::App) -> akyba_core::agents::conversation::Ask {
        use akyba_core::agents::conversation::Ask;
        let Some(view) = self.terminals.get(&tab) else { return Ask::Nothing };
        let view = view.read(cx);
        let (needs_you, failed) = (view.state == AgentState::NeedsYou, view.state == AgentState::Error);
        akyba_core::agents::conversation::ask_for(
            self.waits.get(&tab),
            needs_you,
            failed,
            &view.terminal().screen_text(),
        )
    }

    /// Switches a pane with an agent between its terminal and its conversation (its ⋯, ⌥⌘T), and
    /// gives the keyboard to what shows.
    pub fn switch_view(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if self.agent_in(tab).is_none() {
            return;
        }
        if !self.switched.remove(&tab) {
            self.switched.insert(tab);
        }
        self.sync_conversations(window, cx);
        self.focus_pane_view(tab, window, cx);
        cx.notify();
    }

    /// Gives a pane's keyboard to what it shows: its conversation's message box, or its terminal.
    pub(super) fn focus_pane_view(&self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(conversation) = self.conversations.get(&tab).filter(|_| self.shows_conversation(tab, cx)) {
            window.focus(&conversation.read(cx).composer_focus(cx), cx);
        } else if let Some(view) = self.terminals.get(&tab) {
            window.focus(&view.focus_handle(cx), cx);
        }
    }

    /// Makes a conversation view for each pane in front that shows one, and lets go of the rest.
    /// The keyboard follows: a terminal that had it while its conversation shows hands it to the
    /// message box, and a message box that had it hands it back to the terminal.
    #[profiling::function]
    pub(super) fn sync_conversations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let showing: HashSet<TabId> = self
            .layout
            .rows
            .iter()
            .flat_map(|row| row.cells.iter().map(|cell| cell.active))
            .filter(|tab| self.shows_conversation(*tab, cx))
            .collect();
        let mut focus = None;
        for (tab, view) in &self.conversations {
            if !showing.contains(tab)
                && view.read(cx).composer_focus(cx).contains_focused(window, cx)
                && let Some(terminal) = self.terminals.get(tab)
            {
                focus = Some(terminal.focus_handle(cx));
            }
        }
        self.conversations.retain(|tab, _| showing.contains(tab));
        for tab in showing {
            let Some(terminal) = self.terminals.get(&tab).cloned() else { continue };
            let view = if let Some(view) = self.conversations.get(&tab) {
                view.clone()
            } else {
                let workspace = cx.weak_entity();
                let view = cx.new(|cx| {
                    crate::agents::conversation_view::ConversationView::new(
                        tab,
                        terminal.clone(),
                        workspace,
                        window,
                        cx,
                    )
                });
                self.conversations.insert(tab, view.clone());
                view
            };
            // A screen shown in place in the conversation keeps the keys it was given.
            if terminal.focus_handle(cx).contains_focused(window, cx) && !view.read(cx).shows_screen() {
                focus = Some(view.read(cx).composer_focus(cx));
            }
        }
        if let Some(focus) = focus {
            cx.defer_in(window, move |_, window, cx| window.focus(&focus, cx));
        }
    }
}
