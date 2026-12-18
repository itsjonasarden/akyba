//! Clean up worktrees (the repository's ⋯ and the menu bar): the worktrees whose work is done
//! (their branch merged, or their pull request merged or closed) with no pane open in them,
//! nothing uncommitted and no program running there, each with what it was, ticked to go.
//! "Remove N worktrees" asks first, then removes them as Worktrees does: each recipe's cleanup,
//! the folder, and the branch when git agrees it's merged. Anything still in use is never listed.

use std::collections::HashSet;
use std::path::PathBuf;

use akyba_design::{color, space};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    AppContext as _, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div, px,
};

use crate::chrome;
use crate::git::worktrees_view::{Row, folder_name, read_rows};
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::workspace::Workspace;
use akyba_core::git::Staged;
use akyba_design::text;

pub struct CleanupView {
    workspace: WeakEntity<Workspace>,
    /// The main checkout.
    repo: PathBuf,
    /// Folders Akyba's panes work in.
    pane_folders: Vec<PathBuf>,
    /// The finished worktrees; `None` while they're looked for.
    rows: Option<Vec<Row>>,
    /// The ones ticked to go, by folder.
    picked: HashSet<PathBuf>,
    removing: bool,
    /// What the last removal said.
    said: Option<String>,
    /// A spike acted already.
    spiked: bool,
}

impl CleanupView {
    fn new(
        workspace: WeakEntity<Workspace>,
        repo: PathBuf,
        pane_folders: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            workspace,
            repo,
            pane_folders,
            rows: None,
            picked: HashSet::new(),
            removing: false,
            said: None,
            spiked: false,
        };
        view.read(window, cx);
        view
    }

    /// Looks for the finished worktrees off the main thread (git, `lsof` and `gh` take a while), and
    /// ticks them all.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (repo, panes) = (self.repo.clone(), self.pane_folders.clone());
        cx.spawn_in(window, async move |this, cx| {
            let rows = cx
                .background_spawn(async move {
                    read_rows(&repo, &panes)
                        .into_iter()
                        .filter(|row| !row.worktree.main && row.blocker().is_none())
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.picked = rows.iter().map(|row| row.worktree.path.clone()).collect();
                this.rows = Some(rows);
                this.act_from_env(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Spikes untick a worktree by its folder name (`AKYBA_CLEANUP_UNTICK`), then press Remove
    /// (`AKYBA_CLEANUP_REMOVE=ask` shows the question, `=yes` answers it), once.
    fn act_from_env(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.spiked, true) {
            return;
        }
        if let Ok(name) = std::env::var("AKYBA_CLEANUP_UNTICK") {
            self.picked.retain(|path| folder_name(path) != name);
        }
        match std::env::var("AKYBA_CLEANUP_REMOVE").as_deref() {
            Ok("ask") => self.ask_remove(window, cx),
            Ok("yes") => self.remove(window, cx),
            _ => {}
        }
    }

    fn ask_remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.picked.len();
        if count == 0 {
            return;
        }
        let view = cx.weak_entity();
        chrome::confirm(
            format!("Remove {}?", worktrees_word(count)),
            "Their folders go, with their merged branches. Nothing uncommitted is in them.",
            "Remove",
            move |window, cx| {
                let _ = view.update(cx, |this, cx| this.remove(window, cx));
            },
            window,
            cx,
        );
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let going: Vec<_> = self
            .rows
            .iter()
            .flatten()
            .filter(|row| self.picked.contains(&row.worktree.path))
            .map(|row| row.worktree.clone())
            .collect();
        self.removing = true;
        self.said = None;
        cx.notify();
        let repo = self.repo.clone();
        cx.spawn_in(window, async move |this, cx| {
            let said = cx.background_spawn(async move { crate::git::worktrees_view::remove_all(&repo, &going) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.removing = false;
                this.said = Some(said);
                this.read(window, cx);
                if let Some(workspace) = this.workspace.upgrade() {
                    workspace.update(cx, |_, cx| cx.notify());
                }
            });
        })
        .detach();
    }

    fn render_row(&self, index: usize, row: &Row, now: i64, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let path = row.worktree.path.clone();
        let picked = self.picked.contains(&path);
        // What it was: its branch, its pull request, and when it last changed.
        let detail = [
            row.worktree.branch.clone(),
            row.pull_request.as_ref().map(|pr| format!("#{} {}", pr.number, pr.title)),
            row.last_commit.map(|time| format!("last change {}", crate::git::worktrees_view::ago(now - time))),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        div()
            .id(("cleanup-row", index))
            .flex()
            .items_center()
            .gap(len(space::SPACE_3))
            .px(len(space::SPACE_3))
            .py(len(space::SPACE_2))
            .cursor_pointer()
            .child(crate::git::changes_view::checkbox(
                ("cleanup-pick", index),
                if picked { Staged::Yes } else { Staged::No },
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_scale(text::BODY)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(chrome::row_name(false))
                            .child(folder_name(&path)),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_scale(text::META)
                            .text_color(theme::color(color::INK_FAINT))
                            .child(detail),
                    ),
            )
            .children(row.finished().map(|why| {
                div().flex_none().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child(why)
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.picked.remove(&path) {
                    this.picked.insert(path.clone());
                }
                cx.notify();
            }))
    }
}

impl Render for CleanupView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let quiet = |words: String| {
            div().py(len(space::SPACE_2)).text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(words)
        };
        let Some(rows) = self.rows.clone() else {
            return quiet("Looking for finished worktrees…".to_owned()).into_any_element();
        };
        let said = self
            .said
            .clone()
            .map(|said| div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child(said));
        if rows.is_empty() {
            return div()
                .flex()
                .flex_col()
                .gap(len(space::SPACE_2))
                .children(said)
                .child(quiet(
                    "Nothing to clean up. A worktree is finished when its branch or pull request is merged, or its pull request closed, with no pane open in it and nothing uncommitted."
                        .to_owned(),
                ))
                .into_any_element();
        }
        let now = crate::git::worktrees_view::now();
        let mut list = div().id("cleanup-list").flex().flex_col().max_h(px(440.)).overflow_y_scroll();
        for (index, row) in rows.iter().enumerate() {
            list = list.child(self.render_row(index, row, now, cx));
        }
        let count = self.picked.len();
        let action = if self.removing {
            div()
                .text_scale(text::LABEL)
                .text_color(theme::color(color::INK_MUTED))
                .child("Removing…")
                .into_any_element()
        } else {
            chrome::button("cleanup-remove", format!("Remove {}", worktrees_word(count)), count > 0)
                .on_click(cx.listener(|this, _, window, cx| this.ask_remove(window, cx)))
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .child(
                div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child(
                    "Merged, or their pull request merged or closed, with no pane open and nothing uncommitted.",
                ),
            )
            .child(list)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .pt(len(space::SPACE_2))
                    .child(div().flex_1().min_w_0().children(said))
                    .child(action),
            )
            .into_any_element()
    }
}

/// "1 worktree", "3 worktrees".
fn worktrees_word(count: usize) -> String {
    if count == 1 { "1 worktree".to_owned() } else { format!("{count} worktrees") }
}

/// Opens Clean up worktrees for the main checkout `repo`. `pane_folders` are where Akyba's panes
/// work: a worktree with a pane in it isn't finished.
pub fn open(
    workspace: WeakEntity<Workspace>,
    repo: PathBuf,
    pane_folders: Vec<PathBuf>,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let view = cx.new(|cx| CleanupView::new(workspace, repo, pane_folders, window, cx));
    window.open_dialog(cx, move |dialog, _, _| {
        chrome::dialog(dialog, "Clean up worktrees", akyba_design::size::DIALOG_LARGE, view.clone())
    });
}
