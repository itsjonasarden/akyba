//! The live screen of the iOS simulator a pane's agent may use, in its own card beside that pane: read
//! from the simulator itself (`simctl io`, never the Mac's screen) a few times a second. Where
//! the agent's finger goes shows as it happens: a tap as a blue ring that fades, a swipe as a short
//! blue line ending in one. The person can use it too: a click taps, a drag swipes, and with the tab
//! focused the keys type.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use akyba_core::phone::simulators::{Input, Simulator};
use akyba_core::simulator::Mark;
use akyba_design::{color, space};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseUpEvent, ObjectFit, ParentElement as _, PathBuilder, Pixels, Point, Render,
    RenderImage, Styled as _, StyledImage as _, Task, Window, canvas, div, img, point, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::text;

/// How often the screen is read again; a frame the same as the last isn't shown again.
const EVERY: Duration = Duration::from_millis(200);
/// How long a mark stays, fading.
pub const FADES: Duration = Duration::from_millis(1200);
/// A tap's ring, in the panel's pixels.
const RING: f32 = 14.;

/// Where a shown simulator's screen comes from and where its touches go: this Mac's own, through
/// the helper. One arm for now, so another source (a linked Mac's) is one more arm here.
enum Source {
    Local(crate::simulator::Fingers),
}

impl Source {
    /// This Mac's simulator `udid`, and what its helper says when an input doesn't work.
    fn local(udid: String) -> (Self, async_channel::Receiver<String>) {
        let (fingers, failures) = crate::simulator::Fingers::start(udid);
        (Self::Local(fingers), failures)
    }

    fn send(&self, input: Input) {
        match self {
            Self::Local(fingers) => fingers.send(input),
        }
    }
}

pub struct SimulatorView {
    /// The simulator shown, and the pane it's for; none while the pane has none chosen.
    simulator: Option<Simulator>,
    /// The newest frame, decoded.
    frame: Option<Arc<RenderImage>>,
    marks: Vec<(Mark, Instant)>,
    /// Why the last input or frame didn't work, until the next works.
    said: Option<String>,
    /// Where the screen comes from and the touches go.
    source: Option<Source>,
    /// Where the screen is drawn in the window, for turning a click into the simulator's points.
    screen: Rc<Cell<Bounds<Pixels>>>,
    /// The panel's room, for the next frame.
    room: Rc<Cell<Bounds<Pixels>>>,
    /// Where a press went down, in the simulator's points, and when.
    pressed: Option<((f64, f64), Instant)>,
    focus: FocusHandle,
    /// Reads the screen while the tab is open.
    reading: Option<Task<()>>,
    /// Hears why an input didn't work.
    failures: Option<Task<()>>,
    /// Draws the marks again while they fade.
    fading: Option<Task<()>>,
}

impl SimulatorView {
    pub fn new(simulator: Option<Simulator>, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            simulator: None,
            frame: None,
            marks: Vec::new(),
            said: None,
            source: None,
            screen: Rc::default(),
            room: Rc::default(),
            pressed: None,
            focus: cx.focus_handle(),
            reading: None,
            failures: None,
            fading: None,
        };
        view.show(simulator, cx);
        view
    }

    /// The simulator shown now, by its UDID.
    pub fn udid(&self) -> Option<&str> {
        self.simulator.as_ref().map(|simulator| simulator.udid.as_str())
    }

    /// Shows `simulator` (another pane's, or one chosen anew), or says none is chosen.
    pub fn show(&mut self, simulator: Option<Simulator>, cx: &mut Context<Self>) {
        if self.simulator.as_ref().map(|shown| &shown.udid) == simulator.as_ref().map(|chosen| &chosen.udid) {
            return;
        }
        self.forget_frames(cx);
        self.marks.clear();
        self.said = None;
        self.simulator = simulator;
        self.source = None;
        self.failures = None;
        self.reading = None;
        let Some(simulator) = &self.simulator else {
            cx.notify();
            return;
        };
        let udid = simulator.udid.clone();
        match Source::local(udid.clone()) {
            (source @ Source::Local(_), failures) => {
                self.source = Some(source);
                self.reading = Some(Self::read_local(udid, cx));
                self.failures = Some(cx.spawn(async move |this, cx| {
                    while let Ok(why) = failures.recv().await {
                        if this
                            .update(cx, |this, cx| {
                                this.said = Some(why);
                                cx.notify();
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                }));
            }
        }
        cx.notify();
    }

    /// Reads this Mac's simulator `udid` about every `EVERY`, decoded off the main thread, into
    /// frames ready to draw.
    fn read_local(udid: String, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut last: Option<Vec<u8>> = None;
            loop {
                let started = Instant::now();
                let target = udid.clone();
                let previous = last.take();
                // Read and, when it changed, decoded off the main thread: a frame arrives ready to draw.
                let (taken, kept) = cx
                    .background_spawn(async move {
                        match crate::simulator::screen_now(&target) {
                            Ok(png) if previous.as_ref() == Some(&png) => (Ok(None), Some(png)),
                            Ok(png) => (decode(&png).map(Some), Some(png)),
                            Err(why) => (Err(why), previous),
                        }
                    })
                    .await;
                last = kept;
                let shown = this.update(cx, |this, cx| match taken {
                    Ok(Some(frame)) => this.new_frame(frame, cx),
                    Ok(None) => {}
                    Err(why) => {
                        this.said = Some(why);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
                cx.background_executor().timer(EVERY.saturating_sub(started.elapsed())).await;
            }
        })
    }

    fn new_frame(&mut self, frame: Arc<RenderImage>, cx: &mut Context<Self>) {
        // The frame it replaces leaves the GPU.
        if let Some(gone) = self.frame.replace(frame) {
            cx.drop_image(gone, None);
        }
        if self.said.as_deref().is_some_and(|said| said.contains("isn't running")) {
            self.said = None;
        }
        cx.notify();
    }

    fn forget_frames(&mut self, cx: &mut App) {
        if let Some(gone) = self.frame.take() {
            cx.drop_image(gone, None);
        }
    }

    /// Where an agent's finger went on the simulator shown: drawn, fading.
    pub fn mark(&mut self, mark: Mark, cx: &mut Context<Self>) {
        self.marks.retain(|(_, at)| at.elapsed() < FADES);
        self.marks.push((mark, Instant::now()));
        if self.fading.is_none() {
            // Drawn again as it fades, until nothing is left to fade.
            self.fading = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(33)).await;
                    let fading = this.update(cx, |this, cx| {
                        this.marks.retain(|(_, at)| at.elapsed() < FADES);
                        cx.notify();
                        if this.marks.is_empty() {
                            this.fading = None;
                        }
                        !this.marks.is_empty()
                    });
                    if !matches!(fading, Ok(true)) {
                        break;
                    }
                }
            }));
        }
        cx.notify();
    }

    fn press(&self, input: Input) {
        if let Some(source) = &self.source {
            source.send(input);
        }
    }

    /// A point in the window, in the simulator's points, when it's on its screen.
    fn on_screen(&self, at: Point<Pixels>) -> Option<(f64, f64)> {
        let simulator = self.simulator.as_ref()?;
        let screen = self.screen.get();
        if !screen.contains(&at) || screen.size.width <= px(0.) {
            return None;
        }
        let scale = simulator.width / f64::from(f32::from(screen.size.width));
        let x = f64::from(f32::from(at.x - screen.origin.x)) * scale;
        let y = f64::from(f32::from(at.y - screen.origin.y)) * scale;
        Some((x.clamp(0., simulator.width), y.clamp(0., simulator.height)))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.pressed = self.on_screen(event.position).map(|at| (at, Instant::now()));
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(((x, y), at)) = self.pressed.take() else { return };
        let Some(simulator) = &self.simulator else { return };
        // A release off the screen ends the drag at its edge.
        let screen = self.screen.get();
        let clamped = point(
            event.position.x.clamp(screen.origin.x, screen.origin.x + screen.size.width),
            event.position.y.clamp(screen.origin.y, screen.origin.y + screen.size.height),
        );
        let Some((x2, y2)) = self.on_screen(clamped) else { return };
        // Moved less than a fingertip: a tap.
        if (x2 - x).hypot(y2 - y) < 4. {
            self.press(Input::Tap { x, y });
        } else {
            let duration = at.elapsed().as_secs_f64().clamp(0.1, 2.);
            self.press(Input::Swipe { x, y, x2, y2, duration: Some(duration) });
        }
        let _ = simulator;
        self.said = None;
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.platform || keys.modifiers.control || self.simulator.is_none() {
            return;
        }
        let text = match keys.key.as_str() {
            "enter" => "\n".to_owned(),
            "backspace" => "\u{8}".to_owned(),
            "tab" => "\t".to_owned(),
            _ => match &keys.key_char {
                Some(typed) if !typed.is_empty() => typed.clone(),
                _ => return,
            },
        };
        cx.stop_propagation();
        self.press(Input::Type { text });
    }

    /// Why the last input or frame didn't work, until one works.
    pub fn said(&self) -> Option<&str> {
        self.said.as_deref()
    }

    /// The simulator shown.
    pub fn simulator(&self) -> Option<&Simulator> {
        self.simulator.as_ref()
    }

    /// Presses the simulator's Home button.
    pub fn home(&mut self, cx: &mut Context<Self>) {
        self.press(Input::Button { button: akyba_core::phone::simulators::Button::Home });
        cx.notify();
    }
}

/// A PNG as GPUI draws it: its pixels in BGRA.
fn decode(png: &[u8]) -> Result<Arc<RenderImage>, String> {
    let mut pixels = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|_| "The screen couldn't be read.".to_owned())?
        .into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

impl Focusable for SimulatorView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Where a `width` × `height` screen goes in `room`: as large as fits, in the middle.
fn placed(room: Bounds<Pixels>, width: f64, height: f64) -> Bounds<Pixels> {
    let (room_width, room_height) = (f32::from(room.size.width), f32::from(room.size.height));
    #[expect(clippy::cast_possible_truncation, reason = "a screen's points fit an f32")]
    let ratio = (width / height.max(1.)) as f32;
    let (w, h) = if room_width / room_height.max(1.) > ratio {
        (room_height * ratio, room_height)
    } else {
        (room_width, room_width / ratio.max(0.01))
    };
    // A room already the screen's shape, give or take a point of rounding, is filled: the screen
    // then sits where its room does, to the pixel.
    if (room_width - w).abs() < 1.5 && (room_height - h).abs() < 1.5 {
        return room;
    }
    Bounds::new(
        point(room.origin.x + px((room_width - w) / 2.), room.origin.y + px((room_height - h) / 2.)),
        gpui_kit::size(px(w), px(h)),
    )
}

impl Render for SimulatorView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(simulator) = self.simulator.clone() else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p(len(space::SPACE_4))
                .text_scale(text::LABEL)
                .text_color(theme::color(color::INK_MUTED))
                .child("Choose a simulator for this pane in its ⋯ menu, under Simulator.")
                .into_any_element();
        };
        let room = self.room.get();
        let screen = placed(room, simulator.width, simulator.height);
        self.screen.set(screen);
        let local = Bounds::new(point(screen.origin.x - room.origin.x, screen.origin.y - room.origin.y), screen.size);
        let scale = f32::from(screen.size.width) / f32::max(1., to_f32(simulator.width));
        let marks: Vec<(Mark, f32)> = self
            .marks
            .iter()
            .map(|(mark, at)| (*mark, 1. - at.elapsed().as_secs_f32() / FADES.as_secs_f32()))
            .filter(|(_, left)| *left > 0.)
            .collect();
        let room_cell = Rc::clone(&self.room);
        let mut body = div().id("simulator-screen").relative().flex_1().min_h_0().child(
            // The panel's room, for the next frame; a new size draws that frame now.
            canvas(
                move |bounds, window, _| {
                    if room_cell.get() != bounds {
                        room_cell.set(bounds);
                        window.refresh();
                    }
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_full(),
        );
        if self.frame.is_some() {
            // A hairline round the screen, so a light app's edge reads against a light panel.
            body = body.child(
                div()
                    .absolute()
                    .left(local.origin.x - px(1.))
                    .top(local.origin.y - px(1.))
                    .w(local.size.width + px(2.))
                    .h(local.size.height + px(2.))
                    .border_1()
                    .border_color(chrome::line::inside()),
            );
        }
        if let Some(frame) = self.frame.clone() {
            body = body.child(
                img(frame)
                    .absolute()
                    .left(local.origin.x)
                    .top(local.origin.y)
                    .w(local.size.width)
                    .h(local.size.height)
                    .object_fit(ObjectFit::Fill),
            );
        }
        if self.frame.is_none() {
            body = body.child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_scale(text::LABEL)
                    .text_color(theme::color(color::INK_MUTED))
                    .child("Waiting for the simulator…"),
            );
        }
        body = body.child(marks_layer(marks, scale, local));
        div()
            .id("simulator-view")
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .size_full()
            .on_key_down(cx.listener(Self::key_down))
            .child(
                body.cursor_pointer()
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up)),
            )
            .into_any_element()
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a screen's points fit an f32")]
fn to_f32(value: f64) -> f32 {
    value as f32
}

/// The agent's marks, drawn over the screen at `local` (in the body), `scale` panel pixels to a
/// simulator point.
fn marks_layer(marks: Vec<(Mark, f32)>, scale: f32, local: Bounds<Pixels>) -> impl IntoElement {
    let blue = theme::color(color::BLUE);
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            let at = |x: f64, y: f64| {
                point(bounds.origin.x + px(to_f32(x) * scale), bounds.origin.y + px(to_f32(y) * scale))
            };
            for (mark, left) in &marks {
                let tint = blue.opacity(*left);
                let (end, line) = match *mark {
                    Mark::Tap { x, y } => (at(x, y), None),
                    Mark::Swipe { x, y, x2, y2 } => (at(x2, y2), Some(at(x, y))),
                };
                if let Some(start) = line {
                    let mut path = PathBuilder::stroke(px(2.));
                    path.move_to(start);
                    path.line_to(end);
                    if let Ok(path) = path.build() {
                        window.paint_path(path, tint);
                    }
                }
                // The ring grows a little as it fades, as a touch lifting.
                let radius = px(RING * (1.5 - left * 0.5));
                window.paint_quad(gpui_kit::quad(
                    Bounds::new(point(end.x - radius, end.y - radius), gpui_kit::size(radius * 2., radius * 2.)),
                    radius,
                    gpui_kit::transparent_black(),
                    px(2.),
                    tint,
                    gpui_kit::BorderStyle::Solid,
                ));
            }
        },
    )
    .absolute()
    .left(local.origin.x)
    .top(local.origin.y)
    .w(local.size.width)
    .h(local.size.height)
}
