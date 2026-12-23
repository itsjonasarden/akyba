//! The grid of panes: laying it out, its dividers, scrolling, and dropping tabs on it.

use super::*;

impl Workspace {
    /// Focuses the terminal now in front. It's marked seen once it's used (typed or clicked in),
    /// or gone to on purpose: a repo switched to shows its panes as they were left, rings and all.
    pub(super) fn after_layout_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_root(window, cx);
        self.save_session(cx);
        self.reveal_focused(cx);
        // Hidden behind a linked Mac's repo, this Mac's grid changes without taking the keyboard.
        if self.remote.is_some() {
            cx.notify();
            return;
        }
        if let Some(front) = self.layout.focused_tab() {
            if self.renaming.is_none() {
                self.focus_pane_view(front, window, cx);
            }
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    pub(super) fn update_layout(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Layout),
    ) {
        change(&mut self.layout);
        self.after_layout_change(window, cx);
    }

    /// A pane's tab dropped on another pane's tab or middle: the two trade places.
    pub(super) fn drop_tab(&mut self, tab: TabId, cell: CellId, window: &mut Window, cx: &mut Context<Self>) {
        self.update_layout(window, cx, |layout| layout.swap(tab, cell));
    }

    /// Where a tab being dragged over `cell_id` would land. Every pane hears every move of a drag;
    /// only the one under the pointer answers.
    pub(super) fn track_drop(&mut self, cell_id: CellId, event: &DragMoveEvent<DraggedTab>, cx: &mut Context<Self>) {
        let target = event
            .bounds
            .contains(&event.event.position)
            .then(|| (cell_id, drop_side(event.bounds, event.event.position)));
        let mine = self.drop_target.is_some_and(|(cell, _)| cell == cell_id);
        if target.is_some() && self.drop_target != target {
            self.drop_target = target;
            cx.notify();
        } else if target.is_none() && mine {
            self.drop_target = None;
            cx.notify();
        }
    }

    /// A tab dropped on a pane: its pane moves to the side it landed, or trades places with it.
    pub(super) fn drop_on_pane(&mut self, tab: TabId, cell_id: CellId, window: &mut Window, cx: &mut Context<Self>) {
        let side = self.drop_target.filter(|(cell, _)| *cell == cell_id).and_then(|(_, side)| side);
        self.drop_target = None;
        match side {
            Some(side) => self.update_layout(window, cx, |layout| layout.split_with(tab, cell_id, side)),
            None => self.drop_tab(tab, cell_id, window, cx),
        }
    }

    #[profiling::function]
    pub(super) fn render_cell(&self, cell: &Cell, tour_pane: Option<CellId>, cx: &mut Context<Self>) -> AnyElement {
        let focused = self.layout.focused == Some(cell.id);
        let unseen_states: Vec<AgentState> =
            cell.tabs.iter().filter(|tab| self.unseen.contains(tab)).map(|tab| self.tab_state(*tab, cx)).collect();
        // Orange for anything waiting on you, a stopped turn included; green for a finished one; then
        // ink for the pane with the keyboard; blue while its agent works, as the iPhone shows it.
        let needs_you = unseen_states.iter().any(|state| matches!(state, AgentState::NeedsYou | AgentState::Error));
        let ring = if needs_you {
            chrome::glow_color(shadow::GLOW_NEEDS_YOU)
        } else if !unseen_states.is_empty() {
            chrome::glow_color(shadow::GLOW_YOUR_TURN)
        } else if focused && self.keyboard_in == Some(cell.active) {
            Some(chrome::keyboard_ring())
        } else if self.tab_state(cell.active, cx) == AgentState::Working {
            chrome::glow_color(shadow::GLOW_WORKING)
        } else {
            None
        };
        // Conversation mode draws the agent's conversation where its terminal would be.
        let shown = self.conversations.get(&cell.active).filter(|_| self.shows_conversation(cell.active, cx));
        let conversation = shown.is_some();
        let body: Option<AnyElement> = match shown {
            Some(conversation) => Some(conversation.clone().into_any_element()),
            // Cached: a pane redraws only when its own terminal changed (or the window refreshes, as
            // focus, appearance and font size do), not whenever another pane prints. Without it,
            // every byte in any pane laid out and painted every pane again.
            None => self
                .terminals
                .get(&cell.active)
                .cloned()
                .map(|view| view.cached(gpui_kit::StyleRefinement::default().size_full()).into_any_element()),
        };
        let cell_id: CellId = cell.id;
        // A panel like every other: the tabs in its strip, the terminal in its well.
        let active = cell.active;
        let pane = chrome::ringed_panel(ring)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.update_layout(window, cx, |layout| layout.focus_cell(cell_id));
                    // A click anywhere in a conversation (its turns, its header) gives the pane the
                    // keyboard, as a terminal takes it: its message box, unless what was clicked took
                    // it itself (a selection in a turn).
                    if let Some(conversation) =
                        this.conversations.get(&active).filter(|_| this.shows_conversation(active, cx)).cloned()
                        && !conversation.read(cx).holds_focus(window, cx)
                    {
                        window.focus(&conversation.read(cx).composer_focus(cx), cx);
                    }
                }),
            )
            .child(
                div()
                    .id(("tabs", cell_id.key()))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(len(space::SPACE_1))
                    .h(len(TAB_HEIGHT))
                    .child(
                        div()
                            .id(("tab-strip", cell_id.key()))
                            .flex()
                            .flex_1()
                            // Room for a few letters of the name, whatever the buttons beside it want.
                            .min_w(px(TAB_MIN_WIDTH))
                            .children((0..cell.tabs.len()).map(|index| self.render_tab(cell, index, cx)))
                            .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                                this.drop_tab(dragged.tab, cell_id, window, cx);
                            })),
                    )
                    .child(self.render_pane_actions(cell, tour_pane, cx)),
            )
            .children(self.render_limit_move(cell, cx).or_else(|| self.render_limit_offer(cell, cx)))
            .child(
                chrome::well()
                    .id(("body", cell_id.key()))
                    .map(|well| {
                        // A conversation sits one inset from every wall, its message box too.
                        if conversation {
                            well.p(len(space::SPACE_3))
                        } else {
                            well.pt(len(space::SPACE_3))
                                .pl(len(space::SPACE_4))
                                // Clear of the right border too: a terminal sized for a phone, wider
                                // than the pane, fills its area to the last pixel, and its colours
                                // would touch the line.
                                .pr(len(space::SPACE_2))
                                .pb(len(space::SPACE_1))
                        }
                    })
                    .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                        this.track_drop(cell_id, event, cx);
                    }))
                    .on_drop(cx.listener(move |this, dragged: &DraggedTab, window, cx| {
                        this.drop_on_pane(dragged.tab, cell_id, window, cx);
                    }))
                    .children(body)
                    .children(
                        self.drop_target
                            .filter(|(cell, _)| *cell == cell_id && cx.has_active_drag())
                            .map(|(_, side)| drop_preview(side)),
                    ),
            );
        // The tour's panes: the first one, and the agent's it picks.
        let first = self.layout.rows.first().and_then(|row| row.cells.first()).map(|first| first.id) == Some(cell.id);
        let pane = pane
            .when(first, |pane| pane.child(crate::shell::tour::on_panel("pane")))
            .when(tour_pane == Some(cell.id), |pane| pane.child(crate::shell::tour::on_panel("agent-pane")));
        // The ring is lit and still: nothing redraws a pane while it waits for you.
        let typing = focused && self.keyboard_in == Some(cell.active);
        let terminal = self.terminals.get(&cell.active).filter(|_| typing && !conversation).cloned();
        pane.child(crate::assistants::corner::watch_pane(typing, terminal)).into_any_element()
    }

    /// A divider between rows or cells: the grid's gap, draggable. A double click makes its two
    /// neighbours the same size.
    pub(super) fn render_divider(divider: GridDivider, vertical: bool, cx: &mut Context<Self>) -> AnyElement {
        let id = match divider {
            GridDivider::Rows(index) => ("row-divider", index as u64),
            GridDivider::Cells(row, index) => ("cell-divider", row.key() * 1000 + index as u64),
        };
        div()
            .id(id)
            .flex_none()
            .when(vertical, |d| d.w(len(chrome::pane_gap())).h_full().cursor(CursorStyle::ResizeLeftRight))
            .when(!vertical, |d| d.h(len(chrome::pane_gap())).w_full().cursor(CursorStyle::ResizeUpDown))
            .on_drag(divider, |_, _, _, cx| cx.new(|_| DividerPreview))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if event.click_count() != 2 {
                    return;
                }
                match divider {
                    GridDivider::Rows(index) => {
                        let sizes: Vec<f32> = this.layout.rows.iter().map(|row| row.size).collect();
                        this.layout.resize_rows(&even_divider(&sizes, index));
                    }
                    GridDivider::Cells(row_id, index) => {
                        let Some(row) = this.layout.rows.iter().find(|row| row.id == row_id) else { return };
                        let sizes: Vec<f32> = row.cells.iter().map(|cell| cell.size).collect();
                        this.layout.resize_cells(row_id, &even_divider(&sizes, index));
                    }
                }
                cx.notify();
            }))
            .into_any_element()
    }

    #[profiling::function]
    pub(super) fn render_grid(&self, cx: &mut Context<Self>) -> AnyElement {
        let maximized = self.layout.maximized;
        let row_sizes: Vec<f32> = self.layout.rows.iter().map(|row| row.size).collect();
        // As wide as the window, or wider when the panes would get too narrow to read; the window
        // then scrolls along it.
        let narrowest = self.grid_min_width(cx);
        let mut grid = div().id("grid").flex().flex_col().flex_none().w_full().min_w(px(narrowest)).on_drag_move(
            cx.listener(move |this, event: &DragMoveEvent<GridDivider>, _, cx| {
                if let GridDivider::Rows(index) = *event.drag(cx) {
                    let at =
                        f32::from(event.event.position.y - event.bounds.top()) / f32::from(event.bounds.size.height);
                    let sizes = move_divider(&row_sizes, index, at);
                    this.layout.resize_rows(&sizes);
                    cx.notify();
                }
            }),
        );
        // The pane the tour shows an agent in, found once for every pane's frame: it reads each pane's state.
        let tour_pane = self.tour_pane(cx);
        // A maximised pane stands back from the edges, so what it covers reads as hidden, not gone.
        if maximized.is_some() {
            grid = grid.p(len(space::SPACE_6));
        }
        for (row_index, row) in self.layout.rows.iter().enumerate() {
            let shown: Vec<&Cell> = row.cells.iter().filter(|cell| maximized.is_none_or(|id| id == cell.id)).collect();
            if shown.is_empty() {
                continue;
            }
            if row_index > 0 && maximized.is_none() {
                grid = grid.child(Self::render_divider(GridDivider::Rows(row_index - 1), false, cx));
            }
            let row_id = row.id;
            let cell_sizes: Vec<f32> = row.cells.iter().map(|cell| cell.size).collect();
            let mut row_element =
                div().id(("row", row_id.key())).flex().min_h_0().flex_basis(relative(0.)).on_drag_move(cx.listener(
                    move |this, event: &DragMoveEvent<GridDivider>, _, cx| {
                        if let GridDivider::Cells(dragged_row, index) = *event.drag(cx)
                            && dragged_row == row_id
                        {
                            let at = f32::from(event.event.position.x - event.bounds.left())
                                / f32::from(event.bounds.size.width);
                            let sizes = move_divider(&cell_sizes, index, at);
                            this.layout.resize_cells(row_id, &sizes);
                            cx.notify();
                        }
                    },
                ));
            row_element.style().flex_grow = Some(if maximized.is_some() { 1.0 } else { row.size });
            for (cell_index, cell) in shown.into_iter().enumerate() {
                if cell_index > 0 && maximized.is_none() {
                    row_element =
                        row_element.child(Self::render_divider(GridDivider::Cells(row_id, cell_index - 1), true, cx));
                }
                let mut cell_element = div()
                    .relative()
                    .flex()
                    .min_w_0()
                    .flex_basis(relative(0.))
                    .child(self.render_cell(cell, tour_pane, cx));
                cell_element.style().flex_grow = Some(if maximized.is_some() { 1.0 } else { cell.size });
                row_element = row_element.child(cell_element);
            }
            grid = grid.child(row_element);
        }
        let edges = self.render_hidden_calls(cx);
        div()
            .relative()
            .child(crate::shell::tour::on_panel(crate::shell::tour::GRID))
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(
                div()
                    .id("grid-scroll")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_x_scroll()
                    // A swipe that starts sideways stays sideways, so the terminals' own history
                    // doesn't drift while the grid moves, nor the grid while a history scrolls.
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.grid_scroll)
                    // Once a swipe (and its glide) stops, the grid settles with whole panes in sight.
                    .on_scroll(cx.listener(|this, _: &gpui_kit::ScrollEvent, _, cx| this.settle_grid_soon(cx)))
                    .child(grid),
            )
            .children(edges)
            .into_any_element()
    }

    /// How wide the grid must be at least so no pane is narrower than the setting asks: nothing
    /// while a pane is maximised or the setting squeezes them all in.
    pub(super) fn grid_min_width(&self, cx: &gpui_kit::App) -> f32 {
        let columns = self.settings.terminal.narrowest_pane;
        if !self.settings.terminal.scroll_grid || columns == 0 || self.layout.maximized.is_some() {
            return 0.;
        }
        let across = self.layout.rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
        let narrowest = f32::from(columns) * f32::from(akyba_terminal::element::cell_width(cx)) + PANE_FRAME;
        // From the window's width as last drawn, so it holds whole panes.
        let viewport = f32::from(self.grid_scroll.bounds().size.width);
        grid_scroll::content_width(viewport, across, narrowest, chrome::pane_gap())
    }

    /// Whether panes keep a readable width and the grid scrolls sideways, for its toggle.
    pub fn grid_scrolls(&self) -> bool {
        self.settings.terminal.scroll_grid
    }

    /// Turns the sideways-scrolling grid on or off; off, every pane is back in the window.
    pub(super) fn toggle_grid_scroll(&mut self, cx: &mut Context<Self>) {
        self.change_settings(|settings| settings.terminal.scroll_grid = !settings.terminal.scroll_grid, cx);
        if !self.settings.terminal.scroll_grid {
            self.grid_motion = None;
            self.grid_scroll.set_offset(point(px(0.), px(0.)));
        }
        cx.notify();
    }

    /// Where the grid's panes sit across it, from the window's width as last drawn and the layout
    /// as it is now, so a pane just added can be scrolled to before it's drawn.
    pub(super) fn grid_geometry(&self, cx: &gpui_kit::App) -> GridGeometry {
        let viewport = f32::from(self.grid_scroll.bounds().size.width);
        let width = viewport.max(self.grid_min_width(cx));
        let max = (width - viewport).max(0.);
        let scroll = (-f32::from(self.grid_scroll.offset().x)).clamp(0., max);
        let gap = chrome::pane_gap();
        let mut panes = Vec::new();
        for row in &self.layout.rows {
            let sizes: Vec<f32> = row.cells.iter().map(|cell| cell.size).collect();
            let spans = grid_scroll::spans(&sizes, width, gap);
            panes.extend(row.cells.iter().map(|cell| cell.id).zip(spans));
        }
        GridGeometry { viewport, scroll, max, panes }
    }

    /// Scrolls the grid so the focused pane is wholly in sight, when it isn't.
    pub(super) fn reveal_focused(&mut self, cx: &mut Context<Self>) {
        if let Some(focused) = self.layout.focused {
            self.reveal_pane(focused, cx);
        }
    }

    /// Scrolls the grid so `pane` is wholly in sight, when it isn't.
    pub(super) fn reveal_pane(&mut self, pane: CellId, cx: &mut Context<Self>) {
        let geometry = self.grid_geometry(cx);
        let Some(span) = geometry.span_of(pane) else { return };
        if let Some(to) = grid_scroll::reveal(span, geometry.scroll, geometry.viewport, geometry.max) {
            self.glide_grid(to, cx);
        }
    }

    /// Settles the grid on the nearest pane edge a moment after the last scroll: each scroll puts
    /// the wait off again, so a swipe and its momentum run out first.
    fn settle_grid_soon(&mut self, cx: &mut Context<Self>) {
        if !self.settings.terminal.scroll_grid || self.layout.maximized.is_some() {
            return;
        }
        self.grid_motion = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(SETTLE_AFTER_MS)).await;
            let _ = this.update(cx, |this, cx| {
                let geometry = this.grid_geometry(cx);
                if geometry.max <= 0. {
                    return;
                }
                let lefts: Vec<f32> = geometry.panes.iter().map(|(_, span)| span.left).collect();
                let to = grid_scroll::snap(&lefts, geometry.scroll, geometry.max);
                this.glide_grid(to, cx);
            });
        }));
    }

    /// Moves the grid to `to` (how far scrolled) in a few quick frames, easing out.
    pub(super) fn glide_grid(&mut self, to: f32, cx: &mut Context<Self>) {
        let from = -f32::from(self.grid_scroll.offset().x);
        if (to - from).abs() < 1. {
            self.grid_motion = None;
            return;
        }
        let handle = self.grid_scroll.clone();
        self.grid_motion = Some(cx.spawn(async move |this, cx| {
            for step in 1..=GLIDE_STEPS {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                let progress = f32::from(step) / f32::from(GLIDE_STEPS);
                let eased = 1. - (1. - progress).powi(3);
                handle.set_offset(point(px(-(from + (to - from) * eased)), handle.offset().y));
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        }));
    }

    /// What a pane would light its ring for, when it's out of sight: orange while an agent in it
    /// waits for you (seen or not, it's still stuck), green for a turn that ended unseen.
    pub(super) fn pane_call(&self, cell: &Cell, cx: &gpui_kit::App) -> Option<AgentState> {
        let states: Vec<(TabId, AgentState)> = cell.tabs.iter().map(|tab| (*tab, self.tab_state(*tab, cx))).collect();
        let waiting = states.iter().any(|(tab, state)| {
            *state == AgentState::NeedsYou || (*state == AgentState::Error && self.unseen.contains(tab))
        });
        if waiting {
            return Some(AgentState::NeedsYou);
        }
        states
            .iter()
            .any(|(tab, state)| *state == AgentState::YourTurn && self.unseen.contains(tab))
            .then_some(AgentState::YourTurn)
    }

    /// The grid's edges lit for agents scrolled out of sight past them, orange before green; a
    /// click shows the nearest of them.
    pub(super) fn render_hidden_calls(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.layout.maximized.is_some() {
            return Vec::new();
        }
        let geometry = self.grid_geometry(cx);
        if geometry.max <= 0. {
            return Vec::new();
        }
        // For each side: the most urgent call, and the nearest pane making it.
        let mut calls: [Option<(AgentState, CellId, f32)>; 2] = [None, None];
        for row in &self.layout.rows {
            for cell in &row.cells {
                let Some(span) = geometry.span_of(cell.id) else { continue };
                let Some(side) = grid_scroll::hidden_side(span, geometry.scroll, geometry.viewport) else { continue };
                let Some(call) = self.pane_call(cell, cx) else { continue };
                let (slot, distance) = match side {
                    Side::Left => (0, geometry.scroll - span.right),
                    Side::Right => (1, span.left - geometry.scroll - geometry.viewport),
                };
                let better = calls[slot].is_none_or(|(held, _, held_distance)| {
                    let urgent = call == AgentState::NeedsYou;
                    let held_urgent = held == AgentState::NeedsYou;
                    (urgent && !held_urgent) || (urgent == held_urgent && distance < held_distance)
                });
                if better {
                    calls[slot] = Some((call, cell.id, distance));
                }
            }
        }
        calls
            .into_iter()
            .enumerate()
            .filter_map(|(slot, call)| call.map(|(state, cell, _)| (slot == 1, state, cell)))
            .map(|(right, state, cell)| {
                let tip = if state == AgentState::NeedsYou {
                    "Show the agent waiting for you"
                } else {
                    "Show the agent that finished"
                };
                chrome::edge_glow(if right { "edge-right" } else { "edge-left" }, right, state_color(state))
                    .tooltip(chrome::tip(tip))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.update_layout(window, cx, |layout| layout.focus_cell(cell));
                    }))
                    .into_any_element()
            })
            .collect()
    }
}
