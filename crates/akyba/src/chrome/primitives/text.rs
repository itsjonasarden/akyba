//! Words in their roles: names and their tags, headlines, quiet words in a row, problems, and key
//! caps.

use akyba_design::{color, radius, space};
use gpui_kit::{AnyElement, FontWeight, IntoElement, ParentElement as _, SharedString, Styled as _, div, px};

use crate::chrome::primitives::icon::icon;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::icon;
use akyba_design::text;
use akyba_design::tone;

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

/// The name of a row in a list, whatever the list: a file, a group, an issue, a pull request, a
/// session. It leads its row, over icons and second lines in `ink-muted`: words you read are ink,
/// the first of the three text greys, chosen or not; the row's fill says which is chosen.
pub fn row_name() -> gpui_kit::Hsla {
    theme::color(color::INK)
}

/// What steps back in a list: a file git ignores, an issue's id. The third text grey, the one for
/// what's ignored or not there, which still reads on a hovered row.
pub fn row_quiet() -> gpui_kit::Hsla {
    theme::color(color::INK_FAINT)
}

/// `row_quiet` on a hovered row or a raised surface (a dialog, a menu).
pub fn row_quiet_lit() -> gpui_kit::Hsla {
    theme::color(color::INK_FAINT)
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

/// A row's words, lifted a point over where the text system sets them. Lines centre on the
/// capitals (`gpui_kit::FamilyTuning`), which leaves lowercase words, most of what a row says, low
/// in its fill: at 2x, 23px from the fill's top to the x-height and 20px from the baseline to its
/// foot. A point up, the x-height sits in the middle, as the eye reads a row's middle. Only the
/// words move: an icon beside them stays centred on the row. Every row a row high (files, groups,
/// menus, dropdowns, Settings' list) sets its words through this, so they all sit alike.
pub fn row_words<E: gpui_kit::Styled>(words: E) -> E {
    words.relative().top(px(-1.)) // off-scale: the gap between the capitals' middle and the x-height's
}
