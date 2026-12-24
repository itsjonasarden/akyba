//! A harness for performance spikes and screenshots, driven by environment variables:
//!
//! - `AKYBA_PANES=N` opens N panes instead of one shell (0: the empty grid), `AKYBA_COMMAND`
//!   types a command into each.
//! - `AKYBA_PERF=1` prints how long terminal frames take, every second;
//!   `AKYBA_WHEEL=900,600` turns the scroll wheel there all the time, four seconds each way. `AKYBA_STATE_LOG=<file>`
//!   appends what moved each pane's state there (Claude's reports, hooks, the screen's signs).
//! - `AKYBA_OPEN_SETTINGS=1` opens the Settings dialog on start; `AKYBA_OPEN_FILE=path` opens a file
//!   in the editor, several `:`-separated in tabs of their own (`AKYBA_EDIT_FILES=1` gives each unsaved changes, `AKYBA_TAB_MENU=2` opens the third tab's right-click menu at `AKYBA_TAB_MENU_AT=x,y`; `AKYBA_SAVE=1` saves it after a moment; `AKYBA_ZOOM_PICTURE=8` zooms a picture 8 times); `AKYBA_REVIEW=1` shows the Changes tab and reviews the first change
//!   (`AKYBA_REVIEW_COMMENT="12:text"` comments on its line 12; `AKYBA_REVIEW_SEND=1` sends it;
//!   `AKYBA_REVIEW_PICK=12` clicks line 12, `AKYBA_REVIEW_ACT=stage|revert|undo` presses that; `AKYBA_REVIEW_MENU=1` opens its ⋯;
//!   `AKYBA_REVIEW_WRITE=12` opens a comment's box on its line 12;
//!   `AKYBA_REVIEW_SELECT=12` picks line 12, which shows its +; `AKYBA_REVIEW_SHOW_REVERT=1` shows
//!   each change's Revert).
//! - `AKYBA_FAKE_REVIEW=1` opens the Review page over a made-up review (acme-web's
//!   fix-login-redirect into main, pull request #42, with turns, chapters, findings and comments)
//!   instead of reading git or asking GitHub; `AKYBA_REVIEW_TAB=guide|files|turns` picks its
//!   sidebar's tab, `AKYBA_REVIEW_SHOW=overview|chapter:2|file:src/middleware.ts|turn:4` what the
//!   middle shows, `AKYBA_REVIEW_SCOPE=last-turn` its scope, `AKYBA_REVIEW_SPLIT=1` side by side, `AKYBA_REVIEW_HIDDEN=1` unfolds its tests and generated files, `AKYBA_REVIEW_BIG=1` adds a big branch (long paths, thousands of lines, a path of five boxes before and six after), `AKYBA_REVIEW_EMPTY=1` starts with nothing in To send,
//!   `AKYBA_REVIEW_OPEN_MENU=ask|merge` opens that menu, `AKYBA_REVIEW_ASK=none|running` has no
//!   second agent's review yet or one under way, `AKYBA_REVIEW_GUIDE=none|manual|failed` no guide
//!   (being made by a made-up agent in `AKYBA_REVIEW_GUIDE_TAKES` seconds, not made, or a failed run;
//!   `AKYBA_REVIEW_GUIDE_FAIL=1` makes a run fail), `AKYBA_REVIEW_TURNS=none` no turns but commits,
//!   `AKYBA_REVIEW_BIG=1` 178 more files in long folders (`AKYBA_REVIEW_SHOW=commit:<hash>`,
//!   `AKYBA_REVIEW_OPEN_MENU=guide` and `AKYBA_REVIEW_DO=guide` show a commit, open the guide's
//!   agent menu and make a guide with the made-up agent), and `AKYBA_REVIEW_BACK=1` goes back to the agents
//!   after opening it (the panes' Review chip); `AKYBA_REVIEW_OVER=to-send|sidebar` opens that panel over
//!   the middle once the window is too narrow for it beside it (with `AKYBA_WINDOW`). `AKYBA_REVIEW_OPEN=1` opens the real review of the
//!   first pane's branch instead. In either, `AKYBA_REVIEW_DO=tick,note,send` ticks the first file,
//!   writes a note and sends To send once it's read, and `AKYBA_REVIEW_ESCAPE_AFTER=4` presses Esc
//!   that many seconds after opening it, with the keyboard where a click in its sidebar leaves it.
//! - `AKYBA_FILES_UNDO_GONE=1` undoes a made-up rename whose file has gone, so Files says why it can't.
//! - `AKYBA_PICK=src/a.ts,README.md` picks those files in Files, or in Changes with
//!   `AKYBA_SIDEBAR_TAB=changes`; `AKYBA_PICK_MENU=1` opens the right click's menu on them.
//! - `AKYBA_MORE_REPOS=a:b` adds more repos to the window, as ⌘O would (`AKYBA_SHOW_REPO=a`
//!   clicks that repo's tab after 3 seconds, `b@3;a@6` one and then the other; `AKYBA_CLOSE_REPO=a` asks to close it; `AKYBA_ADD_REPO=path` adds one as ⌘O does, its closed panes and all); `AKYBA_FAKE_AGENTS=1`
//!   gives the panes made-up agents and pull requests (`AKYBA_FAKE_AGENTS_AFTER=3` after 3 seconds;
//!   `AKYBA_FAKE_CONVERSATION=<transcript.jsonl>` a made-up Claude session each, for conversation mode, several comma-separated taken in turn
//!   (`codex:<…/rollout-<id>.jsonl>` a Codex one, under the Codex home; `antigravity:<transcript.jsonl>` an Antigravity one);
//!   `AKYBA_FAKE_PROMPT=<command>` typed into the panes that need you, to draw what they ask;
//!   `AKYBA_FAKE_ASKS=terminal` has one that needs you wait on what only its terminal shows) (`AKYBA_FAKE_STATES=working,needs-you,your-turn`
//!   sets their states in order); `AKYBA_HISTORY=1` opens the History tab, `AKYBA_SCHEMA=1`
//!   the database diagram, `AKYBA_LINEAGE=1` the dbt lineage graph, `AKYBA_CLEANUP=1` Clean up
//!   worktrees (`AKYBA_CLEANUP_UNTICK=<folder>` unticks one, `AKYBA_CLEANUP_REMOVE=ask|yes` presses
//!   Remove); `AKYBA_LSP_PROBE=line:col` asks the open file's language server about
//!   that place (0-based) and prints its answers; `AKYBA_PROBLEMS=1` lists the
//!   servers' errors and warnings; `AKYBA_PALETTE=files|commands` opens a palette, with
//!   `AKYBA_PALETTE_QUERY` typed in it; `AKYBA_TICKET_PICKER=1` opens New agent (with
//!   `AKYBA_NEW_AGENT_QUERY` typed in it, and `AKYBA_GROUP_CHIP=1` opening its group chip);
//!   `AKYBA_TICKET_FILTERS=1` opens the Tickets panel's filters.
//! - `AKYBA_USAGE_POPOVER=1` opens Claude's plan card over the status bar; `AKYBA_SIDEBAR_TAB=changes`
//!   shows Changes in the sidebar; `AKYBA_REPO_MENU=1` opens the repo's right-click menu.
//! - `AKYBA_DROP=path` drops that file on the middle of the window, as Finder would (with
//!   `AKYBA_DROP_HOLD=1`, holds it there without letting go, to see what lights up);
//!   `AKYBA_DRAG=270,600:390,600` drags the mouse from one point to the other, a few pixels a frame
//!   (after `AKYBA_DRAG_AFTER` seconds, else 2; `AKYBA_DRAG_HOLD=1` holds it at the end);
//!   `AKYBA_DOUBLE_CLICK=390,600` double-clicks there four seconds in (a divider goes back), and
//!   `AKYBA_CLICK=390,600` clicks once (`390,600@6;400,300@9` at several places, at those seconds; `390,600@6#2` in the second window alone); `AKYBA_HOVER=390,600` only rests the pointer there.
//! - `AKYBA_RUN_COMMAND="Start the app"` runs that command from the palette's list, by its name
//!   (after `AKYBA_RUN_COMMAND_AFTER` seconds, else 1.5); `AKYBA_THEN_COMMAND` runs a second one
//!   later (`AKYBA_THEN_AFTER`, else 8).
//! - `AKYBA_BROADCAST=text` writes that in Send to several agents (`AKYBA_BROADCAST_SEND=1` sends it
//!   two seconds after it opens).
//! - `AKYBA_BEST_OF=text` writes that in Best of N (`AKYBA_BEST_OF_START=1` starts it,
//!   `AKYBA_BEST_OF_AGENTS=claude,codex` sets each attempt's agent); with Compare attempts open,
//!   `AKYBA_KEEP_ATTEMPT=2` keeps attempt 2. `AKYBA_AGENTS=claude,codex` says which agents the Mac
//!   has, without looking.
//! - `AKYBA_SESSIONS_QUERY=text` types that into Search sessions (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`
//!   and `AKYBA_ANTIGRAVITY_HOME` point it at made-up sessions).
//! - `AKYBA_FAKE_PULL_REQUESTS=1` lists made-up open pull requests in the sidebar's Pull requests (`AKYBA_PULL_REQUESTS_OPEN=1` opens it) (their
//!   branches start where the repo is); `AKYBA_START_PR=168` starts one as soon as the list shows, and
//!   `AKYBA_PR_MENU=168` opens its right-click choices; `AKYBA_PR_SEARCH=text` types that into their
//!   search.
//! - `AKYBA_ROUTINES=1` lets automations run in an automated run (they never do otherwise);
//!   `AKYBA_AUTOMATIONS=1` opens Automations (`AKYBA_AUTOMATION_LINKED=pick|pause` picks a linked Mac's
//!   first automation there, and pauses it), with "Run in a fresh worktree" on when
//!   `AKYBA_AUTOMATIONS_FRESH=1`.
//! - `AKYBA_ASSISTANTS=1` runs the assistants in an automated run (`AKYBA_USER_DATA`'s); `AKYBA_ASSISTANTS_OPEN=1`
//!   opens Assistants, on a new one with `AKYBA_ASSISTANTS_DRAFT=1`, on the one at that place with
//!   `AKYBA_ASSISTANT_PICK=2`, on its Connections with `AKYBA_ASSISTANT_TAB=connections`, there with a
//!   server's permissions open (`AKYBA_ASSISTANT_SERVER=mail`) and a tool unfolded (`AKYBA_ASSISTANT_TOOL=send_reply`), or
//!   with the held call of a message opened as it's sent (`AKYBA_ASSISTANT_EXACT=4`).
//! - `AKYBA_HELP=1` opens the Help menu; `AKYBA_TAKE_TOUR=1` sends Help → Take the tour.
//! - `AKYBA_LINK=akyba://add?…` with `AKYBA_LINK_TO=[::1]:7392` pastes another spike's link.
//! - `AKYBA_GH=stand-in` uses the `gh` on the shell's `PATH`, which the run brings itself, and
//!   `AKYBA_SETUP_RUN=gh` presses its Sign in or Install.
//! - `AKYBA_GH=ready|signed-out|missing|loading|offline|empty` is what `gh` says in setup's
//!   repository step (an automated run never asks the real one), `AKYBA_CLONE_OPEN=1` unfolds Clone
//!   from GitHub, `AKYBA_GH_QUERY` is typed in it, `AKYBA_GH_CLONING=acme/acme-web=45` is part way
//!   through one.
//! - `AKYBA_ONBOARDING=agents` shows setup on that step; a fresh `AKYBA_USER_DATA` shows it from the start.
//!   `AKYBA_SETUP_RUN=claude` presses that agent's Install or Log in after 3 seconds and really runs
//!   it (`AKYBA_SETUP_LOG=1` with its log open): only with `HOME`, and stand-ins for the agents and `curl` on the shell's `PATH`, made for it.
//! - `AKYBA_SETTINGS_SCROLL=1` scrolls the Settings section shown to its end.
//! - `AKYBA_FAKE_BATTERY=9,battery,45` gives the made-up Mac (`AKYBA_FAKE_STATS`) that battery: its
//!   percent, `charging`, `power` or `battery`, and minutes left or to full.
//! - `AKYBA_FAKE_LOGIN=Work:waiting` shows that account logging in in its pane; `Work:done`, its
//!   login just landed.
//! - `AKYBA_FAKE_GROUPS=Onboarding:1+4,Release 0.7:2` makes groups with those panes in them, and
//!   `AKYBA_SHOW_GROUP=Onboarding` shows one; `AKYBA_FAKE_STATES` takes `shell` for a plain pane.
//! - `AKYBA_START_NAMED=fix-login` starts work by name, also in the other repos `AKYBA_ALSO_IN` names.
//! - `AKYBA_UNDO_TURN=6` presses the first pane's "Undo the agent's last turn" after 6 seconds.
//! - `AKYBA_ANSWER=allow|deny` answers the first pane's permission after 5 seconds
//!   (`AKYBA_ANSWER_AFTER` seconds when given).
//! - `AKYBA_RUN_CHECKS=1` runs every check of the focused pane's checkout.
//! - `AKYBA_PICTURES=1` opens "Pictures of the app" after 6 seconds (`AKYBA_TAKE_PICTURES=1` takes a set).
//! - `AKYBA_KEYS="e c h tab"` presses those keys in the focused pane, through the window, and prints
//!   the tab count after each (`AKYBA_KEYS_AFTER` seconds in, else 2); `AKYBA_REBIND=new-tab=cmd-t` moves a shortcut first, as Settings
//!   would. `AKYBA_SETTINGS_SECTION=keyboard` opens Settings on that section,
//!   and `AKYBA_SETTINGS_SEARCH=text` searches it; `AKYBA_ADD_ACCOUNT=claude`
//!   opens its Add account over it (`AKYBA_FAKE_ACCOUNTS=1` makes up who accounts are logged in as, `=same` one login for all);
//!   `AKYBA_PLANS=plans.json` reads every account's limits from that file, again whenever Akyba would read
//!   them (`{"claude/main": [{"label": "Week", "percent": 100}]}`), so a stand-in agent can run out;
//!   `AKYBA_FAKE_MOVE=looking|background|moving|moved` shows the first pane going on in another account;
//!   `AKYBA_ACCOUNT_MENU=Work` opens that account's ⋯, `AKYBA_ACCOUNT_CHIP=1` New agent's account chip
//!   (`AKYBA_REPOS_CHIP=1` its repository chip's).
//!   `AKYBA_CHOICE_OPEN=<id>` opens the dropdown with that id (`appearance`, `automation-agent`);
//!   `AKYBA_AUTOMATION_MENU=1` opens the selected automation's ⋯.
//! - `AKYBA_USAGE_LIVE=1` reads the plans' real usage, as Akyba does when no spike runs it.
//! - `AKYBA_PHONE=1` starts the Phone server, on this Mac only (127.0.0.1) until Akyba has a
//!   Tailscale node of its own (`AKYBA_PHONE_ADDRESS` names another address, `AKYBA_PHONE_PORT`
//!   another port);
//!   `AKYBA_PHONE_ANSWER=allow|deny` answers a phone asking to connect (after
//!   `AKYBA_PHONE_ANSWER_AFTER` seconds, else 4); `AKYBA_PHONE_FORGET=6` removes every allowed phone
//!   after 6 seconds.
//! - `AKYBA_SIDEBAR_WIDTH=200` starts the sidebar that wide (200 is the narrowest it goes).
//! - `AKYBA_LINK_SIMULATORS=1` gives the pane in front the linked Mac's first booted simulator.
//! - `AKYBA_LINK=[::1]:7392` links to another spike's phone server, as Machines links Macs, but
//!   straight over loopback; `AKYBA_SHOW_MACHINE_REPO=acme-api` clicks that linked repo's tab
//!   (`AKYBA_REMOTE_PANE=focus|menu|close|open:src/a.ts|changes|repo-menu|issues|waiting|new-agent|start:fix-login` then
//!   focuses its first pane, opens its ⋯, asks to close it, opens that file in the editor, reviews its first change, opens the repo's ⋯, opens Your issues, opens Waiting for you, opens New agent, or starts named work there); `AKYBA_MACHINE_CARD=1` opens the first linked Mac's card;
//!   `AKYBA_FAKE_NEARBY=Office:akyba-office.acme.ts.net` lists made-up Macs on the network.
//! - `AKYBA_FAKE_DEVICES=new|connecting|slow|failed|signed-out|off|left-behind|wants-logs|found|adding|refused|allowed|
//!   allowed-adding|connected` draws Settings → Devices at that moment with made-up devices (`AKYBA_DEVICES_CODE=1` opens the QR code in its row).
//! - `AKYBA_CLIPBOARD=file` is what Copy link fills instead of the Mac's clipboard; `AKYBA_PASTE_AFTER=9` types
//!   what's in it into the field with the keyboard, then Return, at that second.
//! - `AKYBA_TAILNET_CONTROL=http://127.0.0.1:9000` signs Akyba's Tailscale node in to a stand-in for
//!   Tailscale's servers on this Mac instead (a debug build with the `tailscale` feature), and visits
//!   its sign-in page as the person would; `AKYBA_TAILNET=acme` only pretends a tailnet runs.
//! - `AKYBA_MAXIMIZE_PANE=1` maximises the focused pane, over the grid and the panels.
//! - `AKYBA_CONFIRM=close|undo` asks, after 2 seconds, what closing the focused pane or undoing its
//!   agent's last turn would (`undo` only once the agent changed files).
//! - `AKYBA_SIMULATOR_MARKS="tap:110,140;swipe:330,600,330,520"` draws an agent's touches on the
//!   shown simulator after `AKYBA_SIMULATOR_MARKS_AFTER` seconds (else 5), as if they landed.
//! - `AKYBA_NEW_SIMULATOR=1` makes a fresh simulator for the focused pane, as New simulator would.
//! - `AKYBA_WINDOW=1600x700` opens the window at that size in points (else 1600×1000).
//! - `AKYBA_SIMULATOR=<udid>[,<udid>…]` gives panes without a simulator those booted ones, in order,
//!   as their Simulator menus would; `AKYBA_SIMULATOR_PINNED=1` pins the sidebar's,
//!   `AKYBA_SIMULATOR_HIDDEN=1` closes its view, `AKYBA_SIMULATOR_WAITING=1` keeps its screen from coming
//!   (as while it boots); `AKYBA_RIGHT_TAB=tickets` puts the right panel back on
//!   the tickets once a simulator is given.
//! - `AKYBA_MENU=new-agent|pane|repo|pr|comments|simulator|group|ungrouped` opens that button's menu (`pr` and `comments` on the
//!   first pane with a pull request, or with review comments) after 2 seconds (`AKYBA_MENU_PICK=2`
//!   picks its third line instead).
//! - `AKYBA_GROUPS=Login,Docs` makes those groups in the repo showing, at the start.
//! - `AKYBA_IN_FRONT=1` draws the window as the one in front, so the pane with the keyboard rings.
//! - `AKYBA_REDUCE_MOTION=1` draws as on a Mac that asks for less motion.
//! - `AKYBA_STEPS="click 390,600 ;; wait 1 ;; shot /tmp/a.png"` does those one after the other, as many
//!   pictures as asked for (see `run_steps`).
//! - `AKYBA_SCREENSHOT=path.png` saves what the window draws after `AKYBA_SCREENSHOT_AFTER`
//!   seconds (needs the `capture` feature); `AKYBA_QUIT_AFTER` quits after that many seconds. With
//!   either, `AKYBA_HIDDEN=1` makes the run invisible and silent.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use akyba_core::grid::layout::TabId;
use gpui_kit::{Context, Window};

use crate::workspace::{Placement, Workspace};

fn var<T: std::str::FromStr>(name: &str) -> Option<T> {
    std::env::var(name).ok().and_then(|value| value.parse().ok())
}

/// Whether the Review page shows its made-up review (`AKYBA_FAKE_REVIEW=1`), in an automated run.
pub fn fake_review() -> bool {
    std::env::var_os("AKYBA_FAKE_REVIEW").is_some() && is_automated()
}

/// Whether this run is driven by a script (screenshot or timed quit) rather than a person.
pub fn is_automated() -> bool {
    std::env::var_os("AKYBA_SCREENSHOT").is_some() || std::env::var_os("AKYBA_QUIT_AFTER").is_some()
}

/// The windows a spike opened so far, so a click can be for one of them.
static WINDOWS: AtomicUsize = AtomicUsize::new(0);

/// Takes what was copied, for a spike with a clipboard of its own (`AKYBA_CLIPBOARD=<file>`): the
/// Mac's is the person's.
pub fn copied(text: &str) -> bool {
    let Some(file) = std::env::var_os("AKYBA_CLIPBOARD").filter(|_| is_automated()) else { return false };
    std::fs::write(file, text).is_ok()
}

/// Types what that clipboard holds into the field with the keyboard, then Return.
fn paste(window: &mut Window, cx: &mut Context<Workspace>) {
    let (Some(file), Some(after)) = (std::env::var_os("AKYBA_CLIPBOARD"), var::<u64>("AKYBA_PASTE_AFTER")) else {
        return;
    };
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(Duration::from_secs(after)).await;
        let Ok(text) = std::fs::read_to_string(file) else { return };
        for typed in text.chars().map(String::from).chain(["enter".to_owned()]) {
            let _ = cx.update(|window, cx| {
                let key_char = (typed != "enter").then(|| typed.clone());
                let keystroke = gpui_kit::Keystroke { key: typed, key_char, ..gpui_kit::Keystroke::default() };
                window.dispatch_keystroke(keystroke, cx);
            });
        }
    })
    .detach();
}

/// Whether this run shows nothing at the Mac it runs on: no window, Dock icon or menu bar item, no
/// sound and no notification. An automated run asks for it (`AKYBA_HIDDEN=1`) when somebody is
/// sharing that screen; without it, its window opens behind the others, there to be watched.
pub fn is_hidden() -> bool {
    is_automated() && std::env::var_os("AKYBA_HIDDEN").is_some()
}

/// Whether an automated run draws its window as the one in front (`AKYBA_IN_FRONT=1`), though it
/// stays behind the others: the pane with the keyboard rings as it would for a person typing.
pub fn in_front() -> bool {
    is_automated() && std::env::var_os("AKYBA_IN_FRONT").is_some()
}

/// Whether an automated run draws as on a Mac that asks for less motion (`AKYBA_REDUCE_MOTION=1`).
pub fn less_motion() -> bool {
    is_automated() && std::env::var_os("AKYBA_REDUCE_MOTION").is_some()
}

/// Opens a page in the person's browser; an automated run only says which, as nobody asked to see it.
pub fn open_page(url: &str, cx: &gpui_kit::App) {
    if is_automated() {
        println!("page: {url}");
    } else {
        cx.open_url(url);
    }
}

/// How many panes to open on start, when a spike asks for a number.
pub fn panes() -> Option<usize> {
    var("AKYBA_PANES")
}

/// Lays N panes out like the Electron spike: one row up to 3, two up to 8, three beyond.
pub fn placement(index: usize, panes: usize) -> Placement {
    let rows = match panes {
        0..=3 => 1,
        4..=8 => 2,
        _ => 3,
    };
    let per_row = panes.div_ceil(rows);
    match index {
        0 => Placement::New,
        i if i % per_row == 0 => Placement::Down,
        _ => Placement::Right,
    }
}

/// Asks to close a repo (`AKYBA_CLOSE_REPO`), or adds one with the panes it had when it closed
/// (`AKYBA_ADD_REPO`).
fn close_or_add_repo(window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(path) = std::env::var_os("AKYBA_ADD_REPO") {
        // As ⌘O adds it, with the panes it had when it was closed.
        let path = std::path::PathBuf::from(path);
        cx.defer_in(window, move |workspace, window, cx| workspace.add_project(path, window, cx));
    }
    if let Ok(name) = std::env::var("AKYBA_CLOSE_REPO") {
        // After the repos are in the window.
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = workspace.update_in(cx, |workspace, window, cx| workspace.ask_to_close_repo(&name, window, cx));
        })
        .detach();
    }
}

/// Clicks the tab of the repo `AKYBA_SHOW_REPO` names, later than the panes' made-up states, so
/// the repo left behind shows what waits in it. Several `;`-separated, each with its second
/// (`b@3;a@6`), click one tab and then another, as going there and back does.
fn show_repo(window: &mut Window, cx: &mut Context<Workspace>) {
    show_machine_repo(window, cx);
    let Ok(repos) = std::env::var("AKYBA_SHOW_REPO") else { return };
    let mut after = 0.0;
    for repo in repos.split(';') {
        // Without a second, each three after the one before.
        after += 3.0;
        let (path, at) = match repo.rsplit_once('@') {
            Some((path, at)) => (path, at.parse().unwrap_or(after)),
            None => (repo, after),
        };
        let path = std::path::PathBuf::from(path);
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs_f64(at)).await;
            let _ = workspace.update_in(cx, |workspace, window, cx| workspace.select_project(path, window, cx));
        })
        .detach();
    }
}

/// Clicks a linked Mac's repo tab, by its name (`AKYBA_SHOW_MACHINE_REPO=acme-api`), once the
/// link (`AKYBA_LINK`) has brought it.
fn show_machine_repo(window: &mut Window, cx: &mut Context<Workspace>) {
    let Ok(name) = std::env::var("AKYBA_SHOW_MACHINE_REPO") else { return };
    cx.spawn_in(window, async move |workspace, cx| {
        for _ in 0..60 {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let found = workspace
                .update(cx, |_, cx| {
                    let machines = cx.try_global::<crate::machines::Machines>()?;
                    machines.list.iter().find_map(|machine| {
                        let repo = machine.repos.iter().find(|repo| repo.name == name)?;
                        Some((machine.key, repo.id.clone()))
                    })
                })
                .ok()
                .flatten();
            if let Some((machine, repo)) = found {
                let _ =
                    workspace.update_in(cx, |workspace, window, cx| workspace.select_remote(machine, repo, window, cx));
                // `AKYBA_REMOTE_PANE=focus|menu` then gives its first pane the keyboard, or opens its ⋯.
                if let Ok(what) = std::env::var("AKYBA_REMOTE_PANE") {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let _ =
                        workspace.update_in(cx, |workspace, window, cx| workspace.spike_remote_pane(&what, window, cx));
                }
                return;
            }
        }
    })
    .detach();
}

fn report_perf() {
    let (frames, spent) = akyba_terminal::element::stats::take();
    eprintln!("perf: {frames} terminal frames, {:.1} ms laying them out", spent.as_secs_f64() * 1000.);
}

/// The made-up agents, at once or (`AKYBA_FAKE_AGENTS_AFTER`) once the shells have started, so a
/// perf run measures the panes' states apart from their start. The window stays in the background,
/// as in every automated run.
fn start_fake_agents(window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(seconds) = var::<u64>("AKYBA_FAKE_AGENTS_AFTER") {
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            let _ = workspace.update_in(cx, |workspace, _, cx| workspace.fake_agents(cx));
        })
        .detach();
    } else if std::env::var_os("AKYBA_FAKE_AGENTS").is_some() {
        cx.defer_in(window, |workspace, _, cx| workspace.fake_agents(cx));
    }
    // After the agents, so each pane keeps its made-up agent in its group.
    cx.defer_in(window, Workspace::fake_groups);
    cx.defer_in(window, |workspace, _, cx| workspace.fake_login(cx));
}

pub fn start(workspace: &Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    if let Ok(command) = std::env::var("AKYBA_COMMAND") {
        let tabs: Vec<TabId> = (1..=panes().unwrap_or(0) as u64).map(TabId).collect();
        let views: Vec<_> = tabs.iter().filter_map(|tab| workspace.terminal(*tab).cloned()).collect();
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            for view in views {
                let () = view.update(cx, |view, _| view.write(format!("{command}\r").into_bytes()));
            }
        })
        .detach();
    }
    perf(window, cx);
    if std::env::var_os("AKYBA_OPEN_SETTINGS").is_some() {
        // After the window (and the Root that hosts dialogs) exists.
        cx.defer_in(window, Workspace::open_settings);
    }
    if std::env::var_os("AKYBA_AUTOMATIONS").is_some() {
        cx.defer_in(window, |workspace, window, cx| {
            let folder = workspace.root().to_owned();
            let repos = workspace.repos().to_vec();
            crate::agents::routines_view::open(cx.weak_entity(), folder, repos, window, cx);
        });
    }
    if std::env::var_os("AKYBA_ASSISTANTS_OPEN").is_some() {
        cx.defer_in(window, |_, window, cx| crate::assistants::window::open(None, window, cx));
    }
    if std::env::var_os("AKYBA_LINEAGE").is_some() {
        open_lineage(cx);
    }
    if std::env::var_os("AKYBA_SCHEMA").is_some() {
        cx.defer_in(window, |workspace, _, cx| workspace.show_schema(cx));
    }
    if std::env::var_os("AKYBA_HISTORY").is_some() {
        cx.defer_in(window, |workspace, _, cx| workspace.show_history(cx));
    }
    if std::env::var_os("AKYBA_CLEANUP").is_some() {
        cx.defer_in(window, Workspace::clean_up_worktrees);
    }
    if std::env::var_os("AKYBA_FAKE_TICKETS").is_some() {
        cx.defer_in(window, Workspace::fake_tickets);
    }
    start_fake_agents(window, cx);
    review_from_env(window, cx);
    fake_review_from_env(window, cx);
    real_review_from_env(window, cx);
    if std::env::var_os("AKYBA_SAVE").is_some() {
        // After AKYBA_OPEN_FILE has opened its file.
        cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            let _ = workspace.update(cx, Workspace::save_file);
        })
        .detach();
    }
    if let Some(paths) = std::env::var_os("AKYBA_MORE_REPOS") {
        // Repos added after the first, `:`-separated, as ⌘O would add them.
        for path in std::env::split_paths(&paths) {
            cx.defer_in(window, move |workspace, window, cx| workspace.open_repo_with(path, None, window, cx));
        }
        // The first repo stays selected, as if the others were added earlier.
        let first = workspace.project_path().to_owned();
        cx.defer_in(window, move |workspace, window, cx| workspace.select_project(first, window, cx));
    }
    show_repo(window, cx);
    close_or_add_repo(window, cx);
    if let Some((line, character)) =
        std::env::var("AKYBA_LSP_PROBE").ok().and_then(|at| at.split_once(':').map(|(l, c)| (l.parse(), c.parse())))
        && let (Ok(line), Ok(character)) = (line, character)
    {
        // After the opened file's server has had a moment to start.
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ =
                workspace.update_in(cx, |workspace, window, cx| workspace.probe_language(line, character, window, cx));
        })
        .detach();
    }
    if let Ok(which) = std::env::var("AKYBA_PALETTE") {
        open_palette(which, window, cx);
    }
    groups_from_env(cx);
    rebind_from_env(workspace, cx);
    input_from_env(window, cx);
    run_command_from_env(window, cx);
    start_named_from_env(window, cx);
    press_from_env(cx);
    if std::env::var_os("AKYBA_TICKET_PICKER").is_some() {
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(Duration::from_millis(800)).await;
            let _ = cx.update(|window, cx| window.dispatch_action(Box::new(crate::workspace::OpenTicketPicker), cx));
        })
        .detach();
    }
    maximize_from_env(window, cx);
    if std::env::var_os("AKYBA_PROBLEMS").is_some() {
        // Once the opened file's server has reported.
        cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = workspace.update(cx, Workspace::show_problems);
        })
        .detach();
    }
    if let Some(path) = std::env::var_os("AKYBA_OPEN_FILE") {
        open_file_from_env(path, window, cx);
    }
}

/// What's done to the files `AKYBA_OPEN_FILE` opened: `AKYBA_EDIT_FILES=1` gives each unsaved changes,
/// `AKYBA_TAB_MENU=2` opens the third tab's right-click menu (at `AKYBA_TAB_MENU_AT=x,y`, else under
/// the tabs on the left).
fn tabs_from_env(window: &mut Window, cx: &mut Context<Workspace>) {
    let edit = std::env::var_os("AKYBA_EDIT_FILES").is_some();
    let menu = std::env::var("AKYBA_TAB_MENU").ok().and_then(|place| place.parse::<usize>().ok());
    if !edit && menu.is_none() {
        return;
    }
    let at = std::env::var("AKYBA_TAB_MENU_AT")
        .ok()
        .and_then(|at| at.split_once(',').and_then(|(x, y)| Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))))
        .unwrap_or((400., 90.));
    // Once the files are open.
    cx.spawn_in(window, async move |workspace, cx| {
        cx.background_executor().timer(Duration::from_millis(1500)).await;
        let _ = workspace.update_in(cx, |workspace, window, cx| {
            workspace.editor().clone().update(cx, |editor, cx| {
                if edit {
                    editor.edit_every_file(window, cx);
                }
                if let Some(place) = menu {
                    editor.open_tab_menu(place, gpui_kit::point(gpui_kit::px(at.0), gpui_kit::px(at.1)), cx);
                }
            });
        });
    })
    .detach();
}

/// `AKYBA_OPEN_FILE`: that file in the editor; a picture is then zoomed by `AKYBA_ZOOM_PICTURE`
/// about its middle, once it's been drawn.
fn open_file_from_env(path: std::ffi::OsString, window: &mut Window, cx: &mut Context<Workspace>) {
    // Several, `:`-separated, each in a tab of its own.
    for opened in std::env::split_paths(&path) {
        cx.defer_in(window, move |workspace, window, cx| workspace.open_file(&opened, window, cx));
    }
    tabs_from_env(window, cx);
    if let Some(by) = std::env::var("AKYBA_ZOOM_PICTURE").ok().and_then(|by| by.parse::<f32>().ok()) {
        cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = workspace.update(cx, |workspace, cx| {
                let path = std::path::PathBuf::from(&path);
                workspace.editor().update(cx, |editor, cx| editor.zoom_picture(&path, by, None, cx));
            });
        })
        .detach();
    }
}

/// `AKYBA_REBIND=new-tab=cmd-t` moves a shortcut as Settings would, before any keys are pressed.
fn rebind_from_env(workspace: &Workspace, cx: &mut Context<Workspace>) {
    if let Some((id, keys)) = std::env::var("AKYBA_REBIND")
        .ok()
        .and_then(|value| value.split_once('=').map(|(id, keys)| (id.to_owned(), keys.to_owned())))
        && let Some(shortcut) = crate::settings::keymap::SHORTCUTS.iter().find(|shortcut| shortcut.id == id)
    {
        let before = crate::settings::keymap::keys_of(shortcut, &workspace.settings().keymap);
        let mut after = workspace.settings().keymap.clone();
        after.insert(id, keys);
        crate::settings::keymap::rebind(shortcut, &before, &after, cx);
    }
}

/// `AKYBA_MAXIMIZE_PANE`: the focused pane maximised; `AKYBA_MAXIMIZE_EDITOR`: the editor in the grid's room.
fn maximize_from_env(window: &mut Window, cx: &mut Context<Workspace>) {
    if std::env::var_os("AKYBA_MAXIMIZE_PANE").is_some() {
        cx.defer_in(window, |_, window, cx| window.dispatch_action(Box::new(crate::workspace::ToggleMaximize), cx));
    }
    if std::env::var_os("AKYBA_MAXIMIZE_EDITOR").is_some() {
        cx.defer_in(window, |workspace, _, cx| workspace.maximize_editor(cx));
    }
    if let Ok(which) = std::env::var("AKYBA_CONFIRM") {
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = workspace.update_in(cx, |workspace, window, cx| workspace.spike_confirm(&which, window, cx));
        })
        .detach();
    }
    if std::env::var("AKYBA_RIGHT_TAB").is_ok_and(|tab| tab == "tickets") {
        cx.spawn_in(window, async move |workspace, cx| {
            // Once a simulator is given (its tab opens then), and a second later.
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                match workspace.update(cx, |workspace, _| workspace.simulator_tab_applies()) {
                    Ok(true) => break,
                    Ok(false) => {}
                    Err(_) => return,
                }
            }
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = workspace.update(cx, |workspace, cx| workspace.choose_right_tab(false, cx));
        })
        .detach();
    }
    let pinned = std::env::var_os("AKYBA_SIMULATOR_PINNED").is_some();
    let hidden = std::env::var_os("AKYBA_SIMULATOR_HIDDEN").is_some();
    if pinned || hidden {
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            let _ = workspace.update(cx, |workspace, cx| workspace.spike_sidebar_simulator(pinned, hidden, cx));
        })
        .detach();
    }
    if let Ok(marks) = std::env::var("AKYBA_SIMULATOR_MARKS") {
        let after =
            std::env::var("AKYBA_SIMULATOR_MARKS_AFTER").ok().and_then(|seconds| seconds.parse().ok()).unwrap_or(5.);
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs_f64(after)).await;
            let _ = workspace.update(cx, |workspace, cx| workspace.spike_marks(&marks, cx));
        })
        .detach();
    }
    if std::env::var_os("AKYBA_NEW_SIMULATOR").is_some() {
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let _ = workspace.update(cx, Workspace::spike_new_simulator);
        })
        .detach();
    }
    if let Ok(udid) = std::env::var("AKYBA_SIMULATOR") {
        cx.spawn_in(window, async move |workspace, cx| {
            // The pane in front gets it whenever it has none: panes a test opens later too.
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let given = workspace.update(cx, |workspace, cx| workspace.spike_simulator(&udid, cx));
                if given.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
    if let Ok(name) = std::env::var("AKYBA_MENU") {
        let pick = var("AKYBA_MENU_PICK");
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = workspace.update_in(cx, |workspace, window, cx| workspace.spike_menu(&name, pick, window, cx));
        })
        .detach();
    }
}

/// Makes made-up groups of the repo showing (`AKYBA_GROUPS=Login,Docs`), for a sidebar with groups
/// and a group's ⋯.
fn groups_from_env(cx: &mut Context<Workspace>) {
    let Ok(names) = std::env::var("AKYBA_GROUPS") else { return };
    cx.spawn(async move |workspace, cx| {
        let _ = workspace.update(cx, |workspace, cx| {
            for name in names.split(',').filter(|name| !name.is_empty()) {
                workspace.new_group(name.to_owned(), cx);
            }
        });
    })
    .detach();
}

/// Opens the lineage graph once the folder's walk has found the dbt project.
fn open_lineage(cx: &mut Context<Workspace>) {
    cx.spawn(async move |workspace, cx| {
        cx.background_executor().timer(Duration::from_millis(1500)).await;
        let _ = workspace.update(cx, Workspace::show_lineage);
    })
    .detach();
}

/// Opens the made-up review (`AKYBA_FAKE_REVIEW`), after the made-up agents, so To send lists them.
fn fake_review_from_env(window: &mut Window, cx: &mut Context<Workspace>) {
    if !fake_review() {
        return;
    }
    cx.spawn_in(window, async move |workspace, cx| {
        cx.background_executor().timer(Duration::from_millis(800)).await;
        let _ = workspace.update_in(cx, Workspace::open_fake_review);
    })
    .detach();
}

/// Opens the real review of the first pane's branch (`AKYBA_REVIEW_OPEN`), its made-up agents named
/// so To send lists them.
fn real_review_from_env(window: &mut Window, cx: &mut Context<Workspace>) {
    if std::env::var_os("AKYBA_REVIEW_OPEN").is_none() {
        return;
    }
    cx.spawn_in(window, async move |workspace, cx| {
        cx.background_executor().timer(Duration::from_millis(1500)).await;
        let _ = workspace.update_in(cx, |workspace, window, cx| {
            workspace.name_review_agents();
            workspace.review_branch(window, cx);
        });
    })
    .detach();
}

/// Reviews the first change (`AKYBA_REVIEW`), and comments on it and sends the comment to the agent
/// (`AKYBA_REVIEW_COMMENT`, `AKYBA_REVIEW_SEND`).
fn review_from_env(window: &mut Window, cx: &mut Context<Workspace>) {
    if std::env::var("AKYBA_SIDEBAR_TAB").is_ok_and(|tab| tab == "changes") {
        cx.defer_in(window, |workspace, _, cx| workspace.show_changes(cx));
    }
    if std::env::var_os("AKYBA_PULL_REQUESTS_OPEN").is_some() {
        cx.defer_in(window, Workspace::open_pull_requests);
    }
    if std::env::var_os("AKYBA_REPO_MENU").is_some() {
        cx.defer_in(window, |workspace, _, cx| {
            workspace.open_repo_menu_at(gpui_kit::point(gpui_kit::px(120.), gpui_kit::px(110.)), cx);
        });
    }
    if let Ok(paths) = std::env::var("AKYBA_PICK") {
        let menu = std::env::var_os("AKYBA_PICK_MENU").is_some();
        cx.spawn_in(window, async move |workspace, cx| {
            // Once the files and changes have been read.
            cx.background_executor().timer(Duration::from_millis(2500)).await;
            let paths: Vec<String> = paths.split(',').map(str::to_owned).collect();
            let _ = workspace.update(cx, |workspace, cx| workspace.pick_files(&paths, menu, cx));
        })
        .detach();
    }
    if std::env::var_os("AKYBA_REVIEW").is_none() {
        return;
    }
    cx.defer_in(window, |workspace, _, cx| workspace.review_first_change(cx));
    if let Ok(line) = std::env::var("AKYBA_REVIEW_PICK") {
        let press = std::env::var("AKYBA_REVIEW_ACT").ok();
        cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_millis(3000)).await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.editor().update(cx, |editor, cx| editor.pick_in_review(line.parse().ok(), None, cx));
            });
            // Once the pick has read the diff.
            cx.background_executor().timer(Duration::from_millis(1000)).await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.editor().update(cx, |editor, cx| editor.pick_in_review(None, press.as_deref(), cx));
            });
        })
        .detach();
    }
    if std::env::var_os("AKYBA_REVIEW_MENU").is_some()
        || std::env::var("AKYBA_REVIEW_WRITE").is_ok()
        || std::env::var("AKYBA_REVIEW_SELECT").is_ok()
    {
        let write = std::env::var("AKYBA_REVIEW_WRITE").ok().and_then(|line| line.parse().ok());
        let select: Option<usize> = std::env::var("AKYBA_REVIEW_SELECT").ok().and_then(|line| line.parse().ok());
        cx.spawn_in(window, async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_millis(3500)).await;
            let _ = workspace.update_in(cx, |workspace, window, cx| {
                workspace.editor().update(cx, |editor, cx| {
                    // Big enough to see.
                    editor.maximize(cx);
                    match (write, select) {
                        (Some(line), _) => editor.write_on_review(line, window, cx),
                        (None, Some(line)) => editor.select_in_review(line, cx),
                        (None, None) => editor.open_review_menu(cx),
                    }
                });
            });
        })
        .detach();
    }
    if let Ok(comment) = std::env::var("AKYBA_REVIEW_COMMENT") {
        let send = std::env::var_os("AKYBA_REVIEW_SEND").is_some();
        cx.spawn(async move |workspace, cx| {
            // After the review has opened (it opens 1.5 s in).
            cx.background_executor().timer(Duration::from_millis(3000)).await;
            let (line, text) = comment.split_once(':').unwrap_or(("1", comment.as_str()));
            let line = line.parse().unwrap_or(1);
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.editor().update(cx, |editor, cx| editor.comment_on_review(line, text, send, cx));
            });
        })
        .detach();
    }
}

/// Buttons a spike presses after a while: undo a turn, answer a permission, run the checks.
fn press_from_env(cx: &mut Context<Workspace>) {
    if std::env::var_os("AKYBA_PICTURES").is_some() {
        // Once the pane's server has been seen; `AKYBA_TAKE_PICTURES` presses Take too.
        cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(6)).await;
            cx.update(|cx| {
                let Some(window) = crate::workspace::front_window(cx) else { return };
                let _ = window.update(cx, |_, window, cx| {
                    let _ = workspace.update(cx, |workspace, cx| workspace.show_pictures(window, cx));
                });
            });
        })
        .detach();
    }
    undo_turn_from_env(cx);
    answer_from_env(cx);

    if std::env::var_os("AKYBA_RUN_CHECKS").is_some() {
        // Every check of the focused pane's checkout, as picking "All of them" would.
        cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = workspace.update(cx, Workspace::run_all_checks);
        })
        .detach();
    }
}

/// Presses the first pane's "Undo the agent's last turn" after that many seconds (`AKYBA_UNDO_TURN=6`).
fn undo_turn_from_env(cx: &mut Context<Workspace>) {
    let Ok(after) = std::env::var("AKYBA_UNDO_TURN") else { return };
    let after = after.parse().unwrap_or(6);
    cx.spawn(async move |workspace, cx| {
        cx.background_executor().timer(Duration::from_secs(after)).await;
        let _ = workspace.update(cx, |workspace, cx| workspace.undo_turn(TabId(1), cx));
    })
    .detach();
}

/// Starts work by name in other repos too, as New agent would (`AKYBA_START_NAMED=fix-login`,
/// `AKYBA_ALSO_IN=acme-api` naming the window's other repos to pick, comma separated).
fn start_named_from_env(window: &mut Window, cx: &mut Context<Workspace>) {
    let Ok(name) = std::env::var("AKYBA_START_NAMED") else { return };
    let also: Vec<String> = std::env::var("AKYBA_ALSO_IN").unwrap_or_default().split(',').map(str::to_owned).collect();
    cx.spawn_in(window, async move |workspace, cx| {
        cx.background_executor().timer(Duration::from_secs(2)).await;
        let _ = workspace.update_in(cx, |workspace, window, cx| {
            for repo in workspace.other_repos() {
                if repo.file_name().is_some_and(|folder| also.iter().any(|name| folder == name.as_str())) {
                    workspace.toggle_also_in(&repo, cx);
                }
            }
            let agent = crate::agents::agent_choice::current(cx);
            workspace.start_named(&name, Some(agent), window, cx);
        });
    })
    .detach();
}

/// Answers the first pane's permission after 5 seconds (`AKYBA_ANSWER=allow|deny`, after
/// `AKYBA_ANSWER_AFTER` seconds instead when given).
fn answer_from_env(cx: &mut Context<Workspace>) {
    let Ok(answer) = std::env::var("AKYBA_ANSWER") else { return };
    let after = var("AKYBA_ANSWER_AFTER").map_or(Duration::from_secs(5), Duration::from_secs);
    cx.spawn(async move |workspace, cx| {
        cx.background_executor().timer(after).await;
        // Then once a second until there's a permission to answer, for an agent that takes its time.
        for _ in 0..180 {
            let answered = workspace
                .update(cx, |workspace, cx| workspace.answer_permission(TabId(1), answer == "allow", cx))
                .unwrap_or(true);
            if answered {
                eprintln!("answered the permission: {answer}");
                break;
            }
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
    })
    .detach();
}

/// Runs a palette command by its name (`AKYBA_RUN_COMMAND`), as picking it would, and a second one
/// later (`AKYBA_THEN_COMMAND`, after `AKYBA_THEN_AFTER` seconds, else 8).
/// `AKYBA_LINK_SIMULATORS=1`: once linked, asks the other Mac for its simulators and gives the
/// pane in front its first, as choosing it in the pane's Simulator menu would.
fn linked_simulators_from_env(cx: &mut Context<Workspace>) {
    if std::env::var_os("AKYBA_LINK_SIMULATORS").is_none() {
        return;
    }
    cx.spawn(async move |workspace, cx| {
        cx.background_executor().timer(Duration::from_secs(6)).await;
        cx.update(crate::machines::ask_all_simulators);
        cx.background_executor().timer(Duration::from_secs(2)).await;
        let first = cx.update(|cx| crate::machines::simulators_there(cx).into_iter().next());
        let Some((_, simulator)) = first else {
            eprintln!("linked simulators: none booted there");
            return;
        };
        let _ = workspace.update(cx, |workspace, cx| workspace.spike_simulator(&simulator.udid, cx));
    })
    .detach();
}

fn run_command_from_env(window: &mut Window, cx: &mut Context<Workspace>) {
    linked_simulators_from_env(cx);
    if let Ok(name) = std::env::var("AKYBA_THEN_COMMAND") {
        let after = var("AKYBA_THEN_AFTER").map_or(Duration::from_secs(8), Duration::from_secs);
        run_command_after(name, after, window, cx);
    }
    let Ok(name) = std::env::var("AKYBA_RUN_COMMAND") else { return };
    // Later for commands about a pane's server, which takes a few seconds to be seen.
    let after = var("AKYBA_RUN_COMMAND_AFTER").map_or(Duration::from_millis(1500), Duration::from_secs);
    run_command_after(name, after, window, cx);
}

fn run_command_after(name: String, after: Duration, window: &mut Window, cx: &mut Context<Workspace>) {
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(after).await;
        let _ = cx.update(|window, cx| {
            let command = crate::workspace::commands().into_iter().find(|(label, _, _)| *label == name);
            match command {
                Some((_, _, action)) => window.dispatch_action(action, cx),
                None => eprintln!("AKYBA_RUN_COMMAND: no command named {name:?}"),
            }
        });
    })
    .detach();
}

/// Input as a person would give it: a dropped file (`AKYBA_DROP`), keys (`AKYBA_KEYS`).
fn input_from_env(window: &mut Window, cx: &mut Context<Workspace>) {
    if let Ok(path) = std::env::var("AKYBA_DROP") {
        drop_file(path, window, cx);
    }
    if let Ok(keys) = std::env::var("AKYBA_KEYS") {
        press_keys(keys, window, cx);
    }
    if let Ok(drag) = std::env::var("AKYBA_DRAG") {
        drag_mouse(&drag, window, cx);
    }
    // Help → Take the tour, as the menu sends it (`AKYBA_TAKE_TOUR=1`), two seconds in.
    if std::env::var_os("AKYBA_TAKE_TOUR").is_some() {
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let _ = cx.update(|window, cx| window.dispatch_action(Box::new(crate::shell::help::TakeTour), cx));
        })
        .detach();
    }
    if let Ok(at) = std::env::var("AKYBA_DOUBLE_CLICK") {
        click(&at, 2, window, cx);
    }
    WINDOWS.fetch_add(1, Ordering::Relaxed);
    paste(window, cx);
    for at in std::env::var("AKYBA_CLICK").unwrap_or_default().split(';') {
        click(at, 1, window, cx);
    }
    if let Ok(at) = std::env::var("AKYBA_HOVER") {
        click(&at, 0, window, cx);
    }
}

/// Rests the pointer at a point, four seconds in or when it says (`390,600@6`), and clicks there `times` times: once (`AKYBA_CLICK=390,600`) or twice, after a drag
/// (`AKYBA_DOUBLE_CLICK=390,600`): how a divider's way back to its first place is tried, and what
/// takes a click where one thing lies over another.
fn click(at: &str, times: usize, window: &mut Window, cx: &mut Context<Workspace>) {
    let (at, wanted) = at.split_once('#').map_or((at, None), |(at, which)| (at, which.trim().parse().ok()));
    if wanted.is_some_and(|wanted: usize| wanted != WINDOWS.load(Ordering::Relaxed)) {
        return;
    }
    let (at, after) = at.split_once('@').unwrap_or((at, "4"));
    let Some((x, y)) = at.split_once(',') else { return };
    let (Ok(x), Ok(y)) = (x.trim().parse::<f32>(), y.trim().parse::<f32>()) else { return };
    let after = Duration::from_secs(after.trim().parse().unwrap_or(4));
    let position = gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y));
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(after).await;
        // The pointer comes to rest there first, as a hand's does, with no button held.
        let _ = cx.update(|window, cx| {
            let event =
                gpui_kit::MouseMoveEvent { position, pressed_button: None, modifiers: gpui_kit::Modifiers::default() };
            window.dispatch_event(gpui_kit::PlatformInput::MouseMove(event), cx);
        });
        cx.background_executor().timer(Duration::from_millis(80)).await;
        // A hidden window gets no frames from macOS: drawn here, what shows only under the pointer
        // (a tab's ✕) is there to be clicked.
        let _ = cx.update(|window, cx| window.draw(cx).clear(cx));
        for click_count in 1..=times {
            let _ = cx.update(|window, cx| {
                let button = gpui_kit::MouseButton::Left;
                let modifiers = gpui_kit::Modifiers::default();
                let down = gpui_kit::MouseDownEvent { button, position, modifiers, click_count, first_mouse: false };
                window.dispatch_event(gpui_kit::PlatformInput::MouseDown(down), cx);
                let up = gpui_kit::MouseUpEvent { button, position, modifiers, click_count };
                window.dispatch_event(gpui_kit::PlatformInput::MouseUp(up), cx);
            });
            cx.background_executor().timer(Duration::from_millis(80)).await;
        }
    })
    .detach();
}

/// Presses the mouse at one point and drags it to another a few pixels a frame, as a hand would
/// (`AKYBA_DRAG=270,400:420,400`): how dividers and resize handles are tried.
fn drag_mouse(drag: &str, window: &mut Window, cx: &mut Context<Workspace>) {
    let point = |text: &str| {
        let (x, y) = text.split_once(',')?;
        Some(gpui_kit::point(gpui_kit::px(x.trim().parse().ok()?), gpui_kit::px(y.trim().parse().ok()?)))
    };
    let Some((from, to)) = drag.split_once(':').and_then(|(from, to)| Some((point(from)?, point(to)?))) else {
        return;
    };
    // Later for what shows a while after the window, like a simulator's screen.
    let after = var("AKYBA_DRAG_AFTER").map_or(Duration::from_secs(2), Duration::from_secs);
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(after).await;
        let left = gpui_kit::MouseButton::Left;
        let _ = cx.update(|window, cx| {
            let down = gpui_kit::MouseDownEvent {
                button: left,
                position: from,
                modifiers: gpui_kit::Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            };
            window.dispatch_event(gpui_kit::PlatformInput::MouseDown(down), cx);
        });
        let steps = 40;
        for step in 1..=steps {
            cx.background_executor().timer(Duration::from_millis(16)).await;
            #[allow(clippy::cast_precision_loss)]
            let along = step as f32 / steps as f32;
            let position = from + (to - from) * along;
            let _ = cx.update(|window, cx| {
                let event = gpui_kit::MouseMoveEvent {
                    position,
                    pressed_button: Some(left),
                    modifiers: gpui_kit::Modifiers::default(),
                };
                window.dispatch_event(gpui_kit::PlatformInput::MouseMove(event), cx);
            });
        }
        // Held there, to see what a drag shows on its way (`AKYBA_DRAG_HOLD=1`).
        if std::env::var_os("AKYBA_DRAG_HOLD").is_some() {
            return;
        }
        let _ = cx.update(|window, cx| {
            let up = gpui_kit::MouseUpEvent {
                button: left,
                position: to,
                modifiers: gpui_kit::Modifiers::default(),
                click_count: 1,
            };
            window.dispatch_event(gpui_kit::PlatformInput::MouseUp(up), cx);
        });
    })
    .detach();
}

/// Drops a file on the middle of the window, as Finder would (`AKYBA_DROP=path`).
fn drop_file(path: String, window: &mut Window, cx: &mut Context<Workspace>) {
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(Duration::from_millis(2000)).await;
        let _ = cx.update(|window, cx| {
            let middle = window.bounds().size.center();
            let paths = gpui_kit::ExternalPaths(vec![std::path::PathBuf::from(path)].into());
            let hold = std::env::var_os("AKYBA_DROP_HOLD").is_some();
            let events = [
                gpui_kit::FileDropEvent::Entered { position: middle, paths },
                gpui_kit::FileDropEvent::Pending { position: middle },
                gpui_kit::FileDropEvent::Submit { position: middle },
            ];
            for event in events.into_iter().take(if hold { 2 } else { 3 }) {
                window.dispatch_event(gpui_kit::PlatformInput::FileDrop(event), cx);
            }
        });
    })
    .detach();
}

/// Presses keys in the focused pane as a person would, through the window (`AKYBA_KEYS`,
/// keystrokes separated by spaces: `e c h tab`), to see what reaches the shell.
fn press_keys(keys: String, window: &mut Window, cx: &mut Context<Workspace>) {
    let after = std::env::var("AKYBA_KEYS_AFTER").ok().and_then(|seconds| seconds.parse::<f64>().ok()).unwrap_or(2.);
    cx.spawn_in(window, async move |workspace, cx| {
        cx.background_executor().timer(Duration::from_secs_f64(after)).await;
        for key in keys.split_whitespace() {
            let _ = cx.update(|window, cx| {
                if let Ok(keystroke) = gpui_kit::Keystroke::parse_with_os(key, cx.platform_info().os) {
                    let handled = window.dispatch_keystroke(keystroke, cx);
                    eprintln!("key {key}: handled = {handled}");
                }
            });
            cx.background_executor().timer(Duration::from_millis(100)).await;
            let _ = workspace.update(cx, |workspace, _| eprintln!("tabs: {}", workspace.tab_count()));
        }
    })
    .detach();
}

/// Opens a palette (`files` or `commands`) once the window is up, and reports whether its search
/// has the keyboard.
fn open_palette(which: String, window: &mut Window, cx: &mut Context<Workspace>) {
    // After the window and its dialog layer exist: `files` (⌘P) or `commands` (⇧⌘P).
    cx.spawn_in(window, async move |workspace, cx| {
        cx.background_executor().timer(Duration::from_millis(800)).await;
        let _ = workspace.update_in(cx, |workspace, window, cx| {
            if which == "files" {
                crate::shell::palette::go_to_file(cx.weak_entity(), workspace.root().to_owned(), window, cx);
            } else {
                crate::shell::palette::commands(workspace.remote_repo().is_some(), window, cx);
            }
        });
        cx.background_executor().timer(Duration::from_millis(600)).await;
        let _ = workspace.update_in(cx, |_, window, cx| {
            let palette =
                crate::shell::palette::LAST.with_borrow(|last| last.as_ref().and_then(gpui_kit::WeakEntity::upgrade));
            if let Some(palette) = palette {
                eprintln!("palette: search focused = {}", palette.read(cx).search_has_focus(window, cx));
            }
        });
    })
    .detach();
}

/// The screenshot and the timed quit, for the window itself: they apply on the welcome screen too.
pub fn start_window<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
    capture(window, cx);
    run_steps(window, cx);
    draw_unseen(window, cx);
    if let Some(seconds) = var::<u64>("AKYBA_QUIT_AFTER") {
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            cx.update(crate::editor::unsaved::quit);
        })
        .detach();
    }
}

/// macOS sends no frames to a window that isn't shown, and some of what Akyba does waits for one (a
/// list's first heights, a step that decides what shows): a hidden run draws its own.
fn draw_unseen<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
    if !is_hidden() {
        return;
    }
    let handle = window.window_handle();
    cx.spawn(async move |_, cx| {
        loop {
            cx.background_executor().timer(Duration::from_millis(100)).await;
            if handle.update(cx, |_, window, cx| window.draw(cx).clear(cx)).is_err() {
                break;
            }
        }
    })
    .detach();
}

/// The windows that asked for their picture: a second one has its own, `shot-2.png`.
#[cfg(feature = "capture")]
static TAKEN: AtomicUsize = AtomicUsize::new(0);

#[cfg(feature = "capture")]
fn capture<T: 'static>(window: &mut Window, cx: &mut Context<T>) {
    let Ok(mut path) = std::env::var("AKYBA_SCREENSHOT") else { return };
    let before = TAKEN.fetch_add(1, Ordering::Relaxed);
    if before > 0 {
        path = path.replace(".png", &format!("-{}.png", before + 1));
    }
    let after = var::<u64>("AKYBA_SCREENSHOT_AFTER").unwrap_or(3);
    let handle = window.window_handle();
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(Duration::from_secs(after)).await;
        // macOS stops sending frames to a window it considers hidden, so draw one now: what
        // arrived late (a shell's output, a server's answer) is then in the picture.
        let _ = handle.update(cx, |_, window, cx| window.draw(cx).clear(cx));
        // Twice: a view that sizes itself to the first frame (a diagram fitting the view) settles
        // on the second, as it would on screen.
        let _ = handle.update(cx, |_, window, cx| window.draw(cx).clear(cx));
        let _ = handle.update(cx, |_, window, _| match window.render_to_image() {
            Ok(image) => match image.save(&path) {
                Ok(()) => eprintln!("screenshot: {path}"),
                Err(error) => eprintln!("screenshot failed: {error}"),
            },
            Err(error) => eprintln!("screenshot failed: {error}"),
        });
    })
    .detach();
}

#[cfg(not(feature = "capture"))]
fn capture<T: 'static>(_: &mut Window, _: &mut Context<T>) {}

/// The window's size: `AKYBA_WINDOW=<width>x<height>` in points for a spike, else 1600×1000.
pub fn window_size() -> gpui_kit::Size<gpui_kit::Pixels> {
    let asked = std::env::var("AKYBA_WINDOW").ok().and_then(|size| {
        let (width, height) = size.split_once('x')?;
        Some((width.trim().parse::<f32>().ok()?, height.trim().parse::<f32>().ok()?))
    });
    let (width, height) = asked.unwrap_or((1600., 1000.));
    gpui_kit::size(gpui_kit::px(width), gpui_kit::px(height))
}

/// A run of steps, in order, for the picture review (`AKYBA_STEPS`, separated by `;;`): what a person
/// would do, and as many pictures along the way as asked for, in points from the window's top left.
/// `wait 2`, `move 390,600`, `click 390,600` (`rclick`, `double`, `cmd-click`, `shift-click`, `alt-click`),
/// `press 390,600` and `release 390,600` (a drag, with `pull 390,700` between), `scroll 390,600 0,-300`,
/// `key cmd-shift-p`, `type fix login`, `run History` (a palette command), `drop 390,600 /tmp/a|/tmp/b` (files
/// from Finder), `clip text hello` (see `step_clipboard`), `lines-off` (prints the menu bar's lines that are
/// off), `sidebar` (prints what the sidebar shows), `notified asst-1` (a click on that assistant's notification), `close-window` and `dock-quit` (what macOS does), `shot /tmp/a.png`, `quit`, `menubar-quit` (the menu bar item's Quit, which prints whether the item shows).
fn run_steps(window: &mut Window, cx: &mut gpui_kit::App) {
    let Ok(steps) = std::env::var("AKYBA_STEPS") else { return };
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        for step in steps.split(";;").map(str::trim).filter(|step| !step.is_empty()) {
            let (what, rest) = step.split_once(' ').unwrap_or((step, ""));
            let rest = rest.trim();
            if what == "wait" {
                let seconds = rest.parse::<f64>().unwrap_or(1.);
                cx.background_executor().timer(Duration::from_secs_f64(seconds)).await;
                continue;
            }
            if matches!(what, "close-window" | "dock-quit") {
                step_macos(what);
                continue;
            }
            if what == "quit" {
                cx.update(crate::editor::unsaved::quit);
                return;
            }
            // What the menu bar item's Quit does, also with no window open.
            if what == "menubar-quit" {
                eprintln!("the menu bar item shows: {}", crate::shell::menu_bar::is_shown());
                cx.update(crate::workspace::quit_asking);
                continue;
            }
            let (what, rest) = (what.to_owned(), rest.to_owned());
            let done = handle.update(cx, |_, window, cx| one_step(&what, &rest, window, cx));
            if done.is_err() {
                eprintln!("step failed, the window is gone: {step}");
                return;
            }
            cx.background_executor().timer(Duration::from_millis(120)).await;
        }
    })
    .detach();
}

/// A perf run's report every second (`AKYBA_PERF`), and its scrolling (`AKYBA_WHEEL`).
fn perf(window: &mut Window, cx: &mut Context<Workspace>) {
    if let Some(at) = std::env::var("AKYBA_WHEEL").ok().and_then(|at| step_point(&at)) {
        wheel(at, window, cx);
    }
    if std::env::var("AKYBA_PERF").is_ok() {
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                report_perf();
            }
        })
        .detach();
    }
}

/// Turns the scroll wheel at `at` without stopping, as a hand scrolling through a long list
/// does: up for four seconds, then down for four, from three seconds in.
fn wheel(at: gpui_kit::Point<gpui_kit::Pixels>, window: &mut Window, cx: &mut Context<Workspace>) {
    cx.spawn_in(window, async move |_, cx| {
        cx.background_executor().timer(Duration::from_secs(3)).await;
        let started = std::time::Instant::now();
        loop {
            let up = (started.elapsed().as_secs() / 4).is_multiple_of(2);
            let event = gpui_kit::ScrollEvent {
                position: at,
                delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                    gpui_kit::px(0.),
                    gpui_kit::px(if up { 24. } else { -24. }),
                )),
                modifiers: gpui_kit::Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: gpui_kit::ScrollSource::Pointer,
            };
            if cx.update(|window, cx| window.dispatch_event(gpui_kit::PlatformInput::Scroll(event), cx)).is_err() {
                break;
            }
            cx.background_executor().timer(Duration::from_millis(8)).await;
        }
    })
    .detach();
}

/// Two numbers, `390,600`, as a point.
fn step_point(text: &str) -> Option<gpui_kit::Point<gpui_kit::Pixels>> {
    let (x, y) = text.split_once(',')?;
    Some(gpui_kit::point(gpui_kit::px(x.trim().parse().ok()?), gpui_kit::px(y.trim().parse().ok()?)))
}

fn one_step(what: &str, rest: &str, window: &mut Window, cx: &mut gpui_kit::App) {
    use gpui_kit::{Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput};
    let (first, second) = rest.split_once(' ').unwrap_or((rest, ""));
    let modifiers = Modifiers {
        platform: matches!(what, "cmd-click" | "cmd-move"),
        shift: what == "shift-click",
        alt: what == "alt-click",
        ..Modifiers::default()
    };
    let button = if what == "rclick" { MouseButton::Right } else { MouseButton::Left };
    match what {
        "move" | "cmd-move" | "click" | "rclick" | "double" | "cmd-click" | "shift-click" | "alt-click" | "press"
        | "pull" | "release" => {
            let Some(position) = step_point(first) else {
                eprintln!("step: no point in {what} {rest}");
                return;
            };
            let pressed_button = matches!(what, "pull" | "release").then_some(button);
            if what == "cmd-move" {
                let held = gpui_kit::ModifiersChangedEvent { modifiers, capslock: gpui_kit::Capslock::default() };
                window.dispatch_event(PlatformInput::ModifiersChanged(held), cx);
            }
            window.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent { position, pressed_button, modifiers }), cx);
            // What shows only under the pointer is drawn before it's pressed.
            window.draw(cx).clear(cx);
            let clicks = match what {
                "move" | "cmd-move" | "pull" | "release" => 0,
                "double" => 2,
                _ => 1,
            };
            for click_count in 1..=clicks {
                let down = MouseDownEvent { button, position, modifiers, click_count, first_mouse: false };
                window.dispatch_event(PlatformInput::MouseDown(down), cx);
                if what != "press" {
                    let up = MouseUpEvent { button, position, modifiers, click_count };
                    window.dispatch_event(PlatformInput::MouseUp(up), cx);
                }
            }
            if what == "release" {
                let up = MouseUpEvent { button, position, modifiers, click_count: 1 };
                window.dispatch_event(PlatformInput::MouseUp(up), cx);
            }
        }
        "scroll" => {
            let (Some(position), Some(by)) = (step_point(first), step_point(second)) else {
                eprintln!("step: no point in {what} {rest}");
                return;
            };
            let event = gpui_kit::ScrollEvent {
                position,
                delta: gpui_kit::ScrollDelta::Pixels(by),
                modifiers: Modifiers::default(),
                touch_phase: gpui_kit::TouchPhase::Moved,
                source: gpui_kit::ScrollSource::Pointer,
            };
            window.dispatch_event(PlatformInput::Scroll(event), cx);
        }
        "key" => {
            for key in rest.split_whitespace() {
                if let Ok(keystroke) = gpui_kit::Keystroke::parse_with_os(key, cx.platform_info().os) {
                    window.dispatch_keystroke(keystroke, cx);
                    window.draw(cx).clear(cx);
                }
            }
        }
        "type" => {
            for letter in rest.chars() {
                if let Ok(mut keystroke) = gpui_kit::Keystroke::parse("a") {
                    keystroke.key = letter.to_lowercase().to_string();
                    keystroke.key_char = Some(letter.to_string());
                    window.dispatch_keystroke(keystroke, cx);
                    window.draw(cx).clear(cx);
                }
            }
        }
        "run" => match crate::workspace::commands().into_iter().find(|(label, _, _)| *label == rest) {
            Some((_, _, action)) => window.dispatch_action(action, cx),
            None => eprintln!("step: no command named {rest:?}"),
        },
        "drop" => {
            let Some(position) = step_point(first) else {
                eprintln!("step: no point in {what} {rest}");
                return;
            };
            let paths = gpui_kit::ExternalPaths(second.split('|').map(std::path::PathBuf::from).collect());
            for event in [
                gpui_kit::FileDropEvent::Entered { position, paths },
                gpui_kit::FileDropEvent::Pending { position },
                gpui_kit::FileDropEvent::Submit { position },
            ] {
                window.dispatch_event(PlatformInput::FileDrop(event), cx);
                // What takes a drop is known once the drag is drawn over it.
                window.draw(cx).clear(cx);
            }
        }
        "lines-off" => step_lines_off(window, cx),
        "sidebar" => step_sidebar(cx),
        "clip" => step_clipboard(first, second, cx),
        "notified" => step_notified(first, cx),
        "shot" => step_shot(rest, window, cx),
        _ => eprintln!("step: unknown {what:?}"),
    }
}

/// A click on a notification of the assistant `id`, told from outside any window, as macOS tells it.
fn step_notified(id: &str, cx: &mut gpui_kit::App) {
    let id = id.to_owned();
    cx.defer(move |cx| crate::assistants::open_clicked(&id, cx));
}

/// Prints what each window's sidebar shows.
fn step_sidebar(cx: &gpui_kit::App) {
    for (_, workspace) in crate::workspace::all() {
        eprintln!("{}", workspace.read(cx).spike_sidebar(cx));
    }
}

/// What macOS itself does to close a window (its red button) or to quit (Quit in the Dock). Nothing
/// of GPUI's may be in use meanwhile, as when macOS does it.
#[expect(unsafe_code, reason = "sending AppKit the messages its own buttons send")]
fn step_macos(what: &str) {
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{MainThreadMarker, msg_send};
    let Some(main_thread) = MainThreadMarker::new() else { return };
    let app = objc2_app_kit::NSApplication::sharedApplication(main_thread);
    let nobody: Option<&AnyObject> = None;
    if what == "dock-quit" {
        app.terminate(nobody);
        return;
    }
    // SAFETY: each is sent to what answers it: the app's windows, and GPUI's window, its own delegate.
    unsafe {
        let windows: objc2::rc::Retained<objc2_foundation::NSArray<AnyObject>> = msg_send![&*app, windows];
        for window in windows {
            // Akyba's own window, not an assistant's on the Mac, which is a panel.
            let panel: Bool = msg_send![&*window, isKindOfClass: objc2::class!(NSPanel)];
            if panel.as_bool() {
                continue;
            }
            let delegate: *mut AnyObject = msg_send![&*window, delegate];
            let Some(delegate) = delegate.as_ref() else { continue };
            let closes: Bool = msg_send![delegate, windowShouldClose: &*window];
            eprintln!("the window closes: {}", closes.as_bool());
            if closes.as_bool() {
                let () = msg_send![&*window, close];
            }
            return;
        }
    }
}

/// Prints the menu bar's lines that are off now, asked as macOS does.
fn step_lines_off(window: &Window, cx: &gpui_kit::App) {
    for item in crate::menus().into_iter().flat_map(|menu| menu.items) {
        if let gpui_kit::MenuItem::Action { name, action, .. } = item
            && !window.is_action_available(action.as_ref(), cx)
        {
            eprintln!("line off: {name}");
        }
    }
}

/// Puts something on the run's own clipboard, as another app would (`clip text hello`, `clip image
/// /tmp/a.png`, `clip files /tmp/a.csv|/tmp/b`), or writes its text to a file (`clip save /tmp/a`).
fn step_clipboard(what: &str, rest: &str, cx: &mut gpui_kit::App) {
    use gpui_kit::{ClipboardEntry, ClipboardItem};
    match what {
        "text" => cx.write_to_clipboard(ClipboardItem::new_string(rest.to_owned())),
        "image" => match std::fs::read(rest) {
            Ok(bytes) => {
                let image = gpui_kit::Image::from_bytes(gpui_kit::ImageFormat::Png, bytes);
                cx.write_to_clipboard(ClipboardItem::new_image(&image));
            }
            Err(error) => eprintln!("step: can't read {rest}: {error}"),
        },
        "files" => {
            let paths = gpui_kit::ExternalPaths(rest.split('|').map(std::path::PathBuf::from).collect());
            cx.write_to_clipboard(ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(paths)] });
        }
        "save" => {
            let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
            if let Err(error) = std::fs::write(rest, text) {
                eprintln!("step: can't write {rest}: {error}");
            }
        }
        _ => eprintln!("step: unknown clip {what:?}"),
    }
}

#[cfg(feature = "capture")]
pub(crate) fn step_shot(path: &str, window: &mut Window, cx: &mut gpui_kit::App) {
    window.draw(cx).clear(cx);
    window.draw(cx).clear(cx);
    match window.render_to_image().map(|image| image.save(path)) {
        Ok(Ok(())) => eprintln!("screenshot: {path}"),
        Ok(Err(error)) => eprintln!("screenshot failed: {error}"),
        Err(error) => eprintln!("screenshot failed: {error}"),
    }
}

#[cfg(not(feature = "capture"))]
pub(crate) fn step_shot(_: &str, _: &mut Window, _: &mut gpui_kit::App) {}

/// For a spike: whether the simulator's screen is held back, as while it boots
/// (`AKYBA_SIMULATOR_WAITING=1`).
pub fn simulator_waiting() -> bool {
    std::env::var_os("AKYBA_SIMULATOR_WAITING").is_some()
}
