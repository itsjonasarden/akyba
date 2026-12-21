//! The personas' moving pictures: twelve creatures, nine pictures each (six moods and the three of
//! being carried), drawn by hand on a 64-pixel grid. They are drawn pixelated, every pixel of the
//! art a block of the screen's, never blurred: the GPU samples images smoothly, so each picture is
//! scaled here, nearest neighbour, to exactly the screen pixels it covers, and drawn one to one.
//! Decoding and scaling happen off the main thread, once per picture and size.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use akyba_core::assistants::persona::{self, Mood};
use gpui_kit::{App, AppContext as _, Global, RenderImage};
use image::{AnimationDecoder as _, Frame, RgbaImage};

/// The art's grid: every picture is this many pixels square.
const GRID: u32 = 64;

/// A picture beside the six moods: the three of being picked up, carried and set down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Picture {
    Mood(Mood),
    Pickup,
    Drag,
    Land,
}

impl Picture {
    fn name(self) -> &'static str {
        match self {
            Self::Mood(mood) => mood.picture(),
            Self::Pickup => "Pickup",
            Self::Drag => "Drag",
            Self::Land => "Land",
        }
    }
}

/// Every picture's file, in each persona's order: the moods, then Pickup, Drag and Land.
macro_rules! pictures {
    ($name:literal) => {
        [
            include_bytes!(concat!("../../assets/assistants/", $name, "/", $name, "-Working.gif")).as_slice(),
            include_bytes!(concat!("../../assets/assistants/", $name, "/", $name, "-Needs-you.gif")).as_slice(),
            include_bytes!(concat!("../../assets/assistants/", $name, "/", $name, "-Brief-ready.gif")).as_slice(),
            include_bytes!(concat!("../../assets/assistants/", $name, "/", $name, "-Done.gif")).as_slice(),
            include_bytes!(concat!("../../assets/assistants/", $name, "/", $name, "-Off-duty.gif")).as_slice(),
            include_bytes!(concat!("../../assets/assistants/", $name, "/", $name, "-Sleeping.gif")).as_slice(),
            include_bytes!(concat!("../../assets/assistants/", $name, "/", $name, "-Pickup.gif")).as_slice(),
            include_bytes!(concat!("../../assets/assistants/", $name, "/", $name, "-Drag.gif")).as_slice(),
            include_bytes!(concat!("../../assets/assistants/", $name, "/", $name, "-Land.gif")).as_slice(),
        ]
    };
}

/// The files, persona by persona in `persona::PERSONAS`' order.
const FILES: [[&[u8]; 9]; 12] = [
    pictures!("Yin"),
    pictures!("Spool"),
    pictures!("Ping"),
    pictures!("Cache"),
    pictures!("Tab"),
    pictures!("Socket"),
    pictures!("Byte"),
    pictures!("Relay"),
    pictures!("Reel"),
    pictures!("Chip"),
    pictures!("Amp"),
    pictures!("Null"),
];

/// A picture's file.
fn file(persona_key: &str, picture: Picture) -> &'static [u8] {
    let persona = persona::PERSONAS.iter().position(|known| known.key == persona_key).unwrap_or(0);
    let index = match picture {
        Picture::Mood(Mood::Working) => 0,
        Picture::Mood(Mood::NeedsYou) => 1,
        Picture::Mood(Mood::BriefReady) => 2,
        Picture::Mood(Mood::Done) => 3,
        Picture::Mood(Mood::OffDuty) => 4,
        Picture::Mood(Mood::Sleeping) => 5,
        Picture::Pickup => 6,
        Picture::Drag => 7,
        Picture::Land => 8,
    };
    FILES[persona][index]
}

/// What's wanted of a picture: whose, which, how many screen pixels square, and whether only its
/// first frame, cropped to the creature (a portrait, in lists).
type Key = (&'static str, Picture, u32, bool);

/// The pictures decoded so far, and those on their way.
#[derive(Default)]
struct Sprites {
    ready: HashMap<Key, Arc<RenderImage>>,
    coming: HashSet<Key>,
    /// The pictures of those on screen, whose frames change on a clock of Akyba's.
    moving: HashMap<Key, Arc<Moving>>,
    moving_coming: HashSet<Key>,
}

/// A picture as its frames, each an image of its own with how long it shows.
struct Moving {
    frames: Vec<(Arc<RenderImage>, Duration)>,
    length: Duration,
}

impl Moving {
    /// Which frame shows once it has played for `played`: round and round, or staying on its last.
    fn at(&self, played: Duration, round: bool) -> usize {
        let last = self.frames.len() - 1;
        if self.length.is_zero() || (!round && played >= self.length) {
            return if round { 0 } else { last };
        }
        let mut left =
            u64::try_from(played.as_nanos() % self.length.as_nanos()).map_or(Duration::ZERO, Duration::from_nanos);
        for (index, (_, shows)) in self.frames.iter().enumerate() {
            if left < *shows {
                return index;
            }
            left -= *shows;
        }
        last
    }
}

impl Global for Sprites {}

/// `persona`'s `picture`, moving, `points` square on a screen of `scale`: `None` the first time,
/// while it's decoded; the window is drawn again once it's there.
pub fn picture(persona_key: &str, picture: Picture, points: f32, scale: f32, cx: &mut App) -> Option<Arc<RenderImage>> {
    get((persona::find(persona_key).key, picture, device(points, scale), false), cx)
}

/// `persona`'s portrait: the first frame of its caught-up picture, cropped to the creature, still.
pub fn portrait(persona_key: &str, points: f32, scale: f32, cx: &mut App) -> Option<Arc<RenderImage>> {
    get((persona::find(persona_key).key, Picture::Mood(Mood::Done), device(points, scale), true), cx)
}

fn known(persona_key: &str, picture: Picture, points: f32, scale: f32, cx: &App) -> Option<Arc<Moving>> {
    let key = (persona::find(persona_key).key, picture, device(points, scale), false);
    cx.try_global::<Sprites>()?.moving.get(&key).cloned()
}

/// How long `picture` takes to play once, when it's been decoded at that size.
pub fn length(persona_key: &str, picture: Picture, points: f32, scale: f32, cx: &App) -> Option<Duration> {
    Some(known(persona_key, picture, points, scale, cx)?.length)
}

/// How long the quickest of `picture`'s frames shows, when it's been decoded at that size.
pub fn frame_time(persona_key: &str, picture: Picture, points: f32, scale: f32, cx: &App) -> Option<Duration> {
    known(persona_key, picture, points, scale, cx)?.frames.iter().map(|(_, shows)| *shows).min()
}

/// The frame of `persona`'s `picture` after it has played for a while (`played`, and whether it goes
/// round or stays on its last): `None` while it's decoded; the window is drawn again once it's there.
pub fn frame(
    persona_key: &str,
    picture: Picture,
    points: f32,
    scale: f32,
    (played, round): (Duration, bool),
    cx: &mut App,
) -> Option<Arc<RenderImage>> {
    let moving = read_ahead(persona_key, picture, points, scale, cx)?;
    moving.frames.get(moving.at(played, round)).map(|(image, _)| image.clone())
}

/// Has a picture's frames decoded, so they're there when it's shown.
pub fn prepare(persona_key: &str, picture: Picture, points: f32, scale: f32, cx: &mut App) {
    let _ = read_ahead(persona_key, picture, points, scale, cx);
}

fn read_ahead(persona_key: &str, picture: Picture, points: f32, scale: f32, cx: &mut App) -> Option<Arc<Moving>> {
    let key: Key = (persona::find(persona_key).key, picture, device(points, scale), false);
    let sprites = cx.default_global::<Sprites>();
    if let Some(moving) = sprites.moving.get(&key) {
        return Some(moving.clone());
    }
    if sprites.moving_coming.insert(key) {
        let decoding = cx.background_spawn(async move {
            let frames = decode_frames(file(key.0, key.1), key.2, false)?;
            let frames: Vec<_> = frames
                .into_iter()
                .map(|frame| {
                    let shows = Duration::from(frame.delay());
                    (Arc::new(RenderImage::new(vec![frame])), shows)
                })
                .collect();
            let length = frames.iter().map(|(_, shows)| *shows).sum();
            Ok::<_, String>(Moving { frames, length })
        });
        cx.spawn(async move |cx| {
            let decoded = decoding.await;
            cx.update(|cx| {
                let sprites = cx.default_global::<Sprites>();
                sprites.moving_coming.remove(&key);
                match decoded {
                    Ok(moving) => {
                        sprites.moving.insert(key, Arc::new(moving));
                        cx.refresh_windows();
                    }
                    Err(error) => eprintln!("Assistants: {} couldn't be read: {error}", key.1.name()),
                }
            });
        })
        .detach();
    }
    None
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a picture is a few hundred pixels")]
fn device(points: f32, scale: f32) -> u32 {
    (points * scale).round().max(1.) as u32
}

fn get(key: Key, cx: &mut App) -> Option<Arc<RenderImage>> {
    let sprites = cx.default_global::<Sprites>();
    if let Some(image) = sprites.ready.get(&key) {
        return Some(image.clone());
    }
    if sprites.coming.insert(key) {
        let decoding = cx.background_spawn(async move { decode(file(key.0, key.1), key.2, key.3) });
        cx.spawn(async move |cx| {
            let decoded = decoding.await;
            cx.update(|cx| {
                let sprites = cx.default_global::<Sprites>();
                sprites.coming.remove(&key);
                match decoded {
                    Ok(image) => {
                        sprites.ready.insert(key, Arc::new(image));
                        cx.refresh_windows();
                    }
                    Err(error) => eprintln!("Assistants: {} couldn't be read: {error}", key.1.name()),
                }
            });
        })
        .detach();
    }
    None
}

/// A picture as one image that moves by itself.
fn decode(bytes: &[u8], size: u32, still: bool) -> Result<RenderImage, String> {
    decode_frames(bytes, size, still).map(RenderImage::new)
}

/// Decodes a picture and scales each frame to `size` pixels square, nearest neighbour, in the
/// order GPUI draws (BGRA). A portrait (`still`) is the first frame, cropped to a square round
/// what's drawn in it.
fn decode_frames(bytes: &[u8], size: u32, still: bool) -> Result<Vec<Frame>, String> {
    let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    let mut frames: Vec<Frame> = decoder.into_frames().collect_frames().map_err(|error| error.to_string())?;
    if still {
        frames.truncate(1);
    }
    let first = frames.first().ok_or("a picture with no frames")?;
    let area = if still { drawn_square(first.buffer()) } else { (0, 0, GRID.min(first.buffer().width())) };
    let scaled = frames
        .into_iter()
        .map(|frame| {
            let delay = frame.delay();
            let mut pixels = nearest(frame.buffer(), area, size);
            for pixel in pixels.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            Frame::from_parts(pixels, 0, 0, delay)
        })
        .collect::<Vec<_>>();
    Ok(scaled)
}

/// The smallest square, centred on what's drawn, that holds every pixel that isn't clear: its left
/// and top, and its side.
fn drawn_square(image: &RgbaImage) -> (u32, u32, u32) {
    let drawn = image.enumerate_pixels().filter(|(_, _, pixel)| pixel.0[3] > 0);
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, _) in drawn {
        (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
    }
    if left >= right {
        return (0, 0, image.width());
    }
    let side = (right - left).max(bottom - top).min(image.width().min(image.height()));
    let centre = |low: u32, high: u32, room: u32| u32::midpoint(low, high).saturating_sub(side / 2).min(room - side);
    (centre(left, right, image.width()), centre(top, bottom, image.height()), side)
}

/// `area` (left, top, across) of `source`, scaled to `target` pixels square: each pixel takes the art's pixel
/// under its centre, so edges stay sharp.
fn nearest(source: &RgbaImage, (left, top, across): (u32, u32, u32), target: u32) -> RgbaImage {
    RgbaImage::from_fn(target, target, |x, y| {
        let pick = |at: u32| ((2 * at + 1) * across / (2 * target)).min(across - 1);
        *source.get_pixel(left + pick(x), top + pick(y))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every persona has all nine pictures, each a moving one on the art's grid, so none is missing
    /// or drawn blurred at the wrong size.
    #[test]
    fn every_persona_has_its_nine_pictures_on_the_grid() {
        for persona in &persona::PERSONAS {
            for picture in [
                Picture::Mood(Mood::Working),
                Picture::Mood(Mood::NeedsYou),
                Picture::Mood(Mood::BriefReady),
                Picture::Mood(Mood::Done),
                Picture::Mood(Mood::OffDuty),
                Picture::Mood(Mood::Sleeping),
                Picture::Pickup,
                Picture::Drag,
                Picture::Land,
            ] {
                let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(file(persona.key, picture)))
                    .expect("a picture that reads");
                let frames = decoder.into_frames().collect_frames().expect("its frames");
                let name = format!("{}-{}", persona.name, picture.name());
                assert!(!frames.is_empty(), "{name}");
                assert_eq!(frames[0].buffer().dimensions(), (GRID, GRID), "{name}");
            }
        }
    }

    #[test]
    fn a_picture_goes_round_or_stays_on_its_last_frame() {
        let frame = || Arc::new(RenderImage::new(vec![Frame::new(RgbaImage::new(1, 1))]));
        let shows = [50, 100, 50].map(Duration::from_millis);
        let moving =
            Moving { frames: shows.map(|shows| (frame(), shows)).to_vec(), length: Duration::from_millis(200) };
        let at = |millis, round| moving.at(Duration::from_millis(millis), round);
        assert_eq!([at(0, true), at(49, true), at(50, true), at(149, true), at(150, true)], [0, 0, 1, 1, 2]);
        assert_eq!([at(200, true), at(1255, true)], [0, 1], "round again");
        assert_eq!([at(149, false), at(200, false), at(9000, false)], [1, 2, 2], "set down, and still");
    }

    #[test]
    fn scaling_keeps_every_art_pixel_a_sharp_block() {
        // Two pixels across, red then blue, to 7 screen pixels: 3 or 4 of each, never a mix.
        let source =
            RgbaImage::from_fn(2, 2, |x, _| image::Rgba(if x == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }));
        let scaled = nearest(&source, (0, 0, 2), 7);
        let row: Vec<u8> = (0..7).map(|x| scaled.get_pixel(x, 0).0[0]).collect();
        assert_eq!(row, [255, 255, 255, 0, 0, 0, 0]);
    }
}
