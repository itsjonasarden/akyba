//! The status bar along the window's foot: on the left, the errors and warnings and the file's
//! language server; on the right, the cursor, the file's language, and the branch with how far it
//! is ahead of and behind its upstream, and a new version of Akyba when one waits. A slim card, like the panes, so it reads over any
//! desktop; the counts and the branch are buttons.

use std::path::{Path, PathBuf};

use akyba_core::agents::Agent;
use akyba_core::git;
use akyba_design::{color, radius, space};
use gpui_kit::component::input::EditorState;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EntityId, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, WeakEntity,
    Window, div, prelude::FluentBuilder as _, px,
};

use crate::chrome;
use crate::editor_view::{EditorView, ServerState};
use crate::problems_view;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::{OpenSettings, ToggleEditor, ToggleGridScroll, ToggleSidebar, ToggleTickets, Workspace};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;

pub const HEIGHT: f32 = akyba_design::size::CONTROL;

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
    /// The file in front, watched so the cursor's place stays current.
    watched: Option<EntityId>,
    editor_changes: Subscription,
    file_watch: Option<Subscription>,
    /// The agent whose plan's card is open over the bar.
    usage_open: Option<Agent>,
    /// The agent whose percentage is under the pointer, its card showing after a moment.
    usage_pointed: Option<Agent>,
}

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
            watched: None,
            editor_changes: observed,
            file_watch: None,
            // A spike can open Claude's card, to see it.
            usage_open: std::env::var_os("AKYBA_USAGE_POPOVER").map(|_| Agent::Claude),
            usage_pointed: None,
        };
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

    /// Reads the branch again, off the main thread: after a checkout, a commit, a pull.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let branch = cx
                .background_spawn(async move {
                    let name = git::branch(&root)?;
                    Some(Branch { name, ahead_behind: git::ahead_behind(&root) })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.branch != branch {
                    this.branch = branch;
                    cx.notify();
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
            .gap(len(space::SPACE_1))
            .h(px(20.))
            .px(len(space::SPACE_2))
            // 4px inside the bar's card (radius 10).
            .rounded(theme::corner(radius::RADIUS_SM))
    }

    /// Each plan's limit nearest its end, as the agent's mark and a percentage: quiet, orange from
    /// 80%, red once reached. Pointing at one shows its plan's card above it.
    fn render_usage(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let shown = self.workspace.upgrade().is_some_and(|workspace| workspace.read(cx).settings().show_usage);
        if !shown {
            return Vec::new();
        }
        crate::usage::plans(cx)
            .into_iter()
            .filter_map(|(agent, limits)| {
                let limit = crate::usage::most_used(&limits)?.clone();
                let ink = theme::color(if limit.percent >= 100. {
                    color::RED
                } else if limit.percent >= 80. {
                    color::ORANGE
                } else {
                    color::INK_MUTED
                });
                let open = self.usage_open == Some(agent);
                let card = open.then(|| {
                    // Above the bar with a gap, its right edge on the item's, drawn over everything.
                    // The item fills the bar, so its top is the bar's.
                    div().absolute().top_0().right_0().child(
                        gpui_kit::deferred(
                            gpui_kit::anchored()
                                .anchor(gpui_kit::Anchor::BottomRight)
                                .snap_to_window_with_margin(px(8.))
                                .child(
                                    // The gap is padding: an anchored card's own margin isn't kept.
                                    div().pb(len(space::SPACE_2)).child(crate::usage::card(agent, &limits)),
                                ),
                        )
                        .with_priority(1),
                    )
                });
                Some(
                    Self::item(SharedString::from(format!("usage-{}", agent.name())))
                        // As tall as the bar, so the card above it clears the bar.
                        .h(px(HEIGHT))
                        .rounded_none()
                        .relative()
                        .text_color(ink)
                        .when(open, |item| item.bg(theme::tone(tone::SEPARATOR)))
                        .child(chrome::agent_mark(agent, icon::SM, ink))
                        .child(format!("{:.0}%", limit.percent.min(100.)))
                        // Pointed at a moment, as a tooltip waits, its card shows; gone as the
                        // pointer leaves, so passing over the bar doesn't flash it.
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                this.usage_pointed = Some(agent);
                                cx.spawn(async move |this, cx| {
                                    cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                                    let _ = this.update(cx, |this, cx| {
                                        if this.usage_pointed == Some(agent) {
                                            this.usage_open = Some(agent);
                                            cx.notify();
                                        }
                                    });
                                })
                                .detach();
                            } else if this.usage_pointed == Some(agent) {
                                this.usage_pointed = None;
                                this.usage_open = None;
                                cx.notify();
                            }
                        }))
                        .children(card)
                        .into_any_element(),
                )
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
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .into_any_element()
            })
            .collect()
    }

    /// Settings and the panels' toggles, first in the bar as an editor's are: lit while their
    /// panel is on screen.
    fn render_toggles(&self, cx: &App) -> Vec<AnyElement> {
        let Some(workspace) = self.workspace.upgrade() else { return Vec::new() };
        let (sidebar, editor, tickets) = workspace.read(cx).panels_shown();
        let scrolls = workspace.read(cx).grid_scrolls();
        let follows = workspace.read(cx).follows_pane();
        let weak = self.workspace.clone();
        let toggle = |id: &'static str, icon: &str, on: bool| {
            Self::item(id)
                .justify_center()
                .w(px(24.))
                .px_0()
                .cursor_pointer()
                .when(on, |item| item.bg(theme::tone(tone::SEPARATOR)))
                .hover(|s| s.bg(theme::fill_hover()))
                .child(chrome::icon(icon, icon::SM, theme::color(if on { color::INK } else { color::INK_MUTED })))
        };
        // Settings first, then the window's panels in the order they sit (left, top, right), then
        // how the grid behaves.
        let mut toggles = vec![
            toggle("open-settings", "settings", false)
                .tooltip(chrome::tip_for("Settings", OpenSettings))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx))
                .into_any_element(),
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
        // Only with a tracker connected: without one there's nothing to show.
        if let Some(tickets) = tickets {
            toggles.push(
                toggle("toggle-tickets", "panel-right", tickets)
                    .tooltip(chrome::tip_for("Show or hide your tickets", ToggleTickets))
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
        toggles.push(
            toggle("follow-pane", if follows { "locate-fixed" } else { "locate" }, follows)
                .tooltip(chrome::tip("Follow the focused terminal: the sidebar shows the folder it works in"))
                .on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |workspace, cx| workspace.toggle_follow_pane(window, cx));
                })
                .into_any_element(),
        );
        toggles.push(chrome::track_separator().into_any_element());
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
            .hover(|s| s.bg(theme::fill_hover()))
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
                .hover(|s| s.bg(theme::fill_hover()))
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
    /// to update" once downloaded, else the version, which shows Sparkle's window.
    fn render_update(cx: &App) -> Option<AnyElement> {
        let (label, tip) = match crate::updates::waiting(cx)? {
            crate::updates::Waiting::Ready(version) => (
                "Restart to update".to_owned(),
                format!("Akyba {version} is downloaded; restarting installs it and reopens your agents"),
            ),
            crate::updates::Waiting::Available(version) => {
                (format!("Update to {version}"), format!("Akyba {version} is out; see what's new and install it"))
            }
        };
        let blue = theme::color(color::BLUE);
        Some(
            Self::item("status-update")
                .cursor_pointer()
                .text_color(blue)
                .hover(|s| s.bg(theme::fill_hover()))
                .child(chrome::icon("circle-arrow-down", icon::SM, blue))
                .child(label)
                .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                .on_click(|_, _, _| crate::updates::act())
                .into_any_element(),
        )
    }
}

impl Render for StatusBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.editor.read(cx).status(cx);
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
        chrome::card_cut(chrome::Cut::BottomRight)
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
            .child(Self::render_problems(status.errors, status.warnings, cx))
            .children(server)
            .children(self.render_services(cx))
            .child(div().flex_1())
            .children(self.render_usage(cx))
            .children(
                status
                    .cursor
                    .map(|(line, column)| Self::item("status-cursor").child(format!("Ln {line}, Col {column}"))),
            )
            .children(status.language.map(|language| Self::item("status-language").child(language)))
            .children(self.render_branch(cx))
            .children(Self::render_update(cx))
    }
}
