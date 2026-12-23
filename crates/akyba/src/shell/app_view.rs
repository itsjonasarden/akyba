//! The window's root: the welcome screen until a project is picked, then the workspace for it.
//! Started from a terminal inside a folder, Akyba skips the welcome and opens that folder.

use std::path::{Path, PathBuf};

use akyba_design::{color, radius, space};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, ClickEvent, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, PathPromptOptions, Render, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

use crate::chrome;
use crate::settings;
use crate::spike;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::{OpenProject, Placement, Workspace};
use akyba_design::icon;
use akyba_design::text;

pub struct AppView {
    workspace: Option<Entity<Workspace>>,
    /// First run's setup, or Help → Getting started: shown instead of the window until it's done.
    setup: Option<(Entity<crate::shell::onboarding::Setup>, gpui_kit::Subscription)>,
    focus: FocusHandle,
}

impl AppView {
    pub fn new(project: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self { workspace: None, setup: None, focus: cx.focus_handle() };
        // Files with unsaved changes are asked about before the window closes.
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let workspace = this.upgrade().and_then(|view| view.read(cx).workspace.clone());
            workspace.is_none_or(|workspace| crate::workspace::may_close(&workspace, window, cx))
        });
        spike::start_window(window, cx);
        match project {
            Some(project) => view.open(&project, window, cx),
            None => window.focus(&view.focus, cx),
        }
        // A first run shows setup, over the folder Akyba was started in if there was one; someone who
        // used Akyba before gets the short one, once.
        let plan = crate::shell::onboarding::first_run();
        if plan != akyba_core::onboarding::Plan::Nothing {
            view.show_setup(plan, window, cx);
        }
        // A spike starts the tour (`AKYBA_TOUR=4`, the stop to show).
        crate::shell::tour::spike_start(window);
        view
    }

    /// Shows setup: first run's, or again from Help → Getting started.
    fn show_setup(&mut self, plan: akyba_core::onboarding::Plan, window: &mut Window, cx: &mut Context<Self>) {
        let project = self.workspace.as_ref().map(|workspace| workspace.read(cx).root().to_owned());
        let setup = cx.new(|cx| crate::shell::onboarding::Setup::new(plan, project, window, cx));
        if let Some(workspace) = &self.workspace {
            let workspace = workspace.downgrade();
            setup.update(cx, |setup, _| setup.opened(workspace));
        }
        let events = cx.subscribe_in(&setup, window, |this, _, event, window, cx| this.setup_said(event, window, cx));
        self.setup = Some((setup, events));
        cx.notify();
    }

    /// Opens what setup picked, unless it's `same` as what's open, and shows setup its workspace.
    fn open_from_setup(&mut self, project: &Path, same: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !same {
            self.open(project, window, cx);
        }
        if let (Some((setup, _)), Some(workspace)) = (&self.setup, &self.workspace) {
            let workspace = workspace.downgrade();
            setup.update(cx, |setup, _| setup.opened(workspace));
        }
    }

    fn setup_said(
        &mut self,
        event: &crate::shell::onboarding::SetupEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::shell::onboarding::SetupEvent;
        match event {
            SetupEvent::Open(project) => {
                let same =
                    self.workspace.as_ref().is_some_and(|workspace| workspace.read(cx).root() == project.as_path());
                let files = match &self.workspace {
                    Some(workspace) if !same => workspace.read(cx).unsaved_files(cx),
                    _ => Vec::new(),
                };
                if files.is_empty() {
                    self.open_from_setup(project, same, window, cx);
                    return;
                }
                let (this, project) = (cx.weak_entity(), project.clone());
                let open = move |window: &mut Window, cx: &mut gpui_kit::App| {
                    let _ = this.update(cx, |this, cx| this.open_from_setup(&project, same, window, cx));
                };
                crate::editor::unsaved::ask(files, false, open, window, cx);
            }
            SetupEvent::Done | SetupEvent::Skipped => {
                // Seen: it doesn't show on its own again.
                crate::shell::onboarding::mark_seen();
                self.setup = None;
                if matches!(event, SetupEvent::Done) && self.workspace.is_some() {
                    crate::shell::tour::start(window);
                }
                // With nothing holding the keyboard, the workspace takes it as it draws.
                if self.workspace.is_some() {
                    window.blur(cx);
                } else {
                    window.focus(&self.focus, cx);
                }
                cx.notify();
            }
        }
    }

    /// Opens `project`: its saved grid, else one shell in it.
    fn open(&mut self, project: &Path, window: &mut Window, cx: &mut Context<Self>) {
        settings::remember_project(project);
        let project = project.to_owned();
        self.workspace = Some(cx.new(|cx| {
            let mut workspace = Workspace::new(project, window, cx);
            match spike::panes() {
                Some(panes) => {
                    for index in 0..panes {
                        workspace.open_terminal(spike::placement(index, panes), window, cx);
                    }
                }
                None => {
                    // Last session's panes come back unless Settings → General says not to.
                    if !(settings::load().reopen_panes && workspace.restore(window, cx)) {
                        workspace.open_terminal(Placement::New, window, cx);
                    }
                }
            }
            spike::start(&workspace, window, cx);
            workspace
        }));
        cx.notify();
    }

    fn pick_folder(window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Add Repository".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let paths = match paths.await {
                Ok(Ok(Some(paths))) => paths,
                Ok(Err(_)) => {
                    let _ = this.update_in(cx, |_, window, cx| chrome::picker_failed(window, cx));
                    return;
                }
                _ => return,
            };
            let Some(project) = paths.into_iter().next() else { return };
            let _ = this.update_in(cx, |this, window, cx| this.open(&project, window, cx));
        })
        .detach();
    }

    fn render_recent(recent: &[PathBuf], cx: &mut Context<Self>) -> impl IntoElement {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        div().flex().flex_col().p(len(space::SPACE_1)).children(recent.iter().enumerate().map(|(index, project)| {
            let name =
                project.file_name().map_or_else(|| project.display().to_string(), |n| n.to_string_lossy().into_owned());
            let folder = match home.as_deref().and_then(|home| project.parent()?.strip_prefix(home).ok()) {
                Some(rest) => format!("~/{}", rest.display()),
                None => project.parent().map_or_else(String::new, |parent| parent.display().to_string()),
            };
            let project = project.clone();
            div()
                .id(("recent", index))
                .flex()
                .items_center()
                .gap(len(space::SPACE_3))
                .px(len(space::SPACE_4))
                .py(len(space::SPACE_3))
                .rounded(theme::corner(radius::RADIUS_SM))
                .cursor_pointer()
                .hover(|s| s.bg(theme::fill_hover()))
                .child(chrome::icon("folder", icon::LG, theme::color(color::INK_MUTED)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_scale(text::SUBTITLE)
                                .font_weight(theme::name_weight())
                                .text_color(theme::color(color::INK))
                                .truncate()
                                .child(name),
                        )
                        .child(
                            div()
                                .text_scale(text::META)
                                .text_color(theme::color(color::INK_FAINT))
                                .truncate()
                                .child(folder),
                        ),
                )
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.open(&project, window, cx)))
        }))
    }

    fn render_welcome(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let recent = settings::load().recent();
        let open = chrome::button("open-folder", "Open folder…", true)
            .tooltip(chrome::tip_for("Open a folder", OpenProject))
            .on_click(cx.listener(|_, _, window, cx| Self::pick_folder(window, cx)));
        div()
            .id("welcome")
            .size_full()
            .flex()
            .flex_col()
            .font_family(akyba_design::look().sans)
            // Every line at the text weight unless it says otherwise: GPUI would draw it at 400.
            .font_weight(theme::text_weight())
            .track_focus(&self.focus)
            .key_context("Welcome")
            .on_action(cx.listener(|_, _: &OpenProject, window, cx| Self::pick_folder(window, cx)))
            // The title bar's empty space, which zooms the window on a double-click as everywhere.
            .child(div().id("welcome-titlebar").flex_none().h(px(48.)).on_click(|event: &ClickEvent, window, _| {
                if event.click_count() == 2 {
                    window.titlebar_double_click();
                }
            }))
            .child(
                // A little above centre, where the eye takes the middle to be.
                div().relative().flex_1().flex().items_center().justify_center().pb(len(2. * space::SPACE_6)).child(
                    div()
                        .w(px(akyba_design::size::DIALOG_SMALL))
                        .flex()
                        .flex_col()
                        .gap(len(space::SPACE_6))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(len(space::SPACE_2))
                                .child(div().pb(len(space::SPACE_4)).child(chrome::mark(text::DISPLAY.size)))
                                .child(chrome::headline("Open a", "project", text::DISPLAY.size))
                                .child(div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(
                                    if recent.is_empty() {
                                        "Pick the folder you want your agents to work in."
                                    } else {
                                        "Pick up where you left off, or open another folder."
                                    },
                                )),
                        )
                        .children((!recent.is_empty()).then(|| chrome::card().child(Self::render_recent(&recent, cx))))
                        .child(div().flex().child(open)),
                ),
            )
    }
}

impl Render for AppView {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let setup = self.setup.as_ref().map(|(setup, _)| setup.clone());
        // The assistants' pictures move over the window without drawing it again: while only they
        // change, the workspace is reused as it was. The tour lights parts of it up, so it's drawn then.
        let pictures = self.workspace.as_ref().filter(|_| setup.is_none());
        let pictures = pictures.map(|workspace| workspace.read(cx).assistant_pictures(cx));
        let tour = crate::shell::tour::is_showing(window);
        let content = match (&setup, &self.workspace) {
            (Some(setup), _) => setup.clone().into_any_element(),
            (None, Some(workspace)) if tour => workspace.clone().into_any_element(),
            (None, Some(workspace)) => {
                workspace.clone().cached(gpui_kit::StyleRefinement::default().size_full()).into_any_element()
            }
            (None, None) => self.render_welcome(cx).into_any_element(),
        };
        // The theme's own ground, not the desktop, the same over any wallpaper. The cards stand on it.
        div()
            .relative()
            .size_full()
            .bg(theme::color(color::GROUND))
            .on_action(cx.listener(|this, _: &crate::shell::help::GettingStarted, window, cx| {
                this.show_setup(akyba_core::onboarding::Plan::Full, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::shell::help::TakeTour, window, cx| {
                if this.setup.is_none() && this.workspace.is_some() {
                    crate::shell::tour::start(window);
                    cx.notify();
                }
            }))
            // The tour's keys, before anything in the window gets them: Esc skips it, the arrows
            // step through it, Return goes on.
            .capture_key_down(|event: &gpui_kit::KeyDownEvent, window, cx| {
                if crate::shell::tour::key(&event.keystroke.key, window) {
                    cx.stop_propagation();
                }
            })
            .child(content)
            .children(pictures)
            // The tour, over everything while it shows; never with setup, and no hint either.
            .when(setup.is_none(), |root| root.children(crate::shell::tour::overlay(window, cx)))
    }
}
