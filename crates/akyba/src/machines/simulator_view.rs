//! The live screen of the iOS simulator a pane's agent may use, in its own card beside that pane: read
//! from the simulator itself (`simctl io`, never the Mac's screen) a few times a second. Where
//! the agent's finger goes shows as it happens: a tap as a blue ring that fades, a swipe as a short
//! blue line ending in one. The person can use it too: a click taps, a drag swipes, and with the tab
//! focused the keys type.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use akyba_core::machines::simulator::Mark;
use akyba_core::phone::simulators::{Input, Simulator};
use akyba_design::{color, space};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseUpEvent, ParentElement as _, PathBuilder, Pixels, Point, Render, RenderImage,
    Styled as _, Task, Window, canvas, div, point, px,
};

use crate::chrome;
use crate::theme::TypeScale as _;
use crate::theme::{self, len};
use akyba_design::text;

/// How often the screen is read again; a frame the same as the last isn't shown again.
const EVERY: Duration = Duration::from_millis(200);
/// How long "Saved to Downloads" stays.
const NOTICE: Duration = Duration::from_secs(8);
/// How long a mark stays, fading.
pub const FADES: Duration = Duration::from_millis(1200);
/// A tap's ring, in the panel's pixels.
const RING: f32 = 14.;
/// How wide a linked Mac's screens are sent, in pixels.
const LINKED_WIDTH: u32 = 900;

/// Where a shown simulator's screen comes from and where its touches go: this Mac's own, through
/// the helper, or a linked Mac's, through the link (its screens as JPEG, its touches as messages).
enum Source {
    Local(crate::machines::simulator::Fingers),
    Linked { machine: u64, udid: String },
}

impl Source {
    /// This Mac's simulator `udid`, and what its helper says when an input doesn't work.
    fn local(udid: String) -> (Self, async_channel::Receiver<String>) {
        let (fingers, failures) = crate::machines::simulator::Fingers::start(udid);
        (Self::Local(fingers), failures)
    }

    fn send(&self, input: Input, cx: &mut App) {
        match self {
            Self::Local(fingers) => fingers.send(input),
            Self::Linked { machine, udid } => crate::machines::touch_simulator(*machine, udid, input, cx),
        }
    }

    /// Stops a linked Mac sending this simulator's screens; this Mac's own stop with their task.
    fn stop(&self, cx: &mut App) {
        if let Self::Linked { machine, udid } = self {
            crate::machines::unwatch_simulator(*machine, udid, cx);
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
    /// How wide the room under the panel's row is, as last painted: whether the controls under the
    /// screen have room for their words.
    room: Rc<Cell<Pixels>>,
    /// Where a press went down, in the simulator's points, and when.
    pressed: Option<((f64, f64), Instant)>,
    focus: FocusHandle,
    /// Reads the screen while the tab is open.
    reading: Option<Task<()>>,
    /// Hears why an input didn't work.
    failures: Option<Task<()>>,
    /// Draws the marks again while they fade.
    fading: Option<Task<()>>,
    /// The newest frame as it came (this Mac's PNG, a linked Mac's JPEG), for a screenshot.
    encoded: Option<(Arc<Vec<u8>>, image::ImageFormat)>,
    /// The last screenshot saved, while its notice shows.
    saved: Option<std::path::PathBuf>,
    /// Takes the notice away after a while.
    notice: Option<Task<()>>,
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
            encoded: None,
            saved: None,
            notice: None,
        };
        // A linked Mac stops sending screens nobody here shows.
        cx.on_release(|this, cx| {
            if let Some(source) = this.source.take() {
                source.stop(cx);
            }
        })
        .detach();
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
        self.encoded = None;
        self.saved = None;
        self.marks.clear();
        self.said = None;
        self.simulator = simulator;
        if let Some(source) = self.source.take() {
            source.stop(cx);
        }
        self.failures = None;
        self.reading = None;
        let Some(simulator) = &self.simulator else {
            cx.notify();
            return;
        };
        let udid = simulator.udid.clone();
        if let Some(machine) = simulator.machine {
            self.source = Some(Source::Linked { machine, udid: udid.clone() });
            self.reading = Some(Self::read_linked(machine, &udid, cx));
            cx.notify();
            return;
        }
        let (source, failures) = Source::local(udid.clone());
        self.source = Some(source);
        if !crate::spike::simulator_waiting() {
            self.reading = Some(Self::read_local(udid, cx));
        }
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
                        match crate::machines::simulator::screen_now(&target) {
                            Ok(png) if previous.as_ref() == Some(&png) => (Ok(None), Some(png)),
                            Ok(png) => (
                                decode(&png, image::ImageFormat::Png).map(|frame| Some((frame, png.clone()))),
                                Some(png),
                            ),
                            Err(why) => (Err(why), previous),
                        }
                    })
                    .await;
                last = kept;
                let shown = this.update(cx, |this, cx| match taken {
                    Ok(Some((frame, png))) => this.new_frame(frame, (png, image::ImageFormat::Png), cx),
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

    /// A linked Mac's simulator `udid`: its screens come through the link as JPEG, each decoded off
    /// the main thread into a frame ready to draw.
    fn read_linked(machine: u64, udid: &str, cx: &mut Context<Self>) -> Task<()> {
        // Twice the panel's widest, for a sharp screen at 2x without sending more than is drawn.
        let frames = crate::machines::watch_simulator(machine, udid, Some(LINKED_WIDTH), cx);
        cx.spawn(async move |this, cx| {
            while let Ok(jpeg) = frames.recv().await {
                let decoded = cx
                    .background_spawn(async move { decode(&jpeg, image::ImageFormat::Jpeg).map(|frame| (frame, jpeg)) })
                    .await;
                let shown = this.update(cx, |this, cx| match decoded {
                    Ok((frame, jpeg)) => this.new_frame(frame, (jpeg, image::ImageFormat::Jpeg), cx),
                    Err(why) => {
                        this.said = Some(why);
                        cx.notify();
                    }
                });
                if shown.is_err() {
                    break;
                }
            }
        })
    }

    fn new_frame(&mut self, frame: Arc<RenderImage>, encoded: (Vec<u8>, image::ImageFormat), cx: &mut Context<Self>) {
        self.encoded = Some((Arc::new(encoded.0), encoded.1));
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

    fn press(&self, input: Input, cx: &mut App) {
        if let Some(source) = &self.source {
            source.send(input, cx);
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
            self.press(Input::Tap { x, y }, cx);
        } else {
            let duration = at.elapsed().as_secs_f64().clamp(0.1, 2.);
            self.press(Input::Swipe { x, y, x2, y2, duration: Some(duration) }, cx);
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
        self.press(Input::Type { text }, cx);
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
        self.press(Input::Button { button: akyba_core::phone::simulators::Button::Home }, cx);
        cx.notify();
    }

    /// Presses the simulator's side button: locks it, or wakes it when locked.
    pub fn lock(&mut self, cx: &mut Context<Self>) {
        self.press(Input::Button { button: akyba_core::phone::simulators::Button::Lock }, cx);
        cx.notify();
    }

    /// Whether a screen has come yet: until then there's nothing to press or picture.
    pub fn has_screen(&self) -> bool {
        self.frame.is_some()
    }

    /// Whether keys go to the simulator now.
    pub fn is_typing(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Has the keys go to the simulator, as a click on its screen does.
    pub fn type_into(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// How wide the room under the panel's row was last painted; none before it was.
    pub fn room(&self) -> Option<Pixels> {
        Some(self.room.get()).filter(|width| *width > px(0.))
    }

    /// The last screenshot saved, while its notice shows.
    pub fn saved(&self) -> Option<&std::path::Path> {
        self.saved.as_deref()
    }

    /// Saves the screen as it is now to Downloads, as a PNG named as macOS names its screenshots,
    /// and puts it on the clipboard; the panel says where it went. Written off the main thread.
    pub fn screenshot(&mut self, cx: &mut Context<Self>) {
        let (Some(simulator), Some((bytes, format))) = (&self.simulator, self.encoded.clone()) else { return };
        let name = simulator.name.clone();
        let task = cx.background_spawn(async move {
            let png = if format == image::ImageFormat::Png {
                bytes.as_ref().clone()
            } else {
                let picture =
                    image::load_from_memory_with_format(&bytes, format).map_err(|_| "The screen couldn't be read.")?;
                let mut png = Vec::new();
                picture
                    .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                    .map_err(|_| "The screenshot couldn't be made.")?;
                png
            };
            let downloads = std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .ok_or("Downloads couldn't be found.")?
                .join("Downloads");
            let stamp = std::process::Command::new("/bin/date")
                .arg("+%Y-%m-%d at %H.%M.%S")
                .output()
                .ok()
                .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
                .unwrap_or_default();
            let path =
                akyba_core::machines::simulator::screenshot_file(&downloads, &name, &stamp, std::path::Path::exists);
            std::fs::write(&path, &png).map_err(|_| "The screenshot couldn't be saved to Downloads.")?;
            Ok::<_, &'static str>((path, png))
        });
        cx.spawn(async move |this, cx| {
            let done = task.await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok((path, png)) => {
                        let picture = gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, png);
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_image(&picture));
                        this.saved = Some(path);
                        // The notice stays long enough to reach Show in Finder, then goes.
                        this.notice = Some(cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(NOTICE).await;
                            let _ = this.update(cx, |this, cx| {
                                this.saved = None;
                                cx.notify();
                            });
                        }));
                    }
                    Err(why) => this.said = Some(why.to_owned()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// A screen (this Mac's PNG, a linked Mac's JPEG) as GPUI draws it: its pixels in BGRA.
fn decode(bytes: &[u8], format: image::ImageFormat) -> Result<Arc<RenderImage>, String> {
    let mut pixels = image::load_from_memory_with_format(bytes, format)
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

impl Render for SimulatorView {
    #[profiling::function]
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
        let marks: Vec<(Mark, f32)> = self
            .marks
            .iter()
            .map(|(mark, at)| (*mark, 1. - at.elapsed().as_secs_f32() / FADES.as_secs_f32()))
            .filter(|(_, left)| *left > 0.)
            .collect();
        // The screen is placed as it's painted, from the bounds this frame gives it: never from a
        // size learned a frame before, which a frame nothing redraws would keep.
        let mut body = div().id("simulator-screen").relative().flex_1().min_h_0().size_full().child(screen_layer(
            self.frame.clone(),
            marks,
            (simulator.width, simulator.height),
            Rc::clone(&self.screen),
            Rc::clone(&self.room),
        ));
        // Why none comes is said under the panel's head.
        if self.frame.is_none() && self.said.is_none() {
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

/// The screen, its hairline and the agent's marks, painted where they fit in this frame's bounds:
/// as large as fits clear of the card's padding, centred to the pixel. Where it went is kept in
/// `placed`, for turning a click into the simulator's points.
fn screen_layer(
    frame: Option<Arc<RenderImage>>,
    marks: Vec<(Mark, f32)>,
    simulator: (f64, f64),
    placed: Rc<Cell<Bounds<Pixels>>>,
    room: Rc<Cell<Pixels>>,
) -> impl IntoElement {
    let blue = theme::color(color::BLUE);
    let edge = chrome::line::inside();
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
            room.set(bounds.size.width);
            let room = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            // Clear of the card's padding, and of the hairline's own point.
            let Some((x, y, width, height)) =
                akyba_core::machines::simulator::fit(room, simulator, space::SPACE_1 + 1.)
            else {
                return;
            };
            let origin = point(bounds.origin.x.floor() + px(x), bounds.origin.y.floor() + px(y));
            let screen = Bounds::new(origin, gpui_kit::size(px(width), px(height)));
            placed.set(screen);
            let Some(frame) = &frame else { return };
            // A hairline round the screen, so a light app's edge reads against a light panel.
            let around = Bounds::new(
                point(origin.x - px(1.), origin.y - px(1.)),
                gpui_kit::size(px(width + 2.), px(height + 2.)),
            );
            window.paint_quad(gpui_kit::outline(around, edge, gpui_kit::BorderStyle::Solid));
            let _ = window.paint_image(screen, screen, 0.0.into(), Arc::clone(frame), 0, false);
            let scale = width / f32::max(1., to_f32(simulator.0));
            let at = |x: f64, y: f64| point(origin.x + px(to_f32(x) * scale), origin.y + px(to_f32(y) * scale));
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
    .size_full()
}
