//! This Mac's own stats, read every couple of seconds while Akyba runs. The status bar's chip for
//! this Mac and its card show them, and phones and linked Macs watching this Mac are sent the same
//! look, so every place says the same numbers. The chip needs only the CPU and heat; the rest is
//! read every couple of seconds while something shows it (`watch`), and now and then otherwise, so
//! a card always opens with every reading.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use akyba_core::phone::stats::{self, Stats, Thermal};
use gpui_kit::{App, AppContext as _, BorrowAppContext as _, Global};

/// The latest look at this Mac, and what it is.
#[derive(Default)]
pub struct ThisMac {
    /// None until the first look, a moment after start.
    pub stats: Option<Stats>,
    /// What it is (`Mac mini`) and its system (`macOS 26.1`), once read.
    pub model: Option<String>,
    pub os: Option<String>,
    /// How many show the whole card (this Mac's card, phones, linked Macs): all is read every time
    /// while any does.
    watchers: usize,
    sampler: Option<Arc<Mutex<stats::Sampler>>>,
}

impl Global for ThisMac {}

/// Starts looking: what the Mac is, once, and its stats every `stats::EVERY`.
pub fn start(cx: &mut App) {
    cx.set_global(ThisMac::default());
    // A spike shows the same made-up Mac every time (`AKYBA_FAKE_STATS=1`).
    let fake = std::env::var_os("AKYBA_FAKE_STATS").is_some();
    cx.spawn(async move |cx| {
        // `system_profiler` takes a moment.
        let (model, os) = cx
            .background_spawn(async move {
                if fake {
                    return (Some("MacBook Pro".to_owned()), Some("macOS 26.1".to_owned()));
                }
                let model = std::process::Command::new("system_profiler")
                    .args(["SPHardwareDataType", "-json"])
                    .output()
                    .ok()
                    .and_then(|output| stats::model_from_profiler(&String::from_utf8_lossy(&output.stdout)));
                (model, stats::os_name())
            })
            .await;
        cx.update(|cx| {
            cx.update_global::<ThisMac, _>(|mac, _| {
                mac.model = model;
                mac.os = os;
            });
        });
    })
    .detach();
    cx.spawn(async move |cx| {
        let sampler = cx.background_spawn(async { Arc::new(Mutex::new(stats::Sampler::new())) }).await;
        cx.update(|cx| cx.update_global::<ThisMac, _>(|mac, _| mac.sampler = Some(Arc::clone(&sampler))));
        // CPU use needs a moment between two looks before the first one means anything.
        let mut wait = Duration::from_millis(300);
        loop {
            cx.background_executor().timer(wait).await;
            wait = stats::EVERY;
            look(&sampler, cx).await;
        }
    })
    .detach();
}

/// One look, kept for whoever shows it.
async fn look(sampler: &Arc<Mutex<stats::Sampler>>, cx: &mut gpui_kit::AsyncApp) {
    // A spike shows the same made-up Mac every time (`AKYBA_FAKE_STATS=1`).
    let fake = std::env::var_os("AKYBA_FAKE_STATS").is_some();
    let watched = cx.update(|cx| cx.try_global::<ThisMac>().is_some_and(|mac| mac.watchers > 0));
    let thermal = thermal_state();
    let sampling = Arc::clone(sampler);
    let next = cx
        .background_spawn(async move {
            if fake {
                return stats::Stats {
                    battery: fake_battery().or(stats::fake(thermal).battery),
                    ..stats::fake(thermal)
                };
            }
            sampling.lock().unwrap_or_else(PoisonError::into_inner).sample(thermal, watched)
        })
        .await;
    cx.update(|cx| cx.update_global::<ThisMac, _>(|mac, _| mac.stats = Some(next)));
}

/// Something starts (`on`) or stops showing the whole card. The first one gets a fresh
/// look at once rather than at the next tick.
pub fn watch(on: bool, cx: &mut App) {
    let Some(mac) = cx.try_global::<ThisMac>() else { return };
    let first = on && mac.watchers == 0;
    let sampler = mac.sampler.clone();
    cx.update_global::<ThisMac, _>(|mac, _| {
        mac.watchers = if on { mac.watchers + 1 } else { mac.watchers.saturating_sub(1) };
    });
    if first && let Some(sampler) = sampler {
        cx.spawn(async move |cx| look(&sampler, cx).await).detach();
    }
}

/// The latest look, for whoever sends it on.
pub fn stats(cx: &App) -> Option<Stats> {
    cx.try_global::<ThisMac>().and_then(|mac| mac.stats.clone())
}

/// macOS's thermal state: how hard the Mac cools, and whether it slows itself down.
fn thermal_state() -> Option<Thermal> {
    // A spike shows a hot Mac (`AKYBA_FAKE_THERMAL=serious`).
    if let Ok(fake) = std::env::var("AKYBA_FAKE_THERMAL") {
        return serde_json::from_value(serde_json::Value::String(fake)).ok();
    }
    Thermal::from_raw(objc2_foundation::NSProcessInfo::processInfo().thermalState().0)
}

/// A spike's battery (`AKYBA_FAKE_BATTERY=9,battery,45`: its percent, `charging`, `power` or
/// `battery`, and minutes left or to full, if any), to see each state's icon.
fn fake_battery() -> Option<stats::Battery> {
    let wanted = std::env::var("AKYBA_FAKE_BATTERY").ok()?;
    let mut parts = wanted.split(',');
    let percent = parts.next()?.trim().parse().ok()?;
    let how = parts.next()?.trim().to_owned();
    let minutes = parts.next().and_then(|minutes| minutes.trim().parse().ok());
    Some(stats::Battery { percent, charging: how == "charging", on_power: how != "battery", minutes })
}
