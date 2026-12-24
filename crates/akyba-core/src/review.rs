//! The Review page's logic: a branch's changes read as a review, what you tick and write while you
//! read, and what a second agent finds. See `model` for the data; the Mac's page and the phone both
//! draw from here.

pub mod addressed;
pub mod delivery;
pub mod files;
pub mod github;
pub mod model;
pub mod scope;
pub mod store;
pub mod turns;

pub use model::*;
