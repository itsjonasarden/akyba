//! Akyba's logic without any UI: the terminal grid as data, the agents it runs (Claude Code, Codex)
//! and what each is doing, how to read the signals they send to their terminals, and the file tree with its git state. Everything
//! here is unit-tested.

pub mod agents;
pub mod assistants;
pub mod channel;
pub mod editor;
pub mod files;
pub mod format;
pub mod git;
pub mod grid;
pub mod machines;
pub mod notification;
pub mod onboarding;
pub mod phone;
pub mod program_status;
pub mod review;
pub mod sidebar;
pub mod tracker;
pub mod whats_new;
