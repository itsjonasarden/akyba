//! The Review page: a branch's changes, read in the order an agent's guide gives them, with what a
//! second agent found and what you mean to tell the author, in the middle of the window while it's
//! open. `page` holds what it shows and does, `view` draws its middle, `nav` its sidebar and
//! `send` its side panel; `source` is where its data comes from, `fake` a made-up review for spikes,
//! `outbox` where what's sent waits for its agent.

pub mod diff;
pub mod fake;
pub mod nav;
pub mod outbox;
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
        /// Esc in the review: closes its open menu or box, else goes back to the agents.
        EscapeReview,
    ]
);

/// Esc goes back to the agents whenever the review is in front, wherever in it you clicked last:
/// bound on the window's workspace while it shows the review. A menu, a dialog or a field with its
/// own Esc keeps it.
pub fn bind_keys(cx: &mut gpui_kit::App) {
    cx.bind_keys([gpui_kit::KeyBinding::new("escape", EscapeReview, Some("Workspace && reviewing"))]);
}
