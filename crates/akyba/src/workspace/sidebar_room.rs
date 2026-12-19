//! The sidebar's room for the sections that grow with what they hold: the groups, the files (or
//! changes) and the pull requests. Each frame they report the height they were given; the next
//! frame shares that room out again by what each wants (`akyba_core::sidebar::split`).

use std::rc::Rc;

use akyba_core::sidebar::{self, Sections};
use gpui_kit::{IntoElement, Pixels, Styled as _, px};

/// One of the sections that share the room.
#[derive(Clone, Copy)]
pub enum Section {
    Groups,
    Files,
    PullRequests,
}

/// The heights the sections were drawn at last, read by the next frame. Shared with the probes
/// drawn in them, which update it after layout.
#[derive(Clone, Default)]
pub struct SidebarRoom(Rc<std::cell::Cell<[f32; 3]>>);

impl SidebarRoom {
    /// An unseen box over its parent (which has to be `relative`) that reports the parent's
    /// height for `section`, and redraws the window when it changed, so the share follows a
    /// window being resized or a section folding.
    pub fn probe(&self, section: Section) -> impl IntoElement {
        let room = self.0.clone();
        gpui_kit::canvas(
            move |bounds, window, _| {
                let mut heights = room.get();
                let height = f32::from(bounds.size.height);
                if (heights[section as usize] - height).abs() > 0.5 {
                    heights[section as usize] = height;
                    room.set(heights);
                    window.refresh();
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// A section not drawn this frame (folded, or gone) holds no room.
    pub fn forget(&self, section: Section) {
        let mut heights = self.0.get();
        heights[section as usize] = 0.;
        self.0.set(heights);
    }

    /// The most each section is given this frame, out of the room they had together last frame;
    /// `None` before the first frame has measured it.
    pub fn heights(&self, wants: Sections) -> Option<Sections> {
        let room: f32 = self.0.get().iter().sum();
        (room > 0.).then(|| sidebar::split(room, wants))
    }
}

/// A height for a section's list from `split`, as GPUI takes it.
pub fn at_most(height: f32) -> Pixels {
    px(height.max(0.))
}
