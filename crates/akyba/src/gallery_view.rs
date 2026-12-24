//! The gallery: every component of the design system, in every state, in the theme and appearance
//! Settings has. Akyba's Storybook. Open it with `AKYBA_GALLERY=1 pnpm dev`; with
//! `AKYBA_SCREENSHOT` it draws offscreen like any spike, so each theme can be pictured side by
//! side and a change to a component is seen everywhere it shows.

use akyba_design::{color, icon, radius, shadow, space, text, tone};
use gpui_kit::component::input::InputState;
use gpui_kit::{
    AnyElement, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px,
};

use crate::chrome;
use crate::shell::quiet_job::Line;
use crate::theme::{self, TypeScale as _, len};

pub struct GalleryView {
    input: Entity<InputState>,
}

impl GalleryView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::spike::start_window(window, cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("A field, as tall as a button"));
        Self { input }
    }
}

/// One section of the gallery: its name, then what it shows.
fn section(name: &'static str, content: impl IntoElement) -> impl IntoElement {
    // As tall as what it shows: a card otherwise fills its column.
    chrome::card()
        .h_auto()
        .flex_none()
        .p(len(space::SPACE_4))
        .gap(len(space::SPACE_3))
        .child(div().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).child(name))
        .child(content)
}

fn row() -> gpui_kit::Div {
    div().flex().flex_wrap().items_center().gap(len(space::SPACE_3))
}

fn type_scale() -> impl IntoElement {
    let styles = [
        ("headline", text::HEADLINE),
        ("title", text::TITLE),
        ("lead", text::LEAD),
        ("action", text::ACTION),
        ("subtitle", text::SUBTITLE),
        ("body", text::BODY),
        ("label", text::LABEL),
        ("meta", text::META),
        ("micro", text::MICRO),
        ("badge", text::BADGE),
    ];
    div().flex().flex_col().gap(len(space::SPACE_1)).children(styles.map(|(name, style)| {
        div()
            .flex()
            .items_baseline()
            .gap(len(space::SPACE_3))
            .child(div().w(px(64.)).text_scale(text::MICRO).text_color(theme::color(color::INK_FAINT)).child(name))
            .child(div().text_scale(style).child(format!("Run many agents · {}px", style.size)))
    }))
}

fn spacing() -> impl IntoElement {
    let steps = [
        space::SPACE_0,
        space::SPACE_1,
        space::SPACE_2,
        space::SPACE_3,
        space::SPACE_4,
        space::SPACE_5,
        space::SPACE_6,
        space::SPACE_7,
    ];
    row().children(steps.map(|step| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(len(space::SPACE_1))
            .child(div().w(len(step)).h(px(16.)).bg(theme::color(color::BLUE)))
            .child(div().text_scale(text::MICRO).text_color(theme::color(color::INK_FAINT)).child(format!("{step}")))
    }))
}

fn colours() -> impl IntoElement {
    let tokens = [
        ("ink", color::INK),
        ("muted", color::INK_MUTED),
        ("faint", color::INK_FAINT),
        ("surface", color::SURFACE),
        ("raised", color::SURFACE_RAISED),
        ("blue", color::BLUE),
        ("orange", color::ORANGE),
        ("green", color::TERM_GREEN),
        ("red", color::RED),
    ];
    row().children(tokens.map(|(name, token)| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(len(space::SPACE_1))
            .child(
                div()
                    .size(px(32.))
                    .rounded(theme::corner(radius::RADIUS_XS))
                    .border_1()
                    .border_color(chrome::line::inside())
                    .bg(theme::color(token)),
            )
            .child(div().text_scale(text::MICRO).text_color(theme::color(color::INK_FAINT)).child(name))
    }))
}

fn tones() -> impl IntoElement {
    let tones = [
        ("wash", tone::WASH),
        ("faint", tone::FAINT),
        ("hover", tone::HOVER),
        ("track", tone::TRACK),
        ("control", tone::CONTROL),
        ("separator", tone::SEPARATOR),
        ("pressed", tone::PRESSED),
        ("rule", tone::RULE),
        ("edge", tone::EDGE),
        ("strong", tone::STRONG),
        ("outline", tone::OUTLINE),
        ("outline+", tone::OUTLINE_STRONG),
    ];
    row().children(tones.map(|(name, strength)| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(len(space::SPACE_1))
            .child(div().size(px(32.)).rounded(theme::corner(radius::RADIUS_XS)).bg(theme::tone(strength)))
            .child(div().text_scale(text::MICRO).text_color(theme::color(color::INK_FAINT)).child(name))
    }))
}

fn icons() -> impl IntoElement {
    let sizes = [("xs", icon::XS), ("sm", icon::SM), ("md", icon::MD), ("lg", icon::LG)];
    row().children(sizes.map(|(name, size)| {
        div()
            .flex()
            .items_center()
            .gap(len(space::SPACE_1))
            .child(chrome::icon("git-branch", size, theme::color(color::INK)))
            .child(
                div()
                    .text_scale(text::MICRO)
                    .text_color(theme::color(color::INK_FAINT))
                    .child(format!("{name} {size}")),
            )
    }))
}

/// Every icon the app draws, in any crate (file types too), by name, to review a theme's icons
/// in full.
const EVERY_ICON: &[&str] = &[
    "arrow-left",
    "book-open",
    "bot",
    "box",
    "braces",
    "calendar-clock",
    "camera",
    "check",
    "chevron-down",
    "chevron-right",
    "chevron-up",
    "circle-check",
    "circle-alert",
    "circle-dot",
    "circle-x",
    "columns-2",
    "container",
    "copy",
    "database",
    "delete",
    "ellipsis",
    "external-link",
    "file",
    "file-archive",
    "file-code",
    "file-plus",
    "folder",
    "folder-git",
    "folder-open",
    "folder-plus",
    "git-branch",
    "git-commit-horizontal",
    "git-compare",
    "git-fork",
    "git-merge",
    "git-pull-request",
    "git-pull-request-closed",
    "git-pull-request-draft",
    "globe",
    "image",
    "info",
    "key-round",
    "keyboard",
    "link-2",
    "list-checks",
    "list-filter",
    "locate",
    "locate-fixed",
    "lock",
    "maximize",
    "maximize-2",
    "menu",
    "message-square",
    "minimize-2",
    "minus",
    "monitor",
    "monitor-smartphone",
    "package",
    "palette",
    "panel-left",
    "panel-right",
    "panel-top",
    "pencil",
    "play",
    "plus",
    "redo-2",
    "refresh-cw",
    "rotate-ccw",
    "rows-2",
    "scale",
    "scan",
    "search",
    "send",
    "settings",
    "settings-2",
    "shield",
    "smartphone",
    "sprout",
    "square",
    "square-alert",
    "square-arrow-right",
    "square-dot",
    "square-minus",
    "square-plus",
    "square-terminal",
    "square-x",
    "sun-moon",
    "table-2",
    "tablet",
    "tag",
    "text-align-start",
    "text-search",
    "trash",
    "triangle-alert",
    "undo",
    "undo-2",
    "user",
    "users",
    "workflow",
    "wrench",
    "x",
    "zoom-in",
    "zoom-out",
];

fn every_icon() -> impl IntoElement {
    row().children(EVERY_ICON.iter().map(|name| {
        div()
            .w(px(64.))
            .flex()
            .flex_col()
            .items_center()
            .gap(len(space::SPACE_1))
            .child(chrome::icon(name, icon::LG, theme::color(color::INK)))
            .child(div().text_scale(text::BADGE).text_color(theme::color(color::INK_FAINT)).truncate().child(*name))
    }))
}

/// The icons the app shows most, at the size they are drawn in a control, to see the set's style.
fn icon_set() -> impl IntoElement {
    let names = [
        "folder",
        "folder-git",
        "file-code",
        "file-plus",
        "folder-plus",
        "git-branch",
        "git-compare",
        "git-pull-request",
        "git-merge",
        "settings",
        "panel-left",
        "panel-top",
        "panel-right",
        "ellipsis",
        "x",
        "plus",
        "chevron-down",
        "search",
        "trash",
        "calendar-clock",
        "send",
        "users",
        "bot",
        "circle-check",
        "circle-x",
        "square-terminal",
        "locate",
        "maximize-2",
        "message-square",
        "database",
        "globe",
    ];
    row().children(names.map(|name| chrome::icon(name, icon::LG, theme::color(color::INK))))
}

fn buttons() -> impl IntoElement {
    row()
        .child(chrome::button("plain", "Check now", false))
        .child(chrome::button("primary", "Add repository", true))
        .child(chrome::split_button("split", "Merge", false, false, |_, _, _| {}, |_, _, _| {}))
        .child(chrome::split_button("split-primary", "Merge", true, true, |_, _, _| {}, |_, _, _| {}))
        .child(chrome::icon_button("icon", "settings", false))
        .child(chrome::icon_button("quiet", "ellipsis", true))
        .child(chrome::corner_button("corner", "x", true))
}

fn tracks() -> impl IntoElement {
    row()
        .child(
            chrome::track()
                .child(chrome::track_item("one", true).px(len(space::SPACE_3)).child("Unified"))
                .child(chrome::track_item("two", false).px(len(space::SPACE_3)).child("Split")),
        )
        // Several things each on or off: a schedule's days, weekdays on.
        .child(
            chrome::chip_row().children(
                ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
                    .into_iter()
                    .enumerate()
                    .map(|(index, day)| chrome::toggle_chip(("gallery-day", index), day, index < 5)),
            ),
        )
        // An agent picked from a dropdown, by its mark and name, as every place that picks one.
        .child(chrome::choice(
            "gallery-agent",
            &akyba_core::agents::Agent::ALL.map(chrome::Choice::agent),
            0,
            None,
            |_, _, _| {},
        ))
        .child(
            chrome::tab_row()
                .child(chrome::tab("files", true).px(len(space::SPACE_4)).child("Files"))
                .child(chrome::tab("changes", false).px(len(space::SPACE_4)).child("Changes")),
        )
}

/// Every agent state's square, each with its own fill, beside its words.
fn states() -> impl IntoElement {
    use akyba_core::agents::state::AgentState;
    row().gap(len(space::SPACE_5)).children(
        [
            (AgentState::NeedsYou, "Needs you"),
            (AgentState::Working, "Working"),
            (AgentState::YourTurn, "Your turn"),
            (AgentState::Error, "Error"),
            (AgentState::Idle, "Idle"),
        ]
        .map(|(state, name)| {
            div()
                .flex()
                .items_center()
                .gap(len(space::SPACE_2))
                .text_scale(text::LABEL)
                .child(chrome::state_mark(state))
                .child(name)
        }),
    )
}

/// What went wrong, at both sizes it's said in, under a line its mark lines up with, and wrapped.
fn problems() -> impl IntoElement {
    let said = |style: akyba_design::TextStyle, words: &'static str| {
        div()
            .w(px(240.))
            .flex()
            .flex_col()
            .text_scale(style)
            .line_height(px(style.line_height))
            .child("GitHub Issues")
            .child(chrome::problem(words))
    };
    let column = |style| {
        div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_4))
            .child(said(style, "The code ran out."))
            .child(said(style, "The folder is there already, with files in it. Pick another name for this one."))
    };
    row().items_start().child(column(text::LABEL)).child(column(text::META))
}

/// A row with a job on it in every state (`quiet_job::Line`), as narrow as Settings' column gets or as
/// wide as setup: one sentence and one button each, and a second line where a job needs it.
fn job_rows(width: f32, cx: &gpui_kit::App) -> impl IntoElement {
    const GITHUB: &str = "GitHub Issues";
    let button = |label: &'static str| chrome::row_button(("job-row", label.len()), label, false);
    let mark = || chrome::agent_mark(akyba_core::agents::Agent::Antigravity, icon::MD, theme::color(color::INK));
    let cancel = |line: Line| line.quiet("job-row-cancel", "Cancel", |_, _| {});
    let code = |copied| {
        cancel(Line::new(GITHUB, "Enter this code on GitHub. It continues by itself."))
            .code("4F7K-92QX", crate::git::github_sign_in::code_button(copied, cx))
    };
    let log = ["Downloading Antigravity 1.4.2", "Checking the download", "The download is damaged."].map(str::to_owned);
    let failed = |words: &'static str, log: &'static str| {
        Line::failed("Antigravity", words)
            .lead(mark())
            .quiet("job-row-log", log, |_, _| {})
            .control(button("Try again"))
    };
    let agent = |sentence: &'static str| Line::new("Antigravity", sentence).lead(mark());
    let lines = [
        Line::new(GITHUB, "").control(button("Sign in")),
        Line::new(GITHUB, "Needs GitHub's command line tool.").control(button("Install")),
        cancel(Line::new(GITHUB, "Installing…")),
        Line::new(
            "A name far longer than any tracker or agent has, to see it shortened",
            "A sentence far longer than the row has room for, which ends in an ellipsis before anything moves.",
        )
        .control(button("Connect")),
        code(false),
        code(true),
        cancel(agent("Finish in your browser.")),
        cancel(agent("Finish in your browser.")).control(chrome::row_button("job-row-page", "Open page", true)),
        failed("Didn't log in. This Mac couldn't reach the internet.", "Show log"),
        failed("Didn't install. The download is damaged.", "Hide log").under(crate::shell::quiet_job::log_box(
            u64::from(width > 440.),
            &log,
            false,
            &gpui_kit::ScrollHandle::new(),
            |_, _| {},
            cx,
        )),
    ];
    div()
        .w(px(width))
        .flex()
        .flex_col()
        .gap(len(space::SPACE_1))
        .children(lines.map(|line| chrome::slab(false).child(line.render(cx))))
}

fn choices() -> impl IntoElement {
    row()
        .child(chrome::choice(
            "appearance",
            &["System", "Light", "Dark"].map(chrome::Choice::new),
            1,
            None,
            |_, _, _| {},
        ))
        .child(chrome::dropdown("repository", "acme-web", false))
        .child(chrome::name_with_tag("Main", Some("Default".into())).text_scale(text::LABEL))
        // The two switches side by side, so the row reads as one.
        .child(
            div()
                .flex()
                .flex_none()
                .gap(len(space::SPACE_2))
                .child(chrome::switch("on", true, |_, _, _| {}))
                .child(chrome::switch("off", false, |_, _, _| {})),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(len(space::SPACE_3))
                .child(chrome::checkbox("box-off", akyba_core::git::Staged::No))
                .child(chrome::checkbox("box-on", akyba_core::git::Staged::Yes))
                .child(chrome::checkbox("box-partly", akyba_core::git::Staged::Partly)),
        )
}

fn menu(cx: &gpui_kit::App) -> AnyElement {
    let items: Vec<crate::shell::menu::Item> = vec![
        Some(("file-plus", "New file", Box::new(crate::editor::files_view::NewFile))),
        Some(("folder-plus", "New folder", Box::new(crate::editor::files_view::NewFolder))),
        None,
        Some(("git-branch", "History", Box::new(crate::workspace::ShowHistory))),
    ];
    div()
        .w(px(260.))
        .child(crate::shell::menu::lines("gallery-menu", items, |_, _, _| {}, |_, _| {}, cx))
        .into_any_element()
}

fn panels() -> impl IntoElement {
    let sample = |name: &'static str, ring: Option<gpui_kit::Hsla>| {
        div().w(px(120.)).h(px(64.)).child(
            chrome::ringed_panel(ring)
                .p(len(space::SPACE_3))
                .text_scale(text::META)
                .text_color(theme::color(color::INK_MUTED))
                .child(name),
        )
    };
    row()
        .child(sample("Panel", None))
        .child(sample("Keyboard", Some(chrome::keyboard_ring())))
        .child(sample("Working", chrome::glow_color(shadow::GLOW_WORKING)))
        .child(sample("Needs you", chrome::glow_color(shadow::GLOW_NEEDS_YOU)))
        .child(sample("Your turn", chrome::glow_color(shadow::GLOW_YOUR_TURN)))
        .child(
            chrome::floating(div())
                .p(len(space::SPACE_3))
                .rounded(theme::corner(radius::RADIUS_MD))
                .text_scale(text::META)
                .child("Floating"),
        )
}

impl Render for GalleryView {
    #[profiling::function]
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = chrome::look();
        let column = || div().flex().flex_col().flex_1().min_w_0().gap(len(chrome::pane_gap()));
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(len(chrome::pane_gap()))
            .p(len(chrome::pane_gap()))
            .pt(len(space::SPACE_7))
            .bg(theme::color(color::GROUND))
            .font_family(look.sans)
            .text_color(theme::color(color::INK))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(len(space::SPACE_3))
                    .px(len(space::SPACE_2))
                    .child(div().text_scale(text::TITLE).font_weight(theme::name_weight()).child(look.name))
                    .child(
                        div().text_scale(text::META).text_color(theme::color(color::INK_MUTED)).child(look.description),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .gap(len(chrome::pane_gap()))
                    .child(
                        column()
                            .child(section("Type scale", type_scale()))
                            .child(section("Spacing", spacing()))
                            .child(section("Colours", colours()))
                            .child(section("Tones", tones()))
                            .child(section("Icons", icons()))
                            .child(section("Icon set", icon_set())),
                    )
                    .child(
                        column()
                            .child(section("Buttons", buttons()))
                            .child(section("Tracks and tabs", tracks()))
                            .child(section("Choices and switches", choices()))
                            .child(section("Agent states", states()))
                            .child(section("Problems", problems()))
                            .child(section("Rows with a job", job_rows(480., cx)))
                            .child(section("Field", div().w(px(320.)).child(chrome::input(&self.input))))
                            .child(section("Panels", panels())),
                    )
                    .child(
                        column()
                            .child(section("Menu", menu(cx)))
                            .child(section("Rows with a job, narrow", job_rows(400., cx)))
                            .child(section("Every icon", every_icon())),
                    ),
            )
    }
}
