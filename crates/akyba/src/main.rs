//! Akyba: a terminal grid for running many Claude Code agents side by side.

mod accounts;
mod agent_choice;
mod agent_setup;
mod agents_view;
mod app_view;
mod assets;
mod best_of_view;
mod bonjour;
mod broadcast_view;
mod changes_view;
mod chrome;
mod cleanup_view;
mod clickup;
mod clone_view;
mod context_view;
mod conversation_view;
mod dock;
mod editor_view;
mod files_view;
mod gallery_view;
mod github;
mod github_sign_in;
mod help;
mod history_view;
mod jira;
mod keymap;
mod languages;
mod limits;
mod lineage_view;
mod linear;
mod login;
mod lsp;
mod machine_card;
mod machine_transfer;
mod machines;
mod menu;
mod menu_bar;
mod migrate;
mod notify;
mod onboarding;
mod palette;
mod permissions;
mod phone;
mod phone_agents;
mod phone_data;
mod phone_files;
mod phone_sim;
mod phone_upload;
mod pictures_view;
mod pr_body_view;
mod preview_view;
mod problems_view;
mod pull_requests_view;
mod queue_view;
mod quiet_job;
mod references_view;
mod review_comments;
mod routines_view;
mod schema_view;
mod session;
mod sessions_view;
mod settings;
mod settings_devices;
mod settings_view;
mod simulator;
mod simulator_view;
mod spike;
mod status_bar;
mod status_line;
mod teach_view;
mod team_view;
mod theme;
mod this_mac;
mod ticket_picker;
mod tickets_view;
mod tour;
mod tracker;
mod unsaved;
mod updates;
mod usage;
mod workspace;
mod worktrees_view;

use std::borrow::Cow;

use gpui_kit::{
    App, AppContext as _, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowOptions, actions, point, px, size,
};

use crate::app_view::AppView;
use crate::files_view as akyba_files;
use crate::workspace::{
    BestOfN, ChooseSimulator, CleanUpWorktrees, CloseTab, CommandPalette, CompareAttempts, Copy, CopyRepoPath,
    CreateRecipe, DeleteGroup, EditPrBody, EvenOutPanes, GoToFile, NewTab, NextAttention, NextGroup, NextTab,
    OpenProject, OpenSettings, OpenTicketPicker, Paste, PreviousGroup, PreviousTab, RenameGroup, RunCheck, SaveFile,
    SearchSessions, SendToSeveral, SetUpWorktree, ShowContext, ShowDevices, ShowHistory, ShowLineage, ShowPictures,
    ShowPreview, ShowProblems, ShowPullRequests, ShowRepoInFinder, ShowRoutines, ShowSchema, ShowSimulator,
    ShowWaiting, ShowWorktrees, SimulatorHome, SimulatorLock, SimulatorScreenshot, SplitDown, SplitRight, StartApp,
    StartOnIssue, SwitchPaneView, TeachRepo, TextBigger, TextReset, TextSmaller, ToggleEditor, ToggleGridScroll,
    ToggleMaximize, TogglePullRequests, ToggleSidebar, ToggleSortByState, ToggleTickets, TypeIntoSimulator,
    UseConversations, UseTerminals,
};

actions!(akyba, [Quit, CheckForUpdates]);

/// The login shell's `PATH`, for the tools Akyba runs itself: read at start, and again after an
/// install, which may have added to it.
static LOGIN_PATH: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

/// The login shell's `PATH`, once it has been read.
pub fn known_login_path() -> Option<String> {
    LOGIN_PATH.read().ok().and_then(|path| path.clone())
}

/// Asks the login shell for its `PATH`. Off the main thread: an interactive shell's startup files
/// can take a moment.
pub fn read_login_path() {
    if let Some(path) = akyba_core::machines::shell_env::login_path()
        && let Ok(mut known) = LOGIN_PATH.write()
    {
        *known = Some(path);
    }
}

/// One static file per weight the design system uses: GPUI draws a variable font only at its
/// default weight. JetBrains Mono is instanced from its variable font with fontTools; Oxanium, the
/// interface font, is the project's own static release, unchanged (300 to 700), and one instance of
/// its variable font at 450 for buttons (`scripts/fonts/oxanium-450.py`). Both are OFL 1.1 with no
/// Reserved Font Name.
const FONTS: [&[u8]; 8] = [
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../assets/fonts/Oxanium-Light.ttf"),
    include_bytes!("../assets/fonts/Oxanium-Regular.ttf"),
    include_bytes!("../assets/fonts/Oxanium-Button450.ttf"),
    include_bytes!("../assets/fonts/Oxanium-Medium.ttf"),
    include_bytes!("../assets/fonts/Oxanium-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Oxanium-Bold.ttf"),
];

fn bind_keys(cx: &mut App) {
    akyba_terminal::view::bind_keys(cx);
    ticket_picker::bind_keys(cx);
    editor_view::bind_keys(cx);
    files_view::bind_keys(cx);
    changes_view::bind_keys(cx);
    // Copy, paste and quit are macOS's own and stay where they are; the rest the user can change.
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-v", Paste, None),
        KeyBinding::new("cmd-c", Copy, None),
    ]);
    keymap::bind(&settings::load().keymap, cx);
}

/// The menu bar's menus; set again when a shortcut changes, so they show its new keys.
pub fn set_menus(cx: &mut App) {
    cx.set_menus(menus());
}

/// The Terminal menu: panes, and the groups they're in.
fn terminal_menu() -> Menu {
    Menu::new("Terminal").items([
        MenuItem::action("New Terminal", NewTab),
        MenuItem::action("New Agent…", OpenTicketPicker),
        MenuItem::action("Split Right", SplitRight),
        MenuItem::action("Split Down", SplitDown),
        MenuItem::action("Close Terminal", CloseTab),
        MenuItem::separator(),
        MenuItem::action("Next Pane", NextTab),
        MenuItem::action("Previous Pane", PreviousTab),
        MenuItem::action("Maximise Pane", ToggleMaximize),
        MenuItem::action("Show Terminal or Conversation", SwitchPaneView),
        MenuItem::action("Even Out Panes", EvenOutPanes),
        MenuItem::action("Scroll Panes Sideways", ToggleGridScroll),
        MenuItem::action("Next Agent Needing You", NextAttention),
        MenuItem::separator(),
        MenuItem::action("Next Group", NextGroup),
        MenuItem::action("Previous Group", PreviousGroup),
        MenuItem::action("Rename Group…", RenameGroup),
        MenuItem::action("Delete Group", DeleteGroup),
    ])
}

/// The menu bar's menus. A line is off while nothing in the window in front takes its action.
// One list, read top to bottom as the menu bar shows it: split, it would be harder to follow.
#[allow(clippy::too_many_lines)]
pub fn menus() -> Vec<Menu> {
    vec![
        Menu::new("Akyba").items([
            MenuItem::action("Check for Updates…", CheckForUpdates),
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::action("Devices…", ShowDevices),
            MenuItem::separator(),
            MenuItem::action("Quit Akyba", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New File…", akyba_files::NewFile),
            MenuItem::action("New Folder…", akyba_files::NewFolder),
            MenuItem::separator(),
            MenuItem::action("Go to File…", GoToFile),
            MenuItem::action("Add Repository…", OpenProject),
            MenuItem::action("Save", SaveFile),
        ]),
        terminal_menu(),
        // Every feature has a place here, so none is found only by typing in the command palette.
        Menu::new("Agents").items([
            MenuItem::action("New Agent…", OpenTicketPicker),
            MenuItem::action("New Agent on an Issue…", StartOnIssue),
            MenuItem::action("Best of N…", BestOfN),
            MenuItem::action("Send to Several Agents…", SendToSeveral),
            MenuItem::separator(),
            MenuItem::action("Search Sessions…", SearchSessions),
            MenuItem::action("Automations…", ShowRoutines),
            MenuItem::separator(),
            MenuItem::action("Agents Waiting for You…", ShowWaiting),
        ]),
        Menu::new("Pane").items([
            MenuItem::action("Start the App", StartApp),
            MenuItem::action("Preview the App", ShowPreview),
            MenuItem::action("Pictures of the App…", ShowPictures),
            MenuItem::action("Simulator…", ChooseSimulator),
            MenuItem::action("Show the Simulator", ShowSimulator),
            MenuItem::action("Simulator: Home", SimulatorHome),
            MenuItem::action("Simulator: Lock or Wake", SimulatorLock),
            MenuItem::action("Simulator: Screenshot", SimulatorScreenshot),
            MenuItem::action("Simulator: Type into the App", TypeIntoSimulator),
            MenuItem::action("Run a Check…", RunCheck),
            MenuItem::separator(),
            MenuItem::action("Edit the Pull Request's Description…", EditPrBody),
            MenuItem::action("Set Up This Worktree", SetUpWorktree),
            MenuItem::separator(),
            MenuItem::action("What the Agent Is Told…", ShowContext),
            MenuItem::action("Teach the Repository…", TeachRepo),
        ]),
        Menu::new("Repository").items([
            MenuItem::action("Worktrees…", ShowWorktrees),
            MenuItem::action("Clean Up Worktrees…", CleanUpWorktrees),
            MenuItem::action("Pull Requests", ShowPullRequests),
            MenuItem::action("Compare Attempts…", CompareAttempts),
            MenuItem::action("Create Worktree Recipe", CreateRecipe),
            MenuItem::separator(),
            MenuItem::action("History", ShowHistory),
            MenuItem::separator(),
            MenuItem::action("Copy the Path", CopyRepoPath),
            MenuItem::action("Show in Finder", ShowRepoInFinder),
            MenuItem::separator(),
            MenuItem::action("Database Diagram", ShowSchema),
            MenuItem::action("dbt Lineage", ShowLineage),
            MenuItem::action("Problems", ShowProblems),
        ]),
        Menu::new("View").items([
            MenuItem::action("Command Palette…", CommandPalette),
            MenuItem::separator(),
            MenuItem::action("Toggle Sidebar", ToggleSidebar),
            MenuItem::action("Toggle Editor", ToggleEditor),
            MenuItem::action("Toggle Side Panel", ToggleTickets),
            MenuItem::action("Pull Requests", TogglePullRequests),
            MenuItem::separator(),
            MenuItem::action("Sort Panes by State", ToggleSortByState)
                .checked(workspace::SORT_PANES_BY_STATE.load(std::sync::atomic::Ordering::Relaxed)),
            MenuItem::separator(),
            MenuItem::action("Agents as Conversations", UseConversations),
            MenuItem::action("Agents as Terminals", UseTerminals),
            MenuItem::separator(),
            MenuItem::action("Bigger Text", TextBigger),
            MenuItem::action("Smaller Text", TextSmaller),
            MenuItem::action("Actual Size", TextReset),
        ]),
        Menu::new("Edit").items([MenuItem::action("Copy", Copy), MenuItem::action("Paste", Paste)]),
        Menu::new("Help").items([
            MenuItem::action("Take the Tour", help::TakeTour),
            MenuItem::action("Getting Started", help::GettingStarted),
            MenuItem::action("Keyboard Shortcuts", help::ShowShortcuts),
            MenuItem::separator(),
            MenuItem::action("What's New in This Version", help::ShowWhatsNew),
            MenuItem::action("Check for Updates…", CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action("Documentation", help::OpenDocs),
            MenuItem::action("Report a Problem…", help::ReportProblem),
        ]),
    ]
}

fn main() {
    // Claude Code runs Akyba for its status line: print it and go, without a window.
    if std::env::args().nth(1).as_deref() == Some(status_line::ARGUMENT) {
        status_line::print();
        return;
    }
    std::thread::spawn(read_login_path);
    // A folder Akyba is started in or for; else the windows open when it last quit (an update's
    // relaunch, the Dock); else, with none, the welcome screen.
    let projects: Vec<Option<std::path::PathBuf>> = settings::startup_project().map_or_else(
        || {
            let open = session::take_open_windows();
            if open.is_empty() { vec![None] } else { open.into_iter().map(Some).collect() }
        },
        |project| vec![Some(project)],
    );

    let mut app = gpui_kit::application().with_assets(assets::Assets);
    // Nothing of a hidden run shows, its Dock icon included, so that's said before it launches. It
    // still opens its windows, unseen.
    if spike::is_hidden() {
        app = app.with_windowing(gpui_kit::WindowingRequest::Headless);
    }
    // Clicking the Dock icon with no window open (the last one was closed) opens one, as a fresh
    // start does: the welcome screen, where a recent repo comes back with its grid.
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_main_window(settings::startup_project(), cx);
            cx.activate(true);
        }
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        languages::register();
        migrate::from_saturn();
        // After the move from Saturn, so someone who used it isn't taken for new.
        onboarding::note_first_run();
        tour::find_xcode();
        theme::apply(&settings::load(), cx);
        theme::set_text_size(settings::load().text_size, cx);
        agent_choice::start(cx);
        // Simulators an Akyba that crashed made for its panes, deleted by their UDIDs.
        cx.background_spawn(async { simulator::clean_leftovers() }).detach();
        usage::start(cx);
        accounts::watch_identities(cx);
        routines_view::start(cx);
        this_mac::start(cx);
        phone::start(settings::load().phone, cx);
        machines::init(cx);
        workspace::apply_app_settings(&settings::load(), cx);
        // A first run asks in setup's Permissions, when it can say why.
        if settings::load().notifications
            && !spike::is_automated()
            && onboarding::first_run() == akyba_core::onboarding::Plan::Nothing
        {
            notify::request_permission();
        }
        // The interface face's letter spacing, weights and centring, from the tokens, before any
        // line of it is laid out.
        gpui_kit::tune_family(
            akyba_design::font::SANS,
            gpui_kit::FamilyTuning { tracking: akyba_design::sans_tracking, centre_on_capitals: true },
        );
        cx.text_system()
            .add_fonts(FONTS.iter().map(|font| Cow::Borrowed(*font)).collect())
            .expect("the bundled fonts load");
        bind_keys(cx);
        cx.on_action(|_: &Quit, cx| workspace::quit_asking(cx));
        unsaved::answer_macos(cx);
        menu::close_on_escape(cx);
        cx.on_action(|_: &CheckForUpdates, _| updates::check());
        help::bind(cx);
        // Only when the window's own handler didn't get it: nothing had the keyboard.
        cx.on_action(|_: &CommandPalette, cx| {
            workspace::in_front(cx, |workspace, window, cx| {
                palette::commands(workspace.remote_repo().is_some(), window, cx);
            });
        });
        set_menus(cx);
        // A new version shows in every window's status bar, never in a window of its own.
        cx.set_global(updates::Notice::default());
        let (news, heard) = async_channel::unbounded();
        updates::on_news(news);
        cx.spawn(async move |cx| {
            while let Ok(waiting) = heard.recv().await {
                cx.update(|cx| {
                    cx.set_global(updates::Notice(waiting));
                    cx.refresh_windows();
                });
            }
        })
        .detach();
        if let Ok(version) = std::env::var("AKYBA_FAKE_UPDATE") {
            updates::fake(&version);
        }

        for project in projects {
            open_main_window(project, cx);
        }
        // Automated runs (screenshots, spikes) must not take the keyboard from whatever the user is doing.
        if !spike::is_automated() {
            cx.activate(true);
            show_menu_bar(cx);
            updates::start();
        } else if std::env::var_os("AKYBA_UPDATES_DEBUG").is_some() {
            updates::start();
        }
    });
}

/// Akyba's window: on `project`, or the welcome screen with the recent repos.
fn open_main_window(project: Option<std::path::PathBuf>, cx: &mut App) {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("Akyba".into()),
            appears_transparent: true,
            // Centred in the title bar, as far in from the side as from the top.
            traffic_light_position: Some(point(px(14.), px(13.))),
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, spike::window_size(), cx))),
        // The smallest setup, the tour and one pane beside the sidebar still fit in.
        window_min_size: Some(size(px(720.), px(480.))),
        // Opaque: the theme paints its own ground over the whole window, so a desktop blur behind
        // it was never seen, and it cost WindowServer a pass on every frame the terminals drew.
        window_background: WindowBackgroundAppearance::Opaque,
        // An automated run (a spike, a screenshot, the agent tests) shows its window, so it can be
        // watched, but never takes the keyboard from whoever is at the Mac; a hidden one shows none.
        focus: !spike::is_automated(),
        show: !spike::is_hidden(),
        ..WindowOptions::default()
    };
    // The design system's gallery instead, to see every component in the theme Settings has.
    if std::env::var_os("AKYBA_GALLERY").is_some() {
        gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| gallery_view::GalleryView::new(window, cx)))
            .expect("the window opens");
        return;
    }
    gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| AppView::new(project, window, cx)))
        .expect("the window opens");
}

/// Akyba's menu bar item: its menu brings Akyba forward, on the next agent that needs you when
/// that's what was picked, or quits it.
fn show_menu_bar(cx: &mut App) {
    let (clicks, clicked) = async_channel::unbounded();
    menu_bar::on_click(clicks);
    menu_bar::set_shown(settings::load().menu_bar);
    cx.spawn(async move |cx| {
        while let Ok(choice) = clicked.recv().await {
            cx.update(|cx| {
                if choice == menu_bar::Choice::Quit {
                    workspace::quit_asking(cx);
                    return;
                }
                cx.activate(true);
                if cx.windows().is_empty() {
                    open_main_window(settings::startup_project(), cx);
                } else if let Some(window) = cx.windows().into_iter().next() {
                    let _ = window.update(cx, |_, window, cx| {
                        window.activate_window();
                        if choice == menu_bar::Choice::Next {
                            window.dispatch_action(Box::new(NextAttention), cx);
                        }
                    });
                }
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use akyba_core::tracker::linked_actions::{OnLinked, decided};

    use super::*;

    /// What an action does while a linked Mac's repo shows is decided in `linked_actions`: something new
    /// in the shortcuts, the menu bar or the palette says there whether it acts on that Mac, on the
    /// app as a whole, or is off.
    #[test]
    fn everything_offered_is_decided_for_a_linked_mac() {
        let shortcuts = keymap::SHORTCUTS.iter().map(|shortcut| (shortcut.action)().name());
        let commands = workspace::commands().into_iter().map(|(_, _, action)| action.name());
        let lines = menus().into_iter().flat_map(|menu| menu.items).filter_map(|item| match item {
            MenuItem::Action { action, .. } => Some(action.name()),
            _ => None,
        });
        let every = gpui_kit::generate_list_of_all_registered_actions()
            .map(|action| action.name)
            .filter(|name| name.starts_with("akyba::"));
        let undecided: std::collections::BTreeSet<&str> =
            shortcuts.chain(commands).chain(lines).chain(every).filter(|name| decided(name).is_none()).collect();
        assert!(undecided.is_empty(), "decide what these do on a linked Mac: {undecided:?}");
    }

    /// Something off says its name when its shortcut is pressed.
    #[test]
    fn every_shortcut_thats_off_has_a_name_to_say() {
        for shortcut in keymap::SHORTCUTS {
            let action = (shortcut.action)();
            if decided(action.name()) == Some(OnLinked::Off) {
                assert!(workspace::name_of(action.name()).is_some(), "{}", shortcut.id);
            }
        }
    }
}
