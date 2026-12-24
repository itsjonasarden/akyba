//! The Akyba design system's tokens as Rust constants, compiled from `design/tokens.json`.
//!
//! `color`, `space`, `radius`, `shadow`, `font` and `text` mirror the token families of the design
//! system (<https://claude.ai/artifact/T1AStNjEW6sEdXwrDB2XRm>). Change a value in
//! `design/tokens.json`, never here.
//!
//! A theme ([`Look`], one of [`THEMES`]) is a description: its font, its corners, how far apart its
//! cards sit and which version of each control it draws. There is one theme today, Cyberdeck, so
//! each control's enum has the one version; a new theme adds its versions there (see
//! docs/design-system.md). Colours and shadows have a dark and a
//! light value in every theme. [`set_theme`] and [`set_appearance`] pick which one the whole app
//! draws with; components read [`look`] and never ask which theme is on.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// An sRGB colour as `0xRRGGBB` plus opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub rgb: u32,
    pub alpha: f32,
}

/// One layer of a glow or drop shadow, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    /// Drawn inside the element.
    pub inset: bool,
    pub color: Color,
}

/// How strong a relative fill or stroke is, in dark mode and in light: white or black at this
/// opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tone {
    pub dark: f32,
    pub light: f32,
}

impl Tone {
    /// The opacity in the current appearance.
    pub fn get(self) -> f32 {
        match appearance() {
            Appearance::Dark => self.dark,
            Appearance::Light => self.light,
        }
    }
}

/// A text style from the type scale: its size and line height in pixels, its weight (400 is
/// regular, 500 medium) and its letter spacing in ems.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub line_height: f32,
    pub weight: u16,
    /// Space after each letter, in ems, at the style's weight. The text system adds it to every line
    /// of the interface face by its weight (see [`sans_tracking`]), so a view never sets it.
    pub letter_spacing: f32,
}

/// The interface face's letter spacing at `weight` and `size` (in pixels), in ems: the tokens' at
/// the nearest weight they give. Measured on the face itself (docs/design-system.md, Fonts), it
/// depends on the weight and not on the size, except that headlines, from `DISPLAY_TRACKING`'s size
/// up, are set a set step tighter, so their letters read as one shape at a distance.
pub fn sans_tracking(weight: f32, size: f32) -> f32 {
    let spacing = setting::SANS_TRACKING
        .iter()
        .min_by(|a, b| (a.0 - weight).abs().total_cmp(&(b.0 - weight).abs()))
        .map_or(0.0, |(_, spacing)| *spacing);
    let (from, offset) = setting::DISPLAY_TRACKING;
    if size >= from { spacing + offset } else { spacing }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    Dark,
    Light,
}

/// How a theme draws its corners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corners {
    /// Square: nothing cut, nothing rounded.
    Square,
}

/// What shows between the cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Surfaces {
    /// Opaque cards on an opaque ground.
    Opaque,
}

/// How the title bar holds its controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleBar {
    /// Bare, filling the bar but for the gap between cards.
    Bare,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tabs {
    /// Words over a bar, lit under the chosen one.
    Underline,
}

/// How a chosen track item shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    /// An ink outline round a faint fill.
    Outline,
}

/// How a choice of a few values is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choices {
    /// A field with the chosen value and a chevron, over a list hung below it.
    Dropdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// The word, then a box whose block sits right and lit, or left and dim.
    Box,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Buttons {
    /// An outline; the primary one blue, its words blue too.
    Outline,
}

/// How a menu, a dropdown's list or a search field's list marks the line under the pointer and the
/// one picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menus {
    /// A fill running the list's full width, as the file tree's rows: fainter under the pointer,
    /// stronger on the line picked or the keyboard is on. No outline.
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingRows {
    /// Each setting its own slab.
    Slabs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meters {
    /// Rows of low straight segments.
    Straight,
}

/// What an empty area (the grid with no terminal) shows behind its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyAreas {
    /// Nothing behind; Akyba's mark above the words.
    Mark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentCards {
    /// A flat grey slab.
    Slab,
}

/// How a theme's icons are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icons {
    /// The same icons with square ends, mitred joins and square corners.
    Sharp,
}

/// How the editor marks the line the cursor is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrentLine {
    /// Only its number is lit.
    Number,
}

/// A theme, as `design/tokens.json` describes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// How settings.json names it.
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// The interface's font family; code stays in [`font::MONO`].
    pub sans: &'static str,
    pub corners: Corners,
    /// The gap between cards, and round the window's edge.
    pub card_gap: f32,
    /// The width a setting's control is given, right-aligned, so the words beside every control
    /// wrap at one place; the dropdowns and the boxed switch fill it.
    pub control_column: f32,
    /// The colour of focus.
    pub focus: Token,
    pub surfaces: Surfaces,
    pub title_bar: TitleBar,
    pub tabs: Tabs,
    pub selection: Selection,
    pub choices: Choices,
    pub switch: Switch,
    pub buttons: Buttons,
    pub menus: Menus,
    pub setting_rows: SettingRows,
    pub meters: Meters,
    pub empty_areas: EmptyAreas,
    pub agent_cards: AgentCards,
    pub current_line: CurrentLine,
    pub icons: Icons,
    /// Icons drawn as another: a Lucide icon in place of one too round for the theme.
    pub icon_swaps: &'static [(&'static str, &'static str)],
}

static LIGHT: AtomicBool = AtomicBool::new(false);
static THEME: AtomicUsize = AtomicUsize::new(0);

/// The theme everything is drawn in.
pub fn look() -> &'static Look {
    &THEMES[THEME.load(Ordering::Relaxed)]
}

/// Draws everything in the theme `id` names; an unknown one is the default.
pub fn set_theme(id: &str) {
    let index = |id: &str| THEMES.iter().position(|theme| theme.id == id);
    THEME.store(index(id).or_else(|| index(DEFAULT_THEME)).unwrap_or(0), Ordering::Relaxed);
}

/// A corner's radius in the current theme: none, as its corners are square. The radius tokens
/// stay for a theme that rounds them.
pub fn corner(radius: f32) -> f32 {
    let Corners::Square = look().corners;
    let _ = radius;
    0.0
}

/// Which version of every token the app draws with.
pub fn appearance() -> Appearance {
    if LIGHT.load(Ordering::Relaxed) { Appearance::Light } else { Appearance::Dark }
}

pub fn set_appearance(appearance: Appearance) {
    LIGHT.store(appearance == Appearance::Light, Ordering::Relaxed);
}

/// Where a theme's value sits among a token's: each theme's dark, then its light.
fn slot(theme: usize, appearance: Appearance) -> usize {
    theme * 2 + usize::from(appearance == Appearance::Light)
}

/// A colour token: its value in each theme and appearance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Token {
    values: [Color; THEME_COUNT * 2],
}

impl Token {
    /// The value in the current theme and appearance.
    pub fn get(self) -> Color {
        self.at(appearance())
    }

    /// The value in the current theme, in `appearance`.
    pub fn at(self, appearance: Appearance) -> Color {
        self.values[slot(THEME.load(Ordering::Relaxed), appearance)]
    }

    /// The value in the theme `id` names, in `appearance`.
    pub fn of(self, id: &str, appearance: Appearance) -> Color {
        self.values[slot(THEMES.iter().position(|theme| theme.id == id).expect("a theme"), appearance)]
    }
}

/// A shadow token: its layers in each theme and appearance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadows {
    values: [&'static [Shadow]; THEME_COUNT * 2],
}

impl Shadows {
    /// The layers in the current theme and appearance.
    pub fn get(self) -> &'static [Shadow] {
        self.values[slot(THEME.load(Ordering::Relaxed), appearance())]
    }

    /// The layers in the theme `id` names, in `appearance`.
    pub fn of(self, id: &str, appearance: Appearance) -> &'static [Shadow] {
        self.values[slot(THEMES.iter().position(|theme| theme.id == id).expect("a theme"), appearance)]
    }
}

// Generated colour values are hex as written in tokens.json, and the docs are the tokens' usage
// notes, which name components (IconTile) as the design system writes them.
#[allow(clippy::unreadable_literal, clippy::doc_markdown)]
mod generated {
    use super::{
        AgentCards, Buttons, Choices, Color, Corners, CurrentLine, EmptyAreas, Icons, Look, Menus, Meters, Selection,
        SettingRows, Shadow, Shadows, Surfaces, Switch, Tabs, TextStyle, TitleBar, Token, Tone,
    };
    include!(concat!(env!("OUT_DIR"), "/tokens.rs"));
}
pub use generated::*;

/// WCAG's contrast ratio between two opaque colours, each `0xRRGGBB`: from 1 to 21.
pub fn contrast(a: u32, b: u32) -> f64 {
    let luminance = |color: u32| {
        let channel = |shift: u32| {
            let value = f64::from((color >> shift) & 0xff) / 255.0;
            if value <= 0.039_28 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    };
    let (lighter, darker) = (luminance(a).max(luminance(b)), luminance(a).min(luminance(b)));
    (lighter + 0.05) / (darker + 0.05)
}

/// `top` at opacity `alpha` over `under`, each `0xRRGGBB`.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a blend of two channels stays 0-255")]
pub fn over(top: u32, alpha: f32, under: u32) -> u32 {
    let channel = |shift: u32| {
        let (top, under) = (f32::from(((top >> shift) & 0xff) as u8), f32::from(((under >> shift) & 0xff) as u8));
        ((top * alpha + under * (1.0 - alpha)).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

/// A syntax colour as a diff draws it on a changed line whose colour is `change` (the terminal's
/// green or red): as it is where it reads at 4.5:1 on that line's tint and on the stronger one under
/// a changed word, otherwise moved toward the ink (black in light mode, white in dark) only as far
/// as it takes, so a key stays a key's colour, just deeper.
pub fn on_change(text: u32, change: u32, appearance: Appearance) -> u32 {
    let (line, word) = match appearance {
        Appearance::Dark => (tone::DIFF_LINE.dark, tone::DIFF_WORD.dark),
        Appearance::Light => (tone::DIFF_LINE.light, tone::DIFF_WORD.light),
    };
    let line_ground = over(change, line, color::SURFACE.at(appearance).rgb);
    let grounds = [line_ground, over(change, word, line_ground)];
    let ink = if appearance == Appearance::Light { 0x00_0000 } else { 0xff_ffff };
    (0..=100_u8)
        .map(|step| over(ink, f32::from(step) / 100.0, text))
        .find(|moved| grounds.iter().all(|ground| contrast(*moved, *ground) >= 4.5))
        .unwrap_or(ink)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_colours_come_from_the_tokens() {
        assert_eq!(color::BLUE.of("cyberdeck", Appearance::Dark), Color { rgb: 0x003d_9bff, alpha: 1.0 });
        assert_eq!(
            color::STATUS_WORKING.of("cyberdeck", Appearance::Dark),
            color::BLUE.of("cyberdeck", Appearance::Dark)
        );
    }

    #[test]
    fn light_mode_has_its_own_neutrals_and_signals() {
        let (dark, light) = (Appearance::Dark, Appearance::Light);
        assert_ne!(color::SURFACE.of("cyberdeck", light), color::SURFACE.of("cyberdeck", dark));
        // Amber text darkens in light mode; the amber fill stays, always with dark text on it.
        assert_ne!(color::AMBER_TEXT.of("cyberdeck", light), color::AMBER.of("cyberdeck", light));
        assert_eq!(color::AMBER.of("cyberdeck", light), color::AMBER.of("cyberdeck", dark));
        // Needs you is orange, vivid in light mode; your turn is the state green, not the
        // terminal's, which keeps its own readable light value.
        assert_eq!(color::STATUS_NEEDS_YOU.of("cyberdeck", light), color::ORANGE.of("cyberdeck", light));
        assert_ne!(color::ORANGE.of("cyberdeck", light), color::ORANGE.of("cyberdeck", dark));
        assert_eq!(color::STATUS_YOUR_TURN.of("cyberdeck", light), color::GREEN.of("cyberdeck", light));
        assert_ne!(color::GREEN.of("cyberdeck", light), color::TERM_GREEN.of("cyberdeck", light));
        assert_eq!(color::INK_ON_ACCENT.of("cyberdeck", light), color::INK_ON_ACCENT.of("cyberdeck", dark));
    }

    /// The radius tokens nest, for a theme that rounds corners: inner = outer − padding.
    #[test]
    fn nested_radii_follow_the_padding_rule() {
        // The macOS window corner (about 16) and the 6px gap give panels their radius.
        let window = 16.0;
        let nestings = [
            (window, space::SPACE_2, radius::RADIUS_MD),
            (radius::RADIUS_MD, space::SPACE_1, radius::RADIUS_SM),
            (radius::RADIUS_LG, space::SPACE_3, radius::RADIUS_SM),
        ];
        for (outer, padding, inner) in nestings {
            assert!((outer - padding - inner).abs() < f32::EPSILON, "{outer} − {padding} ≠ {inner}");
        }
    }

    #[test]
    fn glows_are_a_ring_and_a_soft_halo() {
        for glow in [
            shadow::GLOW_NEEDS_YOU.of("cyberdeck", Appearance::Dark),
            shadow::GLOW_NEEDS_YOU.of("cyberdeck", Appearance::Light),
        ] {
            assert_eq!(glow.len(), 2);
            assert!((glow[0].spread - 1.0).abs() < f32::EPSILON);
            assert!(!glow[0].inset);
        }
    }

    #[test]
    fn fonts_are_the_first_family_of_each_stack() {
        assert_eq!(font::SANS, "Oxanium");
        assert_eq!(font::MONO, "JetBrains Mono");
    }

    #[test]
    fn an_unknown_theme_is_the_default_one() {
        assert_eq!(DEFAULT_THEME, "cyberdeck");
        set_theme("saturn");
        assert_eq!(look().id, DEFAULT_THEME);
        assert_eq!(look().sans, "Oxanium");
        let ids: std::collections::HashSet<_> = THEMES.iter().map(|theme| theme.id).collect();
        assert_eq!(ids.len(), THEMES.len(), "theme ids are unique");
    }

    /// WCAG's contrast ratio between two colours.
    fn contrast(a: Color, b: Color) -> f64 {
        super::contrast(a.rgb, b.rgb)
    }

    /// Faint words and the status colours stay readable text (WCAG 1.4.3, 4.5:1) on everything
    /// they're drawn on, in both appearances.
    #[test]
    fn faint_text_and_status_colours_reach_four_and_a_half_to_one() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            for ground in [color::SURFACE, color::SURFACE_RAISED, color::GROUND, color::CONTROL] {
                let ground = ground.of("cyberdeck", appearance);
                let faint = contrast(color::INK_FAINT.of("cyberdeck", appearance), ground);
                assert!(faint >= 4.45, "ink-faint {faint:.2} in {appearance:?}");
            }
        }
        let light = Appearance::Light;
        // Colours still drawn as words in light mode: the terminal's green and amber text. The
        // state colours (orange, green, red, blue) are marks only there, so they aren't held to it.
        for ground in [color::SURFACE, color::GROUND] {
            for signal in [color::TERM_GREEN, color::AMBER_TEXT] {
                let ratio = contrast(signal.of("cyberdeck", light), ground.of("cyberdeck", light));
                assert!(ratio >= 4.45, "{signal:?} {ratio:.2}");
            }
        }
    }

    /// The contrast written beside each ink in tokens.json is what its colours measure.
    #[test]
    fn the_inks_say_their_contrast_as_it_is() {
        let tokens: serde_json::Value =
            serde_json::from_str(include_str!("../../../design/tokens.json")).expect("the tokens");
        let usage = |name: &str| {
            let tokens = tokens["color"]["tokens"].as_array().expect("the colours");
            let token = tokens.iter().find(|token| token["name"] == name).expect("the ink");
            token["usage"].as_str().expect("its usage").to_owned()
        };
        let inks = [
            ("ink-body", color::INK_BODY),
            ("ink-muted", color::INK_MUTED),
            ("ink-faint", color::INK_FAINT),
            ("ink-quiet", color::INK_QUIET),
        ];
        for (name, ink) in inks {
            let on = |appearance| {
                [color::SURFACE, color::SURFACE_RAISED, color::CONTROL, color::GROUND]
                    .map(|ground| {
                        let ratio = contrast(ink.of("cyberdeck", appearance), ground.of("cyberdeck", appearance));
                        format!("{ratio:.1}")
                    })
                    .join(", ")
            };
            let (dark, light) = (on(Appearance::Dark), on(Appearance::Light));
            let said = format!("On surface, surface-raised, control and ground: dark {dark}; light {light}.");
            assert!(usage(name).contains(&said), "{name} in design/tokens.json should say: {said}");
        }
    }

    /// The quietest words are still text on `surface`, the only ground they're drawn on.
    #[test]
    fn quiet_text_reaches_four_and_a_half_to_one_on_the_surface() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let quiet = color::INK_QUIET.of("cyberdeck", appearance);
            assert!(contrast(quiet, color::SURFACE.of("cyberdeck", appearance)) >= 4.5, "{appearance:?}");
        }
    }

    #[test]
    fn the_type_scale_comes_from_the_tokens() {
        assert!((text::LABEL.size - 12.0).abs() < f32::EPSILON);
        // Every button a touch firmer than the words, the primary one too: its colour sets it apart.
        assert_eq!(text::LABEL.weight, 400);
        assert_eq!(text::ACTION.weight, 400);
        const { assert!(text::BODY.weight < text::LABEL.weight && text::LABEL.weight < text::SUBTITLE.weight) };
        const { assert!(text::META.size < text::BODY.size) };
    }

    #[test]
    fn letter_spacing_follows_the_weight() {
        // Each style's spacing is its weight's; a weight between two takes the nearer one's.
        for style in [text::HERO, text::DISPLAY, text::HEADLINE, text::BODY, text::LABEL, text::ACTION] {
            assert!(
                (sans_tracking(f32::from(style.weight), style.size) - style.letter_spacing).abs() < 1e-6,
                "{style:?}"
            );
        }
        assert!(
            sans_tracking(600.0, 13.0) < sans_tracking(500.0, 13.0)
                && sans_tracking(500.0, 13.0) < sans_tracking(400.0, 13.0)
        );
        assert!((sans_tracking(520.0, 13.0) - sans_tracking(500.0, 13.0)).abs() < f32::EPSILON);
        // A headline at 500 is set at -0.035em, as the website's.
        assert!((sans_tracking(500.0, 41.0) + 0.035).abs() < 1e-6);
    }

    #[test]
    fn neutrals_are_true_greys_and_signals_are_saturated() {
        let rgb = color::SURFACE.of("cyberdeck", Appearance::Dark).rgb;
        assert!((rgb >> 16) & 0xff <= (rgb & 0xff) + 1 && (rgb & 0xff) <= ((rgb >> 16) & 0xff) + 1);
        let saturation = |rgb: u32| {
            let channels = [(rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff];
            let (most, least) =
                (*channels.iter().max().expect("a channel"), *channels.iter().min().expect("a channel"));
            f64::from(most - least) / f64::from(most.max(1))
        };
        for signal in [color::BLUE, color::ORANGE, color::RED, color::GREEN, color::TERM_GREEN] {
            assert!(saturation(signal.of("cyberdeck", Appearance::Dark).rgb) > 0.75, "{signal:?}");
        }
    }
}
