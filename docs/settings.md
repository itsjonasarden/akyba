# Settings

Open them with ⌘, or the gear in the title bar. Search finds any setting.

## General

| Setting                               | Default | Does                                                      |
| ------------------------------------- | ------- | --------------------------------------------------------- |
| Sort panes by state                   | Off     | Needs you first, then your turn, working, idle (also ⌃⌘S) |
| Open at login                         | Off     | Starts Akyba when you log in                              |
| Reopen panes and resume agents        | On      | When Akyba starts again                                   |
| Ask before quitting while agents work | On      |                                                           |
| Keep the Mac awake while agents work  | Off     | The display can still sleep                               |
| Dock badge for agents that need you   | On      |                                                           |
| Show in the menu bar                  | On      | With how many agents wait for you                         |
| Share .env files with worktrees       | On      | Also Claude Code's local files                            |
| Show hints                            | On      | A tip the first time you meet something                   |
| Check for updates daily               | On      | **Check now** checks at once                              |

Under **Notifications**, for while Akyba is in the background:

| Setting                       | Default | Does                  |
| ----------------------------- | ------- | --------------------- |
| When an agent needs you       | On      | A failed turn too     |
| When it's your turn           | On      |                       |
| Sound when an agent needs you | None    | One of macOS's sounds |
| Assistant sounds              | On      | Each assistant's own  |

Assistant sounds are each assistant's character's: when you pick it up and set it
down, when something it ran is done, when it tells you something, when something waits for you, and
when a digest is ready. While Akyba is in front they play in the app; behind it they come with the
notification, so Focus and Do Not Disturb silence them as they do any notification. None play in an
assistant's quiet hours, except for what you do to it yourself, and none for small things (a
reaction, a thanks). An assistant's own Settings has Sounds: As in Settings, On or Off, and Commands
on this Mac: what it may run without asking, what it never runs, and the folder they run in (see
[Features](features.md)).

## Permissions

Notifications, Full Disk Access (agents work in any folder without macOS asking), Local network (to
find your other Macs) and Developer Tools. Each row says whether it's given and opens its page in
System Settings.

## Appearance

| Setting                          | Default | Does                  |
| -------------------------------- | ------- | --------------------- |
| Appearance                       | System  | System, Light or Dark |
| Text size in terminals and files | 12      | Also ⌘+ and ⌘−        |
| Plan limits in the status bar    | On      |                       |

## Agents

| Setting                           | Default     | Does                                                                       |
| --------------------------------- | ----------- | -------------------------------------------------------------------------- |
| Show agents as                    | Terminal    | Terminal or Conversation, for every pane (⌥⌘T for one)                     |
| Show tool steps                   | Collapsed   | A conversation's steps as one line that sums them up, or each step         |
| Make a guide when a review opens  | On          | Another kind of agent than the author writes it, once per new commit       |
| Default agent                     | Claude Code | What New agent, Best of N and automations start                            |
| On this Mac                       | –           | Each agent's state, with **Install** or **Log in**                         |
| Add account                       | –           | Log in to another account; see [Accounts](https://akyba.dev/docs/accounts) |
| Switch accounts at a limit        | On          | Carries on in another account with room                                    |
| Start Claude Code with            | `claude`    | An alias works                                                             |
| Status line in Claude Code        | Off         | Model, context and the session's limit, in every terminal                  |
| Name panes after Claude's session | On          | A name you type wins                                                       |
| Name sessions after issues        | On          | `/start abc-224` names the session `ABC-224`                               |
| Start Codex with                  | `codex`     | An alias works                                                             |
| Status line in Codex              | Off         | Model, folder, branch, context and limits                                  |
| Start Antigravity with            | `agy`       | An alias works                                                             |
| Simulator tools in Antigravity    | On          | Adds Akyba's simulator tools to Antigravity                                |

## Repositories

Click a repository's name for its settings.

| Setting                             | Default                    | Does                                        |
| ----------------------------------- | -------------------------- | ------------------------------------------- |
| A row per tracker                   | Everything assigned to you | Which projects, teams or spaces it keeps to |
| Command for Claude Code on an issue | `claude -n {issue}`        | What starts the agent on an issue           |
| Command for Codex on an issue       | `codex`                    |                                             |
| Command for Antigravity on an issue | `agy`                      |                                             |
| A worktree per issue                | On                         | Turn off if the command makes its own       |
| First message on a pull request     | A request to review it     | Empty sends none                            |
| Forget this repository              | –                          | Removes its settings; its files stay        |

## Terminal

| Setting                                   | Default | Does                                      |
| ----------------------------------------- | ------- | ----------------------------------------- |
| Scroll panes sideways when they don't fit | On      | Off squeezes every pane into the window   |
| Narrowest pane, in characters             | 80      | Before the grid scrolls                   |
| Line spacing                              | Compact | Comfortable puts the lines further apart  |
| Copy on select                            | Off     |                                           |
| Open links with a click                   | On      | Off, links open with ⌘-click              |
| Use Option as Meta                        | Off     | ⌥B jumps a word back; ⌥ can't type @ or { |

Inside Claude Code, hold ⇧ or ⌥ to select with Akyba instead of Claude.

## Editor

| Setting         | Default |
| --------------- | ------- |
| Format on save  | On      |
| Tab width       | 2       |
| Wrap long lines | Off     |
| Line numbers    | On      |
| Indent guides   | On      |
| Show whitespace | Off     |

## Integrations

Connect ClickUp, Linear (API key), Jira (site, email, API token) or GitHub Issues (your `gh`
sign-in), any number at once. Keys are kept only on this Mac.

## Devices

| Setting                | Default        | Does                                                            |
| ---------------------- | -------------- | --------------------------------------------------------------- |
| Connect your devices   | Off            | Signs this Mac in to Tailscale, to link iPhones, iPads and Macs |
| Notify the phone after | 5 minutes away | How long this Mac goes untouched before your phone is notified  |

## Keyboard shortcuts

Click a shortcut, then press the keys you want.

Settings live in `~/Library/Application Support/Akyba/settings.json`.
