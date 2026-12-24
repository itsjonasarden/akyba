//! The sidebar while a review is in front: back to the agents, what's reviewed, then the guide's
//! chapters, every file, or the author's turns, and how much is left to read.

use akyba_core::review::ReviewFile;
use akyba_design::{color, icon, space, text, tone};
use gpui_kit::{
    AnyElement, App, Entity, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, prelude::FluentBuilder as _, px,
};

use super::page::{Picked, ReviewPage, Tab};
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// A time of day, as the turns show it: "10:51".
#[must_use]
pub fn clock(seconds: i64) -> String {
    use chrono::TimeZone as _;
    chrono::Local.timestamp_opt(seconds, 0).single().map_or_else(String::new, |time| time.format("%H:%M").to_string())
}

/// When a commit was made, as its row says it: the time today, else the day ("10:51", "23 Dec").
#[must_use]
pub fn when(seconds: i64) -> String {
    use chrono::TimeZone as _;
    let Some(time) = chrono::Local.timestamp_opt(seconds, 0).single() else { return String::new() };
    if time.date_naive() == chrono::Local::now().date_naive() {
        time.format("%H:%M").to_string()
    } else {
        time.format("%-d %b").to_string()
    }
}

/// The review's sidebar.
pub fn render(page: &Entity<ReviewPage>, cx: &mut App) -> AnyElement {
    let this = page.read(cx);
    let number = this.subject.pull_request;
    let title = this.loaded.as_ref().map_or_else(|| this.subject.branch.clone(), |loaded| loaded.title.clone());
    let tab = this.tab;
    let back = page.clone();
    // One line a control high, as the middle's row and To send's head are, so the three heads end on
    // one line: the review's name, then its title, faint, cut short (whole under the pointer).
    let header = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(chrome::CONTROL_HEIGHT))
        .text_scale(text::LABEL)
        .child(
            chrome::icon_button("review-back", "arrow-left", true)
                .tooltip(chrome::tip_for("Back to agents", super::BackToAgents))
                .on_click(move |_, _, cx| back.update(cx, ReviewPage::back)),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_baseline()
                .gap(len(space::SPACE_2))
                .child(
                    div()
                        .flex_none()
                        .font_weight(theme::name_weight())
                        .text_color(theme::color(color::INK))
                        .child(number.map_or_else(|| "Review".to_owned(), |number| format!("Review #{number}"))),
                )
                .child(
                    div()
                        .id("review-title")
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme::color(color::INK_FAINT))
                        .child(title.clone())
                        .tooltip(chrome::tip_saying(title)),
                ),
        );
    // A branch whose work wasn't done in Akyba's panes has commits to list, not turns.
    let steps = if this.loaded.as_ref().is_some_and(|loaded| loaded.turns.is_empty() && !loaded.log.is_empty()) {
        "Commits"
    } else {
        "Turns"
    };
    // The same tabs as the sidebar's Files and Changes, edge to edge.
    let tabs = chrome::tab_strip().children([(Tab::Guide, "Guide"), (Tab::Files, "Files"), (Tab::Turns, steps)].map(
        |(which, words)| {
            let page = page.clone();
            chrome::tab(SharedString::from(format!("review-tab-{words}")), tab == which)
                .flex_1()
                .px(len(space::SPACE_4))
                .child(words)
                .on_click(move |_, _, cx| page.update(cx, |page, cx| page.set_tab(which, cx)))
        },
    ));
    let list = match tab {
        Tab::Guide => guide(page, cx),
        Tab::Files => files(page, cx),
        Tab::Turns => turns(page, cx),
    };
    let foot = foot(page.read(cx));
    chrome::panel()
        .gap(len(space::SPACE_1))
        .child(header)
        .child(chrome::section_line())
        .child(tabs)
        .child(
            chrome::card_list(div().id("review-nav").flex().flex_col().flex_1().min_h_0().overflow_y_scroll())
                .mt(px(0.) - len(space::SPACE_1))
                .children(list),
        )
        .child(foot)
        .into_any_element()
}

/// A row of the list: lit under the pointer, filled while picked, to the card's inner edges.
fn row(id: impl Into<gpui_kit::ElementId>, picked: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    chrome::picked_fill(
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_3))
            .h(px(akyba_design::size::ROW))
            .px(chrome::card_row_inset(space::SPACE_3))
            .cursor_pointer()
            .text_scale(text::LABEL),
        picked,
    )
}

/// A count at a row's end.
fn count(words: impl Into<SharedString>) -> gpui_kit::Div {
    div()
        .flex_none()
        .font_family(akyba_design::font::MONO)
        .text_scale(text::MICRO)
        .text_color(theme::color(color::INK_FAINT))
        .child(words.into())
}

/// A file's row: its icon, name and folder, what it changed, and its tick (none for files not counted).
fn file_row(page: &Entity<ReviewPage>, file: &ReviewFile, indent: bool, picked: bool, folder: bool) -> AnyElement {
    let (name, dir) = match file.path.rsplit_once('/') {
        Some((dir, name)) => (name.to_owned(), dir.to_owned()),
        None => (file.path.clone(), String::new()),
    };
    let path = file.path.clone();
    let open = page.clone();
    let ticked = page.clone();
    let tick_path = file.path.clone();
    let gone = file.status == akyba_core::review::FileStatus::Deleted;
    row(SharedString::from(format!("review-file-{}", file.path)), picked)
        .when(indent, |row| row.pl(chrome::card_row_inset(space::SPACE_3) + len(space::SPACE_5)))
        .child(chrome::icon(
            if file.kind.counted() { "file-code" } else { "file" },
            icon::SM,
            theme::color(color::INK_MUTED),
        ))
        // The name takes the room it needs and the folder what's left, each cut short with an
        // ellipsis (the folder first) before the counts, which keep theirs. A folder with less room
        // than a few letters would be a lone "…": it wraps to a second line instead, which the one
        // line's height hides, so a long name stands alone.
        .child(
            div()
                .flex()
                .flex_wrap()
                .content_start()
                .flex_1()
                .min_w_0()
                .h(px(text::LABEL.line_height))
                .line_height(px(text::LABEL.line_height))
                .overflow_hidden()
                .items_baseline()
                .gap(len(space::SPACE_2))
                .child(
                    div()
                        .flex_shrink(1.)
                        .min_w_0()
                        .truncate()
                        .text_color(if file.kind.counted() { chrome::row_name() } else { chrome::row_quiet() })
                        .when(gone, gpui_kit::Styled::line_through)
                        .child(name),
                )
                .when(folder && !dir.is_empty(), |names| {
                    names.child(chrome::tag(dir).text_scale(text::META).flex_1().min_w(len(space::SPACE_6)).truncate())
                }),
        )
        .child(crate::git::changes_view::stats(file.added, file.removed))
        .when(file.kind.counted(), |row| {
            row.child(
                chrome::checkbox(
                    SharedString::from(format!("review-tick-{}", file.path)),
                    if file.reviewed { akyba_core::git::Staged::Yes } else { akyba_core::git::Staged::No },
                )
                .tooltip(chrome::tip(if file.reviewed { "Mark not reviewed" } else { "Mark reviewed" }))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    ticked.update(cx, |page, cx| page.toggle_reviewed(&tick_path, cx));
                }),
            )
        })
        .on_click(move |_, _, cx| open.update(cx, |page, cx| page.pick(Picked::File(path.clone()), cx)))
        .into_any_element()
}

/// The guide: the overview, the chapters in reading order (the one picked unfolded to its files),
/// and the tests and generated files folded away.
fn guide(page: &Entity<ReviewPage>, cx: &App) -> Vec<AnyElement> {
    let this = page.read(cx);
    let mut rows = Vec::new();
    let overview = page.clone();
    rows.push(
        row("review-overview-row", this.picked == Picked::Overview)
            .child(chrome::icon("book-open", icon::SM, theme::color(color::INK_MUTED)))
            .child(div().flex_none().text_color(chrome::row_name()).child("Overview"))
            .child(chrome::tag("What changed and why").text_scale(text::META).flex_shrink(1.).min_w_0().truncate())
            .on_click(move |_, _, cx| overview.update(cx, |page, cx| page.pick(Picked::Overview, cx)))
            .into_any_element(),
    );
    let chapters = this.chapters();
    if this.loaded.as_ref().is_some_and(|loaded| loaded.guide.is_some()) {
        rows.push(chrome::heading("Chapters", Some(chapters.len())).into_any_element());
    }
    let total = chapters.len();
    for (at, (index, chapter)) in chapters.iter().enumerate() {
        let index = *index;
        let picked = this.picked == Picked::Chapter(index);
        let done = this.chapter_done(index);
        let left = this.chapter_left(index);
        let pick = page.clone();
        rows.push(
            row(("review-chapter", index), picked)
                .child(count(format!("{:02} / {total:02}", at + 1)).text_scale(text::LABEL))
                .child(div().flex_1().min_w_0().truncate().text_color(chrome::row_name()).child(chapter.title.clone()))
                .child(if done {
                    chrome::icon("check", icon::SM, theme::color(color::INK_MUTED)).into_any_element()
                } else {
                    count(left.to_string()).into_any_element()
                })
                .on_click(move |_, _, cx| pick.update(cx, |page, cx| page.pick(Picked::Chapter(index), cx)))
                .into_any_element(),
        );
        if picked && !done {
            for file in this.chapter_files(index) {
                let shown = this.picked == Picked::File(file.path.clone());
                rows.push(file_row(page, &file, true, shown, true));
            }
        }
    }
    if this.loaded.is_some() && chapters.is_empty() && this.loaded.as_ref().is_some_and(|loaded| loaded.guide.is_some())
    {
        rows.push(quiet("Nothing to read in this scope."));
    }
    let hidden = this.hidden_files();
    if !hidden.is_empty() {
        let lines: usize = hidden.iter().map(ReviewFile::lines).sum();
        let open = this.hidden_open;
        let fold = page.clone();
        let files = if hidden.len() == 1 {
            "1 file, not counted".to_owned()
        } else {
            format!("{} files, not counted", hidden.len())
        };
        rows.push(
            row("review-hidden", false)
                .child(chrome::fold_chevron(open))
                // The title gives way; how many files and lines are never cut.
                .child(div().flex_1().min_w_0().truncate().text_color(chrome::row_quiet()).child("Tests and generated"))
                .child(chrome::tag(files).text_scale(text::META))
                .child(count(lines.to_string()))
                .tooltip(chrome::tip("Tests and generated files, left out of the count"))
                .on_click(move |_, _, cx| {
                    fold.update(cx, |page, cx| {
                        page.hidden_open = !page.hidden_open;
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        if open {
            for file in &hidden {
                let shown = this.picked == Picked::File(file.path.clone());
                rows.push(file_row(page, file, true, shown, true));
            }
        }
    }
    rows
}

/// Every file, by folder.
fn files(page: &Entity<ReviewPage>, cx: &App) -> Vec<AnyElement> {
    let this = page.read(cx);
    let files = this.review_files();
    let mut rows = Vec::new();
    let mut last_folder = None;
    for file in super::page::sidebar_order(&files) {
        let folder = file.path.rsplit_once('/').map_or("", |(dir, _)| dir);
        if last_folder != Some(folder) && !folder.is_empty() {
            rows.push(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .h(px(akyba_design::size::ROW))
                    .px(chrome::card_row_inset(space::SPACE_3))
                    .text_scale(text::LABEL)
                    .child(chrome::icon("folder-open", icon::SM, theme::color(color::INK_MUTED)))
                    .child(div().min_w_0().truncate().text_color(chrome::row_quiet()).child(folder.to_owned()))
                    .into_any_element(),
            );
        }
        last_folder = Some(folder);
        let shown = this.picked == Picked::File(file.path.clone());
        rows.push(file_row(page, file, !folder.is_empty(), shown, false));
    }
    if files.is_empty() && this.loaded.is_some() {
        rows.push(quiet("Nothing changed in this scope."));
    }
    rows
}

/// The author's turns: what each was asked, and when; a line where you last looked.
fn turns(page: &Entity<ReviewPage>, cx: &App) -> Vec<AnyElement> {
    let this = page.read(cx);
    let Some(loaded) = &this.loaded else { return Vec::new() };
    let mut rows = Vec::new();
    for turn in &loaded.turns {
        if loaded.last_looked.is_some_and(|looked| turn.number == looked + 1) {
            rows.push(since_you_looked());
        }
        let number = turn.number;
        let pick = page.clone();
        let fresh = loaded.last_looked.is_none_or(|looked| number > looked);
        let files = if turn.files.len() == 1 { "1 file".to_owned() } else { format!("{} files", turn.files.len()) };
        rows.push(
            chrome::picked_fill(
                div()
                    .id(("review-turn", number as usize))
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(len(space::SPACE_1))
                    .px(chrome::card_row_inset(space::SPACE_3))
                    .py(len(space::SPACE_3))
                    .cursor_pointer(),
                this.picked == Picked::Turn(number),
            )
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(len(space::SPACE_3))
                    .text_scale(text::META)
                    .text_color(theme::color(if fresh { color::INK } else { color::INK_MUTED }))
                    .child(div().font_weight(theme::name_weight()).child(format!("Turn {number}")))
                    .child(chrome::tag(clock(turn.ended)))
                    .child(div().flex_1())
                    .child(chrome::tag(files)),
            )
            .child(
                div()
                    .text_scale(text::LABEL)
                    .text_color(chrome::row_name())
                    .line_clamp(2)
                    .text_ellipsis()
                    .child(turn.asked.clone().unwrap_or_else(|| "Asked in the terminal".to_owned())),
            )
            .on_click(move |_, _, cx| pick.update(cx, |page, cx| page.pick(Picked::Turn(number), cx)))
            .into_any_element(),
        );
    }
    // The commits no turn made: all of them on a branch without turns, under their own heading after
    // the turns where there are both.
    if !loaded.log.is_empty() && !loaded.turns.is_empty() {
        rows.push(chrome::heading("Commits", Some(loaded.log.len())).into_any_element());
    }
    let any_seen = loaded.log.iter().any(|commit| commit.seen);
    let mut marked = false;
    for (index, commit) in loaded.log.iter().enumerate() {
        if any_seen && !commit.seen && !marked {
            marked = true;
            rows.push(since_you_looked());
        }
        let picked = this.picked == Picked::Commit(commit.hash.clone());
        rows.push(commit_row(page, commit, index, picked));
    }
    if loaded.turns.is_empty() && loaded.log.is_empty() {
        rows.push(quiet("No turns or commits on this branch yet."));
    }
    rows
}

/// A commit's row: its short hash, when, its size, and its message.
fn commit_row(
    page: &Entity<ReviewPage>,
    commit: &akyba_core::review::Commit,
    index: usize,
    picked: bool,
) -> AnyElement {
    let hash = commit.hash.clone();
    let pick = page.clone();
    let files = if commit.files == 1 { "1 file".to_owned() } else { format!("{} files", commit.files) };
    chrome::picked_fill(
        div()
            .id(("review-commit", index))
            .flex()
            .flex_none()
            .flex_col()
            .gap(len(space::SPACE_1))
            .px(chrome::card_row_inset(space::SPACE_3))
            .py(len(space::SPACE_3))
            .cursor_pointer(),
        picked,
    )
    .child(
        div()
            .flex()
            .items_baseline()
            .gap(len(space::SPACE_3))
            .text_scale(text::META)
            .text_color(theme::color(if commit.seen { color::INK_MUTED } else { color::INK }))
            .child(
                div()
                    .font_family(akyba_design::font::MONO)
                    .font_weight(theme::name_weight())
                    .child(commit.hash.get(..7).unwrap_or(&commit.hash).to_owned()),
            )
            .child(chrome::tag(when(commit.time)))
            .child(div().flex_1())
            .child(chrome::tag(files))
            .child(crate::git::changes_view::stats(commit.added, commit.removed)),
    )
    .child(
        div()
            .text_scale(text::LABEL)
            .text_color(chrome::row_name())
            .line_clamp(2)
            .text_ellipsis()
            .child(commit.subject.clone()),
    )
    .on_click(move |_, _, cx| pick.update(cx, |page, cx| page.pick(Picked::Commit(hash.clone()), cx)))
    .into_any_element()
}

/// The line over the first turn or commit that came after you last looked.
fn since_you_looked() -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .px(chrome::card_row_inset(space::SPACE_3))
        .pt(len(space::SPACE_3))
        .pb(len(space::SPACE_1))
        .text_scale(text::MICRO)
        .text_color(theme::color(color::INK_MUTED))
        .child("Since you last looked")
        .child(div().flex_1().h(px(1.)).bg(chrome::line::inside()))
        .into_any_element()
}

/// How much is left: lines, files ticked, or turns since you last looked, with a meter.
fn foot(this: &ReviewPage) -> AnyElement {
    let (strong, rest, share) = match this.tab {
        Tab::Files => {
            let files: Vec<ReviewFile> = this.review_files().into_iter().filter(|file| file.kind.counted()).collect();
            let done = files.iter().filter(|file| file.reviewed).count();
            (format!("{done} of {}", files.len()), "files reviewed".to_owned(), Some(fraction(done, files.len())))
        }
        Tab::Turns => {
            let (fresh, kind) = this.loaded.as_ref().map_or((0, "turn"), |loaded| {
                if loaded.turns.is_empty() && !loaded.log.is_empty() {
                    (loaded.log.iter().filter(|commit| !commit.seen).count(), "commit")
                } else {
                    let fresh =
                        loaded.turns.iter().filter(|turn| loaded.last_looked.is_none_or(|looked| turn.number > looked));
                    (fresh.count(), "turn")
                }
            });
            let counted = if fresh == 1 { format!("1 {kind}") } else { format!("{fresh} {kind}s") };
            (counted, "since you last looked".to_owned(), None)
        }
        Tab::Guide => {
            let (left, all) = this.lines_left();
            if left == 0 {
                ("All read".to_owned(), format!("{all} lines"), Some(1.))
            } else {
                (format!("{left} lines"), format!("left of {all}"), Some(fraction(all - left, all)))
            }
        }
    };
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(len(space::SPACE_3))
        .mx(len(-space::SPACE_1))
        .px(len(space::SPACE_4))
        .py(len(space::SPACE_4))
        .border_t_1()
        .border_color(chrome::line::inside())
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(len(space::SPACE_2))
                .text_scale(text::META)
                .child(div().font_weight(theme::name_weight()).text_color(theme::color(color::INK)).child(strong))
                .child(div().text_color(theme::color(color::INK_MUTED)).child(rest)),
        )
        .children(share.map(meter))
        .into_any_element()
}

fn fraction(done: usize, all: usize) -> f32 {
    if all == 0 {
        return 1.;
    }
    #[expect(clippy::cast_precision_loss, reason = "a share of a few thousand lines")]
    let share = done as f32 / all as f32;
    share
}

/// The share read, as twenty low segments: read ones in ink, the rest a rule's grey.
fn meter(share: f32) -> gpui_kit::Div {
    const SEGMENTS: u8 = 20;
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a share of 20 segments")]
    let lit = (share.clamp(0., 1.) * f32::from(SEGMENTS)).round() as u8;
    div().flex().w_full().gap(len(space::SPACE_0)).children((0..SEGMENTS).map(|index| {
        div().flex_1().h(px(4.)).bg(if index < lit { theme::color(color::INK_MUTED) } else { theme::tone(tone::RULE) })
    }))
}

fn quiet(words: &'static str) -> AnyElement {
    div()
        .px(chrome::card_row_inset(space::SPACE_3))
        .py(len(space::SPACE_3))
        .text_scale(text::LABEL)
        .text_color(theme::color(color::INK_MUTED))
        .child(words)
        .into_any_element()
}
