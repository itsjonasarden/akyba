//! Yin, the guide through first run's setup and the tour: every step is something she says, in a card
//! beside her, the reply card's own (square, opaque, a hairline edge), with a small square-cut notch on
//! the edge toward her. She stands as big as assistants stand in the window, on the card's foot line,
//! beside it and never over it, so she covers no control.

use std::time::Duration;

use akyba_core::assistants::persona::Mood;
use gpui_kit::{
    AnyElement, App, Bounds, IntoElement, ParentElement as _, Pixels, Styled as _, Window, canvas, div, img, px,
};

use crate::assistants::corner::STANDS;
use crate::assistants::sprites::{self, Picture};
use crate::chrome;

/// The guide's persona.
const GUIDE: &str = "yin";

/// How far the notch reaches out of the card, and half its width: 45 degrees.
const NOTCH: f32 = 8.;

/// How high the notch's middle sits over the card's foot: at her face.
const NOTCH_HEIGHT: f32 = 56.;

/// How far she stands from the card's edge, past the notch's tip.
pub const GAP: f32 = 4.;

/// How wide she and her gap take beside a card.
pub const BESIDE: f32 = STANDS + NOTCH + GAP;

/// How she looks while she says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pose {
    /// Hello: happy, moving.
    Hello,
    /// Explaining something: the first frame of her happy picture, still, eyes open.
    Explaining,
    /// About the assistants' sounds: her news picture, moving.
    Sounds,
    /// The last step: happy, moving.
    Last,
}

impl Pose {
    fn picture(self) -> Picture {
        Picture::Mood(if self == Self::Sounds { Mood::BriefReady } else { Mood::Done })
    }

    fn moves(self) -> bool {
        self != Self::Explaining && !crate::shell::less_motion()
    }
}

/// Which side of the card she stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    Left,
    Right,
}

/// Yin, `STANDS` square, her feet on its foot line: moving, or her picture's first frame. An empty
/// square of her size while she's read.
pub fn yin(pose: Pose, window: &Window, cx: &mut App) -> AnyElement {
    let scale = window.scale_factor();
    let picture = pose.picture();
    let image = if pose.moves() {
        sprites::prepare(GUIDE, picture, STANDS, scale, cx);
        sprites::picture(GUIDE, picture, STANDS, scale, cx)
    } else {
        sprites::frame(GUIDE, picture, STANDS, scale, (Duration::ZERO, true), cx).map(|(image, _)| image)
    };
    let under = sprites::under(GUIDE, picture, STANDS, scale, !pose.moves(), cx);
    div()
        .flex_none()
        .relative()
        .size(px(STANDS))
        .children(
            image.map(|image| div().absolute().left_0().top(px(under)).size(px(STANDS)).child(img(image).size_full())),
        )
        .into_any_element()
}

/// `card` said by Yin, who stands `beside` it: the card `width` wide, on the reply card's surface,
/// its notch toward her. The card's own padding and contents are the caller's.
pub fn says(
    card: gpui_kit::Div,
    width: Pixels,
    beside: Beside,
    pose: Pose,
    window: &Window,
    cx: &mut App,
) -> gpui_kit::Div {
    // The surface first, so the words are drawn over it.
    let card = chrome::floating(div().w(width)).child(card).child(notch(beside));
    let her = div().flex_none().child(yin(pose, window, cx));
    let row = div().flex().items_end().gap(px(NOTCH + GAP));
    match beside {
        Beside::Left => row.child(her).child(card),
        Beside::Right => row.child(card).child(her),
    }
}

/// The notch on the card's edge toward her, at her face: the card's fill, edged as the card is.
fn notch(beside: Beside) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |card: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let (half, length) = (px(NOTCH), px(NOTCH));
            let middle = (card.bottom() - px(NOTCH_HEIGHT)).max(card.top() + half + px(1.));
            // The base a pixel inside the card, over its edge, so the edge breaks for it.
            let inside = px(1.);
            let (edge, out) = match beside {
                Beside::Left => (card.left() + inside, card.left() - length),
                Beside::Right => (card.right() - inside, card.right() + length),
            };
            let one = gpui_kit::point(edge, middle - half);
            let tip = gpui_kit::point(out, middle);
            let two = gpui_kit::point(edge, middle + half);
            let mut fill = gpui_kit::PathBuilder::fill();
            fill.move_to(one);
            fill.line_to(tip);
            fill.line_to(two);
            fill.close();
            if let Ok(path) = fill.build() {
                window.paint_path(path, chrome::floating_surface());
            }
            let mut stroke = gpui_kit::PathBuilder::stroke(px(1.));
            stroke.move_to(one);
            stroke.line_to(tip);
            stroke.line_to(two);
            if let Ok(path) = stroke.build() {
                window.paint_path(path, chrome::line::control());
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
