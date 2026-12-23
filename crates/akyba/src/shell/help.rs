//! Help: the tour of the window and the first-run setup again, the keyboard shortcuts, what's new
//! in this version, checking for updates, the documentation and reporting a problem, from the ? at
//! the foot of the window and the menu bar's Help.

use akyba_core::whats_new;
use akyba_design::{color, space, text};
use gpui_kit::component::WindowExt as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Window, actions, div, prelude::FluentBuilder as _, px,
};

use crate::chrome;
use crate::shell::menu;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};

actions!(akyba, [TakeTour, GettingStarted, ShowShortcuts, ShowWhatsNew, OpenDocs, ReportProblem]);

/// Where Akyba is published: its docs, releases and issues.
const REPO: &str = "https://github.com/itsjonasarden/akyba";

/// The version running.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The Help menu's lines, the same as the menu bar's Help.
pub fn items() -> Vec<menu::Item> {
    let updates: menu::Item = Some(("circle-arrow-down", "Check for updates", Box::new(crate::CheckForUpdates)));
    let mut items: Vec<menu::Item> = vec![
        Some(("map", "Take the tour", Box::new(TakeTour))),
        Some(("list-checks", "Getting started", Box::new(GettingStarted))),
        Some(("keyboard", "Keyboard shortcuts", Box::new(ShowShortcuts))),
        None,
        Some(("sparkles", "What's new in this version", Box::new(ShowWhatsNew))),
    ];
    if crate::shell::updates::offered() {
        items.push(updates);
    }
    items.extend([
        None,
        Some(("book-open", "Documentation", Box::new(OpenDocs) as Box<dyn gpui_kit::Action>)),
        Some(("bug", "Report a problem", Box::new(ReportProblem))),
    ]);
    items
}

/// The actions that need no window: the docs and feedback open in the browser.
pub fn bind(cx: &mut gpui_kit::App) {
    cx.on_action(|_: &OpenDocs, _| open(&format!("{REPO}/tree/main/docs")));
    // A new issue, its title left to you, its body asking what happened and saying which Akyba,
    // macOS and chip it's about; nothing else about the Mac (no names, paths or repositories).
    cx.on_action(|_: &ReportProblem, cx| {
        cx.background_spawn(async move {
            let body = problem_report(&macos_version());
            open(&format!("{REPO}/issues/new?body={}", encode(&body)));
        })
        .detach();
    });
}

/// What a new issue says to begin with.
pub fn problem_report(macos: &str) -> String {
    let chip = if cfg!(target_arch = "aarch64") { "Apple Silicon" } else { "Intel" };
    format!(
        "What happened:\n\n\nWhat you expected instead:\n\n\nHow to make it happen again:\n\n\n---\nAkyba {VERSION} · macOS {macos} · {chip}"
    )
}

/// The macOS version, as `sw_vers` says it (`26.6`).
fn macos_version() -> String {
    std::process::Command::new("sw_vers")
        .arg("-productVersion")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|version| version.trim().to_owned())
        .unwrap_or_default()
}

/// Text made safe for a URL's query.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn open(url: &str) {
    let _ = std::process::Command::new("open").arg(url).spawn();
}

/// What's new in this version: its release notes, read from GitHub.
pub struct WhatsNew {
    /// `None` while they're read; empty when they couldn't be.
    sections: Option<Vec<whats_new::Section>>,
}

impl WhatsNew {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            let sections = cx.background_spawn(async move { release_notes(VERSION) }).await;
            let _ = this.update(cx, |this, cx| {
                this.sections = Some(sections);
                cx.notify();
            });
        })
        .detach();
        Self { sections: None }
    }
}

/// A version's release notes, from its GitHub release (public: no sign-in).
fn release_notes(version: &str) -> Vec<whats_new::Section> {
    let url = format!("https://api.github.com/repos/itsjonasarden/akyba/releases/tags/v{version}");
    let output = std::process::Command::new("curl").args(["-fsSL", "--max-time", "10", &url]).output();
    output
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice::<serde_json::Value>(&output.stdout).ok())
        .and_then(|release| release.get("body").and_then(serde_json::Value::as_str).map(whats_new::sections))
        .unwrap_or_default()
}

/// A line of the notes: its strong words in ink at the names' weight, the rest in body ink, a list
/// item with a faint mark before it.
fn note_line(line: &whats_new::Line) -> gpui_kit::AnyElement {
    let strong = gpui_kit::HighlightStyle {
        color: Some(theme::color(color::INK)),
        font_weight: Some(theme::name_weight()),
        ..Default::default()
    };
    let words = gpui_kit::StyledText::new(line.words.clone())
        .with_highlights(line.strong.iter().map(|range| (range.clone(), strong)));
    div()
        .flex()
        .items_start()
        .gap(len(space::SPACE_3))
        .py(len(space::SPACE_0))
        .text_scale(text::LABEL)
        .line_height(px(18.)) // off-scale: notes read as prose, a little more open than a list
        .text_color(theme::color(color::INK_MUTED))
        .when(line.item, |row| row.child(div().flex_none().text_color(theme::color(color::INK_FAINT)).child("·")))
        .child(div().flex_1().min_w_0().child(words))
        .into_any_element()
}

/// A part of the notes: its small heading (none above the first's), then its lines.
fn note_section((index, section): (usize, &whats_new::Section)) -> gpui_kit::AnyElement {
    div()
        .flex()
        .flex_col()
        .children(
            section
                .title
                .clone()
                .map(|title| chrome::heading(title, None).px_0().when(index == 0, gpui_kit::Styled::pt_0)),
        )
        .children(section.lines.iter().map(note_line))
        .into_any_element()
}

impl Render for WhatsNew {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let quiet = |words: &str| {
            div().text_scale(text::LABEL).text_color(theme::color(color::INK_MUTED)).child(words.to_owned())
        };
        let body = match &self.sections {
            None => quiet("Reading the release notes…").into_any_element(),
            Some(sections) if sections.is_empty() => div()
                .flex()
                .flex_col()
                .items_start()
                .gap(len(space::SPACE_3))
                .child(quiet("The release notes couldn't be read here."))
                .child(chrome::button("whats-new-github", "Read them on GitHub", false).on_click(|_, _, _| {
                    open(&format!("{REPO}/releases/tag/v{VERSION}"));
                }))
                .into_any_element(),
            Some(sections) => div()
                .id("whats-new-lines")
                .flex()
                .flex_col()
                .max_h(chrome::dialog_room(window, px(480.)))
                .overflow_y_scroll()
                .children(sections.iter().enumerate().map(note_section))
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_3))
            .child(
                div()
                    .text_scale(text::META)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(format!("{} {VERSION}", akyba_core::channel::Channel::current().name())),
            )
            .child(body)
    }
}

/// Opens What's new.
pub fn open_whats_new(window: &mut Window, cx: &mut gpui_kit::App) {
    let view: Entity<WhatsNew> = cx.new(WhatsNew::new);
    window.open_dialog(cx, move |dialog, _, _| {
        chrome::dialog(dialog, "What's new", akyba_design::size::DIALOG_LARGE, view.clone())
    });
}
