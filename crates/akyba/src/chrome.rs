//! The window's chrome in the design system: content sits on opaque cards over the ground, a card
//! holds a strip of controls and, under a hairline, its content; controls that belong together sit
//! in a track. Strokes and fills are relative (`theme::overlay`).
//!
//! Each component reads the theme (`look()`) for the version of itself to draw. Where a theme option
//! has only the one version so far, the component names it with an irrefutable `let`
//! (`let Tabs::Underline = look().tabs;`): a theme that adds a version fails to build right there,
//! which is where its drawing goes.

use akyba_core::agent_state::AgentState;
use akyba_design::{Buttons, Choices, Corners, EmptyAreas, Icons, Look, Selection, Switch, Tabs, color, radius, space};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Action, AnyElement, AnyView, App, Bounds, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, PathBuilder, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    canvas, div, point, prelude::FluentBuilder as _, px, size, svg,
};

use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;

/// A tooltip saying what a control does.
pub fn tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| Tooltip::new(text).build(window, cx)
}

/// A tooltip saying what a control does, with the shortcut that does the same (as the keymap
/// binds it, so it's never out of date).
pub fn tip_for<A: Action + Clone>(
    text: &'static str,
    action: A,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| Tooltip::new(text).action(&action, None).build(window, cx)
}

/// The gap between cards (panes, the sidebar, the editor, the status bar) and round the window's
/// edge, as the theme sets it.
pub fn pane_gap() -> f32 {
    look().card_gap
}

/// Height of every control: tabs, buttons, track items, segments. Dense, as development tools are.
pub const CONTROL_HEIGHT: f32 = akyba_design::size::CONTROL;

/// A Lucide icon from gpui-kit's bundled set, e.g. `panel-left`. SVGs don't inherit the text
/// colour, so it is given here.
pub fn icon(name: &str, size: f32, color: gpui_kit::Hsla) -> impl IntoElement + use<> {
    // A theme may draw an angular icon in place of a round one, and with sharp icons draws them
    // squared off (see `assets`).
    let name = look().icon_swaps.iter().find(|(from, _)| *from == name).map_or(name, |(_, to)| *to);
    let Icons::Sharp = look().icons;
    svg().path(SharedString::from(format!("icons-sharp/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

/// An agent's mark: its maker's logo, `size` square, in one colour. All three are filled shapes, so no theme sharpens them as it does the icons.
pub fn agent_mark(agent: akyba_core::agents::Agent, size: f32, color: gpui_kit::Hsla) -> impl IntoElement {
    let path = match agent {
        akyba_core::agents::Agent::Claude => "brand/claude.svg",
        akyba_core::agents::Agent::Codex => "brand/codex.svg",
        akyba_core::agents::Agent::Antigravity => "brand/antigravity.svg",
    };
    svg().path(path).size(px(size)).flex_none().text_color(color)
}

/// An agent's mark where it's picked: larger than an icon (12pt), since the mark alone names the
/// agent there, its name only in the tooltip.
pub const AGENT_MARK: f32 = 16.;

/// The theme: what every component here draws by. Components ask it which version of themselves
/// to draw, never which theme is on.
pub fn look() -> &'static Look {
    akyba_design::look()
}

/// A value that's chosen or not, among others like it: a filter's status, a scope's project.
/// Chosen is blue, as a choice made; the rest are quiet until the pointer is on them.
pub fn chip(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    on: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .h(px(24.))
        .px(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::META)
        .map(|chip| {
            if on {
                chip.bg(theme::color(color::BLUE).opacity(0.16)).text_color(theme::word(color::BLUE))
            } else {
                chip.bg(theme::fill_control())
                    .hover(|s| s.bg(theme::fill_pressed()))
                    .text_color(theme::color(color::INK_MUTED))
            }
        })
        .child(label.into())
}

/// The greys a line may be, and why: lighter the further it sits from the ground. A line is one
/// of these, or a state's colour (blue, orange, green) where it replaces a card's edge; nothing
/// picks a grey of its own.
pub mod line {
    use akyba_design::tone;
    use gpui_kit::Hsla;

    use crate::theme;

    /// The hairline between rows or parts within a card.
    pub fn inside() -> Hsla {
        theme::tone(tone::SEPARATOR)
    }

    /// A card's own edge, where it meets the ground: panes, panels, the sidebar, settings groups,
    /// a diagram's tables.
    pub fn card() -> Hsla {
        theme::tone(tone::EDGE)
    }

    /// The edge of what you press or what floats above the rest: buttons, fields, switches,
    /// dropdowns, checkboxes, menus, dialogs.
    pub fn control() -> Hsla {
        theme::tone(tone::OUTLINE)
    }
}

/// A dot, a badge or a handle: square, as the theme cuts corners rather than rounding them.
pub fn pill<E: gpui_kit::Styled>(element: E) -> E {
    let Corners::Cut = look().corners;
    element
}

/// The colour of an agent's state: blue working, orange needs you, green your turn, red an error,
/// faint when idle or a plain shell.
/// The token of a state's colour, for words that say it (`theme::word`).
pub fn state_token(state: AgentState) -> akyba_design::Token {
    match state {
        AgentState::Shell | AgentState::Idle => color::STATUS_IDLE,
        AgentState::Working => color::STATUS_WORKING,
        AgentState::NeedsYou => color::STATUS_NEEDS_YOU,
        AgentState::YourTurn => color::STATUS_YOUR_TURN,
        AgentState::Error => color::STATUS_ERROR,
    }
}

/// A key cap: a small outline round its slots, each slot as wide as the widest glyph so a slim
/// one sits like a wide one, the glyphs ink-muted. Tour and hint cards draw shortcuts and the
/// buttons they name this way.
fn cap(slot: f32, slots: impl IntoIterator<Item = AnyElement>) -> gpui_kit::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(KEY_GAP))
        .h(px(KEY_CAP))
        .min_w(px(KEY_CAP))
        .px(len(space::SPACE_1))
        // The glyphs sit high in their line box (room kept for descenders they don't have): a
        // point of padding on top centres them on the glyphs themselves.
        .pt(px(1.))
        .border_1()
        .border_color(theme::tone(tone::EDGE))
        .rounded(theme::corner(radius::RADIUS_SM))
        .text_scale(text::META)
        .text_color(theme::color(color::INK_MUTED))
        .children(slots.into_iter().map(|glyph| div().flex().flex_none().justify_center().w(px(slot)).child(glyph)))
}

/// A shortcut as one key cap: "⌘", "⇧" and "A" side by side in it.
pub fn key_caps(keys: &str) -> gpui_kit::Div {
    cap(KEY_SLOT, keys.chars().map(|key| key.to_string().into_any_element()))
}

/// A button named by its symbol (⋯, +), as a key cap holding the button's own icon.
pub fn icon_cap(name: &'static str) -> gpui_kit::Div {
    cap(icon::XS, [icon(name, icon::XS, theme::color(color::INK_MUTED)).into_any_element()])
}

/// Where to click, as a path ("⋯ › Add to group"): a button by its symbol in a cap, a menu item in
/// ink at 500, a faint chevron between them.
pub fn ui_path(items: &[&str]) -> gpui_kit::Div {
    let mut path = div().flex().flex_none().items_center().gap(len(space::SPACE_1));
    for (index, item) in items.iter().enumerate() {
        if index > 0 {
            path = path.child(icon("chevron-right", icon::XS, theme::color(color::INK_FAINT)));
        }
        path = match *item {
            "⋯" => path.child(icon_cap("ellipsis")),
            "+" => path.child(icon_cap("plus")),
            words => path.child(
                div().font_weight(FontWeight::MEDIUM).text_color(theme::color(color::INK)).child((*words).to_owned()),
            ),
        };
    }
    path
}

/// A key cap's height: a META glyph with a hair of room round it.
const KEY_CAP: f32 = 18.; // off-scale: sized to the glyph, as a cap is
/// A key's slot in a cap: ⌘'s width at META size, the widest key drawn.
const KEY_SLOT: f32 = 10.; // off-scale: the widest glyph's own width
/// Between a cap's glyphs: apart enough to read as keys, close enough to read as one shortcut.
const KEY_GAP: f32 = 3.; // off-scale: between SPACE_0 and SPACE_1, for glyphs this small

/// Where a line of `style` puts its baseline in a box `line_height` tall, from the box's top, and
/// how tall its capitals are: to set words of two sizes on one baseline, and to centre an icon on
/// the capitals beside it rather than on the line box.
/// The baseline is where a laid-out line puts it, as text is painted: from the shaped line's own
/// ascent and descent, which differ from the font's table metrics for Rajdhani.
pub fn baseline_and_caps(style: akyba_design::TextStyle, line_height: Pixels, cx: &App) -> (Pixels, Pixels) {
    let text = cx.text_system();
    let font = gpui_kit::font(look().sans);
    let size = px(style.size);
    let caps = text.cap_height(text.resolve_font(&font), size);
    let run = gpui_kit::TextRun {
        len: 1,
        font,
        color: gpui_kit::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = gpui_kit::WindowTextSystem::new(text.clone()).layout_line("0", size, &[run], None);
    ((line_height - line.ascent - line.descent) / 2. + line.ascent, caps)
}

/// The widest digit's width in the theme's face at `style`'s size: a count's slot is this wide per
/// digit, so counts line up from row to row whatever their digits (Rajdhani's 1 is narrower than its
/// 3, and it has no tabular figures to fix that).
pub fn digit_width(style: akyba_design::TextStyle, cx: &App) -> Pixels {
    let text = cx.text_system();
    let font = text.resolve_font(&gpui_kit::font(look().sans));
    let size = px(style.size);
    ('0'..='9')
        .filter_map(|digit| text.advance(font, size, digit).ok().map(|advance| advance.width))
        .fold(px(0.), Pixels::max)
}

pub fn state_color(state: AgentState) -> gpui_kit::Hsla {
    theme::color(match state {
        AgentState::Shell | AgentState::Idle => color::STATUS_IDLE,
        AgentState::Working => color::STATUS_WORKING,
        AgentState::NeedsYou => color::STATUS_NEEDS_YOU,
        AgentState::YourTurn => color::STATUS_YOUR_TURN,
        AgentState::Error => color::STATUS_ERROR,
    })
}

/// An agent's state as a square in its colour, each state with its own fill, so the colour is
/// never the only sign (as on the iPhone): needs you filled, working filled in its bottom half,
/// your turn outlined, an error outlined round a dot, idle a faint outline.
pub fn state_mark(state: AgentState) -> gpui_kit::Div {
    let colour = state_color(state);
    let mark = || pill(div().relative().flex_none().size(px(akyba_design::size::DOT_LARGE)));
    let outlined = || mark().border_1().border_color(colour);
    match state {
        AgentState::NeedsYou => mark().bg(colour),
        AgentState::Working => {
            outlined().child(div().absolute().left_0().right_0().bottom_0().h(gpui_kit::relative(0.5)).bg(colour))
        }
        AgentState::Error => {
            outlined().flex().items_center().justify_center().child(pill(div().size(px(2.)).bg(colour)))
        }
        AgentState::YourTurn | AgentState::Idle | AgentState::Shell => outlined(),
    }
}

/// How far along each edge the theme cuts a panel's corner, and a selection's or a button's.
pub(crate) fn panel_cut() -> f32 {
    look().panel_cut
}

pub(crate) fn control_cut() -> f32 {
    look().control_cut
}

/// The corner Cyberdeck cuts: always the top right, as on the iPhone (panels, buttons, selections,
/// menus); the status bar, along the window's foot, the bottom right.
/// A row (a setting) has its bottom left cut and a raised notch along its top edge.
#[derive(Clone, Copy)]
pub enum Cut {
    TopRight,
    BottomRight,
    Row,
}

/// `bounds` as a path with one corner cut `cut` pixels along each edge.
/// `stroke` draws its outline that many pixels wide instead of filling it.
fn cut_path(bounds: Bounds<Pixels>, cut: f32, corner: Cut, stroke: Option<f32>) -> Option<gpui_kit::Path<Pixels>> {
    let (left, top) = (bounds.origin.x, bounds.origin.y);
    let (right, bottom) = (left + bounds.size.width, top + bounds.size.height);
    let cut = px(cut);
    let points = match corner {
        Cut::TopRight => vec![
            point(left, top),
            point(right - cut, top),
            point(right, top + cut),
            point(right, bottom),
            point(left, bottom),
        ],
        Cut::BottomRight => vec![
            point(left, top),
            point(right, top),
            point(right, bottom - cut),
            point(right - cut, bottom),
            point(left, bottom),
        ],
        Cut::Row => {
            // The top edge sits 3px down, but for a raised stretch from 13px in to two thirds across.
            let step = px(3.);
            let notch_end = left + bounds.size.width * 0.68;
            vec![
                point(left, top + step),
                point(left + px(10.), top + step),
                point(left + px(13.), top),
                point(notch_end, top),
                point(notch_end + step, top + step),
                point(right, top + step),
                point(right, bottom),
                point(left + cut, bottom),
                point(left, bottom - cut),
            ]
        }
    };
    let mut path = stroke.map_or_else(PathBuilder::fill, |width| PathBuilder::stroke(px(width)));
    path.move_to(points[0]);
    for to in &points[1..] {
        path.line_to(*to);
    }
    path.close();
    path.build().ok()
}

/// A Cyberdeck surface, painted under an element's children: `fill` with one corner cut, inside a
/// `width` edge of `edge`. Drawn, not styled, since GPUI's boxes only round their corners.
pub fn cut_surface(edge: gpui_kit::Hsla, fill: gpui_kit::Hsla, width: f32, cut: f32, corner: Cut) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            if let Some(path) = cut_path(bounds, cut, corner, None) {
                window.paint_path(path, fill);
            }
            // The edge is stroked along a path inset by half its width, so it stays inside the
            // bounds, and the fill under it can be translucent.
            let half = width / 2.;
            let inner = Bounds {
                origin: point(bounds.origin.x + px(half), bounds.origin.y + px(half)),
                size: size(bounds.size.width - px(width), bounds.size.height - px(width)),
            };
            if width > 0.
                && let Some(path) = cut_path(inner, (cut - half * 0.41).max(0.), corner, Some(width))
            {
                window.paint_path(path, edge);
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A card: an opaque content surface (a terminal pane, the editor) on the ground, square with its
/// top right corner cut and a relative edge.
pub fn panel() -> gpui_kit::Div {
    lit_panel(None)
}

/// A panel with a status ring (`glow`): focused, your turn, or needs you. The panel's own edge
/// takes the ring's colour, cut corner and all.
pub fn lit_panel(glow: Option<akyba_design::Shadows>) -> gpui_kit::Div {
    lit_panel_cut(glow, Cut::TopRight)
}

/// A card with its cut on `corner`: the bottom right for the status bar, along the window's
/// foot, as the cards above are cut at their top.
pub fn card_cut(corner: Cut) -> gpui_kit::Div {
    lit_panel_cut(None, corner).p_0()
}

fn lit_panel_cut(glow: Option<akyba_design::Shadows>, corner: Cut) -> gpui_kit::Div {
    let Corners::Cut = look().corners;
    let ring = glow.and_then(|glow| glow.get().first()).map(|layer| theme::layers(&[*layer])[0].color);
    let edge = ring.unwrap_or_else(line::card);
    div()
        .relative()
        .flex()
        .flex_col()
        .size_full()
        .min_w_0()
        .min_h_0()
        .px(len(space::SPACE_1))
        .pt(len(space::SPACE_1))
        .child(cut_surface(edge, theme::color(color::SURFACE), 1., panel_cut(), corner))
        .overflow_hidden()
}

/// A setting's slab, in Settings and in an automation's detail: notched along its top, what it
/// holds `SPACE_4` from all four edges, as you see it (compact ones `SPACE_2` above and below). Its words
/// go in `slab_words`, so the distance is to their letters rather than their line boxes.
pub fn slab(compact: bool) -> gpui_kit::Div {
    let akyba_design::SettingRows::Slabs = look().setting_rows;
    let padding = len(if compact { space::SPACE_2 } else { space::SPACE_4 });
    div()
        .relative()
        .pt(padding + px(3.)) // off-scale: the slab's top edge sits 3px under its notch
        .pb(padding)
        .px(len(space::SPACE_4))
        .child(cut_surface(gpui_kit::transparent_black(), theme::tone(tone::FAINT), 0., 9., Cut::Row))
}

/// A slab's words (its title, and the line under it), trimmed to their letters: the title's
/// capitals sit 2px into its line, and the last line's baseline 4px above its box (descenders
/// hang into the padding, as they do on paper).
pub fn slab_words() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .mt(px(-2.)) // off-scale: the capitals' 2px inside their line
        .mb(px(-4.)) // off-scale: the 4px under the last line's baseline
}

/// A card with no strip: just content, edge to edge (a list, an empty state).
pub fn card() -> gpui_kit::Div {
    panel().p_0()
}

/// A card's content, under its strip: edge to edge, below one hairline.
pub fn well() -> gpui_kit::Div {
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .mt(len(space::SPACE_1))
        .mx(len(-space::SPACE_1))
        .border_t_1()
        .border_color(line::inside())
        .overflow_hidden()
}

/// A track: controls that belong together, on a faint relative fill, no border.
pub fn track() -> gpui_kit::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_0))
        .p(len(space::SPACE_1))
        .rounded(theme::corner(radius::RADIUS_MD))
        .bg(theme::tone(tone::TRACK))
}

/// The selected look of every tab and track item. Every item keeps its 1px edge, clear, so
/// selecting one never changes its size and nothing beside it moves; the selection itself is an
/// outline drawn by `selection`, under the item's children.
pub fn raised<E: gpui_kit::Styled>(item: E, pressed: bool) -> E {
    let Selection::Outline = look().selection;
    let _ = pressed;
    item.border_1().border_color(gpui_kit::transparent_black())
}

/// What floats over content (menus, popovers, a diagram's search and zoom): the raised surface the
/// usage card and dialogs stand on, a step up from the cards under it in both appearances, with a
/// control's edge, so it reads over whatever is beneath.
pub fn floating(element: gpui_kit::Div) -> gpui_kit::Div {
    let Corners::Cut = look().corners;
    // Square, its top right corner cut, with a stronger edge than a panel's since it floats.
    element.relative().child(cut_surface(line::control(), floating_surface(), 1., 10., Cut::TopRight))
}

/// The one surface everything that floats is drawn on.
pub fn floating_surface() -> gpui_kit::Hsla {
    theme::color(color::SURFACE_RAISED)
}

/// An item in a track: raised when pressed (see `raised`), else quiet until hovered.
pub fn track_item(id: impl Into<ElementId>, pressed: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .min_w(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .text_scale(text::LABEL)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .map(|item| raised(item, pressed))
        .when(pressed, |item| item.relative().child(selection()))
        .map(|item| {
            if pressed {
                item.text_color(theme::color(color::INK))
            } else {
                item.text_color(theme::color(color::INK_MUTED)).hover(|s| s.text_color(theme::color(color::INK)))
            }
        })
}

/// A row of a list that picks one (Settings' sections): a track item whose hover also fills, as
/// hovered rows do elsewhere, since brighter words alone read as disabled. One hover style: GPUI
/// allows one per element.
pub fn list_item(id: impl Into<ElementId>, selected: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let item = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .min_w(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .text_scale(text::LABEL)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .map(|item| raised(item, selected));
    if selected {
        item.relative().child(selection()).text_color(theme::color(color::INK))
    } else {
        item.text_color(theme::color(color::INK_MUTED))
            .hover(|style| style.bg(theme::tone(tone::HOVER)).text_color(theme::color(color::INK)))
    }
}

/// Words with a command in backticks ("Run `gh auth login` in Terminal"): the command in the code
/// font and in ink, the backticks gone, so it reads as something to type.
pub fn words_with_code(words: impl Into<SharedString>) -> gpui_kit::StyledText {
    let words: SharedString = words.into();
    if !words.contains('`') {
        return gpui_kit::StyledText::new(words);
    }
    let mut plain = String::new();
    let mut code = Vec::new();
    for (index, part) in words.split('`').enumerate() {
        let start = plain.len();
        plain.push_str(part);
        if index % 2 == 1 {
            code.push(start..plain.len());
        }
    }
    let ink = gpui_kit::HighlightStyle { color: Some(theme::color(color::INK)), ..Default::default() };
    gpui_kit::StyledText::new(plain)
        .with_highlights(code.iter().map(|range| (range.clone(), ink)))
        .with_font_family_overrides(code.into_iter().map(|range| (range, SharedString::from(akyba_design::font::MONO))))
}

/// One of several things that are each on or off (a schedule's days): a square as tall as a
/// control, so a row of them reads as one control. On is the selection's ink outline and fill with
/// ink words; off is the control's outline, bare, with muted words. Square, its corners uncut: at
/// this size a cut on each would read as noise.
pub fn toggle_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .border_1()
        .border_color(line::control())
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(FontWeight::MEDIUM)
        .map(|chip| {
            if on {
                // The selection's stroke and fill, as a dropdown's chosen row has, so on reads at a glance.
                chip.border_color(theme::color(color::INK))
                    .bg(theme::tone(tone::CONTROL))
                    .text_color(theme::color(color::INK))
            } else {
                chip.text_color(theme::color(color::INK_MUTED))
                    .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
            }
        })
        .child(label.into())
}

/// The selection, under a selected item's children: an outline in ink round a faint fill,
/// its top right corner cut, as a list marks the line you're on.
pub fn selection() -> impl IntoElement {
    cut_surface(theme::color(color::INK), theme::tone(tone::CONTROL), 1., control_cut(), Cut::TopRight)
}

/// A notice's outline, under its children: a 1px edge in `edge` round no fill, its top right corner
/// cut as a button's is, drawn as one stroke.
pub fn notice_outline(edge: gpui_kit::Hsla) -> impl IntoElement {
    cut_surface(edge, gpui_kit::transparent_black(), 1., control_cut(), Cut::TopRight)
}

/// The hover, under a clickable line's children: a quieter `selection`, shown only while
/// the pointer is over the hover group `group`.
pub fn hover_outline(group: &'static str) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .invisible()
        .group_hover(group, gpui_kit::Styled::visible)
        .child(cut_surface(line::control(), theme::tone(tone::FAINT), 1., control_cut(), Cut::TopRight))
}

/// A list line's hover fill where it sits `SPACE_1` inside a card's cut corner: the same fill,
/// its own top right corner cut as a corner button's is, so the gap along the diagonal matches the
/// gap along the top and the side. Shown only while the pointer is over the hover group `group`.
pub fn hover_fill_under_cut(group: &'static str) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .invisible()
        .group_hover(group, gpui_kit::Styled::visible)
        .child(cut_surface(gpui_kit::transparent_black(), theme::fill_hover(), 0., corner_button_cut(), Cut::TopRight))
}

/// A tab: one of a few views of the same place (Files and Changes, open files, repos): words over
/// a bar, the bar lit under the tab you're on.
pub fn tab(id: impl Into<ElementId>, selected: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Tabs::Underline = look().tabs;
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .min_w(len(CONTROL_HEIGHT))
        .text_scale(text::LABEL)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .text_color(theme::color(if selected { color::INK } else { color::INK_MUTED }))
        .when(!selected, |tab| tab.hover(|s| s.text_color(theme::color(color::INK))))
        .child(div().absolute().bottom_0().left_0().right_0().h(px(2.)).bg(if selected {
            theme::color(color::INK)
        } else {
            line::inside()
        }))
}

/// A row of tabs: bare, as each tab carries its own bar.
pub fn tab_row() -> gpui_kit::Div {
    let Tabs::Underline = look().tabs;
    div().flex().flex_none().items_center().gap(len(space::SPACE_0))
}

/// A small button that empties `field`: Akyba's own, so it is drawn in the theme's icons.
pub fn clear_button(field: &gpui_kit::Entity<gpui_kit::component::input::InputState>) -> impl IntoElement {
    let field = field.clone();
    icon_button("clear-field", "x", true)
        .size(px(akyba_design::size::CONTROL_SMALL))
        .tooltip(tip("Clear"))
        .on_click(move |_, window, cx| field.update(cx, |field, cx| field.set_value("", window, cx)))
}

/// A small word after a name ("Default", "paused"): the name's own size, on its baseline, in faint
/// ink, so it reads as part of that line. Put it in a row that aligns by baseline.
pub fn tag(words: impl Into<SharedString>) -> gpui_kit::Div {
    div().flex_none().font_weight(FontWeight::NORMAL).text_color(theme::color(color::INK_FAINT)).child(words.into())
}

/// A name with its tag after it, on one baseline.
pub fn name_with_tag(name: impl Into<SharedString>, tag_words: Option<SharedString>) -> gpui_kit::Div {
    div()
        .flex()
        .items_baseline()
        .gap(len(space::SPACE_2))
        .min_w_0()
        .child(div().min_w_0().truncate().child(name.into()))
        .children(tag_words.map(tag))
}

/// A dropdown: a field showing the chosen value and a chevron; a click opens its list
/// (`dropdown_list`) of the values to pick from.
pub fn dropdown(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    open: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    dropdown_with(id, None, value, open)
}

/// A dropdown whose value has a mark before it (an agent's).
pub fn dropdown_with(
    id: impl Into<ElementId>,
    mark: Option<AnyElement>,
    value: impl Into<SharedString>,
    open: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let value = div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .min_w_0()
        .children(mark)
        .child(div().min_w_0().truncate().child(value.into()));
    div()
        .id(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .w(px(look().control_column))
        .px(len(space::SPACE_3))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .text_color(theme::color(color::INK))
        // Cut as every control is, its edge in ink while its list is open; lit under the pointer.
        .group("dropdown-field")
        .child(cut_surface(
            if open { theme::color(color::INK) } else { line::control() },
            theme::fill_control(),
            1.,
            control_cut(),
            Cut::TopRight,
        ))
        .child(hover_outline("dropdown-field"))
        .child(value)
        .child(icon("chevron-down", icon::SM, theme::color(color::INK_MUTED)))
}

/// A dropdown's open list, hung under it and drawn over a dialog: `search` on top when it's given
/// (for a long list), then the values, scrolling past a few. A click outside closes it.
pub fn dropdown_list(
    id: &'static str,
    search: Option<AnyElement>,
    rows: Vec<AnyElement>,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    dropdown_list_sized(id, search, rows, px(look().control_column), dismiss)
}

/// A dropdown's open list as wide as its field, `width`.
pub fn dropdown_list_sized(
    id: &'static str,
    search: Option<AnyElement>,
    rows: Vec<AnyElement>,
    width: Pixels,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let list = floating(div())
        .id(id)
        .flex()
        .flex_col()
        .gap(len(space::SPACE_1))
        .w(width)
        .mt(len(space::SPACE_1))
        .p(len(space::SPACE_1))
        .occlude()
        .on_mouse_down_out(move |_, window, cx| dismiss(window, cx))
        .children(search)
        .child(
            div()
                .id((id, 1_usize))
                .flex()
                .flex_col()
                .max_h(px(akyba_design::size::ROW * 7.))
                .overflow_y_scroll()
                .children(rows),
        );
    div()
        .absolute()
        .top_full()
        .left_0()
        .child(
            gpui_kit::deferred(gpui_kit::anchored().snap_to_window_with_margin(px(8.)).child(list)).with_priority(10),
        )
        .into_any_element()
}

/// A value in a dropdown's list, the chosen one checked and outlined as the line you're on.
pub fn dropdown_row(
    id: impl Into<ElementId>,
    value: impl Into<SharedString>,
    chosen: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    dropdown_row_with(id, None, value, chosen)
}

/// A value in a dropdown's list with a mark before its words (an agent's).
pub fn dropdown_row_with(
    id: impl Into<ElementId>,
    mark: Option<AnyElement>,
    value: impl Into<SharedString>,
    chosen: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    track_item(id, chosen)
        .justify_start()
        .gap(len(space::SPACE_2))
        .px(len(space::SPACE_2))
        .font_weight(FontWeight::NORMAL)
        // Every value in ink: a quiet one would read as one that can't be picked.
        .text_color(theme::color(color::INK))
        // The check's column is there on every line, so the words line up whichever is chosen.
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .w(px(icon::SM))
                .children(chosen.then(|| icon("check", icon::SM, theme::color(color::INK)))),
        )
        .children(mark)
        .child(div().min_w_0().truncate().child(value.into()))
}

/// A value to choose in a `choice`: its words, and an agent's mark before them when it names one.
#[derive(Clone)]
pub struct Choice {
    pub label: SharedString,
    pub agent: Option<akyba_core::agents::Agent>,
}

impl Choice {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self { label: label.into(), agent: None }
    }

    pub fn agent(agent: akyba_core::agents::Agent) -> Self {
        Self { label: agent.name().into(), agent: Some(agent) }
    }
}

/// The open choice, and the one a click outside just closed with when.
type OpenChoice = (Option<SharedString>, Option<(SharedString, std::time::Instant)>);

thread_local! {
    /// Which choice's list is open (one at a time, as only one can be under the pointer), and the
    /// one a click outside just closed, with when: the click on its own field that closed it must
    /// not open it again.
    // `AKYBA_CHOICE_OPEN=<id>` opens that choice's list from the start, for a spike's picture.
    static OPEN_CHOICE: std::cell::RefCell<OpenChoice> =
        std::cell::RefCell::new((std::env::var("AKYBA_CHOICE_OPEN").ok().map(SharedString::from), None));
}

/// One value out of several: a dropdown that keeps its own open state, so a view only says what
/// the values are, which is chosen, and what picking one does. As wide as the settings' controls
/// unless `width` says otherwise. Every choice of one value in Akyba is one of these; only on and
/// off is a switch.
pub fn choice(
    id: impl Into<SharedString>,
    values: &[Choice],
    current: usize,
    width: Option<Pixels>,
    pick: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let Choices::Dropdown = look().choices;
    let id: SharedString = id.into();
    let open = OPEN_CHOICE.with(|open| open.borrow().0.as_ref() == Some(&id));
    let width = width.unwrap_or_else(|| px(look().control_column));
    let mark = |agent: Option<akyba_core::agents::Agent>, ink| {
        agent.map(|agent| agent_mark(agent, icon::SM, theme::color(ink)).into_any_element())
    };
    let shown = values.get(current).cloned().unwrap_or_else(|| Choice::new(""));
    let toggled = id.clone();
    let field = dropdown_with(ElementId::Name(id.clone()), mark(shown.agent, color::INK), shown.label, open)
        .w(width)
        .on_click(move |_, window, _| {
            OPEN_CHOICE.with(|open| {
                let mut open = open.borrow_mut();
                let just_closed =
                    open.1.as_ref().is_some_and(|(closed, at)| *closed == toggled && at.elapsed().as_millis() < 400);
                open.0 = (open.0.as_ref() != Some(&toggled) && !just_closed).then(|| toggled.clone());
                open.1 = None;
            });
            window.refresh();
        });
    if !open {
        return field.into_any_element();
    }
    let pick = std::rc::Rc::new(pick);
    let rows = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let pick = pick.clone();
            dropdown_row_with(
                ElementId::NamedInteger(id.clone(), index as u64),
                mark(value.agent, color::INK),
                value.label.clone(),
                index == current,
            )
            .on_click(move |_, window, cx| {
                OPEN_CHOICE.with(|open| open.borrow_mut().0 = None);
                pick(index, window, cx);
                window.refresh();
            })
            .into_any_element()
        })
        .collect();
    let closed = id.clone();
    field
        .child(dropdown_list_sized("choice-list", None, rows, width, move |window, _| {
            OPEN_CHOICE.with(|open| {
                let mut open = open.borrow_mut();
                if open.0.as_ref() == Some(&closed) {
                    open.0 = None;
                    open.1 = Some((closed.clone(), std::time::Instant::now()));
                }
            });
            window.refresh();
        }))
        .into_any_element()
}

/// A text field as tall as every control, so it lines up with the button beside it.
pub fn input(state: &gpui_kit::Entity<gpui_kit::component::input::InputState>) -> gpui_kit::component::input::Input {
    // The style's height: `Input::h` sets only a multi-line field's.
    gpui_kit::Styled::h(gpui_kit::component::input::Input::new(state), len(CONTROL_HEIGHT))
}

/// An on/off switch: the word, then a cut box with a block that sits right and lit when on, left
/// and dim when off.
pub fn switch(id: &'static str, on: bool, toggle: impl Fn(&bool, &mut Window, &mut App) + 'static) -> AnyElement {
    let Switch::Box = look().switch;
    let block = div()
        .absolute()
        .top(px(3.))
        .bottom(px(3.))
        .w(px(22.))
        .map(|block| if on { block.right(px(3.)) } else { block.left(px(3.)) })
        .child(cut_surface(
            gpui_kit::transparent_black(),
            if on { theme::color(color::INK) } else { theme::tone(tone::STRONG) },
            0.,
            5.,
            Cut::TopRight,
        ));
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_end()
        .gap(len(space::SPACE_3))
        // As wide as a dropdown, the switch at its right end, so every setting's words wrap at the
        // same place.
        .w(px(look().control_column))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::color(if on { color::INK } else { color::INK_MUTED }))
        .child(if on { "On" } else { "Off" })
        .child(
            div()
                .relative()
                .w(px(52.))
                .h(px(22.))
                .child(cut_surface(line::control(), theme::color(color::SURFACE), 1., 6., Cut::TopRight))
                .child(block),
        )
        .on_click(move |_, window, cx| toggle(&!on, window, cx))
        .into_any_element()
}

/// A thin divider between groups in a track.
pub fn track_separator() -> impl IntoElement {
    div().flex_none().w(px(1.)).h(px(16.)).mx(len(space::SPACE_1)).bg(theme::tone(tone::RULE))
}

/// A quiet button holding a mark that isn't one of the icons (an agent's mark, a state square), the
/// size of an icon button and lit the same under the pointer.
pub fn mark_button(id: impl Into<ElementId>, mark: impl IntoElement) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .hover(|s| s.bg(theme::fill_hover()))
        .child(mark)
}

/// A square icon button, as tall as every control. Quiet ones have no fill until hovered.
pub fn icon_button(id: impl Into<ElementId>, name: &str, quiet: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .map(|button| {
            if quiet {
                button.hover(|s| s.bg(theme::fill_hover()))
            } else {
                button.bg(theme::fill_control()).hover(|s| s.bg(theme::fill_pressed()))
            }
        })
        .child(icon(name, icon::MD, theme::color(if quiet { color::INK_MUTED } else { color::INK })))
}

/// The cut of a button inset `SPACE_1` into a panel's cut corner, so the gap along the diagonal is
/// as wide as along the top and the side: the panel's cut, less the inset on both edges, plus the
/// inset measured across the diagonal.
fn corner_button_cut() -> f32 {
    panel_cut() - (2. - std::f32::consts::SQRT_2) * space::SPACE_1
}

/// A quiet icon button in a panel's top right corner, the last of its strip. The panel's corner is
/// cut, so the button's fill (under the pointer, or `pressed` while its menu is
/// open) has its top right corner cut along the same diagonal instead of poking past it.
pub fn corner_button(id: impl Into<ElementId>, name: &str, pressed: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Corners::Cut = look().corners;
    let fill = if pressed { theme::fill_pressed() } else { theme::fill_hover() };
    div()
        .id(id)
        .relative()
        .group("corner-button")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .cursor_pointer()
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .when(!pressed, |under| under.invisible().group_hover("corner-button", gpui_kit::Styled::visible))
                .child(cut_surface(gpui_kit::transparent_black(), fill, 0., corner_button_cut(), Cut::TopRight)),
        )
        .child(icon(name, icon::MD, theme::color(color::INK_MUTED)))
}

/// A quiet button with an icon and words, no edge or fill until hovered: an action that sits
/// under a list (Add account) without competing with it.
pub fn quiet_button(
    id: impl Into<ElementId>,
    icon_name: &str,
    label: impl Into<gpui_kit::SharedString>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_3))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::color(color::INK_MUTED))
        .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
        .child(icon(icon_name, icon::SM, theme::color(color::INK_MUTED)))
        .child(label.into())
}

/// A text button with an optional shortcut: an outline with its corner cut, lit under the
/// pointer. `primary` is the one action a view is for, in blue.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    shortcut: Option<&'static str>,
    primary: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let label = label.into();
    let hint = if primary { primary_ink().opacity(0.7) } else { theme::color(color::INK_FAINT) };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_3))
        .h(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_4))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(FontWeight::MEDIUM)
        .map(|button| {
            if primary {
                primary_surface(button)
            } else {
                let Buttons::Outline = look().buttons;
                button
                    .relative()
                    .group("outline-button")
                    .text_color(theme::color(color::INK))
                    .child(cut_surface(line::control(), theme::tone(tone::WASH), 1., control_cut(), Cut::TopRight))
                    .child(hover_outline("outline-button"))
            }
        })
        // Its words cut short with … where a narrow place gives the button less room than they need.
        .child(div().min_w_0().truncate().child(label))
        .children(shortcut.map(|keys| div().flex_none().font_weight(FontWeight::NORMAL).text_color(hint).child(keys)))
}

/// The surface of the one primary action: a blue outline round a faint blue fill, its corner cut.
/// A split button lays its parts on one surface, so the outline runs round both.
pub fn primary_surface<E: gpui_kit::Styled + gpui_kit::ParentElement>(element: E) -> E {
    primary_surface_cut(element, Cut::TopRight)
}

/// `primary_surface` with its cut on `corner`: the top right for New agent, which sits in
/// the window's top right corner, above panels cut there too.
pub fn primary_surface_cut<E: gpui_kit::Styled + gpui_kit::ParentElement>(element: E, corner: Cut) -> E {
    let Buttons::Outline = look().buttons;
    element.relative().text_color(primary_ink()).child(cut_surface(
        theme::color(color::BLUE),
        theme::color(color::BLUE_VIVID).opacity(0.16),
        1.,
        control_cut(),
        corner,
    ))
}

/// The ink on the primary action: the blue of its outline.
pub fn primary_ink() -> gpui_kit::Hsla {
    theme::color(color::BLUE)
}

/// A button for an action that costs something (closing a pane, removing a phone): the same outline,
/// in red, its words red too, so it reads as the one to think twice about.
pub fn danger_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> gpui_kit::Stateful<gpui_kit::Div> {
    danger_button_with(id, None, label)
}

/// A danger button with its icon before its words, in red too (the trash, where something goes).
pub fn danger_button_with(
    id: impl Into<ElementId>,
    mark: Option<&str>,
    label: impl Into<SharedString>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Buttons::Outline = look().buttons;
    div()
        .id(id)
        .relative()
        .group("danger-button")
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_4))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme::color(color::RED))
        .child(cut_surface(
            theme::color(color::RED),
            theme::color(color::RED).opacity(0.08),
            1.,
            control_cut(),
            Cut::TopRight,
        ))
        .child(hover_outline("danger-button"))
        .children(mark.map(|mark| icon(mark, icon::SM, theme::color(color::RED))))
        .child(label.into())
}

/// Asks before something that can't be taken back, saying what it costs, as the iPhone's sheet
/// does: `title` the question ("Close ABC-123?"), `cost` what goes, then Cancel and `action` in
/// red. `confirmed` runs once the action is picked, or Return is pressed: having opened it, the
/// keyboard is already saying yes. Escape cancels.
pub fn confirm(
    title: impl Into<SharedString>,
    cost: impl Into<SharedString>,
    action: &'static str,
    confirmed: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    use gpui_kit::component::WindowExt as _;
    let (title, cost) = (title.into(), cost.into());
    let confirmed = std::rc::Rc::new(confirmed);
    window.open_dialog(cx, move |dialog, _, _| {
        let confirmed = confirmed.clone();
        let on_return = confirmed.clone();
        let content = div()
            .flex()
            .flex_col()
            .gap(len(space::SPACE_5))
            .child(div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(cost.clone()))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(len(space::SPACE_3))
                    .child(
                        button("confirm-cancel", "Cancel", None, false)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(danger_button("confirm-action", action).on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        confirmed(window, cx);
                    })),
            );
        self::dialog(dialog, title.clone(), akyba_design::size::DIALOG_SMALL, content).on_ok(move |_, window, cx| {
            on_return(window, cx);
            true
        })
    });
}

/// A headline in two weights, the point in semibold: "No terminals **yet**".
/// Akyba's mark, the app icon's two slabs, `height` tall in the ink colour. The second slab is
/// drawn at half strength in the file itself, so the mark keeps the icon's white and grey.
pub fn mark(height: f32) -> impl IntoElement {
    // The drawing is 500 by 496.
    svg()
        .path("brand/akyba.svg")
        .w(px(height * 500. / 496.))
        .h(px(height))
        .flex_none()
        .text_color(theme::color(color::INK))
}

pub fn headline(light: &str, bold: &str, size: f32) -> impl IntoElement {
    div()
        .flex()
        .gap(px(size * 0.25))
        .text_size(px(size))
        .line_height(px(size * 1.1))
        .text_color(theme::color(color::INK))
        .child(div().font_weight(FontWeight::LIGHT).child(light.to_owned()))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(bold.to_owned()))
}

/// A dialog's own surface: solid, a step up from the cards.
pub fn dialog_surface() -> gpui_kit::Hsla {
    theme::color(color::SURFACE_RAISED)
}

/// A dialog, `width` wide, titled `title`, holding `content`. Akyba draws the frame itself, since
/// gpui-kit's can only round: an edge with its top right corner cut, the title, and a close button
/// in that corner.
pub fn dialog(
    dialog: gpui_kit::component::dialog::Dialog,
    title: impl Into<SharedString>,
    width: f32,
    content: impl IntoElement,
) -> gpui_kit::component::dialog::Dialog {
    use gpui_kit::component::WindowExt as _;
    let dialog = dialog.entrance(gpui_kit::component::dialog::DialogEntrance::None).w(px(width));
    let Corners::Cut = look().corners;
    let frame = div()
        .relative()
        .flex()
        .flex_col()
        .gap(len(space::SPACE_3))
        .p(len(space::SPACE_5))
        .child(cut_surface(line::control(), dialog_surface(), 1., panel_cut(), Cut::TopRight))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_scale(text::SUBTITLE).font_weight(FontWeight::SEMIBOLD).child(title.into()))
                .child(
                    corner_button("dialog-close", "x", false)
                        .tooltip(tip("Close"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
        )
        .child(content);
    // gpui-kit's frame stays, bare: its padding, fill and edge give way to Akyba's.
    dialog
        .close_button(false)
        .p_0()
        .bg(gpui_kit::transparent_black())
        .border_color(gpui_kit::transparent_black())
        .child(frame)
}

/// The sidebar: the folder's header, the repo's groups, then the Files / Changes tabs and what the
/// one picked shows, and a section under them (the pull requests), each set off by a line, on a
/// card like the panes'.
pub fn sidebar(
    header: impl IntoElement,
    groups: impl IntoElement,
    switch: impl IntoElement,
    content: Option<AnyElement>,
    below: Option<AnyElement>,
) -> AnyElement {
    // A card like the panes, so the file names sit on a solid surface whatever the desktop is.
    panel()
        .gap(len(space::SPACE_1))
        .pb(len(space::SPACE_1))
        .child(header)
        .child(section_line())
        .child(groups)
        .child(section_line())
        .child(switch)
        .map(|card| match content {
            Some(content) => card.child(div().relative().flex_1().min_h_0().overflow_hidden().child(content)),
            // Folded, the files leave their room to what's under them.
            None => card.child(div().flex_1()),
        })
        // A section under the content (the pull requests), set off by the same line.
        .children(below.map(|below| {
            div().flex().flex_none().flex_col().gap(len(space::SPACE_1)).child(section_line()).child(below)
        }))
        .into_any_element()
}

/// The line between two of the sidebar's sections: from the card's inner edge to its inner edge,
/// past its padding but never over its 1px border.
pub fn section_line() -> gpui_kit::Div {
    div().flex_none().h(px(1.)).mx(len(-space::SPACE_1) + px(1.)).bg(line::inside())
}

/// The sidebar's header: the folder it shows, its branch below, and an action; `tip` (where it is
/// on disk, its ports) shows over the name. Its two lines are as tall as a control together, so the
/// folder's mark and the buttons sit as far from the card's top as from its sides.
pub fn sidebar_header(name: &str, detail: &str, tip: Option<String>, action: impl IntoElement) -> impl IntoElement {
    sidebar_header_tagged(name, None, detail, tip, action)
}

/// The sidebar's header with a faint tag after the name: where the repo lives, when it's another
/// Mac's (Machines).
pub fn sidebar_header_tagged(
    name: &str,
    tag_words: Option<&str>,
    detail: &str,
    tip: Option<String>,
    action: impl IntoElement,
) -> impl IntoElement {
    let name = match tag_words {
        Some(words) => name_with_tag(name.to_owned(), Some(SharedString::from(words.to_owned()))).into_any_element(),
        None => div().truncate().child(name.to_owned()).into_any_element(),
    };
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_3))
        // The folder's mark, not a button: nothing happens on a click, so nothing on hover either.
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(len(CONTROL_HEIGHT))
                .rounded(theme::corner(radius::RADIUS_SM))
                .bg(theme::fill_control())
                .child(icon("folder", icon::MD, theme::color(color::INK))),
        )
        .child(
            div()
                .id("sidebar-header-name")
                .flex_1()
                .min_w_0()
                .when_some(tip, |names, tip| {
                    names.tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                })
                .child(
                    div()
                        .text_scale(text::SUBTITLE)
                        .line_height(px(16.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme::color(color::INK))
                        .child(name),
                )
                .child(
                    div()
                        .text_scale(text::MICRO)
                        .line_height(px(12.))
                        .text_color(theme::color(color::INK_FAINT))
                        .truncate()
                        .child(detail.to_owned()),
                ),
        )
        .child(action)
}

/// A section's header in the sidebar, the same for each: a chevron that says whether it's open,
/// its name and its count, a control high. A click on it folds or opens the section.
pub fn section_header(
    id: impl Into<ElementId>,
    open: bool,
    title: &str,
    count: Option<usize>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .pl(len(space::SPACE_2))
        .cursor_pointer()
        .child(fold_chevron(open))
        // The title as the Files and Changes tabs write theirs; the count quieter.
        .child(
            div()
                .text_scale(text::LABEL)
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .text_color(theme::color(color::INK_MUTED))
                .child(title.to_owned()),
        )
        .children(count.map(|count| {
            div().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).child(count.to_string())
        }))
}

/// What went wrong, in words: ink words beside a red mark, as every signal is a mark and words
/// stay ink.
pub fn problem(words: impl Into<SharedString>) -> gpui_kit::Div {
    // In dark the words are red, as they always were; in light they're ink beside a red mark.
    let marks_only = theme::marks_only();
    div()
        .flex()
        .items_start()
        .gap(len(space::SPACE_2))
        .text_color(theme::word(color::RED))
        .when(marks_only, |row| {
            row.child(div().flex_none().pt(px(1.)).child(icon("circle-alert", icon::SM, theme::color(color::RED))))
        })
        .child(div().min_w_0().child(words.into()))
}

/// The chevron of a section that folds.
pub fn fold_chevron(open: bool) -> impl IntoElement {
    icon(if open { "chevron-down" } else { "chevron-right" }, icon::SM, theme::color(color::INK_FAINT))
}

/// The repo's groups under their header: a row each when open, scrolling past eight.
pub fn group_list(header: impl IntoElement, rows: Option<Vec<gpui_kit::Stateful<gpui_kit::Div>>>) -> impl IntoElement {
    div().flex().flex_col().gap(len(space::SPACE_0)).child(header).children(rows.map(|rows| {
        div()
            .id("groups")
            .flex()
            .flex_col()
            .gap(len(space::SPACE_0))
            .max_h(px(akyba_design::size::ROW * 8.))
            .overflow_y_scroll()
            .children(rows)
    }))
}

/// A group in the sidebar's list: its mark, its name, and on its right its agents' states and pane
/// count. Picked, it's pressed, as a tab is; the rest show the pointer.
pub fn group_row(id: impl Into<gpui_kit::ElementId>, selected: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(px(akyba_design::size::ROW))
        .px(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(gpui_kit::FontWeight::MEDIUM)
        .map(|row| {
            if selected {
                row.bg(theme::fill_pressed()).text_color(theme::color(color::INK))
            } else {
                row.text_color(theme::color(color::INK_MUTED)).hover(|s| s.bg(theme::fill_hover()))
            }
        })
}

/// The grid's edge lit in an agent's colour when that agent is scrolled out of sight on that
/// side: a line along the edge, fading into the grid, the way a pane's own ring would show.
pub fn edge_glow(id: &'static str, right: bool, color: gpui_kit::Hsla) -> gpui_kit::Stateful<gpui_kit::Div> {
    let faded = color.opacity(0.);
    let toward = if right { 90. } else { 270. };
    div()
        .id(id)
        .absolute()
        .top_0()
        .bottom_0()
        .when(right, gpui_kit::Styled::right_0)
        .when(!right, gpui_kit::Styled::left_0)
        .w(px(EDGE_GLOW_WIDTH))
        .cursor_pointer()
        .bg(gpui_kit::linear_gradient(
            toward,
            gpui_kit::linear_color_stop(faded, 0.),
            gpui_kit::linear_color_stop(color.opacity(0.16), 1.),
        ))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .when(right, gpui_kit::Styled::right_0)
                .when(!right, gpui_kit::Styled::left_0)
                .w(px(1.))
                .bg(color.opacity(0.7)),
        )
}

/// Wide enough to catch the eye and the pointer, narrow enough to leave the pane under it usable.
const EDGE_GLOW_WIDTH: f32 = 24.;

/// What the grid shows with no terminal open: a headline in two weights, one sentence and the
/// action, with Akyba's mark above them.
pub fn empty_grid(new_terminal: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> AnyElement {
    let EmptyAreas::Mark = look().empty_areas;
    card()
        .child(
            div().relative().flex_1().min_h_0().child(
                div().absolute().size_full().flex().items_center().justify_center().child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(len(space::SPACE_6))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(len(space::SPACE_3))
                                .child(div().pb(len(space::SPACE_4)).child(mark(text::DISPLAY.size)))
                                .child(headline("No terminals", "yet", text::DISPLAY.size))
                                .child(
                                    div()
                                        .text_scale(text::BODY)
                                        .text_color(theme::color(color::INK_MUTED))
                                        .child("Open a shell in the project folder, then start your agent in it."),
                                ),
                        )
                        .child(button("empty-new", "New terminal", Some("⌘T"), true).on_click(new_terminal)),
                ),
            ),
        )
        .into_any_element()
}

/// A quiet divider (nothing at rest, a blue pill under the pointer), and a double click on it
/// puts it back where it began
/// (`reset`), as dividers do in other Mac apps. The click lands on the whole band the divider can
/// be grabbed by, not only its line.
pub fn resettable_resize_handle(
    id: &'static str,
    reset: impl Fn(&mut Window, &mut App) + 'static,
) -> gpui_kit::base::ResizeHandleRenderer {
    // The band reaches this far past the line on each side (the library's handle padding).
    const BAND: f32 = 4.;
    let reset = std::rc::Rc::new(reset);
    std::rc::Rc::new(move |handle, _, _| {
        let reset = reset.clone();
        let across = |band: gpui_kit::Stateful<gpui_kit::Div>| match handle.axis() {
            gpui_kit::Axis::Horizontal => {
                band.h_full().w(px(1. + 2. * BAND)).ml(px(-BAND)).flex().justify_center() // off-scale: the library's band
            }
            gpui_kit::Axis::Vertical => {
                band.w_full().h(px(1. + 2. * BAND)).mt(px(-BAND)).flex().flex_col().justify_center() // off-scale: the library's band
            }
        };
        Some(
            across(div().id(id).flex_none())
                .child(quiet_handle(handle))
                // On the press, not the click: the library's band starts a drag on the same press,
                // and a click that might have been a drag never arrives.
                .on_mouse_down(gpui_kit::MouseButton::Left, move |event, window, cx| {
                    if event.click_count == 2 {
                        reset(window, cx);
                    }
                })
                .into_any_element(),
        )
    })
}

/// What a quiet divider paints: nothing at rest, a blue pill along its line under the pointer.
fn quiet_handle(handle: &gpui_kit::base::ResizeHandleContext) -> AnyElement {
    use gpui_kit::base::ResizeHandleState;
    // An empty element, not `None`: `None` brings back the library's own hairline.
    if handle.state() == ResizeHandleState::Idle {
        return div().into_any_element();
    }
    let pill = theme::color(color::BLUE).opacity(if handle.state() == ResizeHandleState::Hovered { 0.5 } else { 0.9 });
    // The handle's own area is a one-pixel line; the pill is centred along it and overhangs
    // across it.
    match handle.axis() {
        gpui_kit::Axis::Horizontal => div()
            .flex_none()
            .flex()
            .items_center()
            .w(px(1.))
            .h_full()
            .child(div().flex_none().ml(px(-1.)).w(px(3.)).h(px(36.)).map(crate::chrome::pill).bg(pill))
            .into_any_element(),
        gpui_kit::Axis::Vertical => div()
            .flex_none()
            .flex()
            .justify_center()
            .h(px(1.))
            .w_full()
            .child(div().flex_none().mt(px(-1.)).h(px(3.)).w(px(36.)).map(crate::chrome::pill).bg(pill))
            .into_any_element(),
    }
}

/// Says that macOS didn't show its folder picker (its file dialog service can fail to start,
/// right after the Mac wakes), so picking a folder doesn't just do nothing.
pub fn picker_failed(window: &mut Window, cx: &mut App) {
    let detail = "macOS didn't show its folder picker. Try again in a moment.";
    // Only an OK: what it answers changes nothing.
    drop(window.prompt(gpui_kit::PromptLevel::Warning, "Couldn't open a folder", Some(detail), &["OK"], cx));
}
