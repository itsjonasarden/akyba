//! First run: setup and the tour show once, on a Mac where Akyba has never saved its settings.
//! Someone who already uses Akyba (an update, a move from Saturn) has a settings file and never
//! sees them again; Help brings both back on asking.

use std::path::Path;

/// The file whose absence makes a start the first.
pub const SETTINGS_FILE: &str = "settings.json";

/// Whether this start is the first: nothing saved in `data_dir` yet.
#[must_use]
pub fn is_first_run(data_dir: &Path) -> bool {
    !data_dir.join(SETTINGS_FILE).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_mac_gets_setup() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        assert!(is_first_run(dir.path()));
    }

    #[test]
    fn existing_settings_mean_no_setup_and_no_tour() {
        let dir = tempfile::tempdir().expect("a temporary folder");
        std::fs::write(dir.path().join(SETTINGS_FILE), "{}").expect("settings written");
        assert!(!is_first_run(dir.path()));
    }
}
