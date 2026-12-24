//! The Review page's logic: a branch's changes read as a review, what you tick and write while you
//! read, and what a second agent finds. See `model` for the data; the Mac's page and the phone both
//! draw from here.

pub mod addressed;
pub mod ask;
pub mod asked;
pub mod commits;
pub mod delivery;
pub mod file_list;
pub mod files;
pub mod findings;
pub mod front;
pub mod github;
pub mod guide;
pub mod model;
pub mod moves;
pub mod outline;
pub mod patch;
pub mod pathway;
pub mod room;
pub mod scope;
pub mod sending;
pub mod store;
pub mod turns;

pub use model::*;
