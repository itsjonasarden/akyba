//! The middle of the Review page: the top row (the branch, its pull request and author, a second
//! agent's review, the scope, Approve and Merge), then a card with what's picked: the overview, or a
//! chapter's, a file's or a turn's diff.

use std::fmt::Write as _;

use akyba_core::agents::Agent;
use akyba_core::git::pull_request::ChecksState;
use akyba_core::review::{AskState, Scope, pathway};
use akyba_design::{color, icon, space, text};
use gpui_kit::component::diff::DiffMode;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

use super::page::{GuideRun, Menu, Picked, ReviewPage};
use super::source;
use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

impl Render for ReviewPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("review-page")
            .key_context("ReviewPage")
            .track_focus(&gpui_kit::Focusable::focus_handle(self, cx))
            .on_action(cx.listener(|this, _: &super::BackToAgents, _, cx| this.back(cx)))
            .size_full()
            .flex()
            .flex_col()
            .gap(len(chrome::pane_gap()))
            .child(self.top_row(window, cx))
            .child(self.middle(cx))
    }
}

impl ReviewPage {
    /// The row over the middle: what's reviewed, then what can be done with it.
    #[expect(clippy::too_many_lines, reason = "one part of the page, read top to bottom as it's drawn")]
    fn top_row(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let subject = &self.subject;
        let loaded = self.loaded.as_ref();
        let muted = theme::color(color::INK_MUTED);
        // The branch and its base as one line of words, so where the row is short they're cut with …
        // from the end, before anything else gives way; the tooltip says them whole.
        let into = format!("{} → {}", subject.branch, subject.base);
        let base_from = subject.branch.len() + 1;
        let branch = div()
            .id("review-branch")
            .flex()
            .min_w_0()
            .items_center()
            .gap(len(space::SPACE_2))
            .child(chrome::icon("git-branch", icon::SM, muted))
            .child(
                div().min_w_0().truncate().text_color(theme::color(color::INK)).child(
                    gpui_kit::StyledText::new(into.clone())
                        .with_highlights([(base_from..into.len(), gpui_kit::HighlightStyle::color(muted))]),
                ),
            )
            .tooltip(chrome::tip_saying(format!("{} into {}", subject.branch, subject.base)));
        let pull_request = loaded.and_then(|loaded| loaded.pull_request.as_ref()).map(|pr| {
            let (name, tint, state) = match (self.merged, self.approved) {
                (Some(_), _) => ("git-merge", color::TERM_MAGENTA, format!("merged into {}", subject.base)),
                (None, true) => ("git-pull-request", color::TERM_GREEN, "approved".to_owned()),
                (None, false) => ("git-pull-request", color::TERM_GREEN, "open".to_owned()),
            };
            let checks = pr.checks.map(|checks| {
                let (name, tint) = match checks {
                    ChecksState::Passed => ("circle-check", color::TERM_GREEN),
                    ChecksState::Failed => ("circle-x", color::RED),
                    ChecksState::Running => ("circle-dot", color::INK_FAINT),
                };
                div()
                    .id("review-checks")
                    .flex()
                    .child(chrome::icon(name, icon::SM, theme::color(tint)))
                    .tooltip(chrome::tip_saying(pr.checks_words.clone()))
            });
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(len(space::SPACE_3))
                .child(div().flex_none().w(px(1.)).h(len(space::SPACE_5)).bg(chrome::line::inside()))
                .child(
                    div()
                        .id("review-pr")
                        .flex()
                        .items_center()
                        .gap(len(space::SPACE_2))
                        .child(chrome::icon(name, icon::SM, theme::color(tint)))
                        .child(format!("#{}", pr.number))
                        .tooltip(chrome::tip_saying(format!("Pull request #{} · {state}", pr.number))),
                )
                .children(checks)
        });
        let author = self.author_pane().map(|pane| {
            let tab = pane.tab;
            let words = match pane.state {
                akyba_core::agents::state::AgentState::Working => "working",
                akyba_core::agents::state::AgentState::NeedsYou => "needs you",
                akyba_core::agents::state::AgentState::YourTurn => "your turn",
                akyba_core::agents::state::AgentState::Error => "stopped on an error",
                _ => "waiting",
            };
            chrome::mark_button(
                "review-author",
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_2))
                    .child(chrome::state_mark(pane.state))
                    .child(chrome::agent_mark(pane.agent, icon::SM, theme::color(color::INK))),
            )
            .w_auto()
            .px(len(space::SPACE_2))
            .tooltip(chrome::tip_saying(format!("{}: {words}. Go to its pane", pane.words())))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(super::page::ReviewEvent::GoToPane(tab))))
        });
        let has_pr = loaded.is_some_and(|loaded| loaded.pull_request.is_some());
        // A turn or a commit is its own scope: no scope to choose while one is picked.
        let scope = (!matches!(self.picked, Picked::Turn(_) | Picked::Commit(_))).then(|| {
            let values: Vec<chrome::Choice> =
                Scope::ALL.iter().map(|scope| chrome::Choice::new(scope.label())).collect();
            let current = Scope::ALL.iter().position(|scope| *scope == self.scope).unwrap_or(0);
            let page = cx.weak_entity();
            div().id("review-scope").tooltip(chrome::tip("What to review")).child(chrome::choice(
                "review-scope-choice",
                &values,
                current,
                Some(px(152.)), // off-scale: wide enough for its longest value
                move |index, _, cx| {
                    let _ = page.update(cx, |page, cx| page.set_scope(Scope::ALL[index], cx));
                },
            ))
        });
        let approve = has_pr.then(|| {
            chrome::button("review-approve", if self.approved { "Approved" } else { "Approve" }, false)
                .when(self.approved, |button| button.bg(theme::fill_pressed()))
                .on_click(cx.listener(|this, _, _, cx| this.approve(cx)))
        });
        let merge = has_pr.then(|| self.merge_button(window, cx));
        // With the sidebar hidden, by hand or for room, its way back to the agents starts the row.
        let back = self.fit.back().then(|| {
            chrome::icon_button("review-row-back", "arrow-left", true)
                .tooltip(chrome::tip_for("Back to agents", super::BackToAgents))
                .on_click(cx.listener(|this, _, _, cx| this.back(cx)))
        });
        // To send hidden for room: its chip ends the row, the count after its words, and opens it
        // over the middle's right edge (pressed while it's there).
        let chip = self.fit.chip.then(|| {
            let count = self.queued().len();
            let over = self.fit.over == Some(akyba_core::review::room::Side::Panel);
            chrome::quiet_button("review-to-send-chip", "To send")
                .when(count > 0, |chip| chip.child(chrome::tag(count.to_string())))
                .when(over, |chip| chip.bg(theme::fill_pressed()).text_color(theme::color(color::INK)))
                .tooltip(chrome::tip_for("Show To send", crate::workspace::ToggleTickets))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(super::page::ReviewEvent::ToggleToSend)))
        });
        let room = &self.top_room;
        // The marks and the actions keep their size; the branch's words give way first, down to a
        // few letters, and then the review's control drops its words for its mark alone.
        let marks = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_3))
            .children(pull_request)
            .children(author)
            .child(width_probe(self.top_room.clone(), |room| &room.marks));
        let actions = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_3))
            .children(scope)
            .children(approve)
            .children(merge)
            .child(width_probe(self.top_room.clone(), |room| &room.actions));
        let extra = if self.fit.back() { BACK } else { 0. } + if self.fit.chip { self.chip_width(cx) } else { 0. };
        let left = room.row.get() - AROUND - extra - room.marks.get() - room.actions.get();
        let short = room.row.get() > 0. && left < self.ask_width(cx) + BRANCH_LEAST;
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_3))
            // A bar, and the 1pt more that puts its bottom edge on the side panels' head lines, which
            // sit under their heads' 4pt gap; its controls stay 4 in from its top edge, as theirs are.
            .h(px(akyba_design::size::BAR + 1.))
            .pb(px(1.)) // off-scale: the 1pt line under the side panels' heads
            // A button at the start sits 4 in, as the last control does at the end.
            .pl(len(if self.fit.back() { space::SPACE_1 } else { space::SPACE_4 }))
            .pr(len(space::SPACE_1))
            .relative()
            .child(chrome::surface(chrome::line::card(), theme::color(color::SURFACE), 1.))
            .text_scale(text::LABEL)
            .child(width_probe(self.top_room.clone(), |room| &room.row))
            .children(back)
            .child(branch)
            .child(marks)
            .child(div().flex_1())
            .child(self.ask_control(short, cx))
            .child(actions)
            .children(chip)
            .into_any_element()
    }

    /// The top row's least width with both side panels showing, then what To send's chip and the
    /// back button each add to it: what the workspace decides from which panels have room. The marks
    /// and actions are as last drawn; the review's control counts as its mark alone.
    pub fn least_row(&self, cx: &gpui_kit::App) -> (f32, f32, f32) {
        let room = &self.top_room;
        let ask = 2. * space::SPACE_3 + icon::SM + space::SPACE_2 + icon::SM;
        (AROUND + room.marks.get() + room.actions.get() + ask + BRANCH_LEAST, self.chip_width(cx), BACK)
    }

    /// What To send's chip takes in the row, the gap before it included: its words and count in a
    /// quiet button.
    fn chip_width(&self, cx: &gpui_kit::App) -> f32 {
        let weight = theme::weight(text::LABEL);
        let words = |words: &str| f32::from(chrome::text_width(words, text::LABEL, weight, cx));
        let count = self.queued().len();
        let count = if count > 0 { space::SPACE_2 + words(&count.to_string()) } else { 0. };
        space::SPACE_3 + 2. * space::SPACE_3 + words("To send") + count
    }

    /// What the review's control says, and the mark before it, if any.
    fn ask_words(&self) -> (Option<Agent>, String) {
        match &self.ask {
            None => (None, "Ask for a review".to_owned()),
            Some(AskState::Running { agent, .. }) => {
                (Some(*agent), format!("{} is reviewing…", source::short_name(*agent)))
            }
            Some(AskState::Done { agent, .. }) => {
                let count = self.open_findings();
                let found = match count {
                    0 => "nothing found".to_owned(),
                    1 => "1 finding".to_owned(),
                    _ => format!("{count} findings"),
                };
                (Some(*agent), format!("{} review · {found}", source::short_name(*agent)))
            }
            Some(AskState::Failed { agent, .. }) => {
                (Some(*agent), format!("{} review didn't finish", source::short_name(*agent)))
            }
        }
    }

    /// How wide the review's control is with its words: as `quiet_menu_button` draws it, its
    /// padding, the mark, the words and the chevron, with the gaps between them.
    fn ask_width(&self, cx: &gpui_kit::App) -> f32 {
        let (mark, words) = self.ask_words();
        let words = f32::from(chrome::text_width(&words, text::LABEL, theme::weight(text::LABEL), cx));
        let mark = if mark.is_some() { icon::SM + space::SPACE_2 } else { 0. };
        2. * space::SPACE_3 + mark + words + space::SPACE_2 + icon::SM
    }

    /// Ask for a review, or the review asked for: running, or with what it found. Its menu offers
    /// the other agents first and the author last. `short`: the row has no room for its words, so
    /// it shows its mark alone (a search's for asking) and says them in its tooltip.
    fn ask_control(&self, short: bool, cx: &mut Context<Self>) -> AnyElement {
        let author = self.loaded.as_ref().and_then(|loaded| loaded.author);
        let (mark, words) = self.ask_words();
        let running = matches!(self.ask, Some(AskState::Running { .. }));
        let open = self.menu == Some(Menu::Ask);
        let ink = theme::color(if running { color::BLUE } else { color::INK_MUTED });
        let mark = match mark {
            Some(agent) => Some(chrome::agent_mark(agent, icon::SM, ink).into_any_element()),
            None if short => Some(chrome::icon("scan-search", icon::SM, ink).into_any_element()),
            None => None,
        };
        let reason = match &self.ask {
            Some(AskState::Failed { reason, .. }) => Some(reason.clone()),
            _ => None,
        };
        let tip = match (short, reason) {
            (true, Some(reason)) => Some(format!("{words}: {reason}")),
            (true, None) => Some(words.clone()),
            (false, reason) => reason,
        };
        let button = chrome::quiet_menu_button("review-ask", mark, if short { String::new() } else { words }, open)
            .when_some(tip, |button, tip| button.tooltip(chrome::tip_saying(tip)))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Ask, cx)));
        let menu = open.then(|| {
            let done = match &self.ask {
                Some(AskState::Done { agent, .. } | AskState::Failed { agent, .. }) => Some(*agent),
                _ => None,
            };
            // The one that reviewed first, to run again; then the others; the author last, as a
            // second agent reads code it didn't write more freshly.
            let mut order: Vec<Agent> = done.into_iter().collect();
            order.extend(Agent::ALL.into_iter().filter(|agent| Some(*agent) != done && Some(*agent) != author));
            order.extend(author.filter(|author| Some(*author) != done));
            let facts = order
                .into_iter()
                .map(|agent| {
                    let page = cx.weak_entity();
                    let fact = crate::shell::menu::Fact::new(
                        chrome::agent_mark(agent, icon::SM, theme::color(color::INK_MUTED)),
                        if Some(agent) == done { "Run again".to_owned() } else { source::short_name(agent).to_owned() },
                    )
                    .act(move |_, cx| {
                        let _ = page.update(cx, |page, cx| page.ask_for_review(agent, cx));
                    });
                    if Some(agent) == done {
                        fact.tag(source::short_name(agent))
                    } else if Some(agent) == author {
                        fact.tag("wrote these changes")
                    } else {
                        fact
                    }
                })
                .collect();
            let page = cx.weak_entity();
            crate::shell::menu::render(
                "review-ask-menu",
                None,
                facts,
                Vec::new(),
                |_, _, _| {},
                move |_, cx| {
                    let _ = page.update(cx, ReviewPage::close_menu);
                },
                cx,
            )
        });
        div().relative().flex_none().child(button).children(menu).into_any_element()
    }

    /// Merge, and beside it the ways the repository allows; Merged once it is.
    fn merge_button(&self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.merged.is_some() {
            return chrome::button("review-merged", "Merged", false).cursor_default().into_any_element();
        }
        let methods = self.loaded.as_ref().map(|loaded| loaded.merge_methods.clone()).unwrap_or_default();
        let first = methods.first().copied().unwrap_or(source::MergeMethod::Squash);
        let commits = self.loaded.as_ref().map_or(0, |loaded| loaded.commits);
        let open = self.menu == Some(Menu::Merge);
        let split = chrome::split_button(
            "review-merge",
            "Merge",
            self.approved,
            open,
            cx.listener(move |this, _, window, cx| this.merge(first, window, cx)),
            cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Merge, cx)),
        );
        let menu = open.then(|| {
            let facts = methods
                .iter()
                .map(|method| {
                    let (page, method) = (cx.weak_entity(), *method);
                    crate::shell::menu::Fact::new(div(), method.label()).tag(method.detail(commits)).act(
                        move |window, cx| {
                            let _ = page.update(cx, |page, cx| page.merge(method, window, cx));
                        },
                    )
                })
                .collect();
            let page = cx.weak_entity();
            crate::shell::menu::render(
                "review-merge-menu",
                None,
                facts,
                Vec::new(),
                |_, _, _| {},
                move |_, cx| {
                    let _ = page.update(cx, ReviewPage::close_menu);
                },
                cx,
            )
        });
        div().relative().flex_none().child(split).children(menu).into_any_element()
    }

    /// The card in the middle: its title row, then what's picked.
    #[expect(clippy::too_many_lines, reason = "one part of the page, read top to bottom as it's drawn")]
    fn middle(&self, cx: &mut Context<Self>) -> AnyElement {
        let (title, about, body) = match &self.picked {
            Picked::Overview => (title_words(None, "Overview", None), None, self.overview(cx)),
            Picked::Chapter(index) => {
                let chapters = self.chapters();
                let at = chapters.iter().position(|(known, _)| known == index).map_or(0, |at| at + 1);
                let chapter =
                    self.loaded.as_ref().and_then(|loaded| loaded.guide.as_ref()?.chapters.get(*index).cloned());
                let title = chapter.as_ref().map_or_else(String::new, |chapter| chapter.title.clone());
                let body = if self.chapter_files(*index).is_empty() {
                    quiet_middle("Nothing in this chapter changed in this scope.")
                } else {
                    super::diff::render(self, cx)
                };
                (
                    title_words(Some(format!("{at:02} / {:02}", chapters.len())), &title, None),
                    chapter.map(|chapter| chapter.about),
                    body,
                )
            }
            Picked::File(path) => {
                let kind = self.kind_of(path);
                let note = match kind {
                    akyba_core::review::FileKind::Test => Some("A test, not counted".to_owned()),
                    akyba_core::review::FileKind::Generated | akyba_core::review::FileKind::Lockfile => {
                        Some("Generated, not counted".to_owned())
                    }
                    akyba_core::review::FileKind::Code => None,
                };
                let body = if self.files_for(&self.picked).is_empty() {
                    quiet_middle("This file has no changes in this scope.")
                } else {
                    super::diff::render(self, cx)
                };
                (title_words(None, path, note), None, body)
            }
            Picked::Turn(number) => {
                let turn =
                    self.loaded.as_ref().and_then(|loaded| loaded.turns.iter().find(|turn| turn.number == *number));
                let asked = turn
                    .and_then(|turn| turn.asked.clone())
                    .map_or_else(|| format!("Turn {number}"), |asked| format!("“{asked}”"));
                let time = turn.map(|turn| super::nav::clock(turn.ended));
                (title_words(Some(format!("Turn {number}")), &asked, time), None, super::diff::render(self, cx))
            }
            Picked::Commit(hash) => {
                let commit =
                    self.loaded.as_ref().and_then(|loaded| loaded.log.iter().find(|commit| commit.hash == *hash));
                let subject = commit.map_or_else(String::new, |commit| commit.subject.clone());
                let time = commit.map(|commit| super::nav::when(commit.time));
                let short = hash.get(..7).unwrap_or(hash).to_owned();
                (title_words(Some(short), &subject, time), None, super::diff::render(self, cx))
            }
        };
        let body = if self.loaded.is_none() { quiet_middle("Reading the branch…") } else { body };
        let mark = match &self.picked {
            Picked::Chapter(index) if !self.chapter_files(*index).is_empty() => {
                let index = *index;
                let done = self.chapter_done(index);
                Some(
                    chrome::quiet_toggle(
                        "review-mark-chapter",
                        if done { "Chapter reviewed" } else { "Mark chapter reviewed" },
                        done,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.mark_chapter(index, cx))),
                )
            }
            _ => None,
        };
        let split = self.diff.read(cx).mode() == DiffMode::Split;
        let toggle = (!matches!(self.picked, Picked::Overview)).then(|| {
            chrome::icon_button("review-split", "columns-2", true)
                .when(split, |button| button.bg(theme::fill_pressed()))
                .tooltip(chrome::tip(if split { "One column" } else { "Side by side" }))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_split(cx)))
        });
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(len(space::SPACE_4))
            .h(px(akyba_design::size::BAR))
            .pl(len(space::SPACE_4))
            .pr(len(space::SPACE_1))
            .border_b_1()
            .border_color(chrome::line::inside())
            .child(div().flex_1().min_w_0().child(title))
            .children(self.problem.clone().map(|problem| chrome::problem(problem).flex_none().text_scale(text::META)))
            .children(self.said.clone().filter(|_| self.problem.is_none()).map(|said| {
                div().flex_none().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child(said)
            }))
            .children(mark)
            .children(toggle);
        chrome::card()
            .flex_1()
            .child(head)
            .children(about.map(|about| {
                div()
                    .flex_none()
                    .px(len(space::SPACE_4))
                    .py(len(space::SPACE_3))
                    .border_b_1()
                    .border_color(chrome::line::inside())
                    .text_scale(text::BODY)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(about)
            }))
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    /// What changed and why, in the guide's words: its steps, and the path before and after.
    fn overview(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(loaded) = &self.loaded else { return quiet_middle("Reading the branch…") };
        let Some(guide) = &loaded.guide else { return self.no_guide(cx) };
        let progress = matches!(self.guide_run, Some(GuideRun::Running { .. }))
            .then(|| self.guide_progress("Making a new guide for the latest commit", cx));
        let chapters = self.chapters();
        let steps = chapters.iter().enumerate().map(|(at, (index, chapter))| {
            let index = *index;
            let files: Vec<String> = self
                .chapter_files(index)
                .iter()
                .map(|file| file.path.strip_prefix("src/").unwrap_or(&file.path).to_owned())
                .collect();
            chrome::list_item(("review-step", index), false)
                .items_baseline()
                .gap(len(space::SPACE_4))
                .px(len(space::SPACE_3))
                .child(
                    div()
                        .flex_none()
                        .font_family(akyba_design::font::MONO)
                        .text_color(theme::color(color::INK_FAINT))
                        .child(format!("{:02}", at + 1)),
                )
                // The title gives way only once the files have no room left, so a narrow card cuts
                // neither off its right edge.
                .child(div().min_w_0().truncate().text_color(chrome::row_name()).child(chapter.title.clone()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme::color(color::INK_MUTED))
                        .child(files.join(", ")),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.pick(Picked::Chapter(index), cx)))
        });
        let hidden = self.hidden_files().len();
        let open = self.open_findings();
        let mut footnote = String::new();
        if hidden > 0 {
            let _ = write!(footnote, "{hidden} test and generated files are left out of the count. ");
        }
        if let (Some(AskState::Done { agent, .. }), true) = (&self.ask, open > 0) {
            let plural = if open == 1 { "" } else { "s" };
            let _ =
                write!(footnote, "{} review left {open} finding{plural} in the chapters.", source::short_name(*agent));
        }
        div()
            .id("review-overview")
            .size_full()
            .overflow_y_scroll()
            .px(len(space::SPACE_6))
            .py(len(space::SPACE_6))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .max_w(px(760.)) // off-scale: a reading width
                    .gap(len(space::SPACE_3))
                    .children(progress)
                    .child(
                        div().text_scale(text::TITLE).text_color(theme::color(color::INK)).child(guide.title.clone()),
                    )
                    .child(
                        div()
                            .text_scale(text::BODY)
                            .text_color(theme::color(color::INK_MUTED))
                            .child(guide.summary.clone()),
                    )
                    .child(chrome::heading("Steps", None).px_0())
                    .child(div().flex().flex_col().mx(len(-space::SPACE_3)).text_scale(text::LABEL).children(steps))
                    .when(!guide.before.is_empty() || !guide.after.is_empty(), |overview| {
                        overview
                            .child(chrome::heading("The path, before and after", None).px_0())
                            .child(self.path(guide, cx))
                    })
                    .when(!footnote.is_empty(), |overview| {
                        overview.child(
                            div()
                                .pt(len(space::SPACE_5))
                                .text_scale(text::META)
                                .text_color(theme::color(color::INK_MUTED))
                                .child(footnote),
                        )
                    }),
            )
            .into_any_element()
    }
}

impl ReviewPage {
    /// The guide's path: Before and After, each a numbered list of steps on a rail, side by side
    /// with a line between where the overview is wide enough (`pathway::side_by_side`), After
    /// under Before where it isn't. Both lists start at the top, whatever steps they share.
    fn path(&self, guide: &akyba_core::review::Guide, cx: &mut Context<Self>) -> AnyElement {
        // Before the first frame has measured the room, the reading width stands in.
        let width = Some(self.path_room.get()).filter(|width| *width > 0.).unwrap_or(760.);
        let across = pathway::side_by_side(width, guide.before.len(), guide.after.len());
        let before =
            (!guide.before.is_empty()).then(|| self.path_side(("Before", "review-path-before"), &guide.before, 0, cx));
        let after = (!guide.after.is_empty())
            .then(|| self.path_side(("After", "review-path-after"), &guide.after, guide.before.len(), cx));
        let line = div().flex_none().bg(chrome::line::inside());
        let between =
            (before.is_some() && after.is_some()).then(|| if across { line.w(px(1.)) } else { line.h(px(1.)) }); // off-scale: a hairline
        div()
            .relative()
            .flex()
            .when(!across, gpui_kit::Styled::flex_col)
            .gap(len(space::SPACE_4))
            // The rows' words line up with the overview's words, as the chapters' rows above do; the
            // problem's red bar stands in the margin.
            .mx(len(-space::SPACE_3))
            .child(self.path_probe())
            .children(before)
            .children(between)
            .children(after)
            .into_any_element()
    }

    /// One side of the path, under its label. `first` is its first step's place among the
    /// guide's steps, before then after, as `path_code` keeps them. The label is a level under the
    /// section's heading, so it isn't another one: in words and ink, and it starts where the
    /// steps' identifiers do, past the row's padding, the rail and its gap.
    fn path_side(
        &self,
        (label, id): (&'static str, &'static str),
        steps: &[akyba_core::review::PathStep],
        first: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .pl(len(space::SPACE_3 + RAIL + space::SPACE_3))
                    .pr(len(space::SPACE_3))
                    .pb(len(space::SPACE_1))
                    .text_scale(text::LABEL)
                    .font_weight(theme::name_weight())
                    .text_color(theme::color(color::INK))
                    .child(label),
            )
            .children(steps.iter().zip(pathway::rows(steps)).enumerate().map(|(at, (step, row))| {
                let code = self.path_code.get(first + at).cloned().flatten();
                path_step((id, at), step, row, code, cx)
            }))
            .into_any_element()
    }

    /// An unseen box over the paths that notes how wide they may be, and draws again when that
    /// changed, so the boxes are placed for the width the overview has now.
    fn path_probe(&self) -> impl IntoElement + use<> {
        width_probe(self.path_room.clone(), |room| room)
    }
}

/// The fewest points the branch's words keep before the review's control drops its words: a few
/// letters and the …, enough to tell one branch from another.
const BRANCH_LEAST: f32 = icon::SM + space::SPACE_2 + 64.; // off-scale: about eight letters

/// The top row's padding, and the gaps between its five parts: the branch, the marks, the space
/// between, the review's control and the actions.
const AROUND: f32 = space::SPACE_4 + space::SPACE_1 + 4. * space::SPACE_3;

/// What the back button adds to the top row: itself and its gap, less the padding it takes the
/// place of (the row's start comes in to 4, as its end is).
const BACK: f32 = chrome::CONTROL_HEIGHT + space::SPACE_3 - (space::SPACE_4 - space::SPACE_1);

/// An unseen box over its parent that notes the parent's width in the cell `cell` picks out of
/// `owner`, and draws again when that changed, so what depends on the room is laid out for the room
/// there is now. The parent is `relative`.
fn width_probe<T: 'static>(owner: std::rc::Rc<T>, cell: fn(&T) -> &std::cell::Cell<f32>) -> impl IntoElement {
    gpui_kit::canvas(
        move |bounds, window, _| {
            let width = f32::from(bounds.size.width);
            let room = cell(&owner);
            if (room.get() - width).abs() > 0.5 {
                room.set(width);
                window.refresh();
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The column a step's number stands in, its rail through the middle: room for two digits.
const RAIL: f32 = 20.;

/// A step of the path: its number on the rail, its identifier in code's face over a line of words,
/// each cut with … and said whole in a tooltip. The problem has a red number, a red bar down its
/// left edge and a red word; a step as it was before is fainter. A step that names code in the
/// branch opens it, and only such a step answers the pointer.
fn path_step(
    id: (&'static str, usize),
    step: &akyba_core::review::PathStep,
    row: pathway::Row,
    code: Option<pathway::CodeAt>,
    cx: &mut Context<ReviewPage>,
) -> AnyElement {
    let red = theme::color(color::RED);
    let problem = row.mark == pathway::Mark::Problem;
    let rail = |runs: bool| div().flex_1().w(px(1.)).when(runs, |rail| rail.bg(chrome::line::inside()));
    // As tall as a line of the words, and as wide where it's filled red, so the red is a square.
    let mark = text::META.line_height;
    let number = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(mark))
        .text_scale(text::META)
        .font_weight(theme::weight(text::LABEL))
        .map(|number| {
            if problem {
                number.w(px(mark)).bg(red).text_color(theme::color(color::SURFACE))
            } else {
                number.w_full().text_color(theme::color(color::INK_MUTED))
            }
        })
        .child(row.number.to_string());
    let name = if row.mark == pathway::Mark::Same { chrome::row_quiet() } else { chrome::row_name() };
    let identifier = div()
        .id("identifier")
        .min_w_0()
        .truncate()
        .font_family(akyba_design::font::MONO)
        .font_weight(theme::name_weight())
        .text_color(name)
        .child(step.label.clone())
        .tooltip(chrome::tip_saying(step.label.clone()));
    let head = div()
        .flex()
        .items_baseline()
        .h(px(text::LABEL.line_height))
        .line_height(px(text::LABEL.line_height))
        .min_w_0()
        .gap(len(space::SPACE_3))
        .text_scale(text::LABEL)
        .child(identifier)
        .when(problem, |head| head.child(div().flex_none().text_scale(text::META).text_color(red).child("Fails")));
    let about = (!step.words.is_empty()).then(|| {
        div()
            .id("about")
            .truncate()
            .text_scale(text::META)
            .line_height(px(text::META.line_height))
            .font_weight(theme::text_weight())
            .text_color(theme::color(color::INK_FAINT))
            .child(step.words.clone())
            .tooltip(chrome::tip_saying(step.words.clone()))
    });
    div()
        .id(id)
        .relative()
        .flex()
        .min_h(px(chrome::CONTROL_HEIGHT))
        .gap(len(space::SPACE_3))
        .px(len(space::SPACE_3))
        .when(problem, |row| {
            row.child(div().absolute().left_0().top_0().bottom_0().w(px(2.)).bg(red)) // off-scale: the problem's bar
        })
        // The rail runs the row's whole height, so it meets the next row's, and stops at the
        // first and last numbers.
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .items_center()
                .w(px(RAIL))
                .child(rail(row.rail_above))
                .child(number)
                .child(rail(row.rail_below)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .justify_center()
                .flex_1()
                .min_w_0()
                .py(len(space::SPACE_2))
                .child(head)
                .children(about),
        )
        .when_some(code, |step, code| {
            chrome::opens(step).on_click(cx.listener(move |this, _, window, cx| this.open_code(&code, window, cx)))
        })
        .into_any_element()
}

impl ReviewPage {
    /// The overview of a branch with no guide yet: Make a guide (with the agent menu) and how long it
    /// may take, the guide being made with a way to stop it, or why it wasn't, with Try again.
    fn no_guide(&self, cx: &mut Context<Self>) -> AnyElement {
        let estimate = self.loaded.as_ref().map(|loaded| source::guide_estimate(&loaded.files)).unwrap_or_default();
        let (title, body): (&str, AnyElement) = match &self.guide_run {
            Some(GuideRun::Running { .. }) => ("Making the guide…", self.guide_progress("", cx).into_any_element()),
            Some(GuideRun::Failed { reason, .. }) => (
                "The guide wasn't made",
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(len(space::SPACE_5))
                    .child(chrome::problem(reason.clone()).text_scale(text::BODY))
                    .child(self.guide_button("Try again", cx))
                    .into_any_element(),
            ),
            None => (
                "No guide for this branch yet",
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(len(space::SPACE_5))
                    .child(div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(format!(
                        "An agent reads the branch and writes chapters to read it in order. {estimate}."
                    )))
                    .child(self.guide_button("Make a guide", cx))
                    .into_any_element(),
            ),
        };
        // Centred in the card, so the agent menu, which hangs from the button's right edge, opens
        // under it rather than over the sidebar.
        div()
            .id("review-overview")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(len(space::SPACE_6))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .max_w(px(560.)) // off-scale: a reading width for a few lines
                    .gap(len(space::SPACE_3))
                    .text_center()
                    .child(div().text_scale(text::TITLE).text_color(theme::color(color::INK)).child(title))
                    .child(body),
            )
            .into_any_element()
    }

    /// The guide being made: the agent's mark, working blue, how long it may take, and Stop.
    /// `words` say what's made when it isn't the first guide.
    fn guide_progress(&self, words: &str, cx: &mut Context<Self>) -> gpui_kit::Div {
        let Some(GuideRun::Running { agent, started, .. }) = &self.guide_run else { return div() };
        let minutes = self.loaded.as_ref().map_or(1, |loaded| {
            akyba_core::review::guide::minutes(
                loaded.files.len(),
                loaded.files.iter().map(akyba_core::review::ReviewFile::lines).sum(),
            )
        });
        let wait = if minutes == 1 { "about a minute".to_owned() } else { format!("about {minutes} minutes") };
        // The sentence's first word, when it starts one.
        let wait_starting = format!("A{}", &wait[1..]);
        let who = source::short_name(*agent);
        let said = if words.is_empty() {
            format!(
                "{who} has been reading the branch since {}. {wait_starting} for a branch this size.",
                super::nav::clock(*started)
            )
        } else {
            format!("{words}: {who}, {wait}.")
        };
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_3))
            .text_scale(text::BODY)
            .child(chrome::agent_mark(*agent, icon::SM, theme::color(color::BLUE)))
            .child(div().min_w_0().text_color(theme::color(color::INK_MUTED)).child(said))
            .child(
                chrome::button("review-guide-stop", "Stop", false)
                    .flex_none()
                    .on_click(cx.listener(|this, _, _, cx| this.stop_guide(cx))),
            )
    }

    /// Make a guide (or Try again) with the agent it would use, and beside it the menu of every
    /// agent: the others first, the one that wrote the changes last.
    fn guide_button(&self, words: &str, cx: &mut Context<Self>) -> AnyElement {
        let agent = self.guide_agent(cx);
        let author = self.loaded.as_ref().and_then(|loaded| loaded.author);
        let open = self.menu == Some(Menu::Guide);
        let split = chrome::split_button(
            "review-make-guide",
            format!("{words} with {}", source::short_name(agent)),
            true,
            open,
            cx.listener(move |this, _, _, cx| this.make_guide(agent, cx)),
            cx.listener(|this, _, _, cx| this.toggle_menu(Menu::Guide, cx)),
        );
        let menu = open.then(|| {
            let mut order: Vec<Agent> = Agent::ALL.into_iter().filter(|known| Some(*known) != author).collect();
            order.extend(author);
            let facts = order
                .into_iter()
                .map(|choice| {
                    let page = cx.weak_entity();
                    let fact = crate::shell::menu::Fact::new(
                        chrome::agent_mark(choice, icon::SM, theme::color(color::INK_MUTED)),
                        source::short_name(choice),
                    )
                    .act(move |_, cx| {
                        let _ = page.update(cx, |page, cx| page.make_guide(choice, cx));
                    });
                    if Some(choice) == author { fact.tag("wrote these changes") } else { fact }
                })
                .collect();
            let page = cx.weak_entity();
            crate::shell::menu::render(
                "review-guide-menu",
                None,
                facts,
                Vec::new(),
                |_, _, _| {},
                move |_, cx| {
                    let _ = page.update(cx, ReviewPage::close_menu);
                },
                cx,
            )
        });
        div().relative().flex_none().child(split).children(menu).into_any_element()
    }
}

/// The middle card's title: a faint number or label, the words, and a faint note after them.
fn title_words(number: Option<String>, words: &str, note: Option<String>) -> AnyElement {
    div()
        .flex()
        .min_w_0()
        .items_baseline()
        .gap(len(space::SPACE_3))
        .text_scale(text::LABEL)
        .children(number.map(|number| {
            div()
                .flex_none()
                .font_family(akyba_design::font::MONO)
                .text_color(theme::color(color::INK_FAINT))
                .child(number)
        }))
        .child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(theme::name_weight())
                .text_color(theme::color(color::INK))
                .child(SharedString::from(words.to_owned())),
        )
        .children(note.map(chrome::tag))
        .into_any_element()
}

/// One quiet line in the middle, where there's nothing to show.
fn quiet_middle(words: &'static str) -> AnyElement {
    div()
        .p(len(space::SPACE_5))
        .text_scale(text::BODY)
        .text_color(theme::color(color::INK_MUTED))
        .child(words)
        .into_any_element()
}
