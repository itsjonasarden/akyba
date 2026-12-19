# Settings

Open them with ⌘, or the gear in the title bar. Search finds any setting.

## General

| Setting                           | Default | Does                                                                        |
| --------------------------------- | ------- | --------------------------------------------------------------------------- |
| Open at login                     | Off     | Starts Akyba when you log in                                                |
| Reopen panes                      | On      | Reopens panes and resumes their agents                                      |
| Sort panes by state               | Off     | Needs you first, then your turn, working, idle (also ⌃⌘S)                   |
| Ask before quitting               | On      | While agents work                                                           |
| Keep the Mac awake                | Off     | While agents work; the display can sleep                                    |
| Dock badge                        | On      | How many agents need you                                                    |
| Menu bar icon                     | On      | How many agents wait for you                                                |
| Share `.env` files with worktrees | On      | Every worktree links to the main checkout's `.env` and Claude's local files |
| Hints                             | On      | A tip the first time you meet something                                     |
| Check for updates                 | On      | Daily; **Check now** checks at once                                         |
| Notify when an agent needs you    | On      | While Akyba is in the background; a failed turn too                         |
| Notify when it's your turn        | On      | While Akyba is in the background                                            |
| Sound                             | Off     | When an agent needs you                                                     |

## Permissions

Notifications, Full Disk Access (agents work in any folder without macOS asking), Local Network (to
find your other Macs) and Developer Tools. Each row says whether it's given and opens its page in
System Settings.

## Appearance

| Setting                  | Default | Does                                 |
| ------------------------ | ------- | ------------------------------------ |
| Appearance               | System  | System, Light or Dark                |
| Text size                | 13      | Terminals and files (also ⌘+ and ⌘−) |
| Limits in the status bar | On      | Your plans' limits                   |

## Agents

| Setting                        | Default                  | Does                                                                                   |
| ------------------------------ | ------------------------ | -------------------------------------------------------------------------------------- |
| Show agents as                 | Terminal                 | Terminal or conversation, for every pane (⌥⌘T for one)                                 |
| New agents start               | Claude Code              | Claude Code, Codex or Antigravity; **Install** or **Log in** for one that isn't ready  |
| Command                        | `claude`, `codex`, `agy` | Or your own alias                                                                      |
| Akyba's status line            | Off                      | Model, context and the session's limit under Claude Code's prompt                      |
| Codex status line              | Off                      | Model, folder, branch, context and limits                                              |
| Name panes after the session   | On                       | A name you type wins                                                                   |
| Name sessions after issues     | On                       | `/start abc-224` names the session `ABC-224`                                           |
| Accounts                       | –                        | Add, rename, remove, pick the default; see [Accounts](https://akyba.dev/docs/accounts) |
| Switch accounts at a limit     | On                       | Carries on in another account with room                                                |
| Simulator tools in Antigravity | On                       | Adds Akyba's simulator tools to Antigravity                                            |

## Repositories

Click a repository's name for its settings.

| Setting                | Default                      | Does                                                                     |
| ---------------------- | ---------------------------- | ------------------------------------------------------------------------ |
| Issues                 | Everything assigned to you   | Which projects, teams or spaces it keeps to, per tracker                 |
| Issue command          | `claude -n {issue}`, `codex` | What starts an agent on an issue, per agent                              |
| Pull request message   | A request to review it       | The first message to an agent reviewing a pull request; empty sends none |
| Own worktree per issue | On                           | Off when the command makes its own                                       |
| Forget this repository | –                            | Removes its settings; its files aren't touched                           |

## Terminal

| Setting               | Default       | Does                                               |
| --------------------- | ------------- | -------------------------------------------------- |
| Option as Meta        | Off           | ⌥B jumps a word back instead of typing a character |
| Copy on select        | Off           | Copies text as soon as you select it               |
| Scroll panes sideways | On            | Off squeezes every pane into the window            |
| Narrowest pane        | 80 characters | How narrow a pane gets before the grid scrolls     |

Inside Claude Code, hold ⇧ or ⌥ to select with Akyba instead of Claude.

## Editor

| Setting            | Default |
| ------------------ | ------- |
| Format on save     | On      |
| Wrap long lines    | Off     |
| Line numbers       | On      |
| Indent guides      | On      |
| Visible whitespace | Off     |
| Tab width          | 2       |

## Integrations

Connect ClickUp, Linear (API key), Jira (site, email, API token) or GitHub Issues (your `gh`
sign-in), any number at once. Keys are kept in a file only you can read.

## Devices

| Setting                | Default        | Does                                                            |
| ---------------------- | -------------- | --------------------------------------------------------------- |
| Connect                | Off            | Signs this Mac in to Tailscale, to link iPhones, iPads and Macs |
| Notify the phone after | 5 minutes away | How long this Mac goes untouched before your phone is notified  |

## Keyboard shortcuts

Click a shortcut and press the new keys.

Settings live in `~/Library/Application Support/Akyba/settings.json`.
