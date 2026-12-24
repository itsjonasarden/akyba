//! The diff in the middle of the Review page: each file under a header that stays at the top while
//! its lines scroll (its path, what changed, Mark reviewed), each change under the function it's in
//! with the unchanged lines above it folded, and under their lines what a second agent found, your
//! comments and the box you write one in.

use std::rc::Rc;

use akyba_core::review::{Author, Comment, Confidence, Delivery, Finding, FindingState, Severity};
use akyba_design::{color, icon, space, text};
use gpui_kit::component::diff::{Diff, DiffAnnotation, DiffFile, DiffLinePosition, DiffSide};
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AnyElement, Context, ElementId, Entity, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, div, prelude::FluentBuilder as _, px,
};

use super::page::{ReviewPage, position_of};
use super::source::{self, Moved};
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// How far a card under a line is set in: past the two line-number columns, so it starts where the
/// code does.
const GUTTERS: f32 = 64.; // the line-number columns' width, not a spacing step

/// What the cards under the lines are drawn from, taken once per frame.
struct Cards {
    page: WeakEntity<ReviewPage>,
    comments: Vec<Comment>,
    findings: Vec<Finding>,
    moves: Vec<Moved>,
    writing: Option<Entity<InputState>>,
    dismissing: Option<(String, Entity<InputState>)>,
    target: Option<&'static str>,
}

/// The diff of what's picked, with its cards.
pub(super) fn render(page: &ReviewPage, cx: &mut Context<ReviewPage>) -> AnyElement {
    let weak = cx.weak_entity();
    let moves = page.loaded.as_ref().map(|loaded| loaded.moves.clone()).unwrap_or_default();
    let cards = Rc::new(Cards {
        page: weak.clone(),
        comments: page.comments.clone(),
        findings: page.findings.clone(),
        moves: moves.clone(),
        writing: page.writing.as_ref().map(|writing| writing.input.clone()),
        dismissing: page.dismissing.clone(),
        target: page.chosen_target().map(|target| source::short_name(target.agent)),
    });
    let mut annotations = Vec::new();
    for comment in &page.comments {
        // A finding's comment shows as the finding; a note has no line.
        if matches!(comment.author, Author::Finding { .. }) || matches!(comment.delivery, Delivery::Addressed { .. }) {
            continue;
        }
        if page.writing.as_ref().is_some_and(|writing| writing.editing.as_deref() == Some(comment.id.as_str())) {
            continue;
        }
        if let Some(position) = position_of(&comment.anchor) {
            annotations.push(DiffAnnotation::line(SharedString::from(format!("comment:{}", comment.id)), position));
        }
    }
    let running = matches!(page.ask, Some(akyba_core::review::AskState::Running { .. }));
    for finding in page.findings.iter().filter(|_| !running) {
        let position = DiffLinePosition::new(finding.path.clone(), DiffSide::Modified, finding.line);
        annotations.push(DiffAnnotation::line(SharedString::from(format!("finding:{}", finding.id)), position));
    }
    for (index, moved) in moves.iter().enumerate() {
        let id = SharedString::from(format!("moved:{index}"));
        // Over the moved lines: under the line before them, or under the file's header at its top.
        annotations.push(match moved.to_start.checked_sub(1).filter(|line| *line > 0) {
            Some(line) => DiffAnnotation::line(id, DiffLinePosition::new(moved.to.clone(), DiffSide::Modified, line)),
            None => DiffAnnotation::file(id, moved.to.clone()),
        });
    }
    if let Some(writing) = &page.writing {
        annotations.push(DiffAnnotation::line("writing", writing.position.clone()));
    }
    let reviewed: Rc<std::collections::HashSet<String>> = Rc::new(page.reviewed.clone());
    let kinds: Rc<Vec<(String, akyba_core::review::FileKind)>> = Rc::new(
        page.loaded
            .as_ref()
            .map(|loaded| loaded.files.iter().map(|file| (file.path.clone(), file.kind)).collect())
            .unwrap_or_default(),
    );
    let (header_page, label_page, add_page, hover_page) = (weak.clone(), weak.clone(), weak.clone(), weak);
    // Each fold its own id, counted as they're drawn.
    let folds = std::cell::Cell::new(0_usize);
    // The header at the top lies over the lines, on the card's own surface.
    Diff::new(&page.diff)
        .size_full()
        .pinned_header_background(theme::color(color::SURFACE))
        .render_header(move |file, _, _| file_header(file, &reviewed, &kinds, header_page.clone()))
        .render_hunk_label(move |file, hunk, label, hidden, _, _| {
            hunk_label(file, hunk, label, hidden, label_page.clone())
        })
        // The lines folded between a change's own lines look as the ones folded above it do.
        .render_fold(move |file, hidden, expand, _, _| {
            let count = folds.replace(folds.get() + 1);
            let id = SharedString::from(format!("review-fold-{}-in-{count}", file.path()));
            fold(id, hidden).tooltip(chrome::tip("Show these lines")).on_click(move |_, _, cx| expand(cx))
        })
        .on_add_annotation(move |range, window, cx| {
            let _ = add_page.update(cx, |page, cx| page.start_comment(range, window, cx));
        })
        .on_line_hover(move |position, _, cx| {
            let _ = hover_page.update(cx, |page, _| page.hovered = position.cloned());
        })
        .annotations(annotations)
        // The diff pads each card by its own 0.75rem; this takes that back on the right, so the card
        // ends its own padding (`SPACE_4`) short of the diff's edge, as its words do inside it.
        .render_annotation(move |annotation, _, _| div().mr(gpui_kit::rems(-0.75)).child(card(annotation, &cards)))
        .into_any_element()
}

/// A file's header: its folder quiet and its name in ink, what it adds and removes, what it is, and
/// Mark reviewed at its end.
fn file_header(
    file: &DiffFile,
    reviewed: &std::collections::HashSet<String>,
    kinds: &[(String, akyba_core::review::FileKind)],
    page: WeakEntity<ReviewPage>,
) -> AnyElement {
    use gpui_kit::component::diff::DiffFileStatus;
    let path = file.path().to_string();
    let (folder, name) = match path.rsplit_once('/') {
        Some((folder, name)) => (format!("{folder}/"), name.to_owned()),
        None => (String::new(), path.clone()),
    };
    let kind = kinds.iter().find(|(known, _)| *known == path).map(|(_, kind)| *kind);
    let tag = match file.status() {
        DiffFileStatus::Added => Some("new file"),
        DiffFileStatus::Deleted => Some("deleted"),
        DiffFileStatus::Renamed => Some("moved"),
        _ => None,
    };
    let counted = kind.is_none_or(akyba_core::review::FileKind::counted);
    let done = reviewed.contains(&path);
    let toggled = path.clone();
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_baseline()
        .gap(len(space::SPACE_3))
        .child(
            div()
                .flex()
                .min_w_0()
                .text_scale(text::LABEL)
                .child(div().text_color(theme::color(color::INK_MUTED)).child(folder))
                .child(div().text_color(theme::color(color::INK)).font_weight(theme::name_weight()).child(name)),
        )
        .child(crate::git::changes_view::stats(file.additions(), file.deletions()))
        .children(tag.map(|tag| chrome::tag(tag).text_scale(text::META)))
        .when(!counted, |row| row.child(chrome::tag("not counted").text_scale(text::META)))
        .child(div().flex_1())
        .when(counted, |row| {
            row.child(
                word(
                    SharedString::from(format!("review-mark-{path}")),
                    if done { "Reviewed" } else { "Mark reviewed" },
                    done,
                )
                .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, _, cx| {
                    let _ = page.update(cx, |page, cx| page.toggle_reviewed(&toggled, cx));
                }),
            )
        })
        .into_any_element()
}

/// A quiet word you can press: muted, ink under the pointer; `on` in ink with a tick before it.
pub(super) fn word(
    id: impl Into<ElementId>,
    words: impl Into<SharedString>,
    on: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_1))
        .cursor_pointer()
        .text_scale(text::META)
        .font_weight(theme::weight(text::LABEL))
        .text_color(theme::color(if on { color::INK } else { color::INK_MUTED }))
        .hover(|style| style.text_color(theme::color(color::INK)))
        .when(on, |word| word.child(chrome::icon("check", icon::XS, theme::color(color::INK))))
        .child(words.into())
}

/// A fold of `hidden` unchanged lines, under the code past the line numbers: the one look for
/// the lines folded above a change and between its lines.
fn fold(id: SharedString, hidden: usize) -> gpui_kit::Stateful<gpui_kit::Div> {
    let words = if hidden == 1 { "1 unchanged line".to_owned() } else { format!("{hidden} unchanged lines") };
    chrome::fold_line(id, words, len(GUTTERS + space::SPACE_3)) // off-scale: under the code, past the line numbers
}

/// A change's own line: the unchanged lines above it folded (a click shows the file whole), then
/// the function it's in.
fn hunk_label(
    file: &DiffFile,
    hunk: usize,
    label: &SharedString,
    hidden: usize,
    page: WeakEntity<ReviewPage>,
) -> AnyElement {
    let path = file.path().to_string();
    let fold = (hidden > 0).then(|| {
        fold(SharedString::from(format!("review-fold-{path}-{hunk}")), hidden)
            .tooltip(chrome::tip("Show the whole file"))
            .on_click(move |_, _, cx| {
                let _ = page.update(cx, |page, cx| page.expand(&path, cx));
            })
    });
    // A function's line reads as code; with none above the change, plain words say where it is.
    let words = source::enclosing(label);
    let code = words != source::TOP_OF_FILE;
    div()
        .flex()
        .flex_col()
        .w_full()
        .children(fold)
        .child(
            div()
                .flex()
                .items_center()
                .h(len(chrome::CONTROL_HEIGHT))
                .px(len(space::SPACE_4))
                .bg(theme::tone(akyba_design::tone::FAINT))
                .text_scale(text::LABEL)
                .when(code, |row| row.font_family(akyba_design::font::MONO))
                .text_color(theme::color(if code { color::INK_BODY } else { color::INK_MUTED }))
                .child(div().min_w_0().truncate().child(words)),
        )
        .into_any_element()
}

/// A card under a line, by its annotation's id.
fn card(annotation: &DiffAnnotation, cards: &Rc<Cards>) -> AnyElement {
    let id = annotation.id().to_string();
    let inset = || div().ml(px(GUTTERS)).mr(len(space::SPACE_4)).text_scale(text::LABEL);
    if id == "writing" {
        let Some(input) = &cards.writing else { return div().into_any_element() };
        let (cancel, save) = (cards.page.clone(), cards.page.clone());
        return inset()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .px(len(space::SPACE_4))
            .py(len(space::SPACE_3))
            .child(chrome::surface(chrome::line::control(), theme::color(color::SURFACE), 1.))
            .child(chrome::search_input(input))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(len(space::SPACE_4))
                    .child(word("review-cancel", "Cancel", false).on_click(move |_, _, cx| {
                        let _ = cancel.update(cx, ReviewPage::cancel_comment);
                    }))
                    .child(word("review-add", "Add to To send", false).on_click(move |_, _, cx| {
                        let _ = save.update(cx, ReviewPage::save_comment);
                    })),
            )
            .into_any_element();
    }
    if let Some(index) = id.strip_prefix("moved:").and_then(|index| index.parse::<usize>().ok()) {
        let Some(moved) = cards.moves.get(index) else { return div().into_any_element() };
        let lines = if moved.lines == 1 { "1 line".to_owned() } else { format!("{} lines", moved.lines) };
        return inset()
            .flex()
            .items_center()
            .gap(len(space::SPACE_2))
            .text_color(theme::color(color::INK_MUTED))
            .child(chrome::icon("move", icon::SM, theme::color(color::INK_MUTED)))
            .child(format!("Moved from {}", moved.from))
            .child(chrome::tag(format!("{lines}, unchanged")))
            .into_any_element();
    }
    if let Some(finding) =
        id.strip_prefix("finding:").and_then(|id| cards.findings.iter().find(|finding| finding.id == id))
    {
        return finding_card(finding, cards, inset()).into_any_element();
    }
    if let Some(comment) =
        id.strip_prefix("comment:").and_then(|id| cards.comments.iter().find(|comment| comment.id == id))
    {
        return comment_card(comment, cards, inset()).into_any_element();
    }
    div().into_any_element()
}

/// A card's frame: a faint fill, a rule down its left in `edge`, its words `SPACE_4` in.
fn framed(inset: gpui_kit::Div, edge: gpui_kit::Hsla) -> gpui_kit::Div {
    inset
        .flex()
        .flex_col()
        .gap(len(space::SPACE_1))
        .py(len(space::SPACE_3))
        .px(len(space::SPACE_4))
        .border_l_2()
        .border_color(edge)
        .bg(theme::tone(akyba_design::tone::HOVER))
}

/// Who wrote a card, and how sure: its first line.
fn card_head() -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .text_scale(text::META)
        .text_color(theme::color(color::INK_MUTED))
}

fn finding_card(finding: &Finding, cards: &Rc<Cards>, inset: gpui_kit::Div) -> gpui_kit::Div {
    let (severity, tint) = match finding.severity {
        Severity::High => ("High", theme::color(color::RED)),
        Severity::Medium => ("Medium", theme::color(color::INK_MUTED)),
        Severity::Low => ("Low", theme::color(color::INK_FAINT)),
    };
    let confidence = match finding.confidence {
        Confidence::Proven => "Proven",
        Confidence::WorthChecking => "Worth checking",
    };
    let id = finding.id.clone();
    let page = cards.page.clone();
    if let FindingState::Dismissed { reason } = &finding.state {
        let restore = page.clone();
        return inset
            .flex()
            .items_center()
            .gap(len(space::SPACE_3))
            .text_scale(text::META)
            .text_color(theme::color(color::INK_FAINT))
            .child(chrome::agent_mark(finding.agent, icon::SM, theme::color(color::INK_FAINT)))
            .child(div().min_w_0().truncate().child(match reason {
                Some(reason) => format!("Dismissed: {}. {reason}", finding.headline),
                None => format!("Dismissed: {}", finding.headline),
            }))
            .child(word(SharedString::from(format!("restore-{id}")), "Restore", false).on_click(move |_, _, cx| {
                let _ = restore.update(cx, |page, cx| page.restore(&id, cx));
            }));
    }
    let head = card_head()
        .child(chrome::agent_mark(finding.agent, icon::SM, theme::color(color::INK_MUTED)))
        .child(format!("{} review", source::short_name(finding.agent)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_2))
                .text_color(theme::color(color::INK))
                .child(div().size(px(akyba_design::size::DOT_LARGE)).bg(tint))
                .child(severity),
        )
        .child(confidence);
    let actions = match &finding.state {
        FindingState::Queued { comment } => {
            let comment = comment.clone();
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_4))
                .child(div().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child("In To send"))
                .child(word(SharedString::from(format!("take-off-{id}")), "Take it off", false).on_click(
                    move |_, _, cx| {
                        let _ = page.update(cx, |page, cx| page.take_off(&comment, cx));
                    },
                ))
        }
        _ if cards.dismissing.as_ref().is_some_and(|(dismissing, _)| *dismissing == id) => {
            let input = cards.dismissing.as_ref().map(|(_, input)| input.clone());
            let (cancel, dismiss) = (page.clone(), page);
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_4))
                .children(input.map(|input| div().flex_1().child(chrome::input(&input))))
                .child(word("dismiss-cancel", "Cancel", false).on_click(move |_, _, cx| {
                    let _ = cancel.update(cx, ReviewPage::cancel_dismiss);
                }))
                .child(word("dismiss-confirm", "Dismiss", false).on_click(move |_, _, cx| {
                    let _ = dismiss.update(cx, ReviewPage::dismiss);
                }))
        }
        _ => {
            let (queue, dismiss) = (page.clone(), page);
            let (queued, dismissed) = (id.clone(), id.clone());
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_4))
                .child(word(SharedString::from(format!("queue-{id}")), "Send to agent", false).on_click(
                    move |_, _, cx| {
                        let _ = queue.update(cx, |page, cx| page.queue_finding(&queued, cx));
                    },
                ))
                .child(word(SharedString::from(format!("dismiss-{id}")), "Dismiss", false).on_click(
                    move |_, window, cx| {
                        let _ = dismiss.update(cx, |page, cx| page.start_dismiss(&dismissed, window, cx));
                    },
                ))
        }
    };
    framed(inset, tint)
        .child(head)
        .child(div().mt(len(space::SPACE_1)).text_color(theme::color(color::INK)).child(finding.headline.clone()))
        .child(
            div().text_color(theme::color(color::INK_MUTED)).child(chrome::words_with_code(finding.scenario.clone())),
        )
        .child(actions.mt(len(space::SPACE_2)))
}

fn comment_card(comment: &Comment, cards: &Rc<Cards>, inset: gpui_kit::Div) -> gpui_kit::Div {
    let (mark, who) = match &comment.author {
        Author::You => ("user", "You".to_owned()),
        Author::GitHub { login, .. } => ("git-pull-request", format!("{login} on GitHub")),
        Author::Finding { agent, .. } => ("bot", format!("{} review", source::short_name(*agent))),
    };
    let id = comment.id.clone();
    let page = cards.page.clone();
    let state = match &comment.delivery {
        Delivery::Queued => {
            let (edit, take_off) = (page.clone(), page);
            let (edited, taken) = (id.clone(), id.clone());
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_4))
                .child(div().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child("In To send"))
                .when(comment.author == Author::You, |row| {
                    row.child(word(SharedString::from(format!("edit-{id}")), "Edit", false).on_click(
                        move |_, window, cx| {
                            let _ = edit.update(cx, |page, cx| page.edit_comment(&edited, window, cx));
                        },
                    ))
                })
                .child(word(SharedString::from(format!("take-off-{id}")), "Take it off", false).on_click(
                    move |_, _, cx| {
                        let _ = take_off.update(cx, |page, cx| page.take_off(&taken, cx));
                    },
                ))
        }
        Delivery::Waiting { target } => div()
            .text_scale(text::META)
            .text_color(theme::color(color::INK_MUTED))
            .child(format!("Waits until {} finishes", source::short_name(target.agent))),
        Delivery::Sent { target, .. } => div()
            .text_scale(text::META)
            .text_color(theme::color(color::INK_MUTED))
            .child(format!("Sent to {}", source::short_name(target.agent))),
        Delivery::Addressed { turn } => div()
            .text_scale(text::META)
            .text_color(theme::color(color::INK_MUTED))
            .child(format!("Addressed in turn {turn}")),
    };
    let _ = cards.target;
    framed(inset, theme::color(color::INK_MUTED))
        .child(
            card_head()
                .child(chrome::icon(mark, icon::SM, theme::color(color::INK_MUTED)))
                .child(div().text_color(theme::color(color::INK)).child(who)),
        )
        .child(div().mt(len(space::SPACE_1)).text_color(theme::color(color::INK)).child(comment.text.clone()))
        .child(state.mt(len(space::SPACE_2)))
}
