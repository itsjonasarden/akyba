//! Teach the repo (⇧⌘P): a correction you gave an agent, kept for every session after it. The pane's
//! recent prompts, corrections marked first; pick one and say it as a lesson, then add it under the
//! instruction file's `## Lessons` (`akyba_core::agents::instructions::add_lesson`), where it shows in
//! Changes to review like any edit, or ask the agent to word it and add it itself. Each line of a
//! good instruction file is a mistake that won't happen again.

use std::path::PathBuf;

use akyba_core::agents::instructions;
use akyba_core::agents::prompts;
use akyba_design::{color, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::Workspace;
use akyba_design::text;

pub struct TeachView {
    workspace: WeakEntity<Workspace>,
    checkout: PathBuf,
    /// The pane's prompts, newest first, corrections marked.
    prompts: Vec<(String, bool)>,
    lesson: Entity<InputState>,
    /// The files a lesson can go in, and which is picked.
    files: Vec<PathBuf>,
    file: usize,
    said: Option<String>,
}

impl TeachView {
    fn new(
        workspace: WeakEntity<Workspace>,
        checkout: PathBuf,
        asked: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut prompts: Vec<(String, bool)> = asked
            .into_iter()
            .rev()
            .take(40)
            .map(|prompt| {
                let correction = prompts::is_correction(&prompt);
                (prompt, correction)
            })
            .collect();
        // Corrections first, each group newest first.
        prompts.sort_by_key(|(_, correction)| !correction);
        let lesson = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("The lesson, as an instruction: \"Keep loops readable; don't use reduce.\"")
        });
        // The repository's instruction files that exist; else a new AGENTS.md, which Claude Code and
        // Codex both read. The personal CLAUDE.local.md only where Claude reads CLAUDE files anyway:
        // making one beside a lone AGENTS.md would stop Claude Code reading that.
        let mut files: Vec<PathBuf> =
            ["AGENTS.md", "CLAUDE.md"].iter().map(|name| checkout.join(name)).filter(|path| path.is_file()).collect();
        if files.is_empty() {
            files.push(checkout.join("AGENTS.md"));
        }
        let local = checkout.join("CLAUDE.local.md");
        if local.is_file() || checkout.join("CLAUDE.md").is_file() {
            files.push(local);
        }
        Self { workspace, checkout, prompts, lesson, files, file: 0, said: None }
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lesson = self.lesson.read(cx).value().to_string();
        let Some(file) = self.files.get(self.file).cloned() else { return };
        match instructions::add_lesson(&file, &lesson) {
            Ok(_) => {
                let _ = self.workspace.update(cx, |workspace, cx| workspace.open_file(&file, window, cx));
                window.close_dialog(cx);
            }
            Err(problem) => {
                self.said = Some(problem);
                cx.notify();
            }
        }
    }

    fn ask_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let lesson = self.lesson.read(cx).value().trim().to_owned();
        let Some(file) = self.files.get(self.file) else { return };
        let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let message = format!(
            "Turn this into one short, general instruction for {name}, under its \"{}\" heading (add the heading if it isn't there), so future sessions don't repeat the mistake. Say it as a rule, not about this task alone:\n\n{lesson}\n",
            instructions::LESSONS
        );
        let checkout = self.checkout.clone();
        let _ = self.workspace.update(cx, |workspace, cx| workspace.send_to_agent(&checkout, &message, window, cx));
        window.close_dialog(cx);
    }
}

impl Render for TeachView {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list =
            chrome::dialog_list(div().id("teach-prompts").flex().flex_col().max_h(px(300.)).overflow_y_scroll());
        if self.prompts.is_empty() {
            list = list.child(
                div()
                    .py(len(space::SPACE_2))
                    .px(len(space::SPACE_5))
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("No agent session in this pane yet: write the lesson yourself below."),
            );
        }
        for (index, (prompt, correction)) in self.prompts.iter().enumerate() {
            let picked = prompt.clone();
            list = list.child(
                div()
                    .id(("teach-prompt", index))
                    .flex()
                    .items_start()
                    // Across the dialog, its words 16 in; at least a row's 28 tall.
                    .gap(len(space::SPACE_2))
                    .min_h(px(akyba_design::size::CONTROL))
                    .px(len(space::SPACE_5))
                    .py(len(space::SPACE_2))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::fill_hover()))
                    .child(
                        div()
                            .flex_none()
                            .w(px(80.))
                            .text_scale(text::MICRO)
                            .font_weight(theme::name_weight())
                            .text_color(theme::color(if *correction { color::AMBER_TEXT } else { color::INK_FAINT }))
                            .child(if *correction { "Correction" } else { "Prompt" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(text::LABEL)
                            .text_color(theme::color(color::INK))
                            .child(prompt.clone()),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let picked = picked.clone();
                        this.lesson.update(cx, |lesson, cx| lesson.set_value(picked, window, cx));
                    })),
            );
        }
        let labels: Vec<chrome::Choice> = self.files.iter().map(|file| chrome::Choice::new(file_label(file))).collect();
        let view = cx.weak_entity();
        let files = chrome::choice("teach-file", &labels, self.file, None, move |index, _, cx| {
            let _ = view.update(cx, |this, cx| {
                this.file = index;
                cx.notify();
            });
        });
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(
                div()
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("Pick what you told the agent, then say it as a lesson for every session after this one."),
            )
            .child(list)
            .child(crate::chrome::input(&self.lesson))
            .child(
                div()
                    .flex()
                    // 16 under what is above it, with the column's gap.
                    .pt(len(space::SPACE_3))
                    .items_center()
                    .gap(len(space::SPACE_2))
                    .child(files)
                    // What's wrong, as every problem is said: a red mark and words.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(text::LABEL)
                            .children(self.said.clone().map(chrome::problem)),
                    )
                    .child(
                        chrome::button("teach-agent", "Ask the agent to word it", false)
                            .on_click(cx.listener(|this, _, window, cx| this.ask_agent(window, cx))),
                    )
                    .child(
                        chrome::button("teach-add", "Add it", true)
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx))),
                    ),
            )
    }
}

/// A file a lesson can go in, as the choice reads: new or not, shared or only yours.
fn file_label(file: &std::path::Path) -> String {
    let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let new = if file.is_file() { "" } else { " (new)" };
    let whose = if name == "CLAUDE.local.md" { ", only yours" } else { "" };
    format!("{name}{new}{whose}")
}

/// Opens Teach the repo for the pane working in `checkout`, with the prompts typed in its session.
pub fn open(
    workspace: WeakEntity<Workspace>,
    checkout: PathBuf,
    asked: Vec<String>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let view = cx.new(|cx| TeachView::new(workspace, checkout, asked, window, cx));
    let field = view.read(cx).lesson.clone();
    chrome::open_dialog_at(&field, window, cx, move |dialog, _, _| {
        chrome::dialog(dialog, "Teach the repository", akyba_design::size::DIALOG_LARGE, view.clone())
    });
}
