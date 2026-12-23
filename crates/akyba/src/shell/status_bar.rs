//! The status bar along the window's foot: on the left, the errors and warnings and the file's
//! language server; on the right, the cursor, the file's language, and the branch with how far it
//! is ahead of and behind its upstream, and a new version of Akyba when one waits. A slim card, like the panes, so it reads over any
//! desktop; the counts and the branch are buttons.

use std::path::{Path, PathBuf};

use akyba_core::agents::Agent;
use akyba_core::git;
use akyba_design::{color, space};
use gpui_kit::component::input::EditorState;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EntityId, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity,
    Window, div, prelude::FluentBuilder as _, px,
};

use crate::chrome;
use crate::editor::editor_view::{EditorView, ServerState};
use crate::editor::problems_view;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::{OpenSettings, ToggleEditor, ToggleGridScroll, ToggleSidebar, ToggleTickets, Workspace};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;

pub const HEIGHT: f32 = akyba_design::size::CONTROL;

/// Where its top edge is in a window that high.
pub fn top(window: f32) -> f32 {
    window - chrome::pane_gap() - HEIGHT
}

/// What a linked Mac's chip shows: its name, its CPU and heat in words and the heat's colour,
/// and whether it's linked now.
struct MachineChip {
    key: u64,
    name: String,
    words: Option<String>,
    heat: Option<gpui_kit::Hsla>,
    linked: bool,
}

/// The branch checked out, and commits ahead of and behind its upstream.
#[derive(Clone, PartialEq, Eq)]
struct Branch {
    name: String,
    ahead_behind: Option<(usize, usize)>,
}

pub struct StatusBar {
    editor: Entity<EditorView>,
    workspace: WeakEntity<Workspace>,
    root: PathBuf,
    branch: Option<Branch>,
    /// A read of the branch is under way, and whether it was asked for again meanwhile.
    reading_branch: (bool, bool),
    /// The file in front, watched so the cursor's place stays current.
    watched: Option<EntityId>,
    editor_changes: Subscription,
    file_watch: Option<Subscription>,
    /// The agent and account whose item has the agent's card open over the bar.
    usage_open: Option<(Agent, String)>,
    /// The linked Mac whose card is open over the bar.
    machine_open: Option<u64>,
    /// Whether this Mac's card is open over the bar.
    this_mac_open: bool,
    /// Redraws the bar as this Mac's stats come in, when what its chip says changed.
    _this_mac: Subscription,
    /// What this Mac's chip said when last drawn: a new look that says the same redraws nothing.
    this_mac_chip: Option<ThisMacChip>,
    /// This bar, for the Help menu's buttons to reach.
    this: WeakEntity<Self>,
    /// Whether the Help menu is open.
    help_open: bool,
    /// Whether the near-limit card's other accounts are listed.
    nearing_choosing: bool,
}

/// What this Mac's chip says: its CPU in words, and its heat.
type ThisMacChip = (Option<String>, Option<akyba_core::phone::stats::Thermal>);

impl StatusBar {
    pub fn new(
        editor: Entity<EditorView>,
        workspace: WeakEntity<Workspace>,
        root: &Path,
        cx: &mut Context<Self>,
    ) -> Self {
        let observed = cx.observe(&editor, |this, _, cx| {
            this.watch_front(cx);
            cx.notify();
        });
        let mut bar = Self {
            editor,
            workspace,
            root: root.to_owned(),
            branch: None,
            reading_branch: (false, false),
            watched: None,
            editor_changes: observed,
            file_watch: None,
            // A spike can open Claude's card, to see it.
            usage_open: std::env::var_os("AKYBA_USAGE_POPOVER").map(|_| {
                (Agent::Claude, crate::agents::accounts::default_for(Agent::Claude, &crate::settings::load()))
            }),
            // A spike opens the first linked Mac's card (`AKYBA_MACHINE_CARD=1`), or this Mac's
            // (`AKYBA_MACHINE_CARD=this`).
            machine_open: std::env::var("AKYBA_MACHINE_CARD").ok().filter(|card| card != "this").map(|_| 1),
            this_mac_open: std::env::var("AKYBA_MACHINE_CARD").is_ok_and(|card| card == "this"),
            // The stats come every two seconds; the chip shows only the CPU and the heat, and the
            // card, while it's open, shows them all.
            _this_mac: cx.observe_global::<crate::machines::this_mac::ThisMac>(|this: &mut Self, cx| {
                let chip = Self::this_mac_chip(cx);
                if this.this_mac_open || chip != this.this_mac_chip {
                    this.this_mac_chip = chip;
                    cx.notify();
                }
            }),
            this_mac_chip: None,
            this: cx.weak_entity(),
            // A spike opens it (`AKYBA_HELP=1`).
            help_open: std::env::var_os("AKYBA_HELP").is_some(),
            nearing_choosing: false,
        };
        if bar.this_mac_open {
            crate::machines::this_mac::watch(true, cx);
        }
        bar.refresh(cx);
        bar
    }

    /// Follows another editor: the one of the repo now showing.
    pub fn set_editor(&mut self, editor: Entity<EditorView>, cx: &mut Context<Self>) {
        self.editor_changes = cx.observe(&editor, |this, _, cx| {
            this.watch_front(cx);
            cx.notify();
        });
        self.editor = editor;
        self.watch_front(cx);
        cx.notify();
    }

    /// Follows the file in front: a new one is watched, so moving its cursor redraws the bar.
    fn watch_front(&mut self, cx: &mut Context<Self>) {
        let front: Option<Entity<EditorState>> = self.editor.read(cx).front_state();
        let id = front.as_ref().map(Entity::entity_id);
        if id == self.watched {
            return;
        }
        self.watched = id;
        self.file_watch = front.map(|state| cx.observe(&state, |_, _, cx| cx.notify()));
    }

    /// Shows the branch of `root` (the folder the sidebar shows).
    pub fn set_root(&mut self, root: &Path, cx: &mut Context<Self>) {
        if self.root != root {
            root.clone_into(&mut self.root);
            self.refresh(cx);
        }
    }

    /// Reads the branch again, off the main thread: after a checkout, a commit, a pull. Asked again
    /// while a read is under way (at start every repo's tree and the groups ask at once), it reads
    /// once more when that one ends, rather than running git for each ask side by side.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.reading_branch.0 {
            self.reading_branch.1 = true;
            return;
        }
        self.reading_branch = (true, false);
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let folder = root.clone();
            let branch = cx
                .background_spawn(async move {
                    let name = git::branch(&folder)?;
                    Some(Branch { name, ahead_behind: git::ahead_behind(&folder) })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let again = this.reading_branch.1;
                this.reading_branch = (false, false);
                // Another folder's branch, when the bar moved on meanwhile: the next read is its own.
                if this.root == root && this.branch != branch {
                    this.branch = branch;
                    cx.notify();
                }
                if again {
                    this.refresh(cx);
                }
            });
        })
        .detach();
    }

    fn item(id: impl Into<ElementId>) -> gpui_kit::Stateful<gpui_kit::Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            // As tall as the bar, its icon 8 from its words and 8 in from its sides: an item is
            // what you point at, so its fill reaches the bar's edges.
            .gap(len(space::SPACE_3))
            .h(px(HEIGHT))
            .px(len(space::SPACE_3))
    }

    /// Each agent's plan, its limit nearest its end, as the agent's mark and a percentage: quiet,
    /// orange from 80%, red from 95%. With several accounts, the one shown is the focused pane's
    /// (else the default), named, and any other near its limit shows beside it. Pointing at one
    /// shows the agent's card above it, every account's plan in it.
    fn render_usage(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(workspace) = self.workspace.upgrade() else { return Vec::new() };
        let workspace = workspace.read(cx);
        if !workspace.settings().show_usage {
            return Vec::new();
        }
        let settings = workspace.settings().clone();
        // While a linked Mac's repository shows, its plans: its agents do the work there.
        let there = workspace.remote_repo().and_then(|(key, _)| {
            let machine = crate::machines::get(key, cx)?;
            let plans = crate::agents::usage::plans_there(machine.usage.as_deref()?);
            Some((machine.saved.name.clone(), plans, machine.accounts.clone()))
        });
        let focused = if there.is_some() { None } else { workspace.focused_account() };
        let (on, plans, accounts_there) = match there {
            Some((mac, plans, accounts)) => (Some(mac), plans, Some(accounts)),
            None => (None, crate::agents::usage::plans(&settings, cx), None),
        };
        // An account past 90% of a limit, or 95%, rises from its item until it's answered.
        let nearing = if on.is_none() { crate::agents::nearing::now(&settings, cx) } else { None };
        let mut items = Vec::new();
        for agent in Agent::ALL {
            let mine: Vec<crate::agents::usage::Plan> =
                plans.iter().filter(|plan| plan.agent == agent).cloned().collect();
            let shown =
                crate::agents::usage::shown_account(agent, focused.as_ref(), accounts_there.as_ref(), &settings);
            let shown = mine
                .iter()
                .find(|plan| plan.covers(&shown))
                .or(mine.first())
                .map(|plan| plan.account.clone())
                .unwrap_or_default();
            for plan in &mine {
                let Some(limit) = crate::agents::usage::most_used(&plan.limits) else { continue };
                if plan.account != shown && limit.percent < akyba_core::agents::usage::NEAR {
                    continue;
                }
                let told = nearing.as_ref().filter(|told| told.agent == agent && plan.covers(&told.account));
                let told = told.map(|told| (told, crate::agents::limits::called(agent, &told.account, &settings)));
                items.push(self.usage_item(plan, limit.percent, (&mine, on.as_deref()), told, cx));
            }
        }
        items
    }

    /// One account's item in the bar: the agent's mark, the account's name when there are several,
    /// and its fullest limit's percentage; its card above it while pointed at.
    fn usage_item(
        &self,
        plan: &crate::agents::usage::Plan,
        percent: f64,
        (agent_plans, on): (&[crate::agents::usage::Plan], Option<&str>),
        nearing: Option<(&akyba_core::agents::limits::Nearing, String)>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let agent = plan.agent;
        let ink = crate::agents::usage::limit_color(percent, theme::color(color::INK_MUTED));
        let key = (agent, plan.account.clone());
        let open = self.usage_open.as_ref() == Some(&key);
        let this = self.this.clone();
        let choose = move |open: bool, cx: &mut App| {
            let _ = this.update(cx, |this, cx| {
                this.nearing_choosing = open;
                cx.notify();
            });
        };
        // The near-limit card stands where the plan's card would, which waits until it's answered.
        let nearing = nearing.map(|(told, name)| {
            Self::card_above(crate::agents::nearing::card(told, &name, self.nearing_choosing, choose, cx))
        });
        let card = (open && nearing.is_none()).then(|| {
            // Above the bar with a gap, its right edge on the item's, drawn over everything.
            // The item fills the bar, so its top is the bar's.
            div().absolute().top_0().right_0().child(
                gpui_kit::deferred(
                    gpui_kit::anchored()
                        .anchor(gpui_kit::Anchor::BottomRight)
                        .snap_to_window_with_margin(px(8.))
                        .child(
                            // The gap is padding: an anchored card's own margin isn't kept.
                            div().pb(len(space::SPACE_2)).child(crate::agents::usage::card(agent, agent_plans, on)),
                        ),
                )
                .with_priority(1),
            )
        });
        Self::item(SharedString::from(format!("usage-{}-{}", agent.name(), plan.account)))
            // As tall as the bar, so the card above it clears the bar.
            .h(px(HEIGHT))
            .rounded_none()
            .relative()
            // In light the agent's mark says how close the limit is and the words stay quiet; in
            // dark the words take its colour too, as they did.
            .text_color(if theme::marks_only() { theme::color(color::INK_MUTED) } else { ink })
            .when(open, |item| item.bg(theme::tone(tone::SEPARATOR)))
            .child(chrome::agent_mark(agent, icon::SM, ink))
            .children(plan.name.clone())
            .child(format!("{:.0}%", percent.min(100.)))
            // Its card shows as the pointer comes, and goes as it leaves.
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.usage_open = Some(key.clone());
                } else if this.usage_open.as_ref() == Some(&key) {
                    this.usage_open = None;
                }
                cx.notify();
            }))
            .children(card)
            .children(nearing)
            .into_any_element()
    }

    /// A Mac chip's words. They stay quiet; a Mac that runs hot gets a mark in the heat's colour in
    /// light, and its words in that colour in dark.
    fn heat_words(words: String, heat: Option<gpui_kit::Hsla>, faint: gpui_kit::Hsla) -> impl IntoElement {
        let marks_only = theme::marks_only();
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_1))
            .text_color(if marks_only { faint } else { heat.unwrap_or(faint) })
            .children(heat.filter(|_| marks_only).map(|heat| div().size(px(6.)).bg(heat)))
            .child(words)
    }

    /// A Mac's card, over the bar above its chip.
    fn card_above(card: AnyElement) -> impl IntoElement {
        div().absolute().top_0().right_0().child(
            gpui_kit::deferred(
                gpui_kit::anchored()
                    .anchor(gpui_kit::Anchor::BottomRight)
                    .snap_to_window_with_margin(px(8.))
                    .child(div().pb(len(space::SPACE_2)).child(card)),
            )
            .with_priority(1),
        )
    }

    /// This Mac's chip: quiet, its CPU alone, and Hot in orange once it slows itself down; its card
    /// as the pointer comes. Nothing until the first look.
    fn this_mac_chip(cx: &App) -> Option<ThisMacChip> {
        let stats = cx.try_global::<crate::machines::this_mac::ThisMac>()?.stats.as_ref()?;
        Some((crate::machines::card::chip_words(stats), stats.thermal))
    }

    fn render_this_mac(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let mac = cx.try_global::<crate::machines::this_mac::ThisMac>()?;
        let stats = mac.stats.as_ref()?;
        let words = crate::machines::card::chip_words(stats)?;
        let heat = crate::machines::card::heat_color(stats.thermal);
        let open = self.this_mac_open;
        let card = open.then(|| Self::card_above(crate::machines::card::this_mac(mac, cx).into_any_element()));
        let faint = theme::color(color::INK_MUTED);
        Some(
            Self::item("this-mac")
                .h(px(HEIGHT))
                .rounded_none()
                .relative()
                .text_color(faint)
                .when(open, |item| item.bg(theme::tone(tone::SEPARATOR)))
                .child(chrome::icon("monitor", icon::SM, faint))
                .child(Self::heat_words(words, heat, faint))
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    if this.this_mac_open != *hovered {
                        // The card shows every reading, so they're read while it's open.
                        crate::machines::this_mac::watch(*hovered, cx);
                        this.this_mac_open = *hovered;
                    }
                    cx.notify();
                }))
                .children(card)
                .into_any_element(),
        )
    }

    /// Each linked Mac: its name and how busy it is, as muted as the rest of the bar, its card as the
    /// pointer comes. A Mac that's away is fainter still, and says why on hover.
    fn render_machines(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(machines) = cx.try_global::<crate::machines::Machines>() else { return Vec::new() };
        let shown: Vec<MachineChip> = machines
            .list
            .iter()
            .map(|machine| {
                let linked = machine.standing == akyba_core::machines::Standing::Linked;
                let stats = machine.stats.as_ref().map(|report| &report.stats);
                let words = stats.and_then(crate::machines::card::chip_words);
                let heat = stats.and_then(|stats| crate::machines::card::heat_color(stats.thermal));
                MachineChip { key: machine.key, name: machine.saved.name.clone(), words, heat, linked }
            })
            .collect();
        shown
            .into_iter()
            .map(|MachineChip { key, name, words, heat, linked }| {
                // Its card waits for its first stats, so it opens whole.
                let open = self.machine_open == Some(key) && linked && words.is_some();
                let card = open.then(|| {
                    let machine = crate::machines::get(key, cx)?;
                    Some(Self::card_above(crate::machines::card::linked(machine, cx).into_any_element()))
                });
                let faint = theme::color(if linked { color::INK_MUTED } else { color::INK_FAINT });
                let item = Self::item(SharedString::from(format!("machine-{key}")))
                    .h(px(HEIGHT))
                    .rounded_none()
                    .relative()
                    .text_color(faint)
                    .when(open, |item| item.bg(theme::tone(tone::SEPARATOR)))
                    .child(chrome::icon("monitor", icon::SM, faint))
                    .child(name.clone())
                    .children(words.filter(|_| linked).map(|words| Self::heat_words(words, heat, faint)))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.machine_open = Some(key);
                        } else if this.machine_open == Some(key) {
                            this.machine_open = None;
                        }
                        cx.notify();
                    }))
                    .children(card.flatten());
                if linked {
                    item.into_any_element()
                } else {
                    let away = format!("{name} is away right now");
                    item.tooltip(crate::chrome::tip_saying(away)).into_any_element()
                }
            })
            .collect()
    }

    /// The repos' Docker Compose services with ports: shared by every terminal, so they sit here
    /// rather than on a pane. Read-only: they aren't anything to click.
    fn render_services(&self, cx: &App) -> Vec<AnyElement> {
        let Some(workspace) = self.workspace.upgrade() else { return Vec::new() };
        workspace
            .read(cx)
            .services()
            .iter()
            .enumerate()
            .map(|(index, service)| {
                let ports = service.ports.iter().map(|port| format!(":{port}")).collect::<Vec<_>>().join(" ");
                let tip = format!("Docker Compose service, shared by every terminal ({})", service.folder.display());
                Self::item(SharedString::from(format!("service-{index}")))
                    .child(service.name.clone())
                    .child(div().text_color(theme::color(color::INK_FAINT)).child(ports))
                    .tooltip(crate::chrome::tip_saying(tip))
                    .into_any_element()
            })
            .collect()
    }

    /// Help: its menu above it while open.
    fn render_help(&self, cx: &App) -> AnyElement {
        let this = self.this.clone();
        let close = this.clone();
        let menu = self.help_open.then(|| {
            let (pick, dismiss) = (close.clone(), close.clone());
            crate::shell::menu::render_above(
                "help-menu",
                crate::shell::help::items(),
                move |action, window, cx| {
                    let _ = pick.update(cx, |bar, cx| {
                        bar.help_open = false;
                        cx.notify();
                    });
                    window.dispatch_action(action, cx);
                },
                move |_, cx| {
                    let _ = dismiss.update(cx, |bar, cx| {
                        bar.help_open = false;
                        cx.notify();
                    });
                },
                cx,
            )
        });
        let open = self.help_open;
        Self::item("help")
            .relative()
            .justify_center()
            .w(px(HEIGHT))
            .px_0()
            .cursor_pointer()
            .when(open, |item| item.bg(theme::tone(tone::SEPARATOR)))
            .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
            .child(chrome::icon(
                "circle-help",
                icon::SM,
                theme::color(if open { color::INK } else { color::INK_MUTED }),
            ))
            .when(!self.help_open, |item| item.tooltip(chrome::tip("Help: shortcuts, what's new, feedback")))
            .on_click(move |_, _, cx| {
                let _ = this.update(cx, |bar, cx| {
                    bar.help_open = !bar.help_open;
                    cx.notify();
                });
            })
            .children(menu)
            .into_any_element()
    }

    /// Settings and the panels' toggles, first in the bar as an editor's are: lit while their
    /// panel is on screen.
    fn render_toggles(&self, cx: &App) -> Vec<AnyElement> {
        let Some(workspace) = self.workspace.upgrade() else { return Vec::new() };
        let (sidebar, editor, tickets) = workspace.read(cx).panels_shown();
        let scrolls = workspace.read(cx).grid_scrolls();
        let toggle = |id: &'static str, icon: &str, on: bool| {
            // Square, as tall as the bar; a panel on screen lights its icon, as the playground's
            // toggles do, with no fill of its own.
            Self::item(id)
                .justify_center()
                .w(px(HEIGHT))
                .px_0()
                .cursor_pointer()
                .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
                .child(chrome::icon(icon, icon::SM, theme::color(if on { color::INK } else { color::INK_MUTED })))
        };
        // Settings and Help first, then the window's panels in the order they sit (left, top,
        // right), then how the grid behaves.
        let mut toggles = vec![
            toggle("open-settings", "settings", false)
                .tooltip(chrome::tip_for("Settings", OpenSettings))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx))
                .into_any_element(),
            self.render_help(cx),
            chrome::track_separator().into_any_element(),
            toggle("toggle-sidebar", "panel-left", sidebar)
                .tooltip(chrome::tip_for("Show or hide the sidebar", ToggleSidebar))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx))
                .into_any_element(),
            toggle("toggle-editor", "panel-top", editor)
                .tooltip(chrome::tip_for("Show or hide the editor", ToggleEditor))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleEditor), cx))
                .into_any_element(),
        ];
        // Only with something to show there: a tracker connected, or a simulator chosen.
        if let Some(tickets) = tickets {
            toggles.push(
                toggle("toggle-tickets", "panel-right", tickets)
                    .tooltip(chrome::tip_for("Show or hide the side panel", ToggleTickets))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleTickets), cx))
                    .into_any_element(),
            );
        }
        toggles.push(
            toggle("toggle-grid-scroll", "gallery-horizontal-end", scrolls)
                .tooltip(chrome::tip_for("Scroll panes sideways, on or off", ToggleGridScroll))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleGridScroll), cx))
                .into_any_element(),
        );
        // What follows is this Mac's repository's, hidden behind a linked Mac's.
        if workspace.read(cx).remote_repo().is_none() {
            toggles.push(chrome::track_separator().into_any_element());
        }
        toggles
    }

    fn render_problems(errors: usize, warnings: usize, cx: &mut Context<Self>) -> AnyElement {
        let count = |severity, count: usize| {
            let (icon, colour) = problems_view::mark(severity);
            let tint = if count == 0 { color::INK_FAINT } else { colour };
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_1))
                .child(chrome::icon(icon, icon::SM, theme::color(tint)))
                // The interface face's numerals sit high in their line; half a point down puts
                // their middle on the icon's.
                .child(div().pt(px(0.5)).child(count.to_string())) // off-scale: an optical nudge, not a space
        };
        Self::item("status-problems")
            .cursor_pointer()
            .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
            .child(count(lsp_types::DiagnosticSeverity::ERROR, errors))
            .child(count(lsp_types::DiagnosticSeverity::WARNING, warnings))
            .tooltip(chrome::tip("Errors and warnings the language servers found"))
            .on_click(cx.listener(|this, _, _, cx| {
                let _ = this.workspace.update(cx, Workspace::show_problems);
            }))
            .into_any_element()
    }

    fn render_branch(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let branch = self.branch.as_ref()?;
        let sync = match branch.ahead_behind {
            Some((0, 0)) | None => None,
            Some((ahead, behind)) => Some(
                [(ahead > 0).then(|| format!("↑{ahead}")), (behind > 0).then(|| format!("↓{behind}"))]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
        };
        Some(
            Self::item("status-branch")
                .cursor_pointer()
                .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
                .child(chrome::icon("git-branch", icon::SM, theme::color(color::INK_FAINT)))
                .child(branch.name.clone())
                .children(sync.map(|sync| div().text_color(theme::color(color::INK_FAINT)).child(sync)))
                .tooltip(chrome::tip("The branch, and commits to push (↑) and pull (↓); click for History"))
                .on_click(cx.listener(|this, _, _, cx| {
                    let _ = this.workspace.update(cx, Workspace::show_history);
                }))
                .into_any_element(),
        )
    }
}

impl StatusBar {
    /// A new version, last in the bar, where it waits for you instead of interrupting: "Restart
    /// to update" once downloaded, else the version, which shows Sparkle's window. Akyba Test, which
    /// never updates itself, says there which app this is.
    fn render_update(cx: &App) -> Option<AnyElement> {
        if !crate::shell::updates::offered() {
            let name = akyba_core::channel::Channel::current().name();
            return Some(Self::item("status-channel").child(name).into_any_element());
        }
        let (label, tip) = match crate::shell::updates::waiting(cx)? {
            crate::shell::updates::Waiting::Ready(version) => (
                "Restart to update".to_owned(),
                format!("Akyba {version} is downloaded; restarting installs it and reopens your agents"),
            ),
            crate::shell::updates::Waiting::Available(version) => {
                (format!("Update to {version}"), format!("Akyba {version} is out; see what's new and install it"))
            }
        };
        let blue = theme::color(color::BLUE);
        Some(
            Self::item("status-update")
                .cursor_pointer()
                .text_color(blue)
                .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
                .child(chrome::icon("circle-arrow-down", icon::SM, blue))
                .child(label)
                .tooltip(crate::chrome::tip_saying(tip))
                .on_click(|_, _, _| crate::shell::updates::act())
                .into_any_element(),
        )
    }
}

impl Render for StatusBar {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // While a linked Mac's repository shows, its editor; what this Mac's has (problems, services,
        // its branch) is hidden with it.
        let linked = self.workspace.upgrade().filter(|workspace| workspace.read(cx).remote_repo().is_some());
        let editor = linked.as_ref().map_or_else(|| self.editor.clone(), |linked| linked.read(cx).editor().clone());
        let here = linked.is_none();
        let status = editor.read(cx).status(cx);
        let server = status.server.clone().filter(|(name, _)| !name.is_empty()).map(|(name, state)| {
            let (dot, tip) = match state {
                ServerState::Ready => (color::TERM_GREEN, "The language server is ready"),
                ServerState::Starting => (color::BLUE, "The language server is starting"),
                ServerState::Absent => (color::INK_FAINT, "No language server: the editor's strip says why"),
            };
            Self::item("status-server")
                .child(div().size(px(akyba_design::size::DOT)).map(crate::chrome::pill).bg(theme::color(dot)))
                .child(name)
                .tooltip(chrome::tip(tip))
        });
        chrome::card()
            // Where the tour finds the bar.
            .child(crate::shell::tour::on_panel("status-bar"))
            .flex_row()
            .flex_none()
            .items_center()
            .h(px(HEIGHT))
            .mt(len(chrome::pane_gap()))
            .mb(len(chrome::pane_gap()))
            .px(len(space::SPACE_1))
            .text_scale(text::META)
            .text_color(theme::color(color::INK_MUTED))
            .children(self.render_toggles(cx))
            .children(here.then(|| Self::render_problems(status.errors, status.warnings, cx)))
            .children(server)
            .children(here.then(|| self.render_services(cx)).into_iter().flatten())
            .child(div().flex_1())
            .children(self.render_this_mac(cx))
            .children(self.render_machines(cx))
            .children(self.render_usage(cx))
            .children(
                status
                    .cursor
                    .map(|(line, column)| Self::item("status-cursor").child(format!("Ln {line}, Col {column}"))),
            )
            .children(status.language.map(|language| Self::item("status-language").child(language)))
            .children(here.then(|| self.render_branch(cx)).flatten())
            .children(Self::render_update(cx))
    }
}
