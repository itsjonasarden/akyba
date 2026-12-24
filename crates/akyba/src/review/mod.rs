//! The Review page: a branch's changes, read in the order an agent's guide gives them, with what a
//! second agent found and what you mean to tell the author, in the middle of the window while it's
//! open. `page` holds what it shows and does, `view` draws its middle, `nav` its sidebar and
//! `send` its side panel; `source` is where its data comes from, `fake` a made-up review for spikes.

pub mod diff;
pub mod fake;
pub mod nav;
pub mod page;
pub mod send;
pub mod source;
pub mod view;

pub use page::{ReviewEvent, ReviewPage, SendTarget};

gpui_kit::actions!(
    akyba,
    [
        /// Opens the review of the branch in front: the focused pane's, else the sidebar's.
        ReviewBranch,
        /// Leaves the review for the agents' grid, keeping its place.
        BackToAgents,
    ]
);

/// Esc goes back to the agents while the review has the keyboard.
pub fn bind_keys(cx: &mut gpui_kit::App) {
    cx.bind_keys([gpui_kit::KeyBinding::new("escape", BackToAgents, Some("ReviewPage"))]);
}
