//! The pictures of the assistants on screen, moving. They're a view of their own, drawn over the
//! window's: their frames all change on one clock, a frame of the art at a time (ten a second), and
//! a change draws this view alone, the rest of the window reused as it was. So four of them cost
//! about what one does, and none costs a redraw of the panes. They stand still while the window is
//! behind others or macOS asks for less motion.

use std::time::{Duration, Instant};

use gpui_kit::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Task, Window, div, img, px,
};

use super::corner::STANDS;
use super::sprites::{self, Picture};

/// How long a frame shows when its picture isn't read yet.
const FRAME: Duration = Duration::from_millis(100);

/// One picture: whose, which, where, and when it started, or `None` for one that goes round on the
/// clock they share.
#[derive(Clone, PartialEq)]
pub struct Shows {
    pub persona: String,
    pub picture: Picture,
    pub at: [f32; 2],
    pub since: Option<Instant>,
}

pub struct Pictures {
    shows: Vec<Shows>,
    clock: Instant,
    ticking: Option<Task<()>>,
    _active: Subscription,
}

impl Pictures {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let active = cx.observe_window_activation(window, Self::tick);
        Self { shows: Vec::new(), clock: Instant::now(), ticking: None, _active: active }
    }

    /// What shows from now on. Called as the window is drawn, before this view is.
    pub fn show(&mut self, shows: Vec<Shows>, window: &mut Window, cx: &mut Context<Self>) {
        if self.shows != shows {
            self.shows = shows;
            cx.notify();
        }
        self.tick(window, cx);
    }

    fn moves(&self, window: &Window) -> bool {
        !self.shows.is_empty()
            && (window.is_window_active() || crate::spike::in_front())
            && !crate::shell::less_motion()
    }

    /// How long until a frame changes: a whole one of the quickest picture, on the shared clock.
    fn until_next(&self, window: &Window, cx: &Context<Self>) -> Duration {
        let scale = window.scale_factor();
        let frames =
            self.shows.iter().filter_map(|one| sprites::frame_time(&one.persona, one.picture, STANDS, scale, cx));
        let frame = frames.min().unwrap_or(FRAME).max(Duration::from_millis(20));
        let into = self.clock.elapsed().as_nanos() % frame.as_nanos();
        frame.saturating_sub(Duration::from_nanos(u64::try_from(into).unwrap_or(0)))
    }

    /// Keeps the frames changing while something moves; stops by itself once nothing does.
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.ticking.is_some() || !self.moves(window) {
            return;
        }
        let mut wait = self.until_next(window, cx);
        self.ticking = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(wait).await;
                let next = this.update_in(cx, |this, window, cx| {
                    if this.moves(window) {
                        cx.notify();
                        return Some(this.until_next(window, cx));
                    }
                    this.ticking = None;
                    None
                });
                let Ok(Some(next)) = next else { return };
                wait = next;
            }
        }));
    }
}

impl Render for Pictures {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let still = crate::shell::less_motion();
        let mut layer = div().absolute().top_0().left_0().size_full();
        for one in &self.shows {
            let (played, round) = match one.since {
                Some(since) => (since.elapsed(), one.picture == Picture::Drag),
                // Always the same frame while still, whatever has the window drawn again.
                None if still => (Duration::ZERO, true),
                None => (self.clock.elapsed(), true),
            };
            if let Some(frame) = sprites::frame(&one.persona, one.picture, STANDS, scale, (played, round), cx) {
                layer = layer.child(
                    div()
                        .absolute()
                        .left(px(one.at[0]))
                        .top(px(one.at[1]))
                        .size(px(STANDS))
                        .child(img(frame).size_full()),
                );
            }
        }
        layer
    }
}
