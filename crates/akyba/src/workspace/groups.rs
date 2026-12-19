//! Groups of panes: making, naming, moving and sorting them, and the menus that do it.

use super::*;

impl Workspace {
    /// Shows `group`'s grid in place of the one showing, and makes its repo the selected one.
    pub fn show_group(&mut self, group: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != group {
            // Each group keeps its own open files, as it keeps its own grid.
            let next = self.editors.remove(&group).unwrap_or_else(|| Self::new_editor(window, cx));
            let hidden = std::mem::replace(&mut self.editor, next);
            self.editors.insert(self.page.clone(), hidden);
            let editor = self.editor.clone();
            self.status_bar.update(cx, |bar, cx| bar.set_editor(editor, cx));
        }
        self.show_page(&group);
        self.project = self.repo_of_group(&group);
        self.last_group.insert(self.project.clone(), group);
        if !self.roots.contains_key(&self.project) {
            let views = Self::root_views(&self.project, window, cx);
            self.roots.insert(self.project.clone(), views);
        }
        self.root = self.project.clone();
        let root = self.root.clone();
        self.status_bar.update(cx, |bar, cx| bar.set_root(&root, cx));
        self.refresh_pull_requests_view(window, cx);
        cx.notify();
    }

    /// The repo a group is of: itself for a repo's Ungrouped.
    pub(super) fn repo_of_group(&self, group: &Path) -> PathBuf {
        if let Some(known) = self.groups.iter().find(|known| known.key == group) {
            return known.repo.clone();
        }
        self.projects.iter().find(|repo| *repo == group).cloned().unwrap_or_else(|| self.project.clone())
    }

    /// Every group's grid: the one showing, then those put aside.
    pub(super) fn group_grids(&self) -> Vec<(PathBuf, &Layout)> {
        std::iter::once((self.page.clone(), &self.layout))
            .chain(self.pages.iter().map(|(group, grid)| (group.clone(), grid)))
            .collect()
    }

    /// A repo's groups in the sidebar's order: its Ungrouped, then its groups as they were made.
    pub(super) fn groups_of(&self, repo: &Path) -> Vec<PathBuf> {
        std::iter::once(repo.to_owned())
            .chain(self.groups.iter().filter(|group| group.repo == repo).map(|group| group.key.clone()))
            .collect()
    }

    /// A group's name; a repo's Ungrouped is "Ungrouped".
    pub(super) fn group_name(&self, group: &Path) -> String {
        self.groups
            .iter()
            .find(|known| known.key == group)
            .map_or_else(|| "Ungrouped".to_owned(), |known| known.name.clone())
    }

    /// The group whose grid holds `tab`.
    pub(super) fn group_of(&self, tab: TabId) -> Option<PathBuf> {
        self.group_grids().into_iter().find(|(_, grid)| grid.tabs().any(|t| t == tab)).map(|(group, _)| group)
    }

    /// Whether `group` is one of this window's groups.
    pub fn has_group(&self, group: &Path) -> bool {
        self.groups.iter().any(|known| known.key == group)
    }

    /// Moves `tab` into `group`, or into its repo's Ungrouped with none: for a phone.
    pub fn move_to_group_or_ungrouped(
        &mut self,
        tab: TabId,
        group: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(from) = self.group_of(tab) else { return false };
        let to = match group {
            Some(group) if self.has_group(&group) => group,
            Some(_) => return false,
            None => self.repo_of_group(&from),
        };
        self.move_to_group(tab, to, window, cx);
        true
    }

    /// The pane's group, in its ⋯ (and on a right click): the other groups to move it to, a new one,
    /// and out of its group when it's in one.
    pub(super) fn group_facts(&self, cell: CellId, cx: &mut Context<Self>) -> Vec<menu::Fact> {
        let Some(tab) = self.layout.cell(cell).map(|cell| cell.active) else { return Vec::new() };
        let mark = |name: &'static str| chrome::icon(name, icon::SM, theme::color(color::INK_MUTED));
        let weak = cx.weak_entity();
        let mut facts = vec![menu::Fact::heading("Add to group")];
        for group in self.groups_of(&self.project).into_iter().skip(1).filter(|group| *group != self.page) {
            let (weak, name) = (weak.clone(), self.group_name(&group));
            facts.push(menu::Fact::new(mark("layers"), name).act(move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.move_to_group(tab, group.clone(), window, cx));
            }));
        }
        let made = weak.clone();
        facts.push(menu::Fact::new(mark("plus"), "New group…").act(move |window, cx| {
            let _ = made.update(cx, |_, cx| {
                Self::ask_group_name(
                    String::new(),
                    move |this, group, window, cx| this.move_to_group(tab, group, window, cx),
                    window,
                    cx,
                );
            });
        }));
        if self.page != self.project {
            let ungrouped = self.project.clone();
            facts.push(menu::Fact::new(mark("x"), "Remove from group").act(move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.move_to_group(tab, ungrouped.clone(), window, cx));
            }));
        }
        facts
    }

    /// The selected repo's groups for New agent's chip: each one's key, name, and whether it's the
    /// repo's Ungrouped.
    pub fn group_choices(&self) -> Vec<(PathBuf, String, bool)> {
        self.groups_of(&self.project)
            .into_iter()
            .map(|group| {
                let name = self.group_name(&group);
                let ungrouped = group == self.project;
                (group, name, ungrouped)
            })
            .collect()
    }

    /// The group New agent starts in (its name), and whether the work gets a group of its own.
    pub fn group_choice(&self) -> (String, bool) {
        (self.group_name(&self.page), self.next_work_in == Destination::NewGroup)
    }

    /// Sets where New agent starts the work: in the group showing, or a new one.
    pub fn choose_destination(&mut self, destination: Destination, cx: &mut Context<Self>) {
        self.next_work_in = destination;
        cx.notify();
    }

    /// When New agent chose a group of its own for the work: makes it, named `name`, and shows it,
    /// so the work starts there.
    pub(super) fn group_for_work(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.next_work_in) == Destination::NewGroup {
            let name = akyba_core::grid::groups::name(name).unwrap_or_else(|| "New group".to_owned());
            let group = self.new_group(name, cx);
            self.show_group(group, window, cx);
        }
    }

    /// Shows the selected repo's next (or previous) group.
    pub(super) fn cycle_group(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((key, repo)) = self.remote.clone() {
            let ids = Self::remote_groups(key, &repo, cx).into_iter().map(|(id, _)| Some(id));
            let groups: Vec<Option<String>> = std::iter::once(None).chain(ids).collect();
            if let Some(group) = akyba_core::grid::groups::next(&groups, &self.remote_group, forward) {
                self.show_remote_group(group, window, cx);
            }
            return;
        }
        let groups = self.groups_of(&self.project);
        if let Some(group) = akyba_core::grid::groups::next(&groups, &self.page, forward) {
            self.go_to_group(group, window, cx);
        }
    }

    /// Whether the groups of the repo showing can be put in another order: always this Mac's, a
    /// linked Mac's when its Akyba knows how.
    pub(super) fn groups_reorder(&self, cx: &gpui_kit::App) -> bool {
        self.remote
            .as_ref()
            .is_none_or(|(key, _)| crate::machines::get(*key, cx).is_some_and(|machine| machine.move_group))
    }

    /// What a group's ⋯ holds, the `index`th line of the sidebar's list: renaming and deleting.
    /// Groups are put in another order by dragging them.
    pub(super) fn group_menu(&self, index: usize) -> Vec<menu::Item> {
        let mut items: Vec<menu::Item> = Vec::new();
        if index > 0 {
            items.push(Some(("pencil", "Rename group", Box::new(RenameGroup))));
        }
        // The setting, for every group alike, a box ticked while it's on and empty while it's off, so
        // it reads as a switch; this Mac's panes only.
        if self.remote.is_none() {
            let tick = if self.settings.sort_panes_by_state { "square-check" } else { "square" };
            items.push(Some((tick, "Sort panes by state", Box::new(ToggleSortByState))));
        }
        if index == 0 {
            return items;
        }
        items.push(None);
        items.push(Some(("trash", "Delete group", Box::new(DeleteGroup))));
        items
    }

    /// The group a group's action is for, by its line in the sidebar's list: the one whose ⋯ it
    /// came from, else the one showing.
    pub(super) fn acted_group(&mut self, cx: &gpui_kit::App) -> usize {
        if let Some(index) = self.menu_group.take() {
            return index;
        }
        match &self.remote {
            Some((key, repo)) => Self::remote_groups(*key, repo, cx)
                .iter()
                .position(|(id, _)| self.remote_group.as_ref() == Some(id))
                .map_or(0, |at| at + 1),
            None => self.groups_of(&self.project).iter().position(|group| *group == self.page).unwrap_or(0),
        }
    }

    /// Asks for a new name for the group a group's action is for.
    pub(super) fn rename_listed_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.acted_group(cx);
        let Some(at) = index.checked_sub(1) else { return };
        if let Some((key, repo)) = self.remote.clone() {
            if let Some((id, name)) = Self::remote_groups(key, &repo, cx).get(at).cloned() {
                Self::ask_rename_remote_group(key, id, name, window, cx);
            }
            return;
        }
        if let Some(group) = self.groups_of(&self.project).get(index).cloned() {
            let name = self.group_name(&group);
            Self::ask_rename_group(group, name, window, cx);
        }
    }

    /// Moves the repo showing's `from`th group to be its `to`th, counted among its groups alone
    /// (Ungrouped isn't one): what a drag in the list does. A linked Mac's are moved there.
    pub(super) fn move_listed_group_to(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if let Some((key, repo)) = self.remote.clone() {
            let groups = Self::remote_groups(key, &repo, cx);
            if let (Some((id, _)), true, true) = (groups.get(from), to < groups.len(), self.groups_reorder(cx)) {
                let to_mac = akyba_core::phone::protocol::FromPhone::MoveGroup { group: id.clone(), to };
                crate::machines::tell(key, &to_mac, cx);
            }
            return;
        }
        if let Some(group) = self.groups_of(&self.project).get(from + 1).cloned() {
            self.move_group(&group, to, cx);
        }
    }

    /// Moves `group` to be its repo's `to`th group, its Ungrouped not counted: Next and Previous
    /// group, the sidebar and phones follow. False when there's no such group or place.
    pub fn move_group(&mut self, group: &Path, to: usize, cx: &mut Context<Self>) -> bool {
        let Some(repo) = self.groups.iter().find(|known| known.key == group).map(|known| known.repo.clone()) else {
            return false;
        };
        let mine = |known: &Group| known.repo == repo;
        let Some(from) = self.groups.iter().filter(|known| mine(known)).position(|known| known.key == group) else {
            return false;
        };
        if !akyba_core::grid::groups::reorder(&mut self.groups, mine, from, to) {
            return false;
        }
        self.save_session(cx);
        cx.notify();
        true
    }

    /// Deletes the group a group's action is for: its panes go to Ungrouped, still running.
    pub(super) fn delete_listed_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.acted_group(cx);
        let Some(at) = index.checked_sub(1) else { return };
        if let Some((key, repo)) = self.remote.clone() {
            if let Some((id, _)) = Self::remote_groups(key, &repo, cx).get(at).cloned() {
                crate::machines::tell(
                    key,
                    &akyba_core::phone::protocol::FromPhone::DeleteGroup { group: id.clone() },
                    cx,
                );
                if self.remote_group.as_ref() == Some(&id) {
                    self.remote_group = None;
                }
                cx.notify();
            }
            return;
        }
        if let Some(group) = self.groups_of(&self.project).get(index).cloned() {
            self.delete_group(&group, window, cx);
        }
    }

    /// Turns Sort panes by state on or off, in every window; on, the panes are sorted at once.
    pub(super) fn toggle_sort_by_state(&mut self, cx: &mut Context<Self>) {
        let on = !self.settings.sort_panes_by_state;
        self.change_settings(|settings| settings.sort_panes_by_state = on, cx);
        let me = cx.entity_id();
        for (_, other) in all().into_iter().filter(|(_, other)| other.entity_id() != me) {
            other.update(cx, |other, cx| {
                other.settings.sort_panes_by_state = on;
                other.sort_by_state(cx);
            });
        }
        self.sort_by_state(cx);
    }

    /// Sorts the panes by state once the states have been still for two seconds, when Sort panes
    /// by state is on: a pane that needs you rises without the grid jumping at every report.
    pub(super) fn sort_soon(&mut self, cx: &mut Context<Self>) {
        if !self.settings.sort_panes_by_state {
            return;
        }
        self.sort_due = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = this.update(cx, Workspace::sort_by_state);
        }));
    }

    /// Puts each group's panes in order of their states, the pane with the keyboard staying in its
    /// place. Never while something is being dragged or a menu is open, which a moving grid would
    /// pull out from under the pointer: then it tries again shortly.
    pub(super) fn sort_by_state(&mut self, cx: &mut Context<Self>) {
        self.sort_due = None;
        if !self.settings.sort_panes_by_state {
            return;
        }
        if cx.has_active_drag() || self.open_menu.is_some() || self.repo_menu_at.is_some() {
            self.sort_soon(cx);
            return;
        }
        let ranks: HashMap<TabId, u8> = self
            .layout
            .tabs()
            .chain(self.pages.values().flat_map(Layout::tabs))
            .map(|tab| (tab, self.tab_state(tab, cx).sort_rank()))
            .collect();
        let rank = |tab: TabId| ranks.get(&tab).copied().unwrap_or(u8::MAX);
        let mut moved = self.layout.sort_by(rank);
        for grid in self.pages.values_mut() {
            moved |= grid.sort_by(rank);
        }
        if moved {
            self.save_session(cx);
            cx.notify();
        }
    }

    /// Shows `group`, as picking it in the sidebar does.
    pub fn go_to_group(&mut self, group: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.show_group(group, window, cx);
        self.after_layout_change(window, cx);
    }

    /// Makes a group of the selected repo's, named `name`, and gives its key.
    pub fn new_group(&mut self, name: String, cx: &mut Context<Self>) -> PathBuf {
        let repo = self.project.clone();
        self.new_group_in(repo, name, cx)
    }

    /// Makes a group of `repo`'s, named `name`, and gives its key.
    pub fn new_group_in(&mut self, repo: PathBuf, name: String, cx: &mut Context<Self>) -> PathBuf {
        // One of as many numbers as there are groups, and one more, is free.
        let most = u64::try_from(self.groups.len()).unwrap_or(u64::MAX - 1) + 1;
        let key = (1..=most)
            .map(|number| group_key(&repo, number))
            .find(|key| !self.groups.iter().any(|known| known.key == *key))
            .expect("one of n + 1 numbers is free among n groups");
        self.groups.push(Group { key: key.clone(), repo, name });
        self.save_session(cx);
        cx.notify();
        key
    }

    /// Asks for a name, then makes a group of it and runs `then` with its key.
    pub fn ask_group_name(
        initial: String,
        then: impl Fn(&mut Self, PathBuf, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let weak = cx.weak_entity();
        let then = std::rc::Rc::new(then);
        crate::editor::files_view::ask_name(
            "New group",
            String::new(),
            initial,
            "Create group",
            window,
            cx,
            move |typed, window, cx| {
                let name = akyba_core::grid::groups::name(&typed).ok_or("Give the group a name.")?;
                let then = then.clone();
                let _ = weak.update(cx, |this, cx| {
                    let group = this.new_group(name, cx);
                    then(this, group, window, cx);
                });
                Ok(())
            },
        );
    }

    /// Moves `tab` into `group`'s grid, beside what's there; out of sight when that group isn't
    /// the one showing.
    pub fn move_to_group(&mut self, tab: TabId, group: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.group_of(tab) else { return };
        if from == group {
            return;
        }
        if from == self.page {
            self.layout.remove_tab(tab);
        } else if let Some(grid) = self.pages.get_mut(&from) {
            grid.remove_tab(tab);
            if grid.is_empty() {
                self.pages.remove(&from);
            }
        }
        let grid = if group == self.page { &mut self.layout } else { self.pages.entry(group).or_default() };
        if grid.is_empty() {
            grid.add_tab(tab, None);
        } else {
            grid.split_right(tab, None);
        }
        self.after_layout_change(window, cx);
    }

    /// Renames a group.
    pub fn rename_group(&mut self, group: &Path, name: String, cx: &mut Context<Self>) {
        if let Some(known) = self.groups.iter_mut().find(|known| known.key == group) {
            known.name = name;
        }
        self.save_session(cx);
        cx.notify();
    }

    /// Deletes a group: its panes go to its repo's Ungrouped, still running.
    pub fn delete_group(&mut self, group: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let repo = self.repo_of_group(group);
        if self.page == group {
            self.show_group(repo.clone(), window, cx);
        }
        if let Some(left) = self.pages.remove(group) {
            let grid = if repo == self.page { &mut self.layout } else { self.pages.entry(repo).or_default() };
            for tab in left.tabs() {
                if grid.is_empty() {
                    grid.add_tab(tab, None);
                } else {
                    grid.split_right(tab, None);
                }
            }
        }
        // Files being edited go with the panes.
        if let Some(editor) = self.editors.remove(group) {
            let unsaved = editor.update(cx, EditorView::take_unsaved);
            let repo = self.repo_of_group(group);
            if !unsaved.is_empty() {
                let into = if repo == self.page {
                    self.editor.clone()
                } else {
                    self.editors.entry(repo).or_insert_with(|| Self::new_editor(window, cx)).clone()
                };
                into.update(cx, |editor, cx| editor.adopt(unsaved, cx));
            }
        }
        self.groups.retain(|known| known.key != group);
        self.after_layout_change(window, cx);
    }

    /// The selected repo's groups, atop the sidebar: its Ungrouped first, then the groups made, each
    /// with its agents' states and how many panes it has. Picking one shows its panes alone; under
    /// the pointer, a group's ⋯ renames or deletes it (its panes go to Ungrouped), and a group
    /// is dragged to another place in the list.
    pub(super) fn render_groups(&self, most: Option<Pixels>, cx: &mut Context<Self>) -> AnyElement {
        let mut rows = Vec::new();
        let groups: Vec<(PathBuf, Vec<AgentState>)> = self
            .groups_of(&self.project)
            .into_iter()
            .map(|group| {
                let grid = if group == self.page { Some(&self.layout) } else { self.pages.get(&group) };
                let tabs: Vec<TabId> = grid.into_iter().flat_map(Layout::tabs).collect();
                let states = tabs.iter().map(|tab| self.tab_state(*tab, cx)).collect();
                (group, states)
            })
            .collect();
        let digits = akyba_core::agents::state::count_digits(groups.iter().map(|(_, states)| states.as_slice()));
        let count = groups.len();
        for (index, (group, states)) in groups.into_iter().enumerate() {
            let selected = group == self.page;
            let ungrouped = group == self.project;
            let name = self.group_name(&group);
            let marks = state_summary(&states, digits, cx);
            let hover = gpui_kit::SharedString::from(format!("group-{index}"));
            let open = self.open_menu == Some(OpenMenu::Group(index));
            // Ungrouped's ⋯ holds only Sort panes by state.
            let ends = chrome::group_row_ends(index, count);
            let actions = Some(self.group_more(index, (&hover, selected), ends, cx));
            let picked = group.clone();
            let row = chrome::group_row(("group", index), selected, ends);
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
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    // The agents' states, each with its count, at the right of every row; a group's
                    // ⋯ takes their place under the pointer, and while its menu is open.
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .group_hover(hover.clone(), gpui_kit::Styled::invisible)
                            .when(open, gpui_kit::Styled::invisible)
                            .child(marks),
                    )
                    .children(actions)
                    .on_click(cx.listener(move |this, _, window, cx| this.go_to_group(picked.clone(), window, cx))),
            );
        }
        let open = self.section_open("groups");
        let add = chrome::icon_button("new-group", "plus", true).tooltip(chrome::tip("New group")).on_click(
            cx.listener(|_, _, window, cx| {
                cx.stop_propagation();
                Self::ask_group_name(String::new(), Self::go_to_group, window, cx);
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

    /// How tall the sidebar's list of groups would be whole: none while it's folded.
    pub(super) fn groups_want(&self, cx: &gpui_kit::App) -> f32 {
        if !self.section_open("groups") {
            return 0.;
        }
        let count = match &self.remote {
            Some((key, repo)) => crate::machines::get(*key, cx).map_or(0, |machine| {
                1 + machine.repos.iter().find(|known| known.id == *repo).map_or(0, |known| known.groups.len())
            }),
            None => self.groups_of(&self.project).len(),
        };
        chrome::group_list_height(count)
    }

    /// Asks for a group's new name.
    pub(super) fn ask_rename_group(group: PathBuf, old: String, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        crate::editor::files_view::ask_name(
            "Rename group",
            String::new(),
            old,
            "Rename",
            window,
            cx,
            move |typed, _, cx| {
                let name = akyba_core::grid::groups::name(&typed).ok_or("Give the group a name.")?;
                let _ = weak.update(cx, |this, cx| this.rename_group(&group, name, cx));
                Ok(())
            },
        );
    }
}
