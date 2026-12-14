//! A Mac in the status bar: this one, and each linked Mac (Machines). A chip says how busy its CPU
//! is, and as the pointer comes a card shows each reading (CPU, memory, disk, network, heat, and
//! whatever else the Mac reads), drawn like the plans' usage cards beside it.

use akyba_core::phone::stats::{Level, Reading, Stats, Thermal};
use akyba_design::{color, icon, space, text};
use gpui_kit::{FontWeight, Hsla, IntoElement, ParentElement as _, Styled as _, div, px};

use crate::machines::Machine;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use crate::this_mac::ThisMac;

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
    pub plans: &'a [akyba_core::usage::Plan],
}

/// A linked Mac's card: its readings as it worded them, and its plans, which only show here.
pub fn linked(machine: &Machine) -> impl IntoElement {
    let report = machine.stats.clone().unwrap_or_default();
    card(Shown {
        name: &machine.saved.name,
        about: report.stats.about(machine.model.as_deref()),
        rows: report.rows(),
        plans: machine.usage.as_deref().unwrap_or_default(),
    })
}

/// This Mac's card. Its plans sit beside its chip in the status bar already, so they aren't here.
pub fn this_mac(mac: &ThisMac) -> impl IntoElement {
    let stats = mac.stats.clone().unwrap_or_default();
    card(Shown { name: "This Mac", about: stats.about(mac.model.as_deref()), rows: stats.readings(), plans: &[] })
}

/// A Mac's card: its name, what it is and how long it's been up, then a row for each reading.
pub fn card(shown: Shown<'_>) -> impl IntoElement {
    let title = div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .text_scale(text::META)
        .text_color(ink(0.62))
        .child(crate::chrome::icon("monitor", icon::SM, ink(0.62)))
        .child(div().flex_1().min_w_0().truncate().child(shown.name.to_owned()))
        .child(div().flex_none().child(shown.about));
    let rows = div().flex().flex_col().gap(len(space::SPACE_3)).children(shown.rows.into_iter().map(row));
    crate::agents_view::surface("machine-card")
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
fn row(reading: Reading) -> impl IntoElement {
    let meter = reading.meter;
    div()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_2))
        .child(line(reading.label, &reading.detail, reading.value, level_color(reading.level)))
        .children(meter.map(crate::usage::meter))
}

/// The Mac's plans: each agent's account, its limits as the usage cards show them.
fn usage(plans: &[akyba_core::usage::Plan]) -> Option<impl IntoElement> {
    let plans = crate::usage::plans_there(plans);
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
            .child(crate::usage::limit_rows(&plan.limits))
    });
    Some(div().flex().flex_col().gap(len(space::SPACE_5)).pt(len(space::SPACE_2)).children(plans))
}

fn line(label: String, detail: &str, value: String, tint: Option<Hsla>) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap(len(space::SPACE_2))
        .text_scale(text::LABEL)
        .text_color(ink(1.))
        .child(label)
        .child(
            div().flex_1().min_w_0().truncate().text_scale(text::MICRO).text_color(ink(0.5)).child(detail.to_owned()),
        )
        // A reading's words are ink; its warmth shows as a mark before it. The mark hangs beside the
        // words rather than among them, so the row's baseline stays the words'.
        .child(
            div()
                .relative()
                .font_weight(FontWeight::MEDIUM)
                .text_color(if crate::theme::marks_only() { ink(1.) } else { tint.unwrap_or_else(|| ink(1.)) })
                .children(tint.filter(|_| crate::theme::marks_only()).map(|tint| {
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .right_full()
                        .pr(len(space::SPACE_1))
                        .flex()
                        .items_center()
                        .child(div().size(px(6.)).bg(tint))
                }))
                .child(value),
        )
}
