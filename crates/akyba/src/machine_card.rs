//! A linked Mac in the status bar (Machines): a chip with its name and how busy its CPU is, and,
//! as the pointer comes, a card with its CPU, memory, disk, network and heat, drawn like the plans'
//! usage cards beside it.

use akyba_core::phone::stats::{self, Stats, Thermal};
use akyba_design::{color, icon, space, text};
use gpui_kit::{FontWeight, Hsla, IntoElement, ParentElement as _, Styled as _, div, px};

use crate::machines::Machine;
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

/// The Mac's card: its name, what it is and how long it's been up, then a row for each reading.
pub fn card(machine: &Machine) -> impl IntoElement {
    let stats = machine.stats.clone().unwrap_or_default();
    let about = [machine.model.clone(), stats.uptime.map(|up| format!("up {}", stats::uptime(up)))]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    let title = div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .text_scale(text::META)
        .text_color(ink(0.62))
        .child(crate::chrome::icon("monitor", icon::SM, ink(0.62)))
        .child(div().flex_1().min_w_0().truncate().child(machine.saved.name.clone()))
        .child(div().flex_none().child(about));
    let mut rows = div().flex().flex_col().gap(len(space::SPACE_3));
    if let Some(cpu) = stats.cpu {
        let cores = stats.cores.map(|cores| format!("{cores} cores")).unwrap_or_default();
        rows = rows.child(metered("CPU", &cores, format!("{cpu}%"), f64::from(cpu)));
    }
    if let Some(memory) = stats.memory {
        let used = share(memory.used, memory.total);
        rows = rows.child(metered(
            "Memory",
            "",
            format!("{} of {}", stats::bytes(memory.used), stats::bytes(memory.total)),
            used,
        ));
    }
    if let Some(disk) = stats.disk {
        let used = share(disk.total.saturating_sub(disk.free), disk.total);
        rows =
            rows.child(metered("Disk", &format!("{} free", stats::bytes(disk.free)), stats::bytes(disk.total), used));
    }
    if let Some(network) = stats.network {
        rows = rows.child(reading(
            "Network",
            format!("↓ {}   ↑ {}", stats::rate(network.received), stats::rate(network.sent)),
            None,
        ));
    }
    if let Some(thermal) = stats.thermal {
        rows = rows.child(reading("Heat", thermal.words().to_owned(), heat_color(Some(thermal))));
    }
    crate::agents_view::surface("machine-card")
        .w(px(akyba_design::size::ROW * 10.))
        .gap(len(space::SPACE_3))
        .child(title)
        .child(rows)
        .children(usage(machine))
}

/// The Mac's plans: each agent's account, its limits as the usage cards show them.
fn usage(machine: &Machine) -> Option<impl IntoElement> {
    let plans = crate::usage::plans_there(machine.usage.as_deref().unwrap_or_default());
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

#[expect(clippy::cast_precision_loss, reason = "a share to draw")]
fn share(part: u64, whole: u64) -> f64 {
    if whole == 0 { 0. } else { part as f64 / whole as f64 * 100. }
}

/// A reading with its meter: its name, a detail in small words, the value, and the meter under.
fn metered(label: &'static str, detail: &str, value: String, percent: f64) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_2))
        .child(line(label, detail, value, None))
        .child(crate::usage::meter(percent))
}

/// A reading without a meter.
fn reading(label: &'static str, value: String, tint: Option<Hsla>) -> impl IntoElement {
    line(label, "", value, tint)
}

fn line(label: &'static str, detail: &str, value: String, tint: Option<Hsla>) -> impl IntoElement {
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
        // A reading's words are ink; its warmth shows as a mark before it.
        .child(
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_1))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if crate::theme::marks_only() { ink(1.) } else { tint.unwrap_or_else(|| ink(1.)) })
                .children(tint.filter(|_| crate::theme::marks_only()).map(|tint| div().size(px(6.)).bg(tint)))
                .child(value),
        )
}
