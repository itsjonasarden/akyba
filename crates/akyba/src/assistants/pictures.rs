//! The pictures of the assistants on screen, moving. They're a view of their own, drawn over the
//! window's: their frames all change on one clock, and this view is drawn again only when one of them
//! shows another image, the rest of the window reused as it was. So four of them cost about what one
//! does, one that holds still costs nothing, and none costs a redraw of the panes. They stand still
//! while the window is behind others, hidden or covered, or macOS asks for less motion.

use std::time::{Duration, Instant};

use gpui_kit::{
    Context, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Task, Window, div, img, px,
};

use super::corner::STANDS;
use super::sprites::{self, Picture};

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
    /// What draws the next change.
    next: Option<Task<()>>,
    /// Over every app (an assistant on the Mac), where they move also while Akyba is behind.
    over_apps: bool,
    _active: Subscription,
}

impl Pictures {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let active = cx.observe_window_activation(window, |_, _, cx| cx.notify());
        Self { shows: Vec::new(), clock: Instant::now(), next: None, over_apps: false, _active: active }
    }

    /// For an assistant's window on the Mac, which is seen whichever app is in front.
    pub fn over_apps(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { over_apps: true, ..Self::new(window, cx) }
    }

    /// What shows from now on. Called as the window is drawn, before this view is.
    pub fn show(&mut self, shows: Vec<Shows>, cx: &mut Context<Self>) {
        if self.shows != shows {
            self.shows = shows;
            cx.notify();
        }
    }

    fn moves(&self, window: &Window) -> bool {
        (self.over_apps || window.is_window_active() || crate::spike::in_front()) && !crate::shell::less_motion()
    }

    /// Draws this view again when the first of the pictures shows another image, not before. Set as it's
    /// drawn, so while the window is hidden or covered, and nothing is, no picture asks for more.
    fn wait(&mut self, change: Option<Duration>, window: &Window, cx: &mut Context<Self>) {
        self.next = change.filter(|_| self.moves(window)).map(|change| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(change).await;
                let _ = this.update(cx, |_, cx| {
                    profiling::scope!("assistant pictures: next image");
                    cx.notify();
                });
            })
        });
    }
}

impl Render for Pictures {
    #[profiling::function]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let still = crate::shell::less_motion();
        let mut change: Option<Duration> = None;
        let mut layer = div().absolute().top_0().left_0().size_full();
        for one in &self.shows {
            let (played, round) = match one.since {
                Some(since) => (since.elapsed(), one.picture == Picture::Drag),
                // Always the same frame while still, whatever has the window drawn again.
                None if still => (Duration::ZERO, true),
                None => (self.clock.elapsed(), true),
            };
            if let Some((frame, next)) = sprites::frame(&one.persona, one.picture, STANDS, scale, (played, round), cx) {
                change = change.into_iter().chain(next).min();
                // Down by the empty rows under its feet, so they're on the line it stands on.
                let under = sprites::under(&one.persona, one.picture, STANDS, scale, still && one.since.is_none(), cx);
                layer = layer.child(
                    div()
                        .absolute()
                        .left(px(one.at[0]))
                        .top(px(one.at[1] + under))
                        .size(px(STANDS))
                        .child(img(frame).size_full()),
                );
            }
        }
        self.wait(change, window, cx);
        layer
    }
}
