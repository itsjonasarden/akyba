//! Comments on a review, for the agent: the + in a line's gutter (or C) opens a box under it,
//! comments gather under their lines as in a pull request review, and "Send N comments to the agent"
//! hands them all over in one message, each with its file, lines and code (`akyba_core::git::review`).
//!
//! Each change (hunk) offers "Revert this change" on its `@@` line, leaving the file's other changes
//! as they are; it asks first, and can be undone until the next one. A file's header stages it.
//!
//! Each file's header says what was asked that changed it (`akyba_core::agents::prompts`), so the intent
//! sits beside the diff.

use std::path::PathBuf;

use akyba_core::agents::prompts::{self, Asked};
use akyba_core::git::hunks::{self, Hunk};
use akyba_core::git::review::{self, Comment};
use akyba_core::git::{self, Scope};
use akyba_design::{color, space};
use gpui_kit::component::diff::{DiffAnnotation, DiffFile, DiffLinePosition, DiffLineRange, DiffSide};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::text;

/// The comments are ready for the agent working in `repo`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Stage,
    Revert,
    Undo,
}

/// Files in `repo` changed under the review (a change staged, reverted or put back), so the list of
/// changes should be read again.
pub struct Touched {
    pub repo: PathBuf,
}

pub struct SendToAgent {
    pub repo: PathBuf,
    pub message: String,
}

/// Where `range` is once `before` has become `after`; `None` when its file isn't in both.
pub fn moved(range: &DiffLineRange, before: &[DiffFile], after: &[DiffFile]) -> Option<DiffLineRange> {
    let find = |files: &[DiffFile]| files.iter().find(|file| file.path() == range.path()).cloned();
    find(before)?.range_in(&find(after)?, range)
}

struct Written {
    id: u64,
    range: DiffLineRange,
    text: String,
}

/// The comment being written, under the line it's about.
struct Writing {
    range: DiffLineRange,
    /// The comment being changed, when it's one already written.
    editing: Option<u64>,
    input: Entity<InputState>,
    _events: Subscription,
}

pub struct ReviewComments {
    /// The linked Mac and root, when the changes are another Mac's (Machines).
    linked: Option<(u64, String)>,
    /// Their patch as that Mac last sent it, to pick changes from.
    linked_patch: String,
    /// A change was handed to that Mac and its answer hasn't come.
    linked_pending: bool,
    /// Where the reviewed files are.
    repo: PathBuf,
    /// Which changes are reviewed: staging only makes sense for uncommitted ones.
    scope: Scope,
    /// The change the last clicked line is in.
    picked: Option<Hunk>,
    /// The change last reverted, to put back.
    reverted: Option<Hunk>,
    /// What the last stage or revert said.
    said: Option<Result<String, String>>,
    /// The prompts that changed each file, relative to `repo`, oldest first.
    asked: std::collections::HashMap<String, Vec<Asked>>,
    /// When they were last read, so a busy agent doesn't have its transcripts read every second.
    asked_at: Option<std::time::Instant>,
    /// How much of each changed file is staged, relative to `repo`: a staged one offers Unstage.
    staging: std::collections::HashMap<String, git::Staged>,
    written: Vec<Written>,
    writing: Option<Writing>,
    next: u64,
}

impl EventEmitter<SendToAgent> for ReviewComments {}
impl EventEmitter<Touched> for ReviewComments {}

impl ReviewComments {
    pub fn new(repo: PathBuf, scope: Scope) -> Self {
        Self {
            linked: None,
            linked_patch: String::new(),
            linked_pending: false,
            repo,
            scope,
            picked: None,
            reverted: None,
            said: None,
            asked: std::collections::HashMap::new(),
            asked_at: None,
            staging: std::collections::HashMap::new(),
            written: Vec::new(),
            writing: None,
            next: 0,
        }
    }

    /// The comments on another Mac's changes (Machines): changes are picked from the patch it sent
    /// and staged, reverted or put back there; what was asked comes with its git state.
    pub fn linked(mut self, machine: u64, root: String) -> Self {
        self.linked = Some((machine, root));
        self
    }

    /// Another Mac's changes as it read them, with what was asked that changed each file.
    pub fn take_linked(
        &mut self,
        patch: &str,
        asked: &std::collections::HashMap<String, Vec<Asked>>,
        cx: &mut Context<Self>,
    ) {
        patch.clone_into(&mut self.linked_patch);
        self.asked.clone_from(asked);
        self.linked_pending = false;
        cx.notify();
    }

    /// That Mac couldn't do what was asked: says why, when it was this.
    pub fn linked_failed(&mut self, message: &str, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.linked_pending) {
            self.said = Some(Err(message.to_owned()));
            self.reverted = None;
            cx.notify();
        }
    }

    /// Reads what was asked that changed each file, at most every 20 seconds.
    pub fn read_prompts(&mut self, cx: &mut Context<Self>) {
        if self.linked.is_some() {
            return;
        }
        if self.asked_at.is_some_and(|at| at.elapsed() < std::time::Duration::from_secs(20)) {
            return;
        }
        self.asked_at = Some(std::time::Instant::now());
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let asked = cx.background_spawn(async move { prompts::for_checkout(&repo) }).await;
            let _ = this.update(cx, |this, cx| {
                this.asked = asked;
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads how much of each changed file is staged, off the main thread.
    pub fn read_staged(&mut self, cx: &mut Context<Self>) {
        if self.linked.is_some() || !self.stages() {
            return;
        }
        let repo = self.repo.clone();
        cx.spawn(async move |this, cx| {
            let changes = cx.background_spawn(async move { git::changes(&repo) }).await;
            let staging: std::collections::HashMap<String, git::Staged> =
                changes.into_iter().map(|change| (change.path, change.staged)).collect();
            let _ = this.update(cx, |this, cx| {
                if this.staging != staging {
                    this.staging = staging;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether all of `path`'s changes are staged, so its header offers Unstage rather than Stage.
    pub fn all_staged(&self, path: &str) -> bool {
        self.staging.get(path) == Some(&git::Staged::Yes)
    }

    /// For a file's header: the last prompt that changed it, all of them on hover.
    pub fn render_asked(&self, path: &str) -> Option<AnyElement> {
        let asked = self.asked.get(path).filter(|asked| !asked.is_empty())?;
        let short = |text: &str, most: usize| {
            let line = text.lines().next().unwrap_or_default();
            if line.chars().count() > most || text.lines().nth(1).is_some() {
                format!("{}…", line.chars().take(most).collect::<String>().trim_end())
            } else {
                line.to_owned()
            }
        };
        let latest = asked.last().map(|asked| short(&asked.prompt, 70)).unwrap_or_default();
        let all =
            asked.iter().rev().take(5).map(|asked| format!("“{}”", short(&asked.prompt, 240))).collect::<Vec<_>>();
        let tip = format!("What was asked that changed this file, newest first:\n\n{}", all.join("\n\n"));
        Some(
            div()
                .id(gpui_kit::SharedString::from(format!("asked-{path}")))
                .flex_none()
                .max_w(px(420.))
                .truncate()
                .text_scale(text::META)
                .text_color(theme::color(color::INK_MUTED))
                .child(format!("Asked: “{latest}”"))
                .tooltip(crate::chrome::tip_saying(tip))
                .into_any_element(),
        )
    }

    /// Keeps every comment, the one being written too, on its lines as the changes are read again:
    /// on the nearest line left when its own is gone. One in a file that has no changes any more
    /// waits where it was, and shows again with the file.
    pub fn follow(&mut self, before: &[DiffFile], after: &[DiffFile], cx: &mut Context<Self>) {
        let ranges = self.written.iter_mut().map(|written| &mut written.range);
        for range in ranges.chain(self.writing.as_mut().map(|writing| &mut writing.range)) {
            if let Some(now) = moved(range, before, after) {
                *range = now;
            }
        }
        cx.notify();
    }

    /// Whether this holds the comments for `scope`'s changes in `repo`.
    pub fn is_for(&self, repo: &std::path::Path, scope: Scope) -> bool {
        self.repo == repo && self.scope == scope
    }

    /// Picks the change that `position`'s line is in, reading the diff again so it's current.
    pub fn pick(&mut self, position: &DiffLinePosition, cx: &mut Context<Self>) {
        if self.linked.is_some() {
            let removed = position.side() == DiffSide::Original;
            self.picked = hunks::at(&self.linked_patch, position.path(), position.line(), removed);
            self.said = None;
            cx.notify();
            return;
        }
        let (repo, scope) = (self.repo.clone(), self.scope);
        let (path, line, removed) =
            (position.path().to_string(), position.line(), position.side() == DiffSide::Original);
        cx.spawn(async move |this, cx| {
            let hunk =
                cx.background_spawn(async move { hunks::at(&git::patch(&repo, scope), &path, line, removed) }).await;
            let _ = this.update(cx, |this, cx| {
                this.picked = hunk;
                this.said = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// Presses Stage, Revert or Undo by name: for spikes (`AKYBA_REVIEW_ACT`).
    pub fn press(&mut self, name: &str, cx: &mut Context<Self>) {
        match name {
            "stage" => self.act(Action::Stage, cx),
            "revert" => self.act(Action::Revert, cx),
            "undo" => self.act(Action::Undo, cx),
            _ => {}
        }
    }

    /// Stages, reverts or puts back a change, off the main thread. The review follows the files.
    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        let hunk = match action {
            Action::Undo => self.reverted.take(),
            Action::Stage | Action::Revert => self.picked.take(),
        };
        let Some(hunk) = hunk else { return };
        // Another Mac's is done there; its git state follows, or why it couldn't.
        if let Some((machine, root)) = self.linked.clone() {
            let op = match action {
                Action::Stage => akyba_core::phone::repo_files::HunkOp::Stage,
                Action::Revert => akyba_core::phone::repo_files::HunkOp::Revert,
                Action::Undo => akyba_core::phone::repo_files::HunkOp::Reapply,
            };
            let message = akyba_core::phone::protocol::FromPhone::Hunk { root, op, patch: hunk.patch() };
            crate::machines::tell(machine, &message, cx);
            self.linked_pending = true;
            self.said = Some(Ok(done_words(action, &hunk.path)));
            if action == Action::Revert {
                self.reverted = Some(hunk);
            }
            cx.notify();
            return;
        }
        let repo = self.repo.clone();
        let applied = hunk.clone();
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move {
                    match action {
                        Action::Stage => hunks::stage(&repo, &applied),
                        Action::Revert => hunks::revert(&repo, &applied),
                        Action::Undo => hunks::reapply(&repo, &applied),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.said = Some(match &done {
                    Ok(()) => Ok(done_words(action, &hunk.path)),
                    Err(problem) => Err(match action {
                        Action::Stage => format!("Couldn't stage the change: {problem}."),
                        Action::Revert => format!("Couldn't revert the change: {problem}."),
                        Action::Undo => format!("Couldn't put the change back: {problem}."),
                    }),
                });
                if done.is_ok() && action == Action::Revert {
                    this.reverted = Some(hunk);
                }
                if done.is_ok() {
                    cx.emit(Touched { repo: this.repo.clone() });
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens a box for a comment on `range`.
    pub fn start(&mut self, range: DiffLineRange, window: &mut Window, cx: &mut Context<Self>) {
        self.open_box(range, None, String::new(), window, cx);
    }

    /// Where the reviewed files are.
    pub fn repo(&self) -> &std::path::Path {
        &self.repo
    }

    /// Whether a comment is being written, so the review's keys leave its box alone.
    pub fn writing(&self) -> bool {
        self.writing.is_some()
    }

    /// How many comments wait for the agent.
    pub fn count(&self) -> usize {
        self.written.len()
    }

    /// Opens the box under `range`, holding `text` (a written comment's, to change it).
    fn open_box(
        &mut self,
        range: DiffLineRange,
        editing: Option<u64>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("What should the agent change here?").default_value(text)
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.add(cx);
            }
        });
        self.writing = Some(Writing { range, editing, input, _events: events });
        cx.notify();
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(writing) = self.writing.take() else { return };
        let text = writing.input.read(cx).value().trim().to_owned();
        if let Some(id) = writing.editing {
            // Changing one: emptied, it goes.
            if text.is_empty() {
                self.written.retain(|written| written.id != id);
            } else if let Some(written) = self.written.iter_mut().find(|written| written.id == id) {
                written.text = text;
            }
        } else if !text.is_empty() {
            self.next += 1;
            self.written.push(Written { id: self.next, range: writing.range, text });
        }
        cx.notify();
    }

    /// Adds a comment without the box: for spikes (`AKYBA_REVIEW_COMMENT`).
    pub fn comment(&mut self, range: DiffLineRange, text: &str, cx: &mut Context<Self>) {
        self.next += 1;
        self.written.push(Written { id: self.next, range, text: text.to_owned() });
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.writing = None;
        cx.notify();
    }

    fn edit(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(written) = self.written.iter().find(|written| written.id == id) else { return };
        let (range, text) = (written.range.clone(), written.text.clone());
        self.open_box(range, Some(id), text, window, cx);
    }

    fn remove(&mut self, id: u64, cx: &mut Context<Self>) {
        self.written.retain(|written| written.id != id);
        cx.notify();
    }

    /// Hands every comment to the agent, with the code each is about, and clears them.
    pub fn send(&mut self, cx: &mut Context<Self>) {
        // A comment still being written goes too.
        self.add(cx);
        if self.written.is_empty() {
            return;
        }
        let comments: Vec<Comment> = self
            .written
            .drain(..)
            .map(|written| {
                let path = written.range.path().to_string();
                let lines =
                    (written.range.start().min(written.range.end()), written.range.start().max(written.range.end()));
                let removed = written.range.side() == DiffSide::Original;
                // What's there now is on disk; removed lines are only in the diff, so they go unquoted.
                let code = if removed || self.linked.is_some() {
                    Vec::new()
                } else {
                    std::fs::read_to_string(self.repo.join(&path))
                        .map(|text| review::lines_of(&text, lines))
                        .unwrap_or_default()
                };
                Comment { path, lines, removed, code, text: written.text }
            })
            .collect();
        cx.emit(SendToAgent { repo: self.repo.clone(), message: review::message(&comments) });
        cx.notify();
    }

    /// Where each comment shows: under the last line it's about.
    pub fn annotations(&self) -> Vec<DiffAnnotation> {
        let under = |range: &DiffLineRange| DiffLinePosition::new(range.path().clone(), range.end_side(), range.end());
        let mut annotations: Vec<DiffAnnotation> = self
            .written
            .iter()
            .filter(|written| self.writing.as_ref().is_none_or(|writing| writing.editing != Some(written.id)))
            .map(|written| DiffAnnotation::line(("review-comment", written.id), under(&written.range)))
            .collect();
        if let Some(writing) = &self.writing {
            annotations.push(DiffAnnotation::line("review-writing", under(&writing.range)));
        }
        annotations
    }

    /// A comment, or the box for the one being written: set in from the gutter, under its line.
    pub fn render_annotation(&self, annotation: &DiffAnnotation, cx: &mut Context<Self>) -> AnyElement {
        // Set in past the two line-number columns, so a note starts where the code does.
        let gutters = px(64.); // the line-number columns' width, not a spacing step
        let inset = || div().ml(gutters).mr(len(space::SPACE_3)).my(len(space::SPACE_1)).text_scale(text::LABEL);
        if annotation.id() == &gpui_kit::ElementId::from("review-writing") {
            let Some(writing) = &self.writing else { return div().into_any_element() };
            let action = |id: &'static str, words: &'static str, primary: bool| {
                div()
                    .id(id)
                    .cursor_pointer()
                    .text_color(if primary { chrome::primary_ink() } else { theme::color(color::INK_MUTED) })
                    .hover(|style| style.text_color(theme::color(color::INK)))
                    .child(words)
            };
            return inset()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_2))
                .p(len(space::SPACE_2))
                .bg(theme::color(color::SURFACE))
                .border_1()
                .border_color(crate::chrome::line::inside())
                // One box: the field has no border of its own inside the comment's.
                .child(gpui_kit::component::input::Input::new(&writing.input).appearance(false))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(len(space::SPACE_4))
                        .child(
                            action("review-cancel", "Cancel", false)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
                        )
                        .child(
                            action("review-add", "Comment", true).on_click(cx.listener(|this, _, _, cx| this.add(cx))),
                        ),
                )
                .into_any_element();
        }
        let Some(written) = self
            .written
            .iter()
            .find(|written| annotation.id() == &gpui_kit::ElementId::from(("review-comment", written.id)))
        else {
            return div().into_any_element();
        };
        let id = written.id;
        let (start, end) =
            (written.range.start().min(written.range.end()), written.range.start().max(written.range.end()));
        let lines = if start == end { format!("line {start}") } else { format!("lines {start}–{end}") };
        let group = gpui_kit::SharedString::from(format!("review-comment-{id}"));
        let quiet = |key: &'static str, words: &'static str| {
            div()
                .id((key, id))
                .cursor_pointer()
                .text_color(theme::color(color::INK_MUTED))
                .hover(|style| style.text_color(theme::color(color::INK)))
                .child(words)
        };
        // A note ruled in grey on a faint fill: who and where, muted, then the words. Grey, as the
        // comment is the reader's own, not something at work (app ruled in blue).
        inset()
            .id(("review-note", id))
            .group(group.clone())
            .flex()
            .gap(len(space::SPACE_2))
            .py(len(space::SPACE_2))
            .px(len(space::SPACE_3))
            .border_l_2()
            .border_color(theme::color(color::INK_MUTED))
            .bg(theme::fill_hover())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_scale(text::META)
                            .text_color(theme::color(color::INK_MUTED))
                            .child(format!("You · {lines}")),
                    )
                    .child(div().text_color(theme::color(color::INK)).child(written.text.clone())),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(len(space::SPACE_3))
                    .text_scale(text::META)
                    .invisible()
                    .group_hover(group, gpui_kit::Styled::visible)
                    .child(
                        quiet("review-edit", "Edit")
                            .on_click(cx.listener(move |this, _, window, cx| this.edit(id, window, cx))),
                    )
                    .child(
                        quiet("review-remove", "Delete")
                            .on_click(cx.listener(move |this, _, _, cx| this.remove(id, cx))),
                    ),
            )
            .into_any_element()
    }

    /// The end of a change's `@@` line: "Revert this change", under the pointer. It asks first.
    pub fn render_revert(path: &str, label: &str, cx: &mut Context<Self>) -> AnyElement {
        let (path, label) = (path.to_owned(), label.to_owned());
        div()
            .id(gpui_kit::SharedString::from(format!("revert-{path}-{label}")))
            .flex_none()
            .cursor_pointer()
            .text_color(theme::color(color::INK_MUTED))
            .hover(|style| style.text_color(theme::color(color::INK)))
            // A spike shows it, to see one (`AKYBA_REVIEW_SHOW_REVERT=1`).
            .when(std::env::var_os("AKYBA_REVIEW_SHOW_REVERT").is_none(), |revert| {
                revert.invisible().group_hover("diff-hunk", gpui_kit::Styled::visible)
            })
            .child("Revert this change")
            .on_click(cx.listener(move |this, _, window, cx| this.ask_to_revert(&path, &label, window, cx)))
            .into_any_element()
    }

    /// Finds the change `label` (its `@@` line) heads in `path`, then asks before reverting it.
    fn ask_to_revert(&mut self, path: &str, label: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((line, removed)) = first_line(label) else { return };
        let (repo, scope, path) = (self.repo.clone(), self.scope, path.to_owned());
        // Another Mac's patch is the one it sent.
        let linked = self.linked.as_ref().map(|_| self.linked_patch.clone());
        let this = cx.weak_entity();
        let window = window.window_handle();
        cx.spawn(async move |_, cx| {
            let hunk = cx
                .background_spawn(async move {
                    let diff = linked.unwrap_or_else(|| git::patch(&repo, scope));
                    hunks::at(&diff, &path, line, removed)
                })
                .await;
            let Some(hunk) = hunk else { return };
            let _ = window.update(cx, |_, window, cx| {
                let file = hunk.path.clone();
                let picked = hunk.clone();
                let this = this.clone();
                chrome::confirm(
                    "Revert this change?",
                    format!("Its lines in {file} go back to what they were. Undo puts them back."),
                    "Revert",
                    move |_, cx| {
                        let picked = picked.clone();
                        let _ = this.update(cx, |this, cx| {
                            this.picked = Some(picked);
                            this.act(Action::Revert, cx);
                        });
                    },
                    window,
                    cx,
                );
            });
        })
        .detach();
    }

    /// What the last revert or stage did, and Undo after a revert: for the review's header.
    pub fn render_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let said = match self.said.clone()? {
            Ok(said) => said,
            // On the header's one line, as every error: the mark and words, whole under the pointer.
            Err(problem) => {
                return Some(
                    div()
                        .id("review-problem")
                        .min_w_0()
                        .tooltip(chrome::tip_saying(problem.clone()))
                        .child(chrome::problem_line(problem).text_scale(text::META))
                        .into_any_element(),
                );
            }
        };
        Some(
            div()
                .flex()
                .flex_none()
                .items_baseline()
                .gap(len(space::SPACE_3))
                .text_scale(text::META)
                .child(div().text_color(theme::color(color::INK_MUTED)).child(said))
                .children(self.reverted.is_some().then(|| {
                    div()
                        .id("review-undo")
                        .cursor_pointer()
                        // Ink beside the muted words that say what was done (app blue).
                        .text_color(theme::color(color::INK))
                        .hover(|style| style.text_color(theme::color(color::INK_MUTED)))
                        .child("Undo")
                        .on_click(cx.listener(|this, _, _, cx| this.act(Action::Undo, cx)))
                }))
                .into_any_element(),
        )
    }

    /// Stages all of `path`'s changes, off the main thread; `on: false` unstages them again.
    pub fn stage_file(&mut self, path: &str, on: bool, cx: &mut Context<Self>) {
        let (done_word, verb) = if on { ("Staged", "stage") } else { ("Unstaged", "unstage") };
        // Another Mac's is staged there; the review follows when its git state comes back.
        if let Some((machine, root)) = self.linked.clone() {
            let stage = akyba_core::phone::protocol::FromPhone::Stage { root, paths: vec![path.to_owned()], on };
            crate::machines::tell(machine, &stage, cx);
            self.said = Some(Ok(format!("{done_word} {path}.")));
            cx.notify();
            return;
        }
        let (repo, path) = (self.repo.clone(), path.to_owned());
        cx.spawn(async move |this, cx| {
            let staged = path.clone();
            let done = cx
                .background_spawn(async move {
                    if on { git::stage(&repo, &[staged]) } else { git::unstage(&repo, &[staged]) }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.said = Some(match done {
                    Ok(()) => Ok(format!("{done_word} {path}.")),
                    Err(problem) => {
                        let name = path.rsplit('/').next().unwrap_or(&path);
                        Err(format!("Couldn't {verb} {name}: {problem}."))
                    }
                });
                this.reverted = None;
                this.read_staged(cx);
                cx.emit(Touched { repo: this.repo.clone() });
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether staging makes sense: for work not committed yet.
    pub fn stages(&self) -> bool {
        self.scope == Scope::Uncommitted
    }
}

/// What's said once `action` is done to a change in `path`.
fn done_words(action: Action, path: &str) -> String {
    match action {
        Action::Stage => format!("Staged the change in {path}."),
        Action::Revert => format!("Reverted the change in {path}."),
        Action::Undo => format!("Put the change in {path} back."),
    }
}

/// The first line a hunk's `@@ -a,b +c,d @@` header names, and whether it's a removed one: the new
/// side's, unless the change only removes lines.
fn first_line(label: &str) -> Option<(usize, bool)> {
    let mut fields = label.split_whitespace().skip(1);
    let (old, new) = (fields.next()?.strip_prefix('-')?, fields.next()?.strip_prefix('+')?);
    let span = |field: &str| -> Option<(usize, usize)> {
        let mut parts = field.split(',');
        let start = parts.next()?.parse().ok()?;
        Some((start, parts.next().map_or(Some(1), |count| count.parse().ok())?))
    };
    let ((old_start, _), (new_start, new_count)) = (span(old)?, span(new)?);
    Some(if new_count == 0 { (old_start.max(1), true) } else { (new_start, false) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Empty, TestAppContext, VisualTestContext, size};

    fn read(lines: &str) -> Vec<DiffFile> {
        let count = lines.lines().count();
        let patch = format!("--- /dev/null\n+++ b/tour.rs\n@@ -0,0 +1,{count} @@\n{lines}");
        DiffFile::parse(&patch).expect("a patch of one new file")
    }

    #[test]
    fn comments_follow_their_lines_and_keep_their_words() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let window = app.open_window(size(px(400.), px(300.)), |window, cx| {
            let view = cx.new(|_| Empty);
            gpui_kit::base::Root::new(view, window, cx)
        });
        let cx = &mut VisualTestContext::from_window(window.into(), &app);
        let line = |number| DiffLineRange::new("tour.rs", DiffSide::Modified, number, number);
        let comments = cx.new(|_| ReviewComments::new(PathBuf::from("/acme-web"), Scope::Uncommitted));
        cx.update(|window, cx| {
            comments.update(cx, |comments, cx| {
                comments.comment(line(1), "Name it", cx);
                comments.start(line(3), window, cx);
                let input = comments.writing.as_ref().expect("a box is open").input.clone();
                input.update(cx, |input, cx| input.set_value("Use a ta", window, cx));
            });
        });
        let before = read("+one\n+two\n+three\n");
        let held = |comments: &ReviewComments, cx: &gpui_kit::App| {
            let writing = comments.writing.as_ref().expect("the box is still open");
            (comments.written[0].range.start(), writing.range.start(), writing.input.read(cx).value().to_string())
        };
        comments.update(cx, |comments, cx| {
            // Two lines above, and the one commented on is gone: the nearest left.
            comments.follow(&before, &read("+zero\n+half\n+two\n+three\n"), cx);
            assert_eq!(held(comments, cx), (3, 4, "Use a ta".to_owned()));
            // The file has no changes any more: both wait where they were.
            comments.follow(&before, &[], cx);
            assert_eq!(held(comments, cx), (3, 4, "Use a ta".to_owned()));
        });
    }

    #[test]
    fn a_hunk_header_names_its_first_line() {
        assert_eq!(first_line("@@ -1,3 +1,3 @@ function filter"), Some((1, false)));
        assert_eq!(first_line("@@ -12 +14,2 @@"), Some((14, false)));
        assert_eq!(first_line("@@ -7,2 +6,0 @@"), Some((7, true)));
        assert_eq!(first_line("not a header"), None);
    }
}
