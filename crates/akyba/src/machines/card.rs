//! A Mac in the status bar: this one, and each linked Mac (Machines). A chip says how busy its CPU
//! is, and as the pointer comes a card shows each reading (CPU, memory, disk, network, heat, and
//! whatever else the Mac reads), drawn like the plans' usage cards beside it.

use akyba_core::phone::stats::{Level, Reading, Stats, Thermal};
use akyba_design::{color, icon, space, text};
use gpui_kit::{App, FontWeight, Hsla, IntoElement, ParentElement as _, Pixels, Styled as _, div, px};

use crate::machines::Machine;
use crate::machines::this_mac::ThisMac;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

/// The card's ink at `alpha`, as the usage cards have it.
fn ink(alpha: f32) -> Hsla {
    theme::color(color::INK).opacity(alpha)
}

/// The heat's colour: none while it's fine, orange once the Mac slows down, red when critical.
pub fn heat_color(thermal: Option<Thermal>) -> Option<Hsla> {
    match thermal? {
        Thermal::Serious => Some(theme::color(color::ORANGE)),
        Thermal::Critical => Some(theme::color(color::RED)),
        Thermal::Nominal | Thermal::Fair => None,
    }
}

/// What the chip says after the Mac's name: its CPU, and the heat in a word once it slows down.
pub fn chip_words(stats: &Stats) -> Option<String> {
    let cpu = stats.cpu.map(|cpu| format!("{cpu}%"));
    let heat = match stats.thermal {
        Some(Thermal::Serious) => Some("Hot"),
        Some(Thermal::Critical) => Some("Too hot"),
        _ => None,
    };
    match (cpu, heat) {
        (Some(cpu), Some(heat)) => Some(format!("{cpu} {heat}")),
        (cpu, heat) => cpu.or_else(|| heat.map(str::to_owned)),
    }
}

/// What a Mac's card shows: whose it is, a line about it, a row for each reading, and its plans.
pub struct Shown<'a> {
    pub name: &'a str,
    pub about: String,
    pub rows: Vec<Reading>,
    pub plans: &'a [akyba_core::agents::usage::Plan],
}

/// A linked Mac's card: its readings as it worded them, and its plans, which only show here.
pub fn linked(machine: &Machine, cx: &App) -> impl IntoElement {
    let report = machine.stats.clone().unwrap_or_default();
    card(
        Shown {
            name: &machine.saved.name,
            about: report.stats.about(machine.model.as_deref()),
            rows: report.rows(),
            plans: machine.usage.as_deref().unwrap_or_default(),
        },
        cx,
    )
}

/// This Mac's card. Its plans sit beside its chip in the status bar already, so they aren't here.
pub fn this_mac(mac: &ThisMac, cx: &App) -> impl IntoElement {
    let stats = mac.stats.clone().unwrap_or_default();
    card(Shown { name: "This Mac", about: stats.about(mac.model.as_deref()), rows: stats.readings(), plans: &[] }, cx)
}

/// A Mac's card: its name, what it is and how long it's been up, then a row for each reading.
pub fn card(shown: Shown<'_>, cx: &App) -> impl IntoElement {
    let set = Set::new(cx);
    let title = div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .text_scale(text::META)
        .text_color(ink(0.62))
        .child(crate::chrome::icon("monitor", icon::SM, ink(0.62)))
        .child(div().flex_1().min_w_0().truncate().child(shown.name.to_owned()))
        .child(div().flex_none().child(shown.about));
    let rows = div()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_3))
        .children(shown.rows.into_iter().map(|reading| row(reading, set)));
    crate::agents::agents_view::surface("machine-card")
        .w(px(akyba_design::size::ROW * 10.))
        .gap(len(space::SPACE_3))
        .child(title)
        .child(rows)
        .children(usage(shown.plans))
}

/// A reading's value colour: orange when it's worth a look, red when it's bad.
fn level_color(level: Level) -> Option<Hsla> {
    match level {
        Level::Warn => Some(theme::color(color::ORANGE)),
        Level::Alarm => Some(theme::color(color::RED)),
        Level::Normal | Level::Unknown => None,
    }
}

/// One reading: its line, and its meter under it when it has one.
fn row(reading: Reading, set: Set) -> impl IntoElement {
    let meter = reading.meter;
    div()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_2))
        .child(line(reading.label, &reading.detail, &reading.value, reading.icon, level_color(reading.level), set))
        .children(meter.map(crate::agents::usage::meter))
}

/// The Mac's plans: each agent's account, its limits as the usage cards show them.
fn usage(plans: &[akyba_core::agents::usage::Plan]) -> Option<impl IntoElement> {
    let plans = crate::agents::usage::plans_there(plans);
    if plans.is_empty() {
        return None;
    }
    let plans = plans.into_iter().map(|plan| {
        let whose = match &plan.name {
            Some(name) => format!("{} · {name}", plan.agent.name()),
            None => plan.agent.name().to_owned(),
        };
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(len(space::SPACE_2))
                    .text_scale(text::META)
                    .text_color(ink(0.62))
                    .child(crate::chrome::agent_mark(plan.agent, icon::SM, ink(0.62)))
                    .child(whose),
            )
            .child(crate::agents::usage::limit_rows(&plan.limits))
    });
    Some(div().flex().flex_col().gap(len(space::SPACE_5)).pt(len(space::SPACE_2)).children(plans))
}

fn line(
    label: String,
    detail: &str,
    value: &str,
    icon: Option<String>,
    tint: Option<Hsla>,
    set: Set,
) -> impl IntoElement {
    // Words are ink in light mode, a mark beside them carrying the colour; in dark they take it.
    // A low battery is marked the same in both: ink words, the orange mark beside them.
    let battery = label == "Battery";
    let marked = crate::theme::marks_only() || battery;
    let value_ink = if marked { ink(1.) } else { tint.unwrap_or_else(|| ink(1.)) };
    let height = px(text::LABEL.line_height);
    // Each part in a box one line tall, tops together: the detail moved down to the label's
    // baseline, as its smaller type sets its own higher in the box.
    div()
        .flex()
        .items_start()
        .gap(len(space::SPACE_2))
        .text_scale(text::LABEL)
        .line_height(height)
        .text_color(ink(1.))
        .child(label)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .pt(set.label_baseline - set.detail_baseline)
                .text_scale(text::MICRO)
                .text_color(ink(0.5))
                .child(detail.to_owned()),
        )
        .child(
            div()
                .relative()
                .flex()
                .items_start()
                .gap(len(space::SPACE_1))
                .font_weight(FontWeight::MEDIUM)
                .text_color(value_ink)
                // A level's colour as a mark before the words, in light mode, for a reading with no
                // icon to carry it; centred on the capitals, hanging beside the value.
                .children(tint.filter(|_| marked && icon.is_none()).map(|tint| {
                    div()
                        .absolute()
                        .top(set.caps_centre - px(3.))
                        .right_full()
                        .pr(len(space::SPACE_1))
                        .child(div().size(px(6.)).bg(tint))
                }))
                // A state the value has (the battery charging, on power) as its icon, in a square
                // slot as wide as the widest, centred on the value's capitals. It is the mark: in
                // its level's colour in both appearances.
                .children(icon.map(|name| {
                    let size = icon_size(&name);
                    div().relative().flex_none().w(px(READING_ICON)).h(height).child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .top(set.caps_centre - px(size / 2.))
                            .flex()
                            .justify_center()
                            .child(crate::chrome::icon(&name, size, tint.unwrap_or(value_ink))),
                    )
                }))
                .child(figures(value, set)),
        )
}

/// A value whose width holds while its digits change: each digit in a slot as wide as the widest
/// (whatever widths the face gives its digits), and each of a pair of rates ("Read 5.4 MB/s
/// Write 2.2 MB/s") in a slot for the longest rate, its word at the slot's left and its number at
/// the right.
fn figures(value: &str, set: Set) -> impl IntoElement {
    let pair = value.contains(PAIR_GAP);
    div().flex().gap(len(space::SPACE_4)).children(value.split(PAIR_GAP).map(|part| {
        match part.split_once(' ') {
            Some((what, rate)) if pair => div()
                .flex()
                .gap(len(space::SPACE_1))
                .child(what.to_owned())
                .child(div().w(set.rate).flex().justify_end().child(slotted(rate, set.digit))),
            _ => slotted(part, set.digit),
        }
    }))
}

/// What stands between the two halves of a value that says two things, as the Mac words them.
const PAIR_GAP: &str = "   ";

/// Words with each digit centred in a slot `digit` wide.
fn slotted(words: &str, digit: Pixels) -> gpui_kit::Div {
    let mut row = div().flex().flex_none().whitespace_nowrap();
    let mut rest = words;
    while let Some(first) = rest.chars().next() {
        let digits = first.is_ascii_digit();
        let end = if digits { 1 } else { rest.find(|c: char| c.is_ascii_digit()).unwrap_or(rest.len()) };
        let piece = rest[..end].to_owned();
        row = row.child(if digits { div().w(digit).flex().justify_center().child(piece) } else { div().child(piece) });
        rest = &rest[end..];
    }
    row
}

/// A reading icon's slot: as wide as the widest drawn, the plug.
const READING_ICON: f32 = icon::SM;

/// How big a reading's icon is drawn: every one at the small size, drawn to suit it.
fn icon_size(_name: &str) -> f32 {
    icon::SM
}

/// Where a card's lines set their words: the label's baseline and the detail's in a line box, and
/// the middle of the value's capitals, from the box's top.
#[derive(Clone, Copy)]
struct Set {
    label_baseline: Pixels,
    detail_baseline: Pixels,
    caps_centre: Pixels,
    /// A value's digit slot, and the slot for a rate: "99.9 MB/s", the longest one.
    digit: Pixels,
    rate: Pixels,
}

impl Set {
    fn new(cx: &App) -> Self {
        let height = px(text::LABEL.line_height);
        let (label_baseline, caps) = crate::chrome::baseline_and_caps(text::LABEL, height, cx);
        let (detail_baseline, _) = crate::chrome::baseline_and_caps(text::MICRO, height, cx);
        let digit = crate::chrome::digit_width_at(text::LABEL, FontWeight::MEDIUM, cx);
        let rest = crate::chrome::text_width(". MB/s", text::LABEL, FontWeight::MEDIUM, cx);
        Self {
            label_baseline,
            detail_baseline,
            caps_centre: label_baseline - caps / 2.,
            digit,
            rate: digit * 3. + rest,
        }
    }
}
