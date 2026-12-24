//! The titlebar and the sidebar header: repo tabs, new agent, automations.

use super::*;

impl Workspace {
    /// Files / Changes, at the top of the sidebar's folder: a right click on Files offers the
    /// repo's actions.
    pub(super) fn render_sidebar_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let tab = |label: &'static str, target: SidebarTab, cx: &mut Context<Self>| {
            chrome::tab(label, self.sidebar_tab == target).flex_1().px(len(space::SPACE_4)).child(label).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.sidebar_tab = target;
                    cx.notify();
                }),
            )
        };
        chrome::tab_strip()
            .child(tab("Files", SidebarTab::Files, cx).on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    this.repo_menu_at = Some(event.position);
                    cx.notify();
                }),
            ))
            .child(tab("Changes", SidebarTab::Changes, cx))
            .into_any_element()
    }

    /// The sidebar's header: the folder it shows (the selected repo, or, when following, the
    /// checkout the focused pane's agent works in), and the follow switch.
    pub(super) fn render_sidebar_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let short = match home.as_deref().and_then(|home| self.root.strip_prefix(home).ok()) {
            Some(rest) => format!("~/{}", rest.display()),
            None => self.root.display().to_string(),
        };
        let name = self.root.file_name().map_or_else(|| "/".to_owned(), |name| name.to_string_lossy().into_owned());
        let branch = self.roots.get(&self.root).and_then(|views| views.branch.clone());
        let ports = self
            .ports
            .get(&self.root)
            .map(|port| format!("Dev server ports {port}–{}", port + akyba_core::machines::ports::BLOCK - 1));
        // The branch alone under the name; where it is and its ports over the name, on a hover.
        let detail = branch.unwrap_or_default();
        let tip = [Some(short.clone()), ports].into_iter().flatten().collect::<Vec<_>>().join("\n");
        let follow = chrome::icon_button("follow-pane", if self.follow_pane { "locate-fixed" } else { "locate" }, true)
            .when(self.follow_pane, |button| button.bg(theme::fill_pressed()))
            .tooltip(chrome::tip("Follow the focused terminal: the sidebar shows the folder it works in"))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_follow(window, cx)));
        // The database diagram, when this folder describes a database.
        let schema = self.roots.get(&self.root).is_some_and(|views| views.has_schema).then(|| {
            chrome::icon_button("show-schema", "database", true)
                .tooltip(chrome::tip("Database diagram: the tables and how they connect"))
                .on_click(cx.listener(|this, _, _, cx| this.show_schema(cx)))
        });
        // The dbt lineage graph, when this folder holds a dbt project.
        let lineage = self.roots.get(&self.root).is_some_and(|views| views.dbt_project.is_some()).then(|| {
            chrome::icon_button("show-lineage", "workflow", true)
                .tooltip(chrome::tip_for("dbt lineage: which models build on which", ShowLineage))
                .on_click(cx.listener(|this, _, _, cx| this.show_lineage(cx)))
        });
        chrome::sidebar_header(
            &name,
            &detail,
            Some(tip),
            div().flex().items_center().children(lineage).children(schema).child(follow).child(
                self.with_menu(
                    OpenMenu::Repo,
                    chrome::corner_button("repo-menu", "ellipsis", self.open_menu == Some(OpenMenu::Repo))
                        .tooltip(chrome::tip("This repository: worktrees, attempts, history"))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(OpenMenu::Repo, cx))),
                    cx,
                ),
            ),
        )
        .into_any_element()
    }

    /// Which panels are on screen (none while a pane is maximised, as it covers them all), for
    /// their toggles in the status bar: the sidebar, the editor, and the tickets when a tracker is
    /// connected.
    pub fn panels_shown(&self) -> (bool, bool, Option<bool>) {
        let mut panels = self.panels.on_screen(self.covered());
        // The review's show as the room allows, hidden for room counting as hidden.
        if self.review_in_front().is_some() {
            let fit = self.reviewing.fit;
            let over = |side| fit.over == Some(side);
            panels = Panels {
                sidebar: fit.sidebar || over(akyba_core::review::room::Side::Sidebar),
                tickets: fit.panel || over(akyba_core::review::room::Side::Panel),
                ..panels
            };
        }
        let right = self.tracker.connected() || self.simulator_tab_applies();
        (panels.sidebar, panels.editor, right.then_some(panels.tickets))
    }

    #[profiling::function]
    pub(super) fn render_titlebar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut states: Vec<AgentState> = self.terminals.values().map(|view| view.read(cx).state).collect();
        // Linked Macs' agents count too: one place says who needs you, wherever they run.
        states.extend(crate::machines::states(cx));
        let count = |wanted: &[AgentState]| states.iter().filter(|state| wanted.contains(state)).count();
        let summary = [
            (count(&[AgentState::NeedsYou, AgentState::Error]), AgentState::NeedsYou, "need you"),
            (count(&[AgentState::YourTurn]), AgentState::YourTurn, "your turn"),
            (count(&[AgentState::Working]), AgentState::Working, "working"),
        ];
        // The title bar is drawn by Akyba, so the empty parts of it pass a double-click on to
        // macOS, which zooms or minimizes as System Settings says.
        let empty = |id: &'static str| {
            div().id(id).h_full().on_click(|event: &ClickEvent, window, _| {
                if event.click_count() == 2 {
                    window.titlebar_double_click();
                }
            })
        };
        // Controls live in tracks, as everywhere: the panel toggles on the left, what the agents
        // are doing on the right, then the one primary action.
        let live: Vec<(usize, AgentState, &str)> = summary.into_iter().filter(|(n, _, _)| *n > 0).collect();
        let (tabs, tabs_width) = self.render_repo_tabs(cx);
        // In a window too narrow for everything the counts are a square and a number.
        let words = akyba_core::grid::titlebar::counts_in_words(
            window.viewport_size().width.into(),
            TITLEBAR_REST,
            tabs_width,
            live.len(),
            COUNT_WIDTH,
        );
        let activity = (!live.is_empty()).then(|| {
            let mut track = chrome::track();
            for (index, (n, state, label)) in live.into_iter().enumerate() {
                if index > 0 {
                    track = track.child(chrome::track_separator());
                }
                track = track.child(
                    chrome::track_item(label, false)
                        .h(len(titlebar_control()))
                        .px(len(space::SPACE_3))
                        .when(state == AgentState::Working, |item| {
                            item.bg(theme::color(color::BLUE_VIVID).opacity(0.14))
                        })
                        // In light the words are ink and the square says the state; in dark they're its colour.
                        .text_color(chrome::state_word(state))
                        .child(status_dot(state))
                        .child(match (words, label) {
                            (false, _) => n.to_string(),
                            (true, "need you") if n == 1 => "1 needs you".to_owned(),
                            (true, _) => format!("{n} {label}"),
                        })
                        .when(state == AgentState::Working, |item| {
                            item.tooltip(chrome::tip_for("Go to the next agent that needs you", NextAttention))
                                .on_click(cx.listener(|this, _, window, cx| this.next_attention(window, cx)))
                        })
                        .when(state != AgentState::Working, |item| {
                            item.tooltip(chrome::tip("What each agent waits for: answer or go to it")).on_click(
                                cx.listener(|_, _, window, cx| {
                                    crate::agents::queue_view::open(cx.weak_entity(), window, cx);
                                }),
                            )
                        }),
                );
            }
            // The counts stand bare, as the tabs do, as tall as them.
            track.p_0().bg(gpui_kit::transparent_black())
        });
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(len(TITLEBAR_HEIGHT))
            // No padding of its own on the right: the window's gutter alone, so New agent's edge
            // lines up with the cards' below it.
            .child(empty("titlebar-lights").flex_none().w(len(TRAFFIC_LIGHTS_WIDTH)))
            // The repos, as a browser's tabs, then where the one showing works. The panels'
            // toggles and Settings are in the status bar, at the window's foot.
            // The tabs stand bare, each over its own bar, a little way from the window's buttons.
            // They alone shrink: those that don't fit scroll, and what's after them stays.
            .child(
                div()
                    .relative()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .ml(len(space::SPACE_3))
                    .gap(len(space::SPACE_2))
                    .child(tabs)
                    .child(Self::render_add_repo(cx))
                    .child(crate::shell::tour::target("tabs")),
            )
            .child(empty("titlebar-middle").flex_1())
            .children(
                activity.map(|counts| {
                    div().relative().flex_none().child(counts).child(crate::shell::tour::target("counts"))
                }),
            )
            .child(Self::render_assistants_button(cx))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(Self::render_automations_button(cx))
                    .child(crate::shell::tour::target("automations")),
            )
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(self.render_new_agent(cx))
                    .child(crate::shell::tour::on_control("new-agent")),
            )
    }

    /// Automations, beside New agent: their way in from the window. While runs did something since
    /// it was last opened, it carries a small filled square in the colour of the one that matters
    /// most, over the icon's corner (failed red, waiting for you or missed orange, at work blue,
    /// finished green),
    /// and its tooltip says which and when. Opening Automations clears it.
    pub(super) fn render_automations_button(cx: &mut Context<Self>) -> impl IntoElement {
        let news = crate::agents::routines_view::news();
        let now = crate::git::worktrees_view::now();
        let tip = news.as_ref().map_or_else(
            || "Automations".to_owned(),
            |news| news.words(|at| akyba_core::agents::routines::short_local_label(at, now)),
        );
        chrome::icon_button("automations", "calendar-clock", true)
            .relative()
            .size(len(titlebar_control()))
            .tooltip(chrome::tip_saying_for(tip, ShowRoutines))
            .children(news.and_then(|news| chrome::run_mark(news.state.mark())).map(|mark| {
                // Over the icon's top right corner, parted from it by a hairline in the title bar's
                // colour: the 12 icon sits 10 in from the button's corner, so the mark and its
                // ring, 8 square, sit 6 in to centre on the icon's corner.
                div()
                    .absolute()
                    .top(len(space::SPACE_2))
                    .right(len(space::SPACE_2))
                    .p(px(1.)) // off-scale: the ring is one pixel, as an edge is.
                    .bg(theme::color(color::GROUND))
                    .child(mark)
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                let folder = this.focused_checkout(cx);
                let repos = this.repos().to_vec();
                crate::agents::routines_view::open(cx.weak_entity(), folder, repos, window, cx);
            }))
    }

    /// Assistants, beside Automations: their way in from the window. While one needs you, said
    /// something unread, works or has a source failing, it carries that state's square over the
    /// icon's corner, as Automations' button does, and its tooltip names who.
    /// The tour lights it as the assistants' stop.
    pub(super) fn render_assistants_button(cx: &mut Context<Self>) -> impl IntoElement {
        div().relative().flex_none().child(Self::assistants_button(cx)).child(crate::shell::tour::target("assistants"))
    }

    fn assistants_button(cx: &mut Context<Self>) -> impl IntoElement {
        let rows = crate::assistants::shown(cx).0;
        let order = [AgentState::Error, AgentState::NeedsYou, AgentState::YourTurn, AgentState::Working];
        let most = order.into_iter().find_map(|state| {
            let who: Vec<&str> = rows
                .iter()
                .filter(|row| crate::assistants::window::line_state(row) == Some(state))
                .map(|row| row.name.as_str())
                .collect();
            (!who.is_empty()).then(|| (state, who.join(", ")))
        });
        let tip = most.as_ref().map_or_else(
            || "Assistants".to_owned(),
            |(state, who)| {
                let what = match state {
                    AgentState::Error => "can't read a source",
                    AgentState::NeedsYou => "needs you",
                    AgentState::YourTurn => "has news",
                    _ => "is working",
                };
                format!("Assistants: {who} {what}")
            },
        );
        chrome::icon_button("assistants", "inbox", true)
            .relative()
            .size(len(titlebar_control()))
            .tooltip(chrome::tip_saying_for(tip, ShowAssistants))
            .children(most.and_then(|(state, _)| chrome::run_mark(state)).map(|mark| {
                // Where Automations' button carries its square.
                div()
                    .absolute()
                    .top(len(space::SPACE_2))
                    .right(len(space::SPACE_2))
                    .p(px(1.)) // off-scale: the ring is one pixel, as an edge is.
                    .bg(theme::color(color::GROUND))
                    .child(mark)
            }))
            .on_click(|_, window, cx| crate::assistants::window::open(None, window, cx))
    }

    /// New terminals come from each pane's ⋯ (and ⌘N), repos from the ＋ after them. Starting an
    /// agent on new work, named or from a ticket, is the one primary action; its shortcut is in its
    /// tooltip, to keep the bar short. Its arrow holds the other ways to start agents: several at
    /// once, again, on a schedule.
    pub(super) fn render_new_agent(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // As tall as the tabs beside it.
        let height = len(titlebar_control());
        // A part of the button, with no fill of its own: like the primary button, it doesn't light
        // up under the pointer, so the gradient stays whole. The arrow looks pressed while its menu
        // is open.
        let part = |id: &'static str| div().id(id).flex().items_center().h(height).cursor_pointer();
        let open = self.open_menu == Some(OpenMenu::NewAgent);
        let more = part("new-agent-more")
            .px(len(space::SPACE_2))
            .rounded_r(theme::corner(radius::RADIUS_MD))
            .when(open, |part| part.bg(theme::tone(tone::SEPARATOR)))
            .child(chrome::icon("chevron-down", icon::MD, chrome::primary_ink()))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(OpenMenu::NewAgent, cx)));
        chrome::primary_surface(div())
            .flex()
            .items_center()
            .h(height)
            .rounded(theme::corner(radius::RADIUS_MD))
            .text_scale(text::LABEL)
            .font_weight(theme::weight(text::LABEL))
            .child(
                part("new-agent")
                    .px(len(space::SPACE_3))
                    .rounded_l(theme::corner(radius::RADIUS_MD))
                    .child("New agent")
                    .on_click(cx.listener(|this, _, window, cx| {
                        ticket_picker::open(cx.weak_entity(), this.tracker.connected(), window, cx);
                    })),
            )
            .child(div().flex_none().w(px(1.)).h(px(12.)).bg(chrome::primary_ink().opacity(0.3)))
            .child(self.with_menu(OpenMenu::NewAgent, more, cx))
    }

    /// The window's repos, after the panel toggles in the title bar's one toolbar: the selected
    /// one raised, ✕ on hover to take one out (its panes join the one showing). The ＋ after them
    /// (`render_add_repo`) adds one. With them, about how wide they are.
    #[profiling::function]
    pub(super) fn render_repo_tabs(&self, cx: &mut Context<Self>) -> (AnyElement, f32) {
        let removable = self.projects.len() > 1;
        let mut tabs = RepoTabs::default();
        for (index, project) in self.projects.iter().enumerate() {
            let current = *project == self.project;
            let selected = current && self.remote.is_none();
            // A repo whose agents wait for you says so, as a browser tab's title does, selected or not:
            // the mark stays while it's true, so selecting a tab never changes any tab's width.
            let states: Vec<AgentState> = self
                .groups_of(project)
                .iter()
                .filter_map(|task| self.pages.get(task))
                .flat_map(Layout::tabs)
                // The grid of the current repo isn't among the pages put aside, even while a linked
                // Mac's repo shows over it.
                .chain(current.then(|| self.layout.tabs()).into_iter().flatten())
                .map(|tab| self.tab_state(tab, cx))
                .collect();
            let waiting = [AgentState::NeedsYou, AgentState::YourTurn].into_iter().find(|state| states.contains(state));
            let name = project.file_name().map_or_else(|| "/".to_owned(), |name| name.to_string_lossy().into_owned());
            let picked = project.clone();
            let removed = project.clone();
            let menu_for = project.clone();
            // Each tab its own hover group, so only the one under the mouse shows its ✕.
            let group = gpui_kit::SharedString::from(format!("repo-{index}"));
            tabs.add(
                akyba_core::grid::titlebar::tab_width(&name, waiting.is_some()),
                selected,
                chrome::tab(("repo", index), selected)
                    .h(len(titlebar_control()))
                    .relative()
                    .group(group.clone())
                    .px(len(space::SPACE_3))
                    .text_color(theme::color(if selected { color::INK } else { color::INK_MUTED }))
                    .when_some(waiting, |item, state| item.child(status_dot(state)))
                    .child(name)
                    // On hover only, over the tab's end, so a hidden ✕ takes no room.
                    .when(removable, |item| {
                        item.child(chrome::tab_close(
                            group,
                            chrome::close_square(("remove-repo", index))
                                .tooltip(chrome::tip(
                                    "Close this repository here (its panes come back when you open it again)",
                                ))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_project(&removed, window, cx);
                                })),
                        ))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_project(picked.clone(), window, cx);
                    }))
                    // A right click offers the repo's actions, the repo showing first.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                            if this.project != menu_for || this.remote.is_some() {
                                this.select_project(menu_for.clone(), window, cx);
                            }
                            this.repo_menu_at = Some(event.position);
                            cx.notify();
                        }),
                    ),
            );
        }
        self.render_machine_tabs(&mut tabs, cx);
        // The tab showing comes into view when it's picked, and when the room or the tabs change.
        let room = self.tabs_scroll.bounds().size.width;
        if let Some(selected) = tabs.selected
            && self.tab_in_view.replace((selected, tabs.elements.len(), room)) != (selected, tabs.elements.len(), room)
        {
            self.tabs_scroll.scroll_to_item(selected);
        }
        let row = chrome::tab_row()
            .id("repo-tabs")
            .flex_shrink(1.)
            .min_w_0()
            .gap(len(space::SPACE_2))
            .overflow_x_scroll()
            .track_scroll(&self.tabs_scroll)
            .children(tabs.elements);
        (row.into_any_element(), tabs.width)
    }

    /// Adding a repo belongs with the repos, set apart so it doesn't read as one. Square: a track
    /// item is otherwise at least a full control wide.
    pub(super) fn render_add_repo(cx: &mut Context<Self>) -> impl IntoElement {
        chrome::track_item("add-repo", false)
            .flex_none()
            .size(len(titlebar_control()))
            .min_w(len(titlebar_control()))
            .child(chrome::icon("plus", icon::SM, theme::color(color::INK_MUTED)))
            .tooltip(chrome::tip_for("Add repository", OpenProject))
            .on_click(cx.listener(|_, _, window, cx| Self::open_project(window, cx)))
    }
}
