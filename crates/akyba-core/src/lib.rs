//! Akyba's logic without any UI: the terminal grid as data, the agents it runs (Claude Code, Codex)
//! and what each is doing, how to read the signals they send to their terminals, and the file tree with its git state. Everything
//! here is unit-tested.

pub mod agents;
pub mod dbt;
pub mod devices;
pub mod files;
pub mod format;
pub mod git;
pub mod grid;
pub mod identity;
pub mod lsp;
pub mod machines;
pub mod onboarding;
pub mod phone;
pub mod ports;
pub mod program_status;
pub mod schema;
pub mod servers;
pub mod shared_env;
pub mod shell_env;
pub mod simulator;
pub mod tracker;
pub mod transfer;
pub mod whats_new;
