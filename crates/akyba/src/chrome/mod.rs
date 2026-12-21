//! The window's chrome in the design system: content sits on opaque cards over the ground, a card
//! holds a strip of controls and, under a hairline, its content; controls that belong together sit
//! in a track. Strokes and fills are relative (`theme::overlay`).
//!
//! Each component reads the theme (`look()`) for the version of itself to draw. Where a theme option
//! has only the one version so far, the component names it with an irrefutable `let`
//! (`let Tabs::Underline = look().tabs;`): a theme that adds a version fails to build right there,
//! which is where its drawing goes.
//!
//! The components sit in three layers, each using only the ones before it: `layout` (surfaces,
//! stacks, lists, scrolling, splits), `primitives` (controls and marks) and `blocks` (whole parts:
//! dialogs, choices, the sidebar). Views name them all as `chrome::…`, re-exported here.

mod blocks;
mod layout;
mod primitives;

pub use blocks::ask::{ask_answer, ask_bar, ask_card};
pub use blocks::choice::{Choice, choice, dropdown_list, dropdown_list_from_end, field_list};
pub use blocks::dialog::{confirm, dialog, open_dialog_at, question};
pub use blocks::dialog_list::{dialog_list, dialog_row, two_line_row};
pub use blocks::empty::empty_grid;
pub use blocks::pane::edge_glow;
pub use blocks::section::{heading, heading_under_line};
pub use blocks::sidebar::{
    group_list, group_list_height, section_header, sidebar, sidebar_header, sidebar_header_tagged,
};
pub use blocks::steps::{step_count, step_footer, step_row, step_rows};
pub use layout::card_list::{card_bleed, card_list, card_row_inset, pane_gap, section_line};
pub use layout::scroll::more_below;
pub use layout::split::{dialog_room, resettable_resize_handle};
pub use layout::stack::{Above, button_group, chip_row, over_buttons, over_buttons_near, tab_row};
pub use layout::surface::{
    card, dialog_surface, floating, floating_surface, glow_color, keyboard_ring, line, panel, ringed_panel, slab,
    slab_words, surface, well,
};
pub use primitives::button::{button, danger_button, large_button, primary_ink, quiet_button, row_action, row_button};
pub use primitives::checkbox::checkbox;
pub use primitives::chip::{chip, toggle_chip};
pub use primitives::field::{
    dropdown, dropdown_with, input, panel_search_field, search_field, search_input, switch, text_area,
};
pub use primitives::icon::{
    agent_mark, icon, mark, mark_behind, pill, run_mark, state_color, state_counts, state_mark, state_word,
};
pub use primitives::icon_button::{clear_button, close_square, corner_button, icon_button, mark_button};
pub use primitives::outline::{hover_outline, notice_outline, picked_fill, primary_surface, raised, selection};
pub use primitives::row::{
    MENU_INSET, dropdown_row, dropdown_row_with, fold_chevron, group_row, group_row_end, list_item, menu_check,
    menu_label, menu_line, menu_list, menu_row, menu_separator, menu_shortcut,
};
pub use primitives::tab::{tab, tab_close};
pub use primitives::text::{
    headline, key_caps, name_with_tag, problem, problem_line, row_name, row_quiet, row_quiet_lit, row_words, tag,
    ui_path, words_with_code,
};
pub use primitives::tooltip::{tip, tip_for, tip_saying, tip_saying_for};
pub use primitives::track::{track, track_button, track_button_width, track_item, track_separator};

use akyba_design::Look;
use gpui_kit::{App, FontWeight, Pixels, Window, px};

use crate::theme::{self};

/// Height of every control: tabs, buttons, track items, segments. Dense, as development tools are.
pub const CONTROL_HEIGHT: f32 = akyba_design::size::CONTROL;

/// The theme: what every component here draws by. Components ask it which version of themselves
/// to draw, never which theme is on.
pub fn look() -> &'static Look {
    akyba_design::look()
}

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
