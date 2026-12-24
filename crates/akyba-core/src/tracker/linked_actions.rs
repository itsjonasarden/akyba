//! What an action means while a linked Mac's repo shows. What you see is what a shortcut, a menu line
//! or a command acts on: it's done on that Mac where Akyba can, it's about the app as a whole, or
//! it isn't available there. It never reaches the panes or the repo of this Mac hidden behind.

use crate::grid::layout::Direction;

/// What an action does while a linked Mac's repo shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnLinked {
    /// It acts on the linked Mac's repo or pane that shows.
    There,
    /// It's about Akyba, its windows or every Mac's agents, the same whichever repo shows.
    App,
    /// It can't be done on a linked Mac yet: its menu line is off, and its shortcut says so.
    Off,
}

/// What `action` (its name, `akyba::CloseTab`) does while a linked Mac's repo shows. None for one
/// nobody decided about: a test finds those, and until then it's treated as [`OnLinked::Off`].
pub fn decided(action: &str) -> Option<OnLinked> {
    let (_, name) = action.rsplit_once("::").unwrap_or(("", action));
    Some(match name {
        // Its panes: opened, closed, gone to, maximised, and what's copied and pasted in them.
        "NewTab" | "CloseTab" | "NextTab" | "PreviousTab" | "FocusLeft" | "FocusRight" | "FocusUp" | "FocusDown"
        | "FocusPane1" | "FocusPane2" | "FocusPane3" | "FocusPane4" | "FocusPane5" | "FocusPane6" | "FocusPane7"
        | "FocusPane8" | "FocusPane9" | "ToggleMaximize" | "Copy" | "Paste"
        // Its groups.
        | "NextGroup" | "PreviousGroup" | "RenameGroup" | "DeleteGroup"
        // Its agents: new ones, and several on one task.
        | "OpenTicketPicker" | "StartOnIssue" | "BestOfN" | "CompareAttempts"
        // Its files, pull requests and path.
        | "NewFile" | "NewFolder" | "SaveFile" | "ShowPullRequests" | "CopyRepoPath"
        // Its open files, closed from their tabs' menu or its shortcuts.
        | "CloseOtherFiles" | "CloseFilesToTheRight" | "CloseFilesToTheLeft" | "CloseSavedFiles" | "CloseAllFiles"
        // Its pane's ⋯.
        | "RemoteAllow" | "RemoteDeny" | "RemoteMaximize" | "RemoteClose" | "RemoteNewGroup" | "RemoteNewTerminal" => {
            OnLinked::There
        }
        // The window's panels and text, for whatever shows in them.
        "ToggleSidebar" | "ToggleEditor" | "ToggleTickets" | "TogglePullRequests" | "ToggleGridScroll" | "TextBigger"
        | "TextSmaller" | "TextReset" | "CommandPalette"
        // Every agent, on every Mac.
        | "NextAttention" | "ShowWaiting" | "ToggleSortByState" | "SendToSeveral" | "ShowRoutines" | "ShowAssistants" | "SearchSessions" | "ShowSimulator"
        // The simulator shown, this Mac's or a linked Mac's.
        | "SimulatorHome" | "SimulatorLock" | "SimulatorScreenshot" | "TypeIntoSimulator"
        // Akyba itself.
        | "OpenProject" | "OpenSettings" | "ShowDevices" | "Quit" | "CheckForUpdates" | "ShowShortcuts"
        | "ShowWhatsNew" | "TakeTour" | "GettingStarted" | "OpenDocs" | "ReportProblem"
        // How every pane with an agent shows it.
        | "UseConversations" | "UseTerminals"
        // Leaving the Review page, which is this Mac's alone, with ← or Esc.
        | "BackToAgents" | "EscapeReview" => OnLinked::App,
        "SplitRight" | "SplitDown" | "EvenOutPanes" | "GoToFile" | "ShowHistory" | "ShowSchema" | "ShowLineage"
        | "ShowProblems" | "SetUpWorktree" | "StartApp" | "CreateRecipe" | "ShowWorktrees" | "CleanUpWorktrees"
        | "ShowRepoInFinder" | "RunCheck" | "EditPrBody" | "SendFailedChecks" | "SendReviewComments"
        | "OpenPullRequest" | "ShowPictures" | "ChooseSimulator" | "ShowPreview" | "ShowContext" | "TeachRepo"
        // The Review page reads this Mac's git; a linked Mac's branch is reviewed in the editor.
        | "ReviewBranch"
        // A linked Mac's panes show their terminals.
        | "SwitchPaneView"
        // What's done to a linked Mac's files is done there, out of reach of this Mac's undo.
        | "UndoFileChange" | "RedoFileChange" => {
            OnLinked::Off
        }
        _ => return None,
    })
}

/// Whether `action` can be done now: always on this Mac's repos, and on a linked Mac's unless it's off.
pub fn offered(action: &str, linked: bool) -> bool {
    !linked || matches!(decided(action), Some(OnLinked::There | OnLinked::App))
}

/// What's said to who presses the shortcut of something that's off.
pub fn why_off(name: &str) -> String {
    format!("“{name}” isn't available on a linked Mac.")
}

/// The pane an action is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meant<H, T> {
    Here(H),
    There(T),
}

/// Which pane is meant: the one in front of those that show. `linked` is the linked Mac's pane in
/// front while its repo shows (`Some(None)` when none of its panes is), which hides this Mac's.
pub fn meant<H, T>(here: Option<H>, linked: Option<Option<T>>) -> Option<Meant<H, T>> {
    match linked {
        Some(there) => there.map(Meant::There),
        None => here.map(Meant::Here),
    }
}

/// The pane beside the one `at` in a linked Mac's grid of `count` panes, in rows of `across` with the
/// last one filled out: above and below, the one most directly there, as in this Mac's grid.
pub fn beside(at: usize, count: usize, across: usize, direction: Direction) -> Option<usize> {
    if at >= count || across == 0 {
        return None;
    }
    let (row, column) = (at / across, at % across);
    let wide = |row: usize| count.saturating_sub(row * across).min(across);
    let there = match direction {
        Direction::Left => return column.checked_sub(1).map(|_| at - 1),
        Direction::Right => return (column + 1 < wide(row)).then_some(at + 1),
        Direction::Up => row.checked_sub(1)?,
        Direction::Down => row + 1,
    };
    let (from, to) = (wide(row), wide(there));
    // Twice each pane's middle, over both rows' widths, so they compare as whole numbers.
    let middle = (2 * column + 1) * to;
    (0..to).min_by_key(|other| ((2 * other + 1) * from).abs_diff(middle)).map(|other| there * across + other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_shows_is_what_is_meant() {
        assert_eq!(meant(Some(1), None::<Option<&str>>), Some(Meant::Here(1)));
        assert_eq!(meant(Some(1), Some(Some("there"))), Some(Meant::There("there")));
        assert_eq!(meant(Some(1), Some(None::<&str>)), None, "never this Mac's hidden pane");
    }

    #[test]
    fn whats_off_is_off_only_on_a_linked_mac() {
        assert!(offered("akyba::SplitRight", false) && !offered("akyba::SplitRight", true));
        assert!(offered("akyba::CloseTab", true) && offered("akyba::OpenSettings", true));
        assert!(offered("akyba::Brand New", false) && !offered("akyba::Brand New", true), "undecided is off there");
        assert_eq!(why_off("History"), "“History” isn't available on a linked Mac.");
    }

    #[test]
    fn goes_beside_in_rows_of_three() {
        let go = |at, count, direction| beside(at, count, 3, direction);
        assert_eq!((go(0, 5, Direction::Left), go(0, 5, Direction::Right)), (None, Some(1)));
        assert_eq!((go(2, 5, Direction::Right), go(4, 5, Direction::Right)), (None, None));
        // Two wide panes under three: each is under the one its middle is nearest.
        assert_eq!((go(0, 5, Direction::Down), go(2, 5, Direction::Down)), (Some(3), Some(4)));
        assert_eq!((go(3, 5, Direction::Up), go(4, 5, Direction::Up)), (Some(0), Some(2)));
        assert_eq!((go(3, 4, Direction::Up), go(3, 4, Direction::Down)), (Some(1), None));
        assert_eq!(go(7, 5, Direction::Up), None);
    }
}
