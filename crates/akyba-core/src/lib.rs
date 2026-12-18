//! Akyba's logic without any UI: the terminal grid as data, the agents it runs (Claude Code, Codex)
//! and what each is doing, how to read the signals they send to their terminals, and the file tree with its git state. Everything
//! here is unit-tested.

pub mod agents;
pub mod clickup;
pub mod dbt;
pub mod devices;
pub mod file_icon;
pub mod files;
pub mod format;
pub mod fuzzy;
pub mod git;
pub mod grid_scroll;
pub mod groups;
pub mod identity;
pub mod image_zoom;
pub mod jira;
pub mod job_screen;
pub mod layout;
pub mod linear;
pub mod linked_actions;
pub mod links;
pub mod lsp;
pub mod machines;
pub mod onboarding;
pub mod phone;
pub mod pictures;
pub mod ports;
pub mod program_status;
pub mod schema;
pub mod selection;
pub mod servers;
pub mod shared_env;
pub mod sharp_icon;
pub mod shell_env;
pub mod shown_path;
pub mod simulator;
pub mod snapshot;
pub mod status_hue;
pub mod status_line;
pub mod titlebar;
pub mod tracker;
pub mod transfer;
pub mod unsaved;
pub mod whats_new;
