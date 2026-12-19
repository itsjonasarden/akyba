//! The window's chrome in the design system: content sits on opaque cards over the ground, a card
//! holds a strip of controls and, under a hairline, its content; controls that belong together sit
//! in a track. Strokes and fills are relative (`theme::overlay`).
//!
//! Each component reads the theme (`look()`) for the version of itself to draw. Where a theme option
//! has only the one version so far, the component names it with an irrefutable `let`
//! (`let Tabs::Underline = look().tabs;`): a theme that adds a version fails to build right there,
//! which is where its drawing goes.

use akyba_core::agents::state::AgentState;
use akyba_design::{
    Buttons, Choices, Corners, EmptyAreas, Icons, Look, Menus, Selection, Switch, Tabs, color, radius, space,
};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::{
    Action, AnyElement, AnyView, App, AppContext as _, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, svg,
};

use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;

/// A tooltip saying what a control does.
pub fn tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    tip_saying(text)
}

/// A tooltip in words made at run time.
pub fn tip_saying(words: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let words = words.into();
    move |window, cx| {
        if crate::shell::menu::is_open(window) {
            return no_tip(cx);
        }
        Tooltip::new(words.clone()).build(window, cx)
    }
}

/// Nothing to see: while a menu is open the button it's from says nothing over it.
fn no_tip(cx: &mut App) -> AnyView {
    cx.new(|_| gpui_kit::Empty).into()
}

/// A tooltip saying what a control does, with the shortcut that does the same (as the keymap
/// binds it, so it's never out of date).
pub fn tip_for<A: Action + Clone>(
    text: &'static str,
    action: A,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    tip_saying_for(text, action)
}

/// `tip_for` in words made at run time (what the automations did, on their button).
pub fn tip_saying_for<A: Action + Clone>(
    words: impl Into<SharedString>,
    action: A,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let words = words.into();
    move |window, cx| {
        if crate::shell::menu::is_open(window) {
            return no_tip(cx);
        }
        Tooltip::new(words.clone()).action(&action, None).build(window, cx)
    }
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

/// A dot, a badge or a handle: square, as the theme draws every corner.
pub fn pill<E: gpui_kit::Styled>(element: E) -> E {
    let Corners::Square = look().corners;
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
                div().font_weight(theme::name_weight()).text_color(theme::color(color::INK)).child((*words).to_owned()),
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
/// ascent and descent, which the text system centres on the capitals for the interface face.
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

/// How far `letter`'s ink starts in from where it's set, at `size` and `weight`, and how far it
/// reaches under the baseline: to line large letters up with what's under them, and to leave a set
/// room under the last of some words.
pub fn letter_edges(letter: char, size: Pixels, weight: FontWeight, cx: &App) -> (Pixels, Pixels) {
    let text = cx.text_system();
    let font = text.resolve_font(&gpui_kit::Font { weight, ..gpui_kit::font(look().sans) });
    text.typographic_bounds(font, size, letter)
        .map_or((px(0.), px(0.)), |ink| (ink.origin.x, (-ink.origin.y).max(px(0.))))
}

/// How far the first letter of `words` stands in from where they're set, in `font` at `size`: what
/// lines two texts of different faces or sizes up by their letters.
pub fn letter_start(words: &str, size: f32, font: &gpui_kit::Font, cx: &App) -> Pixels {
    let text = cx.text_system();
    let Some(letter) = words.chars().next() else { return px(0.) };
    text.typographic_bounds(text.resolve_font(font), px(size), letter).map_or(px(0.), |ink| ink.origin.x)
}

/// The widest digit's width in the theme's face at `style`'s size: a count's slot is this wide per
/// digit, so counts line up from row to row whatever their digits, in a face whose 1 is narrower
/// than its 3 as much as in one whose digits are one width.
pub fn digit_width(style: akyba_design::TextStyle, cx: &App) -> Pixels {
    digit_width_at(style, theme::text_weight(), cx)
}

/// How wide `words` are in the theme's face at `style`'s size and `weight`.
pub fn text_width(words: &str, style: akyba_design::TextStyle, weight: FontWeight, cx: &App) -> Pixels {
    let run = gpui_kit::TextRun {
        len: words.len(),
        font: gpui_kit::Font { weight, ..gpui_kit::font(look().sans) },
        color: gpui_kit::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    gpui_kit::WindowTextSystem::new(cx.text_system().clone()).layout_line(words, px(style.size), &[run], None).width
}

/// `digit_width` at a `weight` of its own.
pub fn digit_width_at(style: akyba_design::TextStyle, weight: FontWeight, cx: &App) -> Pixels {
    let text = cx.text_system();
    let font = text.resolve_font(&gpui_kit::Font { weight, ..gpui_kit::font(look().sans) });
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

/// What became of an automation's run, as a small square filled in its state's colour: on the
/// title bar's Automations button and beside a run's time. Filled whatever the state, since an
/// outlined square that small reads as a checkbox; none for a run with nothing to tell (idle).
pub fn run_mark(state: AgentState) -> Option<gpui_kit::Div> {
    let news = !matches!(state, AgentState::Idle | AgentState::Shell);
    news.then(|| pill(div().flex_none().size(px(akyba_design::size::DOT))).bg(state_color(state)))
}

/// A surface, laid under an element's children: `fill` inside a `width` edge of `edge` (no edge
/// at 0), square as the theme draws every corner. A layer of its own rather than the element's
/// border, so the edge sits inside the element's padding and takes no room from what it holds.
pub fn surface(edge: gpui_kit::Hsla, fill: gpui_kit::Hsla, width: f32) -> gpui_kit::Div {
    let Corners::Square = look().corners;
    let layer = div().absolute().top_0().left_0().size_full().bg(fill);
    if width >= 2. {
        layer.border_2().border_color(edge)
    } else if width > 0. {
        layer.border_1().border_color(edge)
    } else {
        layer
    }
}

/// A card: an opaque content surface (a terminal pane, the editor, the status bar) on the ground,
/// square, with a relative edge.
pub fn panel() -> gpui_kit::Div {
    lit_panel(None)
}

/// A panel with a status ring (`glow`): working, your turn, or needs you. The panel's own edge
/// takes the ring's colour.
pub fn lit_panel(glow: Option<akyba_design::Shadows>) -> gpui_kit::Div {
    ringed_panel(glow.and_then(glow_color))
}

/// The colour of a status ring: its first layer's.
pub fn glow_color(glow: akyba_design::Shadows) -> Option<gpui_kit::Hsla> {
    glow.get().first().map(|layer| theme::layers(&[*layer])[0].color)
}

/// The ring of the pane with the keyboard: ink at the focus tone, white in dark and black in light,
/// softer than full ink. Blue means an agent works and nothing else, so where you type is neutral.
/// This is the one place that decides it; text fields keep their own focus look.
pub fn keyboard_ring() -> gpui_kit::Hsla {
    theme::tone(akyba_design::tone::FOCUS)
}

/// A panel whose edge is `ring`, or a card's own edge without one.
pub fn ringed_panel(ring: Option<gpui_kit::Hsla>) -> gpui_kit::Div {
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
        .child(surface(edge, theme::color(color::SURFACE), 1.))
        .overflow_hidden()
}

/// A setting's slab, in Settings and in an automation's detail: a faint square, what it holds
/// `SPACE_4` from all four edges, as you see it (compact ones `SPACE_2` above and below). Its words
/// go in `slab_words`, so the distance is to their letters rather than their line boxes.
pub fn slab(compact: bool) -> gpui_kit::Div {
    let akyba_design::SettingRows::Slabs = look().setting_rows;
    let padding = len(if compact { space::SPACE_2 } else { space::SPACE_4 });
    div().relative().py(padding).px(len(space::SPACE_4)).child(surface(
        gpui_kit::transparent_black(),
        theme::tone(tone::FAINT),
        0.,
    ))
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
    // A stronger edge than a panel's, since it floats. It's drawn out of its view's tree (over
    // everything), so it sets the text weight its view would have given it.
    element.relative().font_weight(theme::text_weight()).child(surface(line::control(), floating_surface(), 1.))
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
        .font_weight(theme::weight(text::LABEL))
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

/// A track item that does something: its icon and, when `words`, its name, side by side. Muted
/// until hovered, ink while `pressed` (on, outlined as every selection is), dimmed and still while
/// it can't be used (`enabled` false): no hover, no pointer. The phone's `TrackItemStyle` draws the same.
pub fn track_button(
    id: &'static str,
    name: &'static str,
    words: Option<&'static str>,
    pressed: bool,
    enabled: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Icons::Sharp = look().icons;
    let ink = theme::color(color::INK);
    let rest = theme::color(if pressed { color::INK } else { color::INK_MUTED });
    let swapped = look().icon_swaps.iter().find(|(from, _)| *from == name).map_or(name, |(_, to)| *to);
    // The icon follows the words' colour under the pointer: both are the button's.
    let glyph = svg()
        .path(SharedString::from(format!("icons-sharp/{swapped}.svg")))
        .size(px(icon::SM))
        .flex_none()
        .text_color(rest)
        .when(enabled && !pressed, |glyph| glyph.group_hover(id, |s| s.text_color(ink)));
    let item = div()
        .id(id)
        .group(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .min_w(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .text_color(rest)
        .map(|item| raised(item, pressed))
        .when(pressed, |item| item.relative().child(selection()))
        .when(enabled, gpui_kit::Styled::cursor_pointer)
        // Dimmed as the phone's buttons are while they can't be used. off-scale: no tone for it
        .when(!enabled, |item| item.opacity(0.4))
        .when(enabled && !pressed, |item| item.hover(|s| s.text_color(ink)))
        .child(glyph);
    match words {
        Some(words) => item.child(words),
        None => item,
    }
}

/// How wide a `track_button` with `words` is drawn.
pub fn track_button_width(words: &'static str, cx: &App) -> Pixels {
    px(icon::SM + space::SPACE_2 * 3.) + text_width(words, text::LABEL, theme::weight(text::LABEL), cx)
}

/// A row of a list that picks one (Settings' sections, the automations): drawn as the file tree's
/// rows and every menu line are, a fill running the list's width, the stronger one on the row
/// picked and a fainter one under the pointer, never an outline. Its words brighten under the
/// pointer too, since brighter words alone would read as disabled. One hover style: GPUI allows
/// one per element.
pub fn list_item(id: impl Into<ElementId>, selected: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Menus::Fill = look().menus;
    let item = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(len(CONTROL_HEIGHT))
        .min_w(len(CONTROL_HEIGHT))
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .cursor_pointer();
    if selected {
        item.bg(theme::fill_pressed()).text_color(theme::color(color::INK))
    } else {
        item.text_color(theme::color(color::INK_MUTED))
            .hover(|style| style.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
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

/// One of several things that are each on or off, side by side in a `chip_row` (a schedule's
/// days): a square as tall as a control, its words centred, so every one is as wide as the next.
/// Drawn as a group row is: no stroke, a fill under the pointer, the stronger picked fill while on;
/// off is plain words in the row's colour, not dimmed, as it can be picked. A choice of one value is
/// a dropdown instead (`choice`), and a single on or off a `switch`.
pub fn toggle_chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let chip = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .text_color(row_name(on));
    picked_fill(chip, on).child(label.into())
}

/// Toggle chips side by side, 2 apart, with no padding or ground of their own, so the first starts
/// where the words and fields above and below it do.
pub fn chip_row() -> gpui_kit::Div {
    div().flex().flex_none().items_center().gap(len(space::SPACE_0))
}

/// The selection, under a selected item's children: an outline in ink round a faint fill, as a
/// list marks the line you're on.
pub fn selection() -> impl IntoElement {
    surface(theme::color(color::INK), theme::tone(tone::CONTROL), 1.)
}

/// A notice's outline, under its children: a 1px edge in `edge` round no fill, as a button's is.
pub fn notice_outline(edge: gpui_kit::Hsla) -> impl IntoElement {
    surface(edge, gpui_kit::transparent_black(), 1.)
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
        .child(surface(line::control(), theme::tone(tone::FAINT), 1.))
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
        .font_weight(theme::weight(text::LABEL))
        .cursor_pointer()
        .text_color(theme::color(if selected { color::INK } else { color::INK_MUTED }))
        .when(!selected, |tab| tab.hover(|s| s.text_color(theme::color(color::INK))))
        .child(div().absolute().bottom_0().left_0().right_0().h(px(2.)).bg(if selected {
            theme::color(color::INK)
        } else {
            line::inside()
        }))
}

/// The ✕ a tab closes by, a small filled square.
pub fn close_square(id: impl Into<ElementId>) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(akyba_design::size::CONTROL_SMALL))
        .rounded(theme::corner(radius::RADIUS_XS))
        .bg(theme::fill_control())
        .hover(|s| s.bg(theme::fill_pressed()))
        .child(icon("x", icon::XS, theme::color(color::INK_MUTED)))
}

/// `close` over the end of a title-bar tab while the pointer is on the hover group `group`: on the
/// line of the tab's name, its right edge where the tab's bar ends, the bar under it whole.
pub fn tab_close(group: SharedString, close: impl IntoElement) -> gpui_kit::Div {
    // The tab's bar is 2px.
    over_end(group, akyba_design::size::CONTROL_SMALL, theme::color(color::GROUND), 2.).child(close)
}

/// The end of a group's row while the pointer is on it, for its ⋯, over its marks.
pub fn group_row_end(group: SharedString, selected: bool, (above, below): (Pixels, Pixels)) -> gpui_kit::Div {
    let fill = if selected { theme::fill_pressed() } else { theme::fill_hover() };
    let ground = theme::color(color::SURFACE).blend(fill);
    // Padded as its row is (`group_row`), so its buttons sit in the middle of the row's words.
    over_end(group, CONTROL_HEIGHT, ground, 0.).pr(card_row_inset(space::SPACE_1)).pt(above).pb(below)
}

/// A place for buttons over the end of a tab or row, `width` wide, there only while the pointer is
/// on the hover group `group`, so they take no room otherwise. The name under them fades into
/// `ground` before they start, rather than being cut mid-letter. `foot` pixels at the bottom stay
/// uncovered.
fn over_end(group: SharedString, width: f32, ground: gpui_kit::Hsla, foot: f32) -> gpui_kit::Div {
    let covers = || div().absolute().top_0().bottom(px(foot));
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right_0()
        .w(len(width + space::SPACE_5))
        .flex()
        .items_center()
        .justify_end()
        .invisible()
        .group_hover(group, gpui_kit::Styled::visible)
        .child(covers().left_0().w(len(space::SPACE_5)).bg(gpui_kit::linear_gradient(
            90.,
            gpui_kit::linear_color_stop(ground.opacity(0.), 0.),
            gpui_kit::linear_color_stop(ground, 1.),
        )))
        .child(covers().right_0().w(len(width)).bg(ground))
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
    div().flex_none().font_weight(theme::text_weight()).text_color(theme::color(color::INK_FAINT)).child(words.into())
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
        // Its edge in ink while its list is open; lit under the pointer.
        .group("dropdown-field")
        .child(surface(if open { theme::color(color::INK) } else { line::control() }, theme::fill_control(), 1.))
        .child(hover_outline("dropdown-field"))
        .child(value)
        .child(icon("chevron-down", icon::SM, theme::color(color::INK_MUTED)))
}

/// A dropdown's open list, hung under it and drawn over a dialog: `search` on top when it's given
/// (for a long list), then the values, scrolling past a few. It never leaves the dialog or window
/// it's in: it stands on the field when there's more room over it, and scrolls sooner when neither
/// side has room for it all. The field has to be `relative`, with this its child. A click outside
/// closes it.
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
    // Esc closes the list alone, not the dialog it's drawn over.
    let dismiss: crate::shell::menu::Close = std::rc::Rc::new(dismiss);
    let up = crate::shell::menu::opens_up(id);
    // Seven values, or fewer where the dialog or window has less room, past the search and the gap.
    let searched = if search.is_some() { len(CONTROL_HEIGHT + 2. * space::SPACE_1) } else { px(0.) };
    let tallest =
        (px(akyba_design::size::ROW * 7.) + px(2.)).min(crate::shell::menu::room(id) - searched - len(space::SPACE_1));
    // Its rows meet one under another and run to the edge's inner side (`menu_list`), so a row's
    // fill runs the list's full width, as a group row's does the sidebar's. The search keeps an inset.
    let list = floating(div())
        .id(id)
        .flex()
        .flex_col()
        .w(width)
        .occlude()
        .child(crate::shell::menu::mark_open(&dismiss))
        .on_mouse_down_out(move |_, window, cx| dismiss(window, cx))
        .children(search.map(|search| div().p(len(space::SPACE_1)).child(search)))
        .child(
            div()
                .id((id, 1_usize))
                .flex()
                .flex_col()
                .max_h(tallest)
                .overflow_y_scroll()
                .child(menu_list().children(rows)),
        )
        .child(crate::shell::menu::measure_hung(id));
    let (point, anchor) = if up {
        (div().absolute().bottom_full(), gpui_kit::Anchor::BottomLeft)
    } else {
        (div().absolute().top_full(), gpui_kit::Anchor::TopLeft)
    };
    // The gap from its field, on whichever side it hangs (a margin is lost on a list standing up).
    let list = div().map(|gap| if up { gap.pb(len(space::SPACE_1)) } else { gap.pt(len(space::SPACE_1)) }).child(list);
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(crate::shell::menu::measure_button(id))
        .child(
            point.left_0().child(
                gpui_kit::deferred(gpui_kit::anchored().anchor(anchor).snap_to_window_with_margin(px(8.)).child(list))
                    .with_priority(10),
            ),
        )
        .into_any_element()
}

/// How many rows a field's list shows before it scrolls.
const FIELD_LIST_ROWS: f32 = 8.;

/// The list under a search field as it's typed in: hung off the field's bottom edge (or standing on
/// its top one, with no room under it), as wide as the field, over whatever is there, so nothing on
/// the page moves for it. As tall as its rows, up to eight, then it scrolls (`scroll` keeps the
/// selected one in view). The field has to be `relative`, with this its child. A click outside
/// closes it.
pub fn field_list(
    id: &'static str,
    rows: Vec<AnyElement>,
    scroll: &gpui_kit::ScrollHandle,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let up = crate::shell::menu::opens_up(id);
    let dismiss: crate::shell::menu::Close = std::rc::Rc::new(dismiss);
    let list = floating(div())
        .id(id)
        .child(crate::shell::menu::mark_open(&dismiss))
        .w(crate::shell::menu::width_over(id))
        .occlude()
        .on_mouse_down_out(move |_, window, cx| dismiss(window, cx))
        .child(
            div()
                .id((id, 1_usize))
                .flex()
                .flex_col()
                .max_h(px(akyba_design::size::ROW * FIELD_LIST_ROWS) + px(2.))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .child(menu_list().children(rows)),
        )
        .child(crate::shell::menu::measure_hung(id));
    let (point, anchor) = if up {
        (div().absolute().bottom_full(), gpui_kit::Anchor::BottomLeft)
    } else {
        (div().absolute().top_full(), gpui_kit::Anchor::TopLeft)
    };
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(crate::shell::menu::measure_button(id))
        .child(
            point.left_0().child(
                gpui_kit::deferred(gpui_kit::anchored().anchor(anchor).snap_to_window_with_margin(px(8.)).child(list))
                    .with_priority(10),
            ),
        )
        .into_any_element()
}

/// A value in a dropdown's list, the chosen one checked and filled as a picked group is.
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
    // Its mark and its words a step closer than a menu's icon and words, starting where a menu's
    // words do: no column kept for the check, which stands at the row's right end instead.
    menu_row(id, chosen)
        .relative()
        .gap(len(space::SPACE_2))
        // Room for the check on every row, so a long value is cut at the same place on each.
        .pr(len(MENU_INSET) - px(1.) + px(icon::SM) + len(space::SPACE_2))
        // A row's name, never quieter: that would read as one that can't be picked.
        .text_color(row_name(chosen))
        .children(mark)
        .child(div().min_w_0().truncate().child(value.into()))
        // Over the row's right padding, so whatever a caller adds after the words stays before it.
        .children(chosen.then(|| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right(len(MENU_INSET) - px(1.))
                .flex()
                .items_center()
                .child(menu_check())
        }))
}

/// The check on the picked line of a pick-one list or menu, at the line's right end.
pub fn menu_check() -> impl IntoElement {
    icon("check", icon::SM, theme::color(color::INK))
}

/// A value to choose in a `choice`: its words, and an agent's mark before them when it names one.
#[derive(Clone)]
pub struct Choice {
    pub label: SharedString,
    pub agent: Option<akyba_core::agents::Agent>,
    /// The section it's listed under in a long list (a model's family): a label over the first
    /// value of each.
    pub section: Option<SharedString>,
}

impl Choice {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self { label: label.into(), agent: None, section: None }
    }

    pub fn agent(agent: akyba_core::agents::Agent) -> Self {
        Self { label: agent.name().into(), agent: Some(agent), section: None }
    }

    /// The same, listed under `section`.
    #[must_use]
    pub fn in_section(self, section: impl Into<SharedString>) -> Self {
        Self { section: Some(section.into()), ..self }
    }
}

/// A section's label in a choice's list: a menu's section title (`menu_label`) over its first
/// value, lined up with the values' words past the column their check sits in.
fn choice_section(words: SharedString) -> AnyElement {
    // The list's 1px is part of the inset, as a menu line's.
    menu_label(words).flex_none().pl(len(MENU_INSET + icon::SM + space::SPACE_2) - px(1.)).into_any_element()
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
        .flat_map(|(index, value)| {
            let pick = pick.clone();
            // A section's label over the first of its values.
            let starts = value
                .section
                .as_ref()
                .filter(|section| index == 0 || values[index - 1].section.as_ref() != Some(*section));
            let label = starts.cloned().map(choice_section);
            let row = dropdown_row_with(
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
            .into_any_element();
            label.into_iter().chain([row])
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

/// A search field: grey, as tall as every control, its words `SPACE_2` in from its edge and no
/// magnifier before them, so they line up with a panel's title above (the title sits `SPACE_2` in
/// from where the field starts).
pub fn search_field(state: &gpui_kit::Entity<gpui_kit::component::input::InputState>) -> gpui_kit::Div {
    let field = search_input(state);
    div()
        .flex()
        .items_center()
        .h(len(CONTROL_HEIGHT))
        .px(len(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .bg(theme::fill_control())
        .child(div().flex_1().min_w_0().child(field))
}

/// A list's search field in a panel or a sidebar section (Your issues, Pull requests): the search
/// field set in by the content's own inset, so its edges line up with the title, the headings and
/// the rows' words on the left and leave the same room on the right.
pub fn panel_search_field(state: &gpui_kit::Entity<gpui_kit::component::input::InputState>) -> gpui_kit::Div {
    search_field(state).mx(len(space::SPACE_2))
}

/// A search field's words, bare: no magnifier, no fill and no padding of their own, so they start
/// at the padding of whatever holds them, as every search field's do.
pub fn search_input(
    state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
) -> gpui_kit::component::input::Input {
    gpui_kit::Styled::px(gpui_kit::component::input::Input::new(state).appearance(false), px(0.))
}

/// A text field as tall as every control, so it lines up with the button beside it.
pub fn input(state: &gpui_kit::Entity<gpui_kit::component::input::InputState>) -> gpui_kit::component::input::Input {
    // The style's height: `Input::h` sets only a multi-line field's.
    gpui_kit::Styled::h(gpui_kit::component::input::Input::new(state), len(CONTROL_HEIGHT))
}

/// An on/off switch: the word, then a box two knobs wide whose square knob sits right and lit
/// when on, left and dim when off. Compact: the box is a knob and its inset tall, well inside a
/// control's height.
pub fn switch(id: &'static str, on: bool, toggle: impl Fn(&bool, &mut Window, &mut App) + 'static) -> AnyElement {
    let Switch::Box = look().switch;
    // The knob, and how far it sits in from the box's edge all round.
    let (knob, inset) = (space::SPACE_4, space::SPACE_0);
    let block = div()
        .absolute()
        .top(len(inset))
        .size(len(knob))
        .map(|block| if on { block.right(len(inset)) } else { block.left(len(inset)) })
        .child(surface(
            gpui_kit::transparent_black(),
            if on { theme::color(color::INK) } else { theme::tone(tone::STRONG) },
            0.,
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
        .font_weight(theme::weight(text::LABEL))
        .text_color(theme::color(if on { color::INK } else { color::INK_MUTED }))
        .child(if on { "On" } else { "Off" })
        .child(
            div()
                .relative()
                .flex_none()
                .w(len(2. * (knob + 2. * inset)))
                .h(len(knob + 2. * inset))
                .child(surface(line::control(), theme::color(color::SURFACE), 1.))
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

/// A quiet icon button in a panel's top right corner, the last of its strip: filled under the
/// pointer, or while `pressed` (its menu open).
pub fn corner_button(id: impl Into<ElementId>, name: &str, pressed: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(len(CONTROL_HEIGHT))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .map(
            |button| {
                if pressed { button.bg(theme::fill_pressed()) } else { button.hover(|s| s.bg(theme::fill_hover())) }
            },
        )
        .child(icon(name, icon::MD, theme::color(color::INK_MUTED)))
}

/// A quiet button, its words alone, no edge or fill until hovered: an action that sits under a list
/// (Add account) without competing with it.
pub fn quiet_button(
    id: impl Into<ElementId>,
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
        .font_weight(theme::weight(text::LABEL))
        .text_color(theme::color(color::INK_MUTED))
        .hover(|s| s.bg(theme::fill_hover()).text_color(theme::color(color::INK)))
        .child(label.into())
}

/// A text button, its words alone: an outline, lit under the pointer. `primary` is the one action
/// a view is for, in blue. A shortcut that does the same goes in its tooltip (`tip_for`).
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    primary: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let label = label.into();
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
        .font_weight(theme::weight(text::LABEL))
        .map(|button| {
            if primary {
                primary_surface(button)
            } else {
                let Buttons::Outline = look().buttons;
                button
                    .relative()
                    .group("outline-button")
                    .text_color(theme::color(color::INK))
                    .child(surface(line::control(), theme::tone(tone::WASH), 1.))
                    .child(hover_outline("outline-button"))
            }
        })
        // Its words cut short with … where a narrow place gives the button less room than they need.
        .child(div().min_w_0().truncate().child(label))
}

/// The one large button of setup's first screen: the primary action, 44px tall, beside a headline.
pub fn large_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> gpui_kit::Stateful<gpui_kit::Div> {
    primary_surface(
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(akyba_design::size::CONTROL_LARGE))
            .min_w(px(akyba_design::size::CONTROL_LARGE_WIDTH))
            .px(len(space::SPACE_6))
            .rounded(theme::corner(radius::RADIUS_SM))
            .cursor_pointer()
            .text_scale(text::ACTION)
            .font_weight(theme::weight(text::ACTION)),
    )
    .child(label.into())
}

/// The surface of the one primary action: a blue outline round a faint blue fill. A split
/// button lays its parts on one surface, so the outline runs round both.
pub fn primary_surface<E: gpui_kit::Styled + gpui_kit::ParentElement>(element: E) -> E {
    let Buttons::Outline = look().buttons;
    element.relative().text_color(primary_ink()).child(surface(
        theme::color(color::BLUE),
        theme::color(color::BLUE_VIVID).opacity(0.16),
        1.,
    ))
}

/// The ink on the primary action: the blue of its outline.
pub fn primary_ink() -> gpui_kit::Hsla {
    theme::color(color::BLUE)
}

/// How wide the action at the end of a list's row is (Connect, Use, Check again, Remove), so the
/// actions down one list line up whatever their words: room for the longest of them.
pub const ROW_ACTION_WIDTH: f32 = 96.; // off-scale: "Check again" and its padding

/// A button as the action at the end of a list's row: `ROW_ACTION_WIDTH` wide at least, its words
/// centred, so it lines up with the others down the list.
pub fn row_action(button: gpui_kit::Stateful<gpui_kit::Div>) -> gpui_kit::Stateful<gpui_kit::Div> {
    button.min_w(px(ROW_ACTION_WIDTH)).justify_center()
}

/// A row's closing action: a `button` with no shortcut, as wide as `row_action` makes it.
pub fn row_button(
    id: impl Into<ElementId>,
    label: impl Into<gpui_kit::SharedString>,
    primary: bool,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    row_action(button(id, label, primary))
}

/// Buttons that belong together (Back and Continue, Cancel and Remove), side by side, each as wide
/// as the widest of them, its words centred: a grid of equal columns sized to the longest words.
pub fn button_group(gap: f32, buttons: impl IntoIterator<Item = gpui_kit::Stateful<gpui_kit::Div>>) -> gpui_kit::Div {
    let buttons: Vec<_> = buttons.into_iter().map(gpui_kit::Styled::justify_center).collect();
    let columns = u16::try_from(buttons.len()).unwrap_or(u16::MAX);
    div().grid().grid_cols_min_content(columns).gap(len(gap)).children(buttons)
}

/// The foot of a step in a run of them (setup, the tour): `back` at the left edge, the way past it
/// all (`skip`, quiet words) and then the way on at the right, back and on one width. The first step
/// has no back, the last no skip.
pub fn step_footer(
    back: Option<gpui_kit::Stateful<gpui_kit::Div>>,
    skip: Option<gpui_kit::Stateful<gpui_kit::Div>>,
    forward: gpui_kit::Stateful<gpui_kit::Div>,
) -> gpui_kit::Div {
    div()
        .flex()
        .items_center()
        .gap(len(space::SPACE_2))
        .children(back.map(row_action))
        .child(div().flex_1())
        .children(skip)
        .child(row_action(forward))
}

/// What a card or dialog holds last above its buttons: words, whose line box has room of its own
/// under the letters, or something with an edge (a field, a row).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Above {
    Words,
    Edge,
}

/// `content` with its buttons under it, 24px of clear space between the two, so the buttons read as
/// a group of their own. Every card and dialog with buttons at its foot is laid out by this.
pub fn over_buttons(content: impl IntoElement, above: Above, buttons: impl IntoElement) -> gpui_kit::Div {
    // off-scale: what a line of BODY holds under its descenders, taken off so 24px is what you see.
    let under_letters = if above == Above::Words { 5. } else { 0. };
    div().flex().flex_col().child(content).child(div().pt(len(space::SPACE_6 - under_letters)).child(buttons))
}

/// Where a run of steps is, for the end of its title's line: "2 of 4", small and faint.
pub fn step_count(number: usize, of: usize) -> gpui_kit::Div {
    div()
        .flex_none()
        .text_scale(text::META)
        .text_color(theme::color(color::INK_FAINT))
        .child(format!("{number} of {of}"))
}

/// A button for an action that costs something (closing a pane, removing a phone): the same outline,
/// in red, its words red too, so it reads as the one to think twice about. Words alone, as every
/// button's are.
pub fn danger_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> gpui_kit::Stateful<gpui_kit::Div> {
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
        .font_weight(theme::weight(text::LABEL))
        .text_color(theme::color(color::RED))
        .child(surface(theme::color(color::RED), theme::color(color::RED).opacity(0.08), 1.))
        .child(hover_outline("danger-button"))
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
        let content = over_buttons(
            div().text_scale(text::BODY).text_color(theme::color(color::INK_MUTED)).child(cost.clone()),
            Above::Words,
            div().flex().justify_end().child(button_group(
                space::SPACE_3,
                [
                    button("confirm-cancel", "Cancel", false).on_click(|_, window, cx| window.close_dialog(cx)),
                    danger_button("confirm-action", action).on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        confirmed(window, cx);
                    }),
                ],
            )),
        );
        question(dialog, title.clone(), akyba_design::size::DIALOG_SMALL, content).on_ok(move |_, window, cx| {
            on_return(window, cx);
            true
        })
    });
}

/// Opens a dialog with the keyboard in `field`, so what's typed next lands there. A dialog takes the
/// focus as it opens, after whoever asked for it is done: a field focused before that has lost it
/// by the time the dialog shows. Every dialog that starts with a field opens through this.
pub fn open_dialog_at<T: gpui_kit::Focusable>(
    field: &gpui_kit::Entity<T>,
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(gpui_kit::component::dialog::Dialog, &mut Window, &mut App) -> gpui_kit::component::dialog::Dialog
    + 'static,
) {
    use gpui_kit::component::WindowExt as _;
    window.open_dialog(cx, build);
    let field = field.read(cx).focus_handle(cx);
    window.defer(cx, move |window, cx| window.focus(&field, cx));
}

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

/// Akyba's mark behind a whole window, very faint, as `akyba_core::onboarding::mark_behind` places
/// it: the short slab at half the tall one's strength, as in the logo. Drawn as shapes, so a window
/// being resized doesn't keep a picture of each size.
pub fn mark_behind() -> impl IntoElement {
    // The slabs' corners in the drawing, 500 by 496.
    const SLABS: [([(f32, f32); 4], akyba_design::Tone); 2] = [
        ([(0., 496.), (190., 0.), (310., 0.), (120., 496.)], tone::BEHIND),
        ([(265., 196.), (385., 196.), (500., 496.), (380., 496.)], tone::BEHIND_FAINT),
    ];
    gpui_kit::canvas(
        |_, _, _| (),
        |window_bounds, (), window, _| {
            let (left, top, tall) = akyba_core::onboarding::mark_behind(
                f32::from(window_bounds.size.width),
                f32::from(window_bounds.size.height),
                500. / 496.,
            );
            let place = |(x, y): (f32, f32)| {
                window_bounds.origin + gpui_kit::point(px(left + x * tall / 496.), px(top + y * tall / 496.))
            };
            for ([first, rest @ ..], strength) in SLABS {
                let mut fill = gpui_kit::PathBuilder::fill();
                fill.move_to(place(first));
                for corner in rest {
                    fill.line_to(place(corner));
                }
                fill.close();
                if let Ok(path) = fill.build() {
                    window.paint_path(path, theme::tone(strength));
                }
            }
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// A headline in two weights, the point in medium: "No terminals **yet**".
pub fn headline(light: &str, bold: &str, size: f32) -> impl IntoElement {
    div()
        .flex()
        .gap(px(size * 0.25))
        .text_size(px(size))
        .line_height(px(size * 1.1))
        .text_color(theme::color(color::INK))
        .child(div().font_weight(FontWeight::LIGHT).child(light.to_owned()))
        .child(div().font_weight(theme::name_weight()).child(bold.to_owned()))
}

/// A dialog's own surface: solid, a step up from the cards.
pub fn dialog_surface() -> gpui_kit::Hsla {
    theme::color(color::SURFACE_RAISED)
}

/// A dialog, `width` wide, titled `title`, holding `content`. Akyba draws the frame itself, since
/// gpui-kit's is its own: a square edge, the title, and a close button in the top right corner.
pub fn dialog(
    dialog: gpui_kit::component::dialog::Dialog,
    title: impl Into<SharedString>,
    width: f32,
    content: impl IntoElement,
) -> gpui_kit::component::dialog::Dialog {
    use gpui_kit::component::WindowExt as _;
    // Its right edge on the content's: past the button's own room and the icon's. Up a little, since
    // a line of the title holds more room above its capitals than under them.
    let past = (CONTROL_HEIGHT - icon::MD) / 2. + icon::MD * 5. / 24.;
    let close = corner_button("dialog-close", "x", false)
        .relative()
        .top(px(-1.)) // off-scale: onto the middle of the title's capitals
        .mr(px(-past))
        .tooltip(tip("Close"))
        .on_click(|_, window, cx| window.close_dialog(cx));
    dialog_frame(dialog, title, width, Some(close), content)
}

/// How tall a dialog's content is: as `wanted`, or what a small window has room for, so it scrolls
/// inside the dialog and the title and its ✕ stay.
pub fn dialog_room(window: &Window, wanted: Pixels) -> Pixels {
    // The dialog's distance from the window's top and foot, and its title.
    let around = window.viewport_size().height * 0.1 + px(96.);
    wanted.min(window.viewport_size().height - around).max(px(160.))
}

/// A dialog that asks something, its answers at its foot: no close button, since one of them (and
/// Escape) already says no.
pub fn question(
    dialog: gpui_kit::component::dialog::Dialog,
    title: impl Into<SharedString>,
    width: f32,
    content: impl IntoElement,
) -> gpui_kit::component::dialog::Dialog {
    dialog_frame(dialog, title, width, None, content)
}

fn dialog_frame(
    dialog: gpui_kit::component::dialog::Dialog,
    title: impl Into<SharedString>,
    width: f32,
    close: Option<gpui_kit::Stateful<gpui_kit::Div>>,
    content: impl IntoElement,
) -> gpui_kit::component::dialog::Dialog {
    let dialog = dialog.entrance(gpui_kit::component::dialog::DialogEntrance::None).w(px(width));
    // A dialog stands over the window's view, not in it, so it sets the text weight itself.
    let frame = div()
        .relative()
        .flex()
        .flex_col()
        .font_weight(theme::text_weight())
        .gap(len(space::SPACE_3))
        .p(len(space::SPACE_5))
        // What hangs in it (a dropdown's list) stays inside it: its edges noted before its content.
        .child(crate::shell::menu::frame_start())
        .child(surface(line::control(), dialog_surface(), 1.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_scale(text::SUBTITLE).font_weight(theme::name_weight()).child(title.into()))
                .children(close),
        )
        .child(content)
        .child(crate::shell::menu::frame_end());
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
    probe: impl IntoElement,
) -> AnyElement {
    // How far under the content its box reaches: to the line over the section under it, or to the
    // card's inner edge (its padding less its 1px edge).
    let foot = if below.is_some() { len(space::SPACE_1) } else { card_bleed() };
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
            // Its box reaches the card's inner edges, and up to the tabs' line and down to what's
            // under it, so a list in it can too; padded back by as much, what it shows stays where it
            // was.
            Some(content) => card.child(
                card_list(div().relative().flex_1().min_h_0().overflow_hidden())
                    .px(card_bleed())
                    .mt(px(0.) - len(space::SPACE_1))
                    .pt(len(space::SPACE_1))
                    .mb(px(0.) - foot)
                    .pb(foot)
                    .child(content)
                    // Measures what the files are given, for the sidebar's share of its room.
                    .child(probe),
            ),
            // Folded, the files leave their room to what's under them.
            None => card.child(div().flex_1()),
        })
        // A section under the content (the pull requests), set off by the same line.
        .children(below.map(|below| {
            div().flex().flex_none().flex_col().gap(len(space::SPACE_1)).child(section_line()).child(below)
        }))
        .into_any_element()
}

/// How far a list on a card reaches past the card's padding: the padding less the card's 1px
/// edge, so the fill of a row under the pointer or picked runs to the card's inner edges, as the
/// section lines do, instead of stopping short and leaving a strip on each side. The list is
/// widened by it (`card_list`) and its rows padded by as much more (`card_row_inset`), so what
/// they show stays where it was.
pub fn card_bleed() -> Pixels {
    len(space::SPACE_1) - px(1.)
}

/// A list on a card, widened to the card's inner edges (see `card_bleed`). Everything in it is
/// padded by `card_row_inset` to stay put.
pub fn card_list<E: gpui_kit::Styled>(list: E) -> E {
    list.mx(px(0.) - card_bleed())
}

/// The padding a row of a `card_list` takes on a side for `inset` to show: `inset` and the
/// card's bleed.
pub fn card_row_inset(inset: f32) -> Pixels {
    len(inset) + card_bleed()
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
        // The repo's name stays whole while it can; the Mac's gives way.
        Some(words) => div()
            .flex()
            .items_baseline()
            .gap(len(space::SPACE_2))
            .child(div().flex_none().max_w_full().truncate().child(name.to_owned()))
            .child(tag(words.to_owned()).flex_shrink(1.).min_w_0().truncate())
            .into_any_element(),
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
                .when_some(tip, |names, tip| names.tooltip(tip_saying(tip)))
                .child(
                    div()
                        .text_scale(text::SUBTITLE)
                        .line_height(px(16.))
                        .font_weight(theme::name_weight())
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

/// The name of a row in a list, whatever the list: a file, a group, an issue, a pull request, a
/// session. It leads its row, over icons and second lines in `ink-muted`; the selected row's is ink.
pub fn row_name(selected: bool) -> gpui_kit::Hsla {
    theme::color(if selected { color::INK } else { color::INK_BODY })
}

/// What steps back in a list on a panel's surface: a file git ignores, an issue's id. Its row takes
/// `row_quiet_lit` under the pointer, as this is too weak to read on a fill.
pub fn row_quiet() -> gpui_kit::Hsla {
    theme::color(color::INK_QUIET)
}

/// `row_quiet` on a hovered row or a raised surface (a dialog, a menu).
pub fn row_quiet_lit() -> gpui_kit::Hsla {
    theme::color(color::INK_FAINT)
}

/// A section's header in the sidebar, the same for each: a chevron that says whether it's open,
/// its name (in `ink`) and its count, a control high. A click on it folds or opens the section.
pub fn section_header(
    id: impl Into<ElementId>,
    open: bool,
    title: &str,
    ink: gpui_kit::Hsla,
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
                .font_weight(theme::weight(text::LABEL))
                .text_color(ink)
                .child(title.to_owned()),
        )
        .children(count.map(|count| {
            div().text_scale(text::META).text_color(theme::color(color::INK_FAINT)).child(count.to_string())
        }))
}

/// What went wrong, in words: ink words beside a red mark, as every signal is a mark and words
/// stay ink. Every error is drawn by this, the same in light and dark.
pub fn problem(words: impl Into<SharedString>) -> gpui_kit::Div {
    div()
        .flex()
        .items_start()
        .gap(len(space::SPACE_2))
        .text_color(theme::color(color::INK))
        .child(
            // As tall as the first line of its words, whatever their size, with the mark centred in
            // it: an unseen letter of no width gives it that height.
            div().flex_none().flex().items_center().child(div().w_0().child("\u{200b}")).child(icon(
                "circle-alert",
                icon::SM,
                theme::color(color::RED),
            )),
        )
        .child(div().min_w_0().child(words.into()))
}

/// `problem` on one line, cut with an ellipsis where there's no room: in a strip or a header.
pub fn problem_line(words: impl Into<SharedString>) -> gpui_kit::Div {
    problem(words).min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis()
}

/// The chevron of a section that folds.
pub fn fold_chevron(open: bool) -> impl IntoElement {
    icon(if open { "chevron-down" } else { "chevron-right" }, icon::SM, theme::color(color::INK_FAINT))
}

/// How far the first group row's fill reaches up to the Groups header, and the last one's down to
/// the line under the list: the same room each way, so a row alone (Ungrouped) has as much over its
/// words as under them.
pub const GROUP_REACH: (f32, f32) = (space::SPACE_0, space::SPACE_0);

/// How tall the list of `count` groups is whole: a row each, as tall as the file tree's, and the
/// room its first and last rows take on (`GROUP_REACH`).
pub fn group_list_height(count: usize) -> f32 {
    if count == 0 {
        return 0.;
    }
    let count = f32::from(u16::try_from(count).unwrap_or(u16::MAX));
    akyba_design::size::ROW * count + GROUP_REACH.0 + GROUP_REACH.1
}

/// The repo's groups under their header: a row each when open, as tall as it's given (`most`, the
/// sidebar's share for it) and scrolling past that; eight rows before the sidebar has measured its
/// room. `probe` measures the list for that share.
pub fn group_list(
    header: impl IntoElement,
    rows: Option<Vec<gpui_kit::Stateful<gpui_kit::Div>>>,
    most: Option<Pixels>,
    probe: impl IntoElement,
) -> impl IntoElement {
    div().flex().flex_col().gap(len(space::SPACE_0)).child(header).children(rows.map(|rows| {
        div()
            .id("groups")
            .relative()
            .flex()
            .flex_col()
            // Rows touch, as the file tree's do, so a group's row is as tall as a file's.
            .max_h(most.unwrap_or_else(|| px(group_list_height(8))))
            .overflow_y_scroll()
            .child(probe)
            .map(card_list)
            // Its box reaches the header above and the line under it; the first and last rows take
            // that room on (`group_row_ends`), so their fills reach them and nothing moves. Under
            // it, the sidebar's gap between sections is taken up whole: the line then sits as far
            // under the last row as the header over the first.
            .mt(px(0.) - len(GROUP_REACH.0))
            .mb(px(0.) - len(space::SPACE_1))
            .children(rows)
    }))
}

/// The lines of anything that floats with lines to pick from: a menu, a right click's menu, a
/// dropdown's values, what a search field finds. One pixel in from the floating card's edge, so a
/// line's fill runs to the edge's inner side and the edge stays one stroke.
pub fn menu_list() -> gpui_kit::Div {
    let Menus::Fill = look().menus;
    div().flex().flex_col().flex_none().p(px(1.))
}

/// How far a menu line's icon and words sit from the floating card's outer edge.
pub const MENU_INSET: f32 = space::SPACE_1 + space::SPACE_2;

/// A line of a `menu_list`, the one look every menu, dropdown and search list shares, as the file
/// tree's rows: no stroke, no inset, no corner, a fill running the list's full width, fainter
/// under the pointer and stronger on the line that's picked or the keyboard is on (`picked`). At
/// least a control high, for a two-line entry taller; its icon and words `MENU_INSET` in.
pub fn menu_row(id: impl Into<ElementId>, picked: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    let Menus::Fill = look().menus;
    picked_fill(menu_line(id).cursor_pointer(), picked)
}

/// A `menu_row` that is only read (a fact about the work with nothing to open): laid out the
/// same, but nothing lights under the pointer, as nothing happens on a click.
pub fn menu_line(id: impl Into<ElementId>) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_3))
        .min_h(len(CONTROL_HEIGHT))
        // The list's 1px is part of the inset.
        .px(len(MENU_INSET) - px(1.))
        .text_scale(text::LABEL)
        .font_weight(theme::text_weight())
}

/// A section's title in a menu ("This work", "Add to group"): small faint words over its lines,
/// in line with their words.
pub fn menu_label(words: impl Into<SharedString>) -> gpui_kit::Div {
    div()
        .px(len(MENU_INSET) - px(1.))
        .pt(len(space::SPACE_2))
        .pb(len(space::SPACE_0))
        .text_scale(text::META)
        .text_color(theme::color(color::INK_FAINT))
        .child(words.into())
}

/// The line between a menu's groups of lines, from its words' left edge to as far in on the right.
pub fn menu_separator() -> gpui_kit::Div {
    // No room above or below it: the rows on either side meet it, so their fills run up to the line.
    div().flex_none().h(px(1.)).mx(len(MENU_INSET) - px(1.)).bg(line::inside())
}

/// A menu line's shortcut at its right end, as macOS menus show it (⇧⌘N).
pub fn menu_shortcut(keys: impl Into<SharedString>) -> gpui_kit::Div {
    div()
        .flex_none()
        .pl(len(space::SPACE_4))
        .text_scale(text::META)
        .text_color(theme::color(color::INK_FAINT))
        .child(keys.into())
}

/// A line you pick from a list (a group, a dropdown's value, a day): no stroke, a fill under the
/// pointer and a stronger one while it's picked, as the sidebar's groups are.
pub fn picked_fill(item: gpui_kit::Stateful<gpui_kit::Div>, picked: bool) -> gpui_kit::Stateful<gpui_kit::Div> {
    if picked { item.bg(theme::fill_pressed()) } else { item.hover(|s| s.bg(theme::fill_hover())) }
}

/// The room the `index`th of `count` group rows takes on above and below its own: the first row
/// the gap under the Groups header, the last the gap over the line under the list (`GROUP_REACH`).
pub fn group_row_ends(index: usize, count: usize) -> (Pixels, Pixels) {
    (if index == 0 { len(GROUP_REACH.0) } else { px(0.) }, if index + 1 == count { len(GROUP_REACH.1) } else { px(0.) })
}

/// A group in the sidebar's list: its mark, its name, and on its right its agents' states and pane
/// count. Picked, it's pressed, as a tab is; the rest show the pointer. `ends`: the room it takes on
/// above and below (`group_row_ends`), padded so its words stay put.
pub fn group_row(
    id: impl Into<gpui_kit::ElementId>,
    selected: bool,
    (above, below): (Pixels, Pixels),
) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(id)
        .flex()
        // A row keeps its height in a list that scrolls, as a file's does, rather than squeezing
        // to fit.
        .flex_none()
        .items_center()
        .gap(len(space::SPACE_2))
        .h(px(akyba_design::size::ROW) + above + below)
        .pt(above)
        .pb(below)
        .px(card_row_inset(space::SPACE_2))
        .rounded(theme::corner(radius::RADIUS_SM))
        .cursor_pointer()
        .text_scale(text::LABEL)
        .font_weight(theme::weight(text::LABEL))
        .map(|row| picked_fill(row, selected))
        .text_color(row_name(selected))
}

/// Over the bottom of a list that scrolls on (`scroll` tracks it): its last lines fade into the
/// dialog's surface while there's more under them, so a line cut at the edge reads as more to come.
/// The list's parent has to be `relative`.
pub fn more_below(scroll: &gpui_kit::ScrollHandle) -> Option<gpui_kit::Div> {
    let (offset, most) = (scroll.offset().y, scroll.max_offset().y);
    if most <= px(1.) || -offset >= most - px(1.) {
        return None;
    }
    let ground = floating_surface();
    Some(div().absolute().left_0().right_0().bottom_0().h(len(space::SPACE_6)).bg(gpui_kit::linear_gradient(
        180.,
        gpui_kit::linear_color_stop(ground.opacity(0.), 0.),
        gpui_kit::linear_color_stop(ground, 1.),
    )))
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
                        .child(
                            button("empty-new", "New terminal", true)
                                .tooltip(tip_for("New terminal", crate::workspace::NewTab))
                                .on_click(new_terminal),
                        ),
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

#[cfg(test)]
mod tests {
    use gpui_kit::component::input::{Input, InputState};
    use gpui_kit::{AppContext as _, Empty, ParentElement as _, TestAppContext, VisualTestContext, px, size};

    /// What's typed right after a dialog opens is in its field, opened as a button or a key opens it:
    /// from inside an update of the window.
    #[test]
    fn what_is_typed_after_a_dialog_opens_lands_in_its_field() {
        let mut app = TestAppContext::single();
        app.update(gpui_kit::init);
        let window = app.open_window(size(px(800.), px(600.)), |window, cx| {
            let view = cx.new(|_| Empty);
            gpui_kit::base::Root::new(view, window, cx)
        });
        let cx = &mut VisualTestContext::from_window(window.into(), &app);
        let field = cx.update(|window, cx| {
            let field = cx.new(|cx| InputState::new(window, cx));
            let shown = field.clone();
            super::open_dialog_at(&field, window, cx, move |dialog, _, _| dialog.child(Input::new(&shown)));
            field
        });
        cx.run_until_parked();
        cx.simulate_input("fix-login");
        assert_eq!(field.read_with(cx, |field, _| field.value().to_string()), "fix-login");
    }
}
