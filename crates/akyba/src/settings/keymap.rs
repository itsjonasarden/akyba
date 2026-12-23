//! Akyba's shortcuts: each one's default keys, and the keys the user chose instead in Settings
//! (kept in `settings.json` by the shortcut's id, an empty string for none). Menus, tooltips and the
//! palettes read the keymap, so they follow a change at once.

use std::collections::BTreeMap;

use gpui_kit::{Action, App, KeyBinding, Keystroke, SharedString, Unbind};

use crate::editor::editor_view::{
    CloseAllFiles, CloseFilesToTheLeft, CloseFilesToTheRight, CloseOtherFiles, CloseSavedFiles,
};
use crate::editor::files_view::{NewFile, NewFolder};
use crate::workspace::{
    BestOfN, CloseTab, CommandPalette, CompareAttempts, CreateRecipe, EvenOutPanes, FocusDown, FocusLeft, FocusPane1,
    FocusPane2, FocusPane3, FocusPane4, FocusPane5, FocusPane6, FocusPane7, FocusPane8, FocusPane9, FocusRight,
    FocusUp, GoToFile, NewTab, NextAttention, NextGroup, NextTab, OpenProject, OpenSettings, OpenTicketPicker,
    PreviousGroup, PreviousTab, SaveFile, SearchSessions, SendToSeveral, ShowAssistants, ShowHistory, ShowRoutines,
    ShowWorktrees, SimulatorHome, SimulatorLock, SimulatorScreenshot, SplitDown, SplitRight, StartOnIssue,
    SwitchPaneView, TextBigger, TextReset, TextSmaller, ToggleEditor, ToggleGridScroll, ToggleMaximize,
    TogglePullRequests, ToggleSidebar, ToggleSortByState, ToggleTickets,
};

/// One shortcut a user can change.
pub struct Shortcut {
    /// Its key in `settings.json`.
    pub id: &'static str,
    /// What it does, as Settings lists it.
    pub name: &'static str,
    pub group: &'static str,
    /// The keys it has until the user picks others; the first is the one shown.
    pub keys: &'static [&'static str],
    pub action: fn() -> Box<dyn Action>,
}

macro_rules! shortcut {
    ($id:literal, $name:literal, $group:literal, [$($key:literal),*], $action:expr) => {
        Shortcut { id: $id, name: $name, group: $group, keys: &[$($key),*], action: || Box::new($action) }
    };
}

/// Every shortcut, in the order Settings lists them. Copy, paste and quit stay macOS's own. A few
/// have no keys of their own (`[]`): they're in the menu bar, the palette and their buttons, and
/// anyone can give them some.
pub const SHORTCUTS: &[Shortcut] = &[
    // ⌘T as terminals open a tab; ⌘N makes a file, as editors do.
    shortcut!("go-to-file", "Go to file", "Everyday", ["cmd-p"], GoToFile),
    shortcut!("new-tab", "New terminal", "Everyday", ["cmd-t"], NewTab),
    shortcut!("new-file", "New file", "Everyday", ["cmd-n"], NewFile),
    shortcut!("new-folder", "New folder", "Everyday", ["cmd-alt-n"], NewFolder),
    shortcut!("save", "Save the file", "Everyday", ["cmd-s"], SaveFile),
    shortcut!("close-tab", "Close the pane, or the file you type in", "Everyday", ["cmd-w"], CloseTab),
    // ⌥⌘W as Safari closes the other tabs; ⇧⌘W closes them all, as the window's would.
    shortcut!("close-other-files", "Close the other files", "Everyday", ["cmd-alt-w"], CloseOtherFiles),
    shortcut!("close-all-files", "Close all files", "Everyday", ["cmd-shift-w"], CloseAllFiles),
    shortcut!("open-project", "Add a repository", "Everyday", ["cmd-o"], OpenProject),
    shortcut!("settings", "Settings", "Everyday", ["cmd-,"], OpenSettings),
    shortcut!("split-right", "Split right", "Everyday", ["cmd-d"], SplitRight),
    shortcut!("split-down", "Split down", "Everyday", ["cmd-shift-d"], SplitDown),
    shortcut!("focus-1", "Pane 1", "Everyday", ["cmd-1"], FocusPane1),
    shortcut!("focus-2", "Pane 2", "Everyday", ["cmd-2"], FocusPane2),
    shortcut!("focus-3", "Pane 3", "Everyday", ["cmd-3"], FocusPane3),
    shortcut!("focus-4", "Pane 4", "Everyday", ["cmd-4"], FocusPane4),
    shortcut!("focus-5", "Pane 5", "Everyday", ["cmd-5"], FocusPane5),
    shortcut!("focus-6", "Pane 6", "Everyday", ["cmd-6"], FocusPane6),
    shortcut!("focus-7", "Pane 7", "Everyday", ["cmd-7"], FocusPane7),
    shortcut!("focus-8", "Pane 8", "Everyday", ["cmd-8"], FocusPane8),
    shortcut!("focus-9", "Pane 9", "Everyday", ["cmd-9"], FocusPane9),
    // ⌘+ is ⌘= without shift on most keyboards; both make text bigger.
    shortcut!("text-bigger", "Bigger text", "Everyday", ["cmd-=", "cmd-+"], TextBigger),
    shortcut!("text-smaller", "Smaller text", "Everyday", ["cmd--"], TextSmaller),
    shortcut!("text-reset", "Actual size", "Everyday", ["cmd-0"], TextReset),
    shortcut!("toggle-sidebar", "Sidebar", "Show or hide", ["cmd-b"], ToggleSidebar),
    shortcut!("toggle-editor", "Editor", "Show or hide", ["cmd-e"], ToggleEditor),
    shortcut!("toggle-tickets", "Side panel", "Show or hide", ["cmd-i"], ToggleTickets),
    shortcut!("toggle-pull-requests", "Pull requests", "Show or hide", ["cmd-r"], TogglePullRequests),
    shortcut!("new-agent", "New agent, in a worktree of its own", "Agents", ["cmd-shift-n"], OpenTicketPicker),
    shortcut!("start-on-issue", "New agent on one of your issues", "Agents", ["cmd-shift-i"], StartOnIssue),
    shortcut!("next-attention", "Next agent that needs you", "Agents", ["cmd-shift-a"], NextAttention),
    shortcut!("search-sessions", "Search sessions and resume one", "Agents", ["cmd-shift-r"], SearchSessions),
    shortcut!("best-of-n", "Best of N: one task, several agents", "Agents", ["cmd-shift-b"], BestOfN),
    shortcut!("send-to-several", "Send to several agents", "Agents", ["cmd-shift-m"], SendToSeveral),
    shortcut!("compare-attempts", "Compare attempts", "Agents", ["cmd-shift-c"], CompareAttempts),
    shortcut!("command-palette", "Command palette", "Agents", ["cmd-shift-p"], CommandPalette),
    shortcut!("focus-left", "Pane to the left", "Moving around", ["cmd-alt-left"], FocusLeft),
    shortcut!("focus-right", "Pane to the right", "Moving around", ["cmd-alt-right"], FocusRight),
    shortcut!("focus-up", "Pane above", "Moving around", ["cmd-alt-up"], FocusUp),
    shortcut!("focus-down", "Pane below", "Moving around", ["cmd-alt-down"], FocusDown),
    shortcut!("next-tab", "Next pane", "Moving around", ["cmd-shift-]"], NextTab),
    shortcut!("previous-tab", "Previous pane", "Moving around", ["cmd-shift-["], PreviousTab),
    shortcut!("next-group", "Next group", "Moving around", ["cmd-ctrl-down"], NextGroup),
    shortcut!("previous-group", "Previous group", "Moving around", ["cmd-ctrl-up"], PreviousGroup),
    shortcut!("sort-by-state", "Sort panes by state, on or off", "Moving around", ["cmd-ctrl-s"], ToggleSortByState),
    shortcut!("maximize", "Maximise the pane", "Moving around", ["cmd-shift-enter"], ToggleMaximize),
    // ⌥⌘T: the pane's Terminal, or its conversation; ⇧⌘T reads as reopening a closed tab on a Mac.
    // As Simulator.app's Home; its ⌘S for a screenshot is Save here.
    shortcut!("simulator-home", "Simulator: Home", "Agents", ["cmd-shift-h"], SimulatorHome),
    shortcut!("simulator-lock", "Simulator: lock or wake", "Agents", ["cmd-l"], SimulatorLock),
    shortcut!("simulator-screenshot", "Simulator: screenshot", "Agents", ["cmd-shift-s"], SimulatorScreenshot),
    shortcut!("switch-pane-view", "The agent's terminal or conversation", "Agents", ["cmd-alt-t"], SwitchPaneView),
    shortcut!("history", "History", "No keys by default", [], ShowHistory),
    shortcut!("worktrees", "Worktrees", "No keys by default", [], ShowWorktrees),
    shortcut!("routines", "Automations: agents on a schedule", "No keys by default", [], ShowRoutines),
    shortcut!(
        "assistants",
        "Assistants: they watch your sources and tell you what matters",
        "No keys by default",
        [],
        ShowAssistants
    ),
    shortcut!("worktree-recipe", "Create worktree recipe", "No keys by default", [], CreateRecipe),
    shortcut!("even-out", "Even out the panes", "No keys by default", [], EvenOutPanes),
    shortcut!("scroll-grid", "Scroll panes sideways, on or off", "No keys by default", [], ToggleGridScroll),
    shortcut!("close-files-right", "Close the files to the right", "No keys by default", [], CloseFilesToTheRight),
    shortcut!("close-files-left", "Close the files to the left", "No keys by default", [], CloseFilesToTheLeft),
    shortcut!("close-saved-files", "Close the saved files", "No keys by default", [], CloseSavedFiles),
];

/// The keys `shortcut` has now: the user's choice (none, when they cleared it), else its defaults.
pub fn keys_of(shortcut: &Shortcut, chosen: &BTreeMap<String, String>) -> Vec<String> {
    match chosen.get(shortcut.id) {
        Some(keys) if keys.is_empty() => Vec::new(),
        Some(keys) => vec![keys.clone()],
        None => shortcut.keys.iter().map(|&keys| keys.to_owned()).collect(),
    }
}

/// Binds every shortcut, as the user chose them. Once, as Akyba starts.
pub fn bind(chosen: &BTreeMap<String, String>, cx: &mut App) {
    let bindings: Vec<KeyBinding> = SHORTCUTS
        .iter()
        .flat_map(|shortcut| {
            keys_of(shortcut, chosen).into_iter().filter_map(|keys| binding(&keys, (shortcut.action)(), cx))
        })
        .collect();
    cx.bind_keys(bindings);
}

/// Moves every shortcut `chosen` changes from the keys it came with, for settings that arrive after
/// `bind`.
pub fn bind_changed(chosen: &BTreeMap<String, String>, cx: &mut App) {
    for shortcut in SHORTCUTS.iter().filter(|shortcut| chosen.contains_key(shortcut.id)) {
        rebind(shortcut, &keys_of(shortcut, &BTreeMap::new()), chosen, cx);
    }
}

/// Moves `shortcut` from the keys it had (`before`) to the ones now chosen. GPUI has no way to take
/// one binding out, so the old keys get an `Unbind` for this action, which outranks them.
pub fn rebind(shortcut: &Shortcut, before: &[String], chosen: &BTreeMap<String, String>, cx: &mut App) {
    let name = SharedString::from((shortcut.action)().name());
    let mut bindings: Vec<KeyBinding> =
        before.iter().filter_map(|keys| binding(keys, Box::new(Unbind(name.clone())), cx)).collect();
    bindings.extend(keys_of(shortcut, chosen).iter().filter_map(|keys| binding(keys, (shortcut.action)(), cx)));
    cx.bind_keys(bindings);
}

/// A binding for `keys`, when they parse.
fn binding(keys: &str, action: Box<dyn Action>, cx: &App) -> Option<KeyBinding> {
    KeyBinding::load(keys, action, None, false, None, cx).ok()
}

/// The keys of a keystroke as Akyba stores them (`cmd-shift-n`), or `None` for a lone modifier,
/// which can't be a shortcut.
pub fn keys_for(keystroke: &Keystroke) -> Option<String> {
    let lone_modifier = matches!(keystroke.key.as_str(), "shift" | "control" | "alt" | "platform" | "function" | "");
    let modified = keystroke.modifiers.platform || keystroke.modifiers.control || keystroke.modifiers.alt;
    // A plain letter would stop it being typed anywhere; F-keys and the like can stand alone.
    let plain_typing = !modified && keystroke.key.chars().count() == 1;
    // Akyba stores the Mac's spelling (`cmd-`), whatever GPUI would call the platform key elsewhere.
    (!lone_modifier && !plain_typing).then(|| keystroke.unparse(gpui_kit::OperatingSystem::Mac))
}

/// The other shortcut already on `keys`, if one is.
pub fn taken_by(keys: &str, except: &str, chosen: &BTreeMap<String, String>) -> Option<&'static Shortcut> {
    SHORTCUTS.iter().find(|shortcut| shortcut.id != except && keys_of(shortcut, chosen).iter().any(|k| k == keys))
}

/// `cmd-shift-n` as macOS writes it: ⇧⌘N.
pub fn symbols(keys: &str) -> String {
    let mut text = String::new();
    let mut parts: Vec<&str> = keys.split('-').collect();
    // `cmd--` splits into an empty last part: the key is the minus itself.
    if keys.ends_with("--") {
        parts.truncate(parts.len() - 2);
        parts.push("-");
    }
    let Some((key, modifiers)) = parts.split_last() else { return text };
    // In macOS's own order, as its menus write them: ⌃⌥⇧⌘.
    let mut modifiers = modifiers.to_vec();
    modifiers.sort_by_key(|modifier| match *modifier {
        "ctrl" | "control" => 1,
        "alt" | "option" => 2,
        "shift" => 3,
        "cmd" | "platform" => 4,
        _ => 0,
    });
    for modifier in modifiers {
        text.push_str(match modifier {
            "ctrl" | "control" => "⌃",
            "alt" | "option" => "⌥",
            "shift" => "⇧",
            "cmd" | "platform" => "⌘",
            "fn" | "function" => "fn ",
            other => other,
        });
    }
    let key = match *key {
        "enter" => "↩".to_owned(),
        "left" => "←".to_owned(),
        "right" => "→".to_owned(),
        "up" => "↑".to_owned(),
        "down" => "↓".to_owned(),
        "space" => "Space".to_owned(),
        "tab" => "⇥".to_owned(),
        "escape" => "⎋".to_owned(),
        "backspace" => "⌫".to_owned(),
        other => other.to_uppercase(),
    };
    text.push_str(&key);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_keys_as_macos_does() {
        assert_eq!(symbols("cmd-shift-n"), "⇧⌘N");
        assert_eq!(symbols("cmd--"), "⌘-");
        assert_eq!(symbols("cmd-alt-left"), "⌥⌘←");
        assert_eq!(symbols("cmd-shift-enter"), "⇧⌘↩");
    }

    #[test]
    fn a_choice_replaces_the_defaults_and_an_empty_one_clears_them() {
        let bigger = SHORTCUTS.iter().find(|shortcut| shortcut.id == "text-bigger").expect("listed");
        let mut chosen = BTreeMap::new();
        assert_eq!(keys_of(bigger, &chosen), ["cmd-=", "cmd-+"]);
        chosen.insert("text-bigger".to_owned(), "cmd-shift-=".to_owned());
        assert_eq!(keys_of(bigger, &chosen), ["cmd-shift-="]);
        chosen.insert("text-bigger".to_owned(), String::new());
        assert_eq!(keys_of(bigger, &chosen), Vec::<String>::new());
        assert_eq!(taken_by("cmd-n", "x", &chosen).map(|shortcut| shortcut.id), Some("new-file"));
    }

    #[test]
    fn every_default_parses_and_ids_are_unique() {
        let mut ids = std::collections::HashSet::new();
        for shortcut in SHORTCUTS {
            assert!(ids.insert(shortcut.id), "{} twice", shortcut.id);
            for keys in shortcut.keys {
                assert!(Keystroke::parse(keys).is_ok(), "{keys}");
            }
        }
    }
}
