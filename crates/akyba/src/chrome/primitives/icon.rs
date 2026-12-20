//! Icons and marks: the icon set, an agent's mark, Akyba's mark, and an agent's state as a square.

use akyba_core::agents::state::AgentState;
use akyba_design::{Corners, Icons, color, space, text};
use gpui_kit::{IntoElement, ParentElement as _, SharedString, Styled as _, div, px, svg};

use crate::chrome::look;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::tone;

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

/// A group's agents' states: a mark and its count for each state that has panes, the most urgent
/// first, the count 4 from its mark and each pair 8 from the next. Every count shows, 1 included, in
/// `digits` slots a widest digit wide, `digits` being the longest count among the rows shown
/// together, so a 12 in one row can't push its marks out of line with a 1 in another, whatever widths
/// the face gives its digits. The phone draws the same.
pub fn state_counts(states: &[AgentState], digits: usize, cx: &gpui_kit::App) -> gpui_kit::Div {
    #[expect(clippy::cast_precision_loss, reason = "a count has a few digits")]
    let slot = crate::chrome::digit_width(text::LABEL, cx) * digits as f32;
    div().flex().items_center().gap(len(space::SPACE_3)).children(
        akyba_core::agents::state::group_counts(states).into_iter().map(|(state, count)| {
            div().flex().items_center().gap(len(space::SPACE_1)).child(state_mark(state)).child(
                div()
                    .flex_none()
                    .w(slot)
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child(count.to_string()),
            )
        }),
    )
}

/// What became of an automation's run, as a small square filled in its state's colour: on the
/// title bar's Automations button and beside a run's time. Filled whatever the state, since an
/// outlined square that small reads as a checkbox; none for a run with nothing to tell (idle).
pub fn run_mark(state: AgentState) -> Option<gpui_kit::Div> {
    let news = !matches!(state, AgentState::Idle | AgentState::Shell);
    news.then(|| pill(div().flex_none().size(px(akyba_design::size::DOT))).bg(state_color(state)))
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
