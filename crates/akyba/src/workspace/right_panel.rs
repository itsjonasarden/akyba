//! The panel on the right: its tabs, the tickets list and the simulator card.

use super::*;

impl Workspace {
    /// Where an agent's finger went on `udid`, for whoever shows that simulator.
    pub(super) fn simulator_marked(
        &mut self,
        udid: &str,
        mark: akyba_core::machines::simulator::Mark,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.sidebar_simulator.view.clone().filter(|view| view.read(cx).udid() == Some(udid)) {
            view.update(cx, |view, cx| view.mark(mark, cx));
        }
        crate::phone::simulator_touched(udid, mark, cx);
    }

    /// Each chosen simulator's tab, for phones.
    pub fn simulator_tabs(&self) -> Vec<(String, TabId)> {
        self.simulators.iter().map(|(tab, (udid, _))| (udid.clone(), *tab)).collect()
    }

    /// Opens the Simulator menu of the pane in front: which simulator its agent may use.
    pub(super) fn choose_simulator(&mut self, cx: &mut Context<Self>) {
        let Some(cell) = self.layout.focused else { return };
        self.read_simulators(cx);
        self.open_menu = Some(OpenMenu::Simulator(cell));
        cx.notify();
    }

    /// Reads which simulators are booted, for the Simulator menu, off the main thread.
    pub(super) fn read_simulators(&mut self, cx: &mut Context<Self>) {
        self.booted_simulators = None;
        // Linked Macs' come with their answers; the menu lists them as they're heard.
        crate::machines::ask_all_simulators(cx);
        let read = cx.background_spawn(async { crate::machines::simulator::list() });
        cx.spawn(async move |this, cx| {
            let booted = read.await;
            let _ = this.update(cx, |this, cx| {
                this.booted_simulators = Some(booted);
                cx.notify();
            });
        })
        .detach();
    }

    /// Deletes the simulators Akyba made, as it quits; a crash leaves them to the next start.
    pub(super) fn delete_made_simulators(&mut self) {
        for udid in self.made_simulators.drain() {
            crate::machines::simulator::delete_owned(&udid);
        }
    }

    /// Makes a fresh simulator for `tab` and gives it to its agent once it has booted; it's deleted
    /// when the pane closes.
    pub(super) fn new_simulator(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if !self.making_simulator.insert(tab) {
            return;
        }
        self.open_menu = None;
        let checkout = self.checkouts.get(&tab).map(|checkout| checkout.root.clone());
        let folder = checkout.unwrap_or_else(|| self.root.clone());
        let repo = git::main_worktree(&folder).unwrap_or(folder);
        let name = repo.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let made = cx.background_spawn(async move { crate::machines::simulator::create_fresh(&name) });
        cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.making_simulator.remove(&tab);
                match made {
                    Ok((udid, name)) => {
                        this.made_simulators.insert(udid.clone());
                        if this.terminals.contains_key(&tab) {
                            this.set_simulator(tab, Some((udid, name)), cx);
                        } else {
                            // The pane closed while it booted.
                            this.made_simulators.remove(&udid);
                            cx.background_spawn(async move { crate::machines::simulator::delete_owned(&udid) })
                                .detach();
                        }
                    }
                    Err(why) => this.note(tab, &why, cx),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Gives `tab`'s agent `chosen` (a UDID and name), taking it from any other tab, or none.
    pub(super) fn set_simulator(&mut self, tab: TabId, chosen: Option<(String, String)>, cx: &mut Context<Self>) {
        // A simulator Akyba made for this pane, given up for another, is deleted.
        if let Some((held, _)) = self.simulators.get(&tab).cloned()
            && chosen.as_ref().map(|(udid, _)| udid) != Some(&held)
            && self.made_simulators.remove(&held)
        {
            cx.background_spawn(async move { crate::machines::simulator::delete_owned(&held) }).detach();
        }
        if let Some((udid, name)) = chosen {
            self.simulators.retain(|_, (held, _)| *held != udid);
            self.simulators.insert(tab, (udid, name));
            // Chosen to be seen: it shows beside the pane.
            self.show_simulator_of(tab, cx);
        } else {
            self.simulators.remove(&tab);
            if self.sidebar_simulator.tab == Some(tab) {
                self.sidebar_simulator.view = None;
            }
        }
        self.open_menu = None;
        cx.notify();
    }

    /// Shows the pane in front's simulator in the right panel, or brings back the one put away when
    /// that pane has none.
    /// The simulator the right panel shows, when it shows one with a screen: what the simulator's
    /// controls and their shortcuts act on.
    pub(super) fn shown_simulator(
        &self,
        cx: &gpui_kit::App,
    ) -> Option<Entity<crate::machines::simulator_view::SimulatorView>> {
        let shown = &self.sidebar_simulator;
        let view = shown.view.clone().filter(|_| !shown.hidden && self.on_simulator_tab())?;
        view.read(cx).has_screen().then_some(view)
    }

    /// Does `act` on the simulator shown, when there is one.
    pub(super) fn on_simulator(
        &mut self,
        cx: &mut Context<Self>,
        act: fn(
            &mut crate::machines::simulator_view::SimulatorView,
            &mut Context<crate::machines::simulator_view::SimulatorView>,
        ),
    ) {
        if let Some(view) = self.shown_simulator(cx) {
            view.update(cx, act);
        }
    }

    pub(super) fn show_simulator(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.focused_tab().filter(|tab| self.simulators.contains_key(tab)) {
            self.show_simulator_of(tab, cx);
        } else if !self.simulators.is_empty() {
            self.open_simulator_tab(cx);
        }
    }

    /// Shows `tab`'s simulator in the right panel's Simulator tab, pinned or not: asked for, it's what
    /// the person wants to see.
    pub(super) fn show_simulator_of(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.open_simulator_tab(cx);
        self.sidebar_simulator.tab = Some(tab);
        self.load_sidebar_simulator(cx);
        cx.notify();
    }

    /// Follows focus: the sidebar switches to the focused pane's simulator when it has one and the
    /// shown one isn't pinned. A pane without one leaves the shown one in place.
    pub(super) fn follow_simulator(&mut self, cx: &mut Context<Self>) {
        let shown = &self.sidebar_simulator;
        if shown.pinned || shown.hidden {
            return;
        }
        if let Some(tab) = self.focused_tab().filter(|tab| self.simulators.contains_key(tab))
            && shown.tab != Some(tab)
        {
            self.sidebar_simulator.tab = Some(tab);
        }
        self.load_sidebar_simulator(cx);
    }

    /// Reads the shown pane's simulator (its name, iOS and screen size) and puts it in the view, unless
    /// the view already shows it or it's being read.
    pub(super) fn load_sidebar_simulator(&mut self, cx: &mut Context<Self>) {
        let Some(udid) =
            self.sidebar_simulator.tab.and_then(|tab| self.simulators.get(&tab)).map(|(udid, _)| udid.clone())
        else {
            return;
        };
        let showing = self.sidebar_simulator.view.as_ref().and_then(|view| view.read(cx).udid().map(str::to_owned));
        if showing.as_deref() == Some(udid.as_str()) || self.sidebar_simulator.reading.as_deref() == Some(udid.as_str())
        {
            return;
        }
        // A linked Mac's is known from what it last said; no need to read this Mac's.
        if let Some((_, simulator)) =
            crate::machines::simulators_there(cx).into_iter().find(|(_, simulator)| simulator.udid == udid)
        {
            self.put_sidebar_simulator(Some(simulator), cx);
            return;
        }
        self.sidebar_simulator.reading = Some(udid.clone());
        let read = cx.background_spawn(async move {
            crate::machines::simulator::list().into_iter().find(|simulator| simulator.udid == udid)
        });
        cx.spawn(async move |this, cx| {
            let simulator = read.await;
            let _ = this.update(cx, |this, cx| {
                this.sidebar_simulator.reading = None;
                this.put_sidebar_simulator(simulator, cx);
            });
        })
        .detach();
    }

    /// Shows `simulator` in the right panel's view, made when there's none yet.
    pub(super) fn put_sidebar_simulator(&mut self, simulator: Option<Simulator>, cx: &mut Context<Self>) {
        if let Some(view) = self.sidebar_simulator.view.clone() {
            view.update(cx, |view, cx| view.show(simulator, cx));
        } else {
            let view = cx.new(|cx| crate::machines::simulator_view::SimulatorView::new(simulator, cx));
            self.sidebar_simulator.view = Some(view);
        }
        cx.notify();
    }

    /// Opens the right panel on its Simulator tab, the simulator back in view; a maximised pane would
    /// cover the panel, so it's restored.
    pub(super) fn open_simulator_tab(&mut self, cx: &mut Context<Self>) {
        self.sidebar_simulator.hidden = false;
        self.layout.maximized = None;
        self.panels.tickets = true;
        self.remember_panels(cx);
        self.choose_right_tab(true, cx);
    }

    /// Picks the right panel's tab, remembered for next time.
    pub fn choose_right_tab(&mut self, simulator: bool, cx: &mut Context<Self>) {
        if self.settings.simulator_tab != simulator {
            self.change_settings(|settings| settings.simulator_tab = simulator, cx);
        }
        if let Some(tickets) = &self.tickets_view {
            tickets.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    /// Whether the right panel has a Simulator tab: a simulator is chosen for some pane and not put
    /// away.
    pub fn simulator_tab_applies(&self) -> bool {
        !self.simulators.is_empty() && !self.sidebar_simulator.hidden
    }

    /// Whether the right panel has its tickets: a tracker is connected, or there's nothing else to
    /// show (it then says how to connect one).
    pub(super) fn tickets_tab_apply(&self) -> bool {
        self.tracker.connected() || !self.simulator_tab_applies()
    }

    /// Whether the right panel is on its Simulator tab: the one remembered when both apply.
    pub fn on_simulator_tab(&self) -> bool {
        self.simulator_tab_applies() && (self.settings.simulator_tab || !self.tickets_tab_apply())
    }

    /// The right panel's two tabs, Your issues and Simulator, when both apply.
    pub fn render_right_tabs(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !(self.simulator_tab_applies() && self.tickets_tab_apply()) {
            return None;
        }
        let on_simulator = self.on_simulator_tab();
        let tab = |label: &'static str, simulator: bool, cx: &mut Context<Self>| {
            // As the sidebar's Files | Changes: equal halves of the row, labels centred.
            chrome::tab(label, on_simulator == simulator)
                .flex_1()
                .px(len(space::SPACE_4))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_right_tab(simulator, cx)))
        };
        Some(
            // As far under the card's 1pt edge as the sidebar's row stands under its 1pt section
            // line: the card's padding counts its edge, the sidebar's gap doesn't.
            chrome::tab_row()
                .w_full()
                .mt(px(1.)) // off-scale: the 1pt card edge the sidebar's section line matches
                .child(tab("Your issues", false, cx))
                .child(tab("Simulator", true, cx))
                .into_any_element(),
        )
    }

    /// The right panel: the tickets, or the simulator on its tab, measured as it's drawn for the
    /// simulator's screen.
    pub(super) fn render_right_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let content = if self.on_simulator_tab() {
            self.render_simulator_card(window, cx)?
        } else {
            self.tickets_view.clone()?.into_any_element()
        };
        Some(content)
    }

    /// The right panel's top: its two tabs when both apply, nothing else on their row; else, for the
    /// tickets alone, their title.
    pub fn render_right_head(&self, title: Option<&'static str>, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.render_right_tabs(cx).or_else(|| {
            title.map(|title| {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(len(chrome::CONTROL_HEIGHT))
                    .pl(len(space::SPACE_2))
                    .text_scale(text::LABEL)
                    .font_weight(theme::weight(text::LABEL))
                    .child(title)
                    .into_any_element()
            })
        })
    }

    /// The Simulator tab: the tabs when the tickets have one too, a row with the simulator's name and
    /// the pane it belongs to as a tag (its iOS in a tooltip), Home, the pin and ×, then the screen
    /// centred in the room under it at the phone's proportions, as large as fits.
    /// What the Simulator tab tags its simulator with: the linked Mac it's on, else the pane it's for.
    pub(super) fn simulator_tag(
        &self,
        tab: TabId,
        view: &Entity<crate::machines::simulator_view::SimulatorView>,
        cx: &mut Context<Self>,
    ) -> String {
        let machine = view.read(cx).simulator().and_then(|simulator| simulator.machine);
        match machine.and_then(|key| crate::machines::name_of(key, cx)) {
            Some(machine) => machine,
            None => self.tab_name(tab, cx),
        }
    }

    /// Under the simulator's screen, its buttons in one track, as on the phone: Home, Lock, a
    /// screenshot and typing, each with its words when the panel has room for all of them, else its
    /// icon alone (its tooltip says it then). They wait for the screen.
    pub(super) fn render_simulator_controls(
        view: &Entity<crate::machines::simulator_view::SimulatorView>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        const BUTTONS: [(&str, &str, &str); 4] = [
            ("simulator-home", "house", "Home"),
            ("simulator-lock", "lock", "Lock"),
            ("simulator-screenshot", "camera", "Screenshot"),
            ("simulator-type", "keyboard", "Type"),
        ];
        let (enabled, typing, room) = {
            let read = view.read(cx);
            (read.has_screen(), read.is_typing(window), read.room())
        };
        // The track's own padding and its edge's from the card's.
        let needed: Pixels = BUTTONS.iter().map(|(_, _, words)| chrome::track_button_width(words, cx)).sum::<Pixels>()
            + px(space::SPACE_1 * 4.);
        let words = room.is_none_or(|room| room >= needed);
        let button = |(id, name, label): (&'static str, &'static str, &'static str), pressed: bool| {
            chrome::track_button(id, name, words.then_some(label), pressed, enabled).flex_grow(1.)
        };
        let (home, lock, shot) = (view.clone(), view.clone(), view.clone());
        let typed = view.clone();
        chrome::track()
            .mx(len(space::SPACE_1))
            .child(button(BUTTONS[0], false).tooltip(chrome::tip_for("Home", SimulatorHome)).when(enabled, |button| {
                button.on_click(move |_, _, cx| home.update(cx, crate::machines::simulator_view::SimulatorView::home))
            }))
            .child(button(BUTTONS[1], false).tooltip(chrome::tip_for("Lock or wake", SimulatorLock)).when(
                enabled,
                |button| {
                    button
                        .on_click(move |_, _, cx| lock.update(cx, crate::machines::simulator_view::SimulatorView::lock))
                },
            ))
            .child(
                button(BUTTONS[2], false)
                    .tooltip(chrome::tip_for("Screenshot to Downloads and the clipboard", SimulatorScreenshot))
                    .when(enabled, |button| {
                        button.on_click(move |_, _, cx| {
                            shot.update(cx, crate::machines::simulator_view::SimulatorView::screenshot);
                        })
                    }),
            )
            .child(
                button(BUTTONS[3], typing)
                    .tooltip(chrome::tip("Type into the app: your keys go to the simulator"))
                    .when(enabled, |button| {
                        button.on_click(move |_, window, cx| typed.update(cx, |view, cx| view.type_into(window, cx)))
                    }),
            )
    }

    /// Where the screenshot went, for a while, and the way to it.
    pub(super) fn render_screenshot_notice(path: std::path::PathBuf) -> impl IntoElement + use<> {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_2))
            .h(len(chrome::CONTROL_HEIGHT))
            .pl(len(space::SPACE_2))
            .pr(len(space::SPACE_1))
            .text_scale(text::LABEL)
            .text_color(theme::color(color::INK))
            .child(chrome::icon("check", icon::SM, theme::color(color::GREEN)))
            .child(div().flex_1().min_w_0().truncate().child("Saved to Downloads"))
            .child(chrome::quiet_button("simulator-shot-finder", "Show in Finder").on_click(move |_, _, _| {
                let _ = std::process::Command::new("open").arg("-R").arg(&path).spawn();
            }))
    }

    pub(super) fn render_simulator_card(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = &self.sidebar_simulator;
        let tab = shown.tab?;
        let view = shown.view.clone()?;
        let (name, runtime, said) = {
            let read = view.read(cx);
            let simulator = read.simulator()?;
            (simulator.name.clone(), simulator.runtime.clone(), read.said().map(str::to_owned))
        };
        let tag = self.simulator_tag(tab, &view, cx);
        let pinned = shown.pinned;
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_1))
            .h(len(chrome::CONTROL_HEIGHT))
            .pl(len(space::SPACE_2))
            .child(
                div()
                    .id("simulator-name")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_scale(text::LABEL)
                    .font_weight(theme::weight(text::LABEL))
                    .text_color(theme::color(color::INK))
                    // The device's name whole; the pane's tag is what's cut when the panel is narrow.
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(len(space::SPACE_2))
                            .min_w_0()
                            .child(div().flex_none().child(name))
                            .child(chrome::tag(tag).flex_shrink(1.).min_w_0().truncate()),
                    )
                    .tooltip(crate::chrome::tip_saying(runtime)),
            )
            .child(
                chrome::icon_button("simulator-pin", "pin", true)
                    .when(pinned, |button| button.bg(theme::fill_pressed()))
                    .tooltip(chrome::tip(if pinned { "Follow the focused agent" } else { "Keep this simulator" }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sidebar_simulator.pinned = !this.sidebar_simulator.pinned;
                        cx.notify();
                    })),
            )
            .child(
                chrome::corner_button("simulator-hide", "x", false)
                    .tooltip(chrome::tip_for("Close the simulator view (it keeps running)", ShowSimulator))
                    .on_click(cx.listener(|this, _, _, cx| this.close_simulator_tab(cx))),
            );
        let saved = view.read(cx).saved().map(std::path::Path::to_path_buf);
        let shape = view.read(cx).simulator().map(|simulator| (simulator.width, simulator.height));
        let controls = Self::render_simulator_controls(&view, window, cx);
        // The screen as tall as its width asks, with the room the view keeps round it, shrinking when
        // the panel is shorter; the screen and its controls stay together, centred in what's left.
        let around = f64::from(2. * (space::SPACE_1 + 1.));
        let ratio = shape.map_or(1., |(width, height)| to_f32((width + around) / (height + around).max(1.)));
        let body = div().w_full().aspect_ratio(ratio).flex_shrink(1.).min_h_0().child(view);
        let stage = div()
            .flex()
            .flex_col()
            .justify_center()
            .flex_1()
            .min_h_0()
            .gap(len(space::SPACE_1))
            .child(body)
            .children(saved.map(Self::render_screenshot_notice))
            .child(controls);
        let card = chrome::panel()
            .pb(len(space::SPACE_1))
            .gap(len(space::SPACE_1))
            .children(self.render_right_head(None, cx))
            .child(row)
            .children(said.map(|said| chrome::problem(said).px(len(space::SPACE_2)).text_scale(text::META)))
            .child(stage);
        Some(card.into_any_element())
    }

    /// × on the Simulator tab: the view closes (the simulator keeps running), back to the tickets, or
    /// the panel closes when they have no tab.
    pub(super) fn close_simulator_tab(&mut self, cx: &mut Context<Self>) {
        self.sidebar_simulator.hidden = true;
        if !self.tracker.connected() {
            self.panels.tickets = false;
            self.remember_panels(cx);
        }
        self.choose_right_tab(false, cx);
    }

    /// For a spike: makes a fresh simulator for the pane in front, as New simulator would.
    pub fn spike_new_simulator(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.focused_tab() {
            self.new_simulator(tab, cx);
        }
    }

    /// For a spike: gives the pane in front the booted simulator `udid`, once it's read, when it
    /// has none.
    pub fn spike_simulator(&mut self, udids: &str, cx: &mut Context<Self>) {
        let tabs: Vec<TabId> = self.layout.tabs().filter(|tab| !self.simulators.contains_key(tab)).collect();
        let free: Vec<String> = udids
            .split(',')
            .filter(|udid| !self.simulators.values().any(|(held, _)| held == udid))
            .map(str::to_owned)
            .collect();
        if tabs.is_empty() || free.is_empty() {
            return;
        }
        let read = cx.background_spawn(async { crate::machines::simulator::list() });
        let there: Vec<Simulator> =
            crate::machines::simulators_there(cx).into_iter().map(|(_, simulator)| simulator).collect();
        cx.spawn(async move |this, cx| {
            let mut found = read.await;
            found.extend(there);
            let _ = this.update(cx, |this, cx| {
                for (tab, udid) in tabs.into_iter().zip(free) {
                    if let Some(simulator) = found.iter().find(|simulator| simulator.udid == udid) {
                        this.set_simulator(tab, Some((simulator.udid.clone(), simulator.name.clone())), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// For a spike: pins the simulator shown, or closes its view.
    pub fn spike_sidebar_simulator(&mut self, pinned: bool, hidden: bool, cx: &mut Context<Self>) {
        self.sidebar_simulator.pinned = pinned;
        self.sidebar_simulator.hidden = hidden;
        cx.notify();
    }

    /// The pane's simulator, when one is chosen: its name, blue while the agent uses it. A click
    /// opens the Simulator menu.
    pub(super) fn render_simulator_chip(&self, cell: &Cell, cx: &mut Context<Self>) -> Option<AnyElement> {
        let making = self.making_simulator.contains(&cell.active).then(|| "Making a simulator…".to_owned());
        let name = self.simulators.get(&cell.active).map(|(_, name)| name.clone()).or(making)?;
        let which = OpenMenu::Simulator(cell.id);
        let busy = self.simulator_busy.contains_key(&cell.active) || self.making_simulator.contains(&cell.active);
        let tint = if busy { color::BLUE } else { color::INK_MUTED };
        Some(
            div()
                .id(("simulator-chip", cell.id.key()))
                .flex()
                .flex_none()
                .items_center()
                .gap(len(space::SPACE_1))
                .h(len(TAB_HEIGHT))
                .px(len(space::SPACE_2))
                .rounded(theme::corner(radius::RADIUS_SM))
                .cursor_pointer()
                .text_scale(text::META)
                .font_weight(FontWeight::MEDIUM)
                .text_color(if busy { theme::word(color::BLUE) } else { theme::color(color::INK_MUTED) })
                .hover(|s| s.bg(theme::fill_hover()))
                .when(self.open_menu == Some(which), |chip| chip.bg(theme::fill_pressed()))
                .child(chrome::icon("smartphone", icon::SM, theme::color(tint)))
                .child(name)
                .tooltip(chrome::tip_for("The simulator this pane's agent can use", ChooseSimulator))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.open_menu != Some(which) {
                        this.read_simulators(cx);
                    }
                    this.toggle_menu(which, cx);
                }))
                .into_any_element(),
        )
    }

    /// The Simulator menu's lines: the booted simulators, the one chosen ticked, and none.
    pub(super) fn simulator_facts(&self, cell: CellId, cx: &mut Context<Self>) -> Vec<menu::Fact> {
        let Some(tab) = self.layout.cell(cell).map(|cell| cell.active) else { return Vec::new() };
        let chosen = self.simulators.get(&tab).map(|(udid, _)| udid.clone());
        let tick = || chrome::icon("circle-check", icon::SM, theme::color(color::BLUE));
        let mut facts = Vec::new();
        // This Mac's, then each linked Mac's with its name.
        let there = crate::machines::simulators_there(cx);
        let listed: Option<Vec<(Option<String>, Simulator)>> = self.booted_simulators.as_ref().map(|booted| {
            let here = booted.iter().map(|simulator| (None, simulator.clone()));
            here.chain(there.into_iter().map(|(machine, simulator)| (Some(machine), simulator))).collect()
        });
        match &listed {
            None => facts.push(menu::Fact::new(faint("smartphone"), "Looking for simulators…")),
            Some(booted) if booted.is_empty() => facts.push(
                menu::Fact::new(faint("smartphone"), "No simulator is running")
                    .detail("Start one in Xcode or Simulator, then choose it here"),
            ),
            Some(booted) => {
                for (machine, simulator) in booted {
                    let on = chosen.as_deref() == Some(simulator.udid.as_str());
                    let elsewhere = !on && self.simulators.values().any(|(udid, _)| *udid == simulator.udid);
                    let mut detail = simulator.runtime.clone();
                    if let Some(machine) = machine {
                        detail = format!("{detail} · {machine}");
                    }
                    if elsewhere {
                        detail = format!("{detail} · another pane's");
                    }
                    let mark = if on { tick().into_any_element() } else { faint("smartphone").into_any_element() };
                    let (workspace, picked) = (cx.weak_entity(), (simulator.udid.clone(), simulator.name.clone()));
                    facts.push(menu::Fact::new(mark, simulator.name.clone()).detail(detail).act(move |_, cx| {
                        let _ = workspace.update(cx, |this, cx| this.set_simulator(tab, Some(picked.clone()), cx));
                    }));
                }
            }
        }
        // A crossed square, the size the tick and the phone read at (a bare × reads smaller).
        let workspace = cx.weak_entity();
        let making = self.making_simulator.contains(&tab);
        facts.push(
            menu::Fact::new(faint("square-plus"), if making { "Making a simulator…" } else { "New simulator" })
                .detail("A fresh iPhone, deleted when the pane closes")
                .act(move |_, cx| {
                    let _ = workspace.update(cx, |this, cx| this.new_simulator(tab, cx));
                }),
        );
        let mark = if chosen.is_none() { tick().into_any_element() } else { faint("circle-x").into_any_element() };
        let workspace = cx.weak_entity();
        facts.push(menu::Fact::new(mark, "None").detail("The agent can't touch a simulator").act(move |_, cx| {
            let _ = workspace.update(cx, |this, cx| this.set_simulator(tab, None, cx));
        }));
        facts
    }
}
