//! What an assistant does on its own, in its Settings: its jobs, each in the plain words it was asked for
//! in, with when. Unfolded, a job shows what came of its last runs, and is changed or paused by hand;
//! only there are there days and hours to set. They're made by asking for them, in What it does or in
//! the conversation.

use akyba_core::agents::routines::{Day, Schedule};
use akyba_core::assistants::jobs::{Job, When};
use akyba_design::{color, icon, space, text};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window, div,
    prelude::FluentBuilder as _, px,
};

use super::ShownJob;
use super::learned::note;
use super::window::{leak, slab_title};
use crate::chrome;
use crate::theme::{self, TypeScale as _, len};

/// How often a job comes on its days: once, or every few hours.
const OFTEN: [Option<u32>; 4] = [None, Some(1), Some(2), Some(3)];

/// The unfolded job, as its fields have it.
struct Editing {
    job: Job,
    what: Entity<InputState>,
    /// Its time, or when quiet begins.
    at: Entity<InputState>,
    /// The end of its hours, or of quiet.
    until: Entity<InputState>,
    _changes: Vec<Subscription>,
}

pub struct Jobs {
    assistant: String,
    shown: Vec<ShownJob>,
    editing: Option<Editing>,
    problem: Option<String>,
    read: bool,
    reading: Option<Task<()>>,
    /// The last change being kept: the next waits for it, so they're kept in order.
    keeping: Option<Task<()>>,
    _read_again: Subscription,
}

/// A job was tried: its answer comes in the conversation.
pub struct Tried;

impl gpui_kit::EventEmitter<Tried> for Jobs {}

impl Jobs {
    pub fn new(assistant: String, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            assistant,
            shown: Vec::new(),
            editing: None,
            problem: None,
            read: false,
            reading: None,
            keeping: None,
            // One set in the conversation shows as the assistants are read again.
            _read_again: cx.observe_global::<super::Shown>(Self::load),
        };
        this.load(cx);
        this
    }

    pub fn assistant(&self) -> &str {
        &self.assistant
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let reading = super::jobs(&self.assistant, cx);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let jobs = reading.await;
            let _ = this.update(cx, |this, cx| {
                (this.shown, this.read) = (jobs, true);
                if this
                    .editing
                    .as_ref()
                    .is_some_and(|editing| !this.shown.iter().any(|shown| shown.job.id == editing.job.id))
                {
                    this.editing = None;
                }
                cx.notify();
            });
        }));
    }

    /// Unfolds a job, its fields filled, or folds the one that is.
    fn unfold(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.problem = None;
        if self.editing.take().is_some_and(|editing| editing.job.id == id) {
            cx.notify();
            return;
        }
        let Some(job) = self.shown.iter().find(|shown| shown.job.id == id).map(|shown| shown.job.clone()) else {
            return;
        };
        let (at, until) = match &job.when {
            When::Quiet { from, until, .. } => (from.clone(), until.clone()),
            _ => job.schedule().map_or_else(Default::default, |schedule| {
                (schedule.at.clone(), schedule.until.clone().unwrap_or_default())
            }),
        };
        let field = |window: &mut Window, cx: &mut Context<Self>, value: String, hint: &'static str| {
            cx.new(|cx| InputState::new(window, cx).default_value(value).placeholder(hint))
        };
        let what = field(window, cx, job.what.clone(), "What it does");
        let (at, until) = (field(window, cx, at, "09:00"), field(window, cx, until, "24:00"));
        let changes = [&what, &at, &until].map(|state| {
            cx.subscribe(state, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.typed(cx);
                }
            })
        });
        self.editing = Some(Editing { job, what, at, until, _changes: changes.into() });
        cx.notify();
    }

    /// A field changed: the job takes what they say, and is kept when that can be.
    fn typed(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = &mut self.editing else { return };
        let value = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let (what, at, until) = (value(&editing.what), value(&editing.at), value(&editing.until));
        if !matches!(editing.job.when, When::Quiet { .. } | When::Status(_) | When::Reminder(_)) {
            editing.job.what = what;
        }
        match &mut editing.job.when {
            When::Quiet { from, until: to, .. } => (*from, *to) = (at, until),
            When::Times(schedule) | When::Digest(schedule) | When::Status(schedule) => {
                schedule.at = at;
                schedule.until = (schedule.every.is_some() && !until.is_empty() && until != "24:00").then_some(until);
            }
            When::Comes(_) | When::Reminder(_) => {}
        }
        self.keep(cx);
    }

    /// Changes the unfolded job's days or how often it comes, and keeps it.
    fn set(&mut self, change: impl FnOnce(&mut Schedule), cx: &mut Context<Self>) {
        if let Some(Editing { job, .. }) = &mut self.editing
            && let When::Times(schedule) | When::Digest(schedule) | When::Status(schedule) = &mut job.when
        {
            change(schedule);
            self.keep(cx);
        }
    }

    /// Keeps the unfolded job as it is now, after the changes before it.
    fn keep(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.editing.as_ref().map(|editing| editing.job.clone()) else { return };
        self.problem = if job.what.is_empty() && !matches!(job.when, When::Quiet { .. }) {
            Some("Say in a few words what it does.".to_owned())
        } else {
            job.schedule().and_then(Schedule::problem).map(str::to_owned)
        };
        cx.notify();
        if self.problem.is_none() {
            self.then(move |assistant, cx| super::change_job(assistant, job, cx), cx);
        }
    }

    /// Makes a change once the last one is made, and says why when it couldn't be.
    fn then(&mut self, change: impl FnOnce(&str, &App) -> Task<Result<(), String>> + 'static, cx: &mut Context<Self>) {
        let before = self.keeping.take();
        let assistant = self.assistant.clone();
        self.keeping = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let outcome = cx.update(|cx| change(&assistant, cx)).await;
            let _ = this.update(cx, |this, cx| {
                this.problem = outcome.err();
                super::refresh(cx);
                this.load(cx);
                cx.notify();
            });
        }));
    }

    /// A job: its words and when, whether it's paused or waits for something, and a way to stop it.
    fn render_job(&self, shown: &ShownJob, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let job = &shown.job;
        let editing = self.editing.as_ref().filter(|editing| editing.job.id == job.id);
        let (unfolds, stops) = (job.id.clone(), job.id.clone());
        let when = job.when_words(now);
        let (title, when) = if job.what.is_empty() { (when, None) } else { (sentence(&job.what), Some(when)) };
        let paused = job.paused_words(now);
        let waits = shown.waits_for.as_ref().map(|(name, _)| format!("Waits until {name} is on"));
        let watches = job.watching().map(|watching| format!("Watches {watching}"));
        let detail: Vec<String> = [when, watches, paused, waits].into_iter().flatten().collect();
        let words = div()
            .id(ElementId::Name(format!("assistant-job-{}", job.id).into()))
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(len(space::SPACE_3))
            .cursor_pointer()
            .child(chrome::fold_chevron(editing.is_some()))
            .child(slab_title(title, Some(detail.join(" · "))))
            .on_click(cx.listener(move |this, _, window, cx| this.unfold(&unfolds, window, cx)));
        let switch_on = shown.waits_for.clone().map(|(_, key)| {
            chrome::button(ElementId::Name(format!("assistant-job-server-{}", job.id).into()), "Switch on", false)
                .tooltip(chrome::tip("Reading is allowed, changes ask you first"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let key = key.clone();
                    this.then(
                        move |assistant, cx| {
                            let assistant = assistant.to_owned();
                            super::change_connections(move |service| service.give(&assistant, &key, true), cx)
                        },
                        cx,
                    );
                }))
        });
        let tries = job.id.clone();
        let try_now = shown.can_try.then(|| {
            chrome::icon_button(ElementId::Name(format!("assistant-job-try-{}", job.id).into()), "play", true)
                .tooltip(chrome::tip("Try it now"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.problem = None;
                    let view = cx.weak_entity();
                    let told = move |outcome: Result<(), String>, cx: &mut App| {
                        let _ = view.update(cx, |this, cx| {
                            this.problem = outcome.err();
                            cx.notify();
                        });
                    };
                    super::try_job(&this.assistant, &tries, told, cx);
                    cx.emit(Tried);
                }))
        });
        let stop = chrome::icon_button(ElementId::Name(format!("assistant-job-stop-{}", job.id).into()), "trash", true)
            .tooltip(chrome::tip("Stop this job"))
            .on_click(cx.listener(move |this, _, _, cx| {
                let job = stops.clone();
                this.then(move |assistant, cx| super::stop_job(assistant, &job, cx), cx);
            }));
        chrome::slab(false)
            .flex()
            .flex_col()
            .gap(len(space::SPACE_4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .child(words)
                    .children(switch_on)
                    .child(div().flex().flex_none().gap(len(space::SPACE_1)).children(try_now).child(stop)),
            )
            .children(editing.map(|editing| self.render_unfolded(editing, shown, now, cx)))
            .into_any_element()
    }

    /// An unfolded job: its words, its days and hours, whether it's on, and its last runs.
    fn render_unfolded(&self, editing: &Editing, shown: &ShownJob, now: i64, cx: &mut Context<Self>) -> AnyElement {
        let job = &editing.job;
        // Under the name's words, past the chevron.
        let mut parts = div().flex().flex_col().gap(len(space::SPACE_4)).pl(len(icon::SM + space::SPACE_3));
        match &job.when {
            When::Reminder(reminder) => {
                parts = parts.child(
                    div()
                        .text_scale(text::LABEL)
                        .line_height(px(text::LABEL.line_height))
                        .text_color(theme::color(color::INK_BODY))
                        .child(reminder.text.clone()),
                );
            }
            When::Quiet { .. } | When::Status(_) => {}
            _ => parts = parts.child(chrome::input(&editing.what).px(len(space::SPACE_2))),
        }
        if let Some(schedule) = job.schedule() {
            parts = parts.child(Self::render_times(editing, schedule, cx));
        }
        let view = cx.weak_entity();
        if let When::Quiet { urgent, .. } = &job.when {
            let through = *urgent;
            parts = parts
                .child(
                    line("From")
                        .child(time_field(&editing.at, cx))
                        .child(quiet("to"))
                        .child(time_field(&editing.until, cx)),
                )
                .child(line("What's urgent still comes").child(chrome::switch(
                    "assistant-job-urgent",
                    through,
                    move |on, _, cx| {
                        let on = *on;
                        let _ = view.update(cx, |this, cx| {
                            if let Some(When::Quiet { urgent, .. }) =
                                this.editing.as_mut().map(|editing| &mut editing.job.when)
                            {
                                *urgent = on;
                            }
                            this.keep(cx);
                        });
                    },
                )));
        }
        let once = matches!(&job.when, When::Reminder(reminder) if reminder.repeat.is_none());
        if !once {
            let view = cx.weak_entity();
            let on = shown.job.on;
            parts = parts.child(line("Runs by itself").child(chrome::switch(
                leak(format!("assistant-job-on-{}", job.id)),
                on,
                move |on, _, cx| {
                    let on = *on;
                    let _ = view.update(cx, |this, cx| {
                        if let Some(editing) = &mut this.editing {
                            (editing.job.on, editing.job.until) = (on, None);
                        }
                        this.keep(cx);
                    });
                },
            )));
        }
        if !matches!(job.when, When::Quiet { .. }) && !once {
            parts = parts.child(render_runs(shown, now));
        }
        parts = parts.children(shown.asked.clone().map(|asked| {
            div()
                .text_scale(text::META)
                .line_height(px(text::META.line_height))
                .text_color(theme::color(color::INK_MUTED))
                .child(asked)
        }));
        let problem = self.problem.clone().map(|problem| chrome::problem(problem).text_scale(text::META));
        parts.children(problem).into_any_element()
    }

    /// Its days, how often on them, and its hours, as an automation's schedule is laid out.
    fn render_times(editing: &Editing, schedule: &Schedule, cx: &mut Context<Self>) -> AnyElement {
        let mut days = chrome::chip_row();
        for day in Day::ALL {
            let on = schedule.days.contains(&day);
            days = days.child(
                chrome::toggle_chip(("assistant-job-day", day as usize), day.short(), on)
                    .tooltip(chrome::tip(day.name()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set(
                            |schedule| {
                                let picked = |known: &Day| (*known == day) != schedule.days.contains(known);
                                schedule.days = Day::ALL.into_iter().filter(picked).collect();
                            },
                            cx,
                        );
                    })),
            );
        }
        let mut often = OFTEN.to_vec();
        if !often.contains(&schedule.every) {
            often.push(schedule.every);
        }
        let words: Vec<chrome::Choice> = often.iter().map(|every| chrome::Choice::new(often_words(*every))).collect();
        let chosen = often.iter().position(|every| *every == schedule.every).unwrap_or(0);
        let weight = theme::weight(text::LABEL);
        let longest = words
            .iter()
            .map(|word| chrome::text_width(&word.label, text::LABEL, weight, cx))
            .fold(px(0.), gpui_kit::Pixels::max);
        let width = longest + len(space::SPACE_3 * 2. + space::SPACE_2 + icon::SM + space::SPACE_1);
        let view = cx.weak_entity();
        let how = chrome::choice("assistant-job-often", &words, chosen, Some(width), move |index, _, cx| {
            let every = often[index];
            let _ = view.update(cx, |this, cx| {
                this.set(
                    |schedule| {
                        schedule.every = every;
                        schedule.until = schedule.until.take().filter(|_| every.is_some());
                    },
                    cx,
                );
            });
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(len(space::SPACE_3))
            .child(days)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .ml_auto()
                    .items_center()
                    .gap(len(space::SPACE_3))
                    .child(how)
                    .child(time_field(&editing.at, cx))
                    .when(schedule.every.is_some(), |times| {
                        times.child(quiet("to")).child(time_field(&editing.until, cx))
                    }),
            )
            .into_any_element()
    }
}

impl Render for Jobs {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = crate::git::worktrees_view::now();
        let rows: Vec<AnyElement> = self.shown.iter().map(|shown| self.render_job(shown, now, cx)).collect();
        let problem = self.problem.clone().filter(|_| self.editing.is_none());
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_1))
            .child(chrome::heading("What it does on its own", Some(self.shown.len())).px_0())
            .children(rows)
            .children(problem.map(|problem| chrome::problem(problem).text_scale(text::META)))
            .children((self.read && self.shown.is_empty()).then(|| {
                note("Nothing yet. Say it above or in the conversation: “Every weekday at 9, tell me what's on my list.”")
            }))
    }
}

/// What came of a job's last runs, a line each.
fn render_runs(shown: &ShownJob, now: i64) -> AnyElement {
    let mut lines = div().flex().flex_col().gap(len(space::SPACE_1));
    if shown.runs.is_empty() {
        return lines.child(quiet("It hasn't run yet.")).into_any_element();
    }
    for ran in &shown.runs {
        lines = lines.child(
            div()
                .flex()
                .gap(len(space::SPACE_4))
                .text_scale(text::META)
                .line_height(px(text::META.line_height))
                .child(
                    div()
                        .flex_none()
                        .w(px(132.)) // off-scale: the longest day and time, "Mon 28 Dec at 09:00"
                        .text_color(theme::color(color::INK_FAINT))
                        .child(ran.when(now)),
                )
                .child(div().flex_1().min_w_0().text_color(theme::color(color::INK_MUTED)).child(ran.came.words())),
        );
        // The commands it ran, each with what came of it, under the run.
        for line in &ran.commands {
            lines = lines.child(
                div()
                    .flex()
                    .gap(len(space::SPACE_4))
                    .text_scale(text::META)
                    .line_height(px(text::META.line_height))
                    .child(div().flex_none().w(px(132.))) // off-scale: under the run's time, as above
                    .child(div().flex_1().min_w_0().text_color(theme::color(color::INK_FAINT)).child(format!(
                        "{} · {}",
                        line.command,
                        line.outcome()
                    ))),
            );
        }
    }
    lines.into_any_element()
}

fn often_words(every: Option<u32>) -> String {
    match every {
        None => "Once a day".to_owned(),
        Some(1) => "Every hour".to_owned(),
        Some(hours) => format!("Every {hours} hours"),
    }
}

/// Words with a capital, as a row's name has.
fn sentence(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map(char::to_uppercase).into_iter().flatten().chain(letters).collect()
}

/// A line of an unfolded job: what it sets, and room for its control at the end.
fn line(words: &'static str) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        .child(div().flex_1().text_scale(text::LABEL).text_color(theme::color(color::INK_BODY)).child(words))
}

fn quiet(words: &'static str) -> gpui_kit::Div {
    div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child(words)
}

/// A time field, just wide enough for "00:00", as an automation's are.
fn time_field(state: &Entity<InputState>, cx: &App) -> gpui_kit::Div {
    let width = chrome::text_width("00:00", text::LABEL, theme::weight(text::LABEL), cx)
        + len(space::SPACE_3 * 2. + space::SPACE_0);
    div().flex_none().w(width).child(chrome::input(state).px(len(space::SPACE_2)))
}
