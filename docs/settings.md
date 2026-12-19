# Settings

Open them with ⌘, or the gear in the title bar: sections on the left, in groups parted by a line
(General, Permissions, Appearance; Agents, Repositories, Terminal, Editor; Integrations,
Devices; Keyboard shortcuts), with a search across all of them. They're stored in `~/Library/Application Support/Akyba/settings.json`, along with which
panels (sidebar, editor, issues) were showing, so Akyba opens with the same ones.

- **General**: open at login; reopening panes and resuming their agents (on); sorting panes by
  state (off: each group's panes keep in order, needs you first, then your turn, working and idle,
  the pane you're typing in staying where it is; also in a group's ⋯, View → Sort Panes by State
  and ⌃⌘S); asking before quitting while agents work (on); keeping the Mac awake while agents work
  (off; the display can still sleep); the Dock badge for agents that need you (on); showing Akyba
  in the menu bar, with how many wait for you; sharing `.env` files with worktrees, linked so a
  change in one is in both (Claude Code's own local files too, see [agents](agents.md)); hints the
  first time you meet something new (on); checking for updates daily (on), and Check now beside
  Akyba's version. Under Notifications, the iPhone's two switches in the same words, for while Akyba
  is in the background: when an agent needs you (a failed turn too) and when it's your turn, each on
  its own (only in the installed app); and a sound when an agent needs you (one of macOS's own, off
  by default, with a button to hear it).
- **Permissions**: each macOS permission Akyba uses or works better with, whether it's given, why it
  helps (where that isn't plain from its name) and Open System Settings on its page: notifications (Allow while never asked), Full Disk
  Access (agents read and write anywhere without macOS asking for each folder), the local network
  (asked the first time Akyba looks for your other Macs; it's in Privacy & Security, under Local Network) and Developer Tools (optional: macOS lists
  only apps added with +, so its button also shows Akyba.app in Finder to drag in). Read again
  whenever Akyba comes to the front.
- **Appearance**: System, Light or Dark; the text size in terminals and files; plan limits in the status bar. Akyba has one theme, Cyberdeck; the theme row shows up here once there's more than one to choose from.
- **Agents**: show agents as, for every pane and agent: their terminal, or their conversation,
  formatted, with a message box (⌥⌘T switches one pane). Which agents Akyba found (Claude Code, Codex, Antigravity: installed and logged in), with Install or Log in for one that isn't, and the default agent (New agent, Best of N and
  automations start it, and remember what you pick there). Akyba's status line under Claude Code's prompt (model, context, the task list's
  step, the session's limit), in Akyba and in any other terminal; turning it on keeps the one you
  had, to put back. What starts each agent, `claude` and `codex` or an alias of your own (`cdsk`, say):
  Akyba types what it needs after it, so a resumed session is `cdsk --resume …`. Codex's status line (its own items: model, folder, branch, context, limits), in
  the Codex sessions Akyba starts. Panes named after Claude's session (a name you type yourself always wins); sessions
  named after issues, so `/start abc-224` renames the session to `ABC-224`, as `/rename ABC-224`
  would. Issues mentioned in normal prompts never rename anything. Each agent's accounts: who
  each is logged in as (its email, when the agent gives one), which hold the same login, which one new agents start on (Default), Rename and Remove, and Add account,
  which logs in to another one in a pane, sharing the main account's settings or not. Switch accounts
  at a limit (on): an agent stopped by its account's limit goes on by itself in another of its accounts
  that has room; off, its pane only offers to. One Antigravity account per Mac: it signs in once. Simulator tools
  in Antigravity (on): Akyba adds them to your own Antigravity setup once
  (`agy mcp add akyba-simulator`), says so in the pane in front, and turning it off removes them.
- **Repositories**: every repository Akyba has opened, the one open now first and unfolded. Click
  a repository's name to unfold its settings: which issues it keeps to in each connected tracker,
  the commands an issue starts, one for each agent (`claude -n {issue}` and `codex` by default;
  `claude -n {issue} "/start {issue}"` sends the agent a first message, so it starts working at
  once, and is each field's example while it's empty), the first message on a pull request
  ({number}, {title}, {branch} and {url} filled in; empty sends none), and whether an issue gets its
  own worktree (off when the command makes its own). Its last row,
  Forget this repository, asks first: its settings go and it leaves your recent repositories; its
  files aren't touched.
- **Terminal**: using Option as Meta (Option+B jumps a word back in the shell) instead of typing the
  characters your keyboard layout puts on it; copy on select; scrolling panes sideways (on, or every pane squeezed
  into the window) and how narrow a pane may get before the grid scrolls (80 characters). Inside Claude Code, dragging selects
  in Claude itself and copies what you select; hold Shift or Option to select with Akyba instead.
  Dropping files (a screenshot, say) on a terminal types their paths, so the agent attaches them;
  the terminal they'll land in lights up while you drag. On a linked Mac's terminal they're sent there first.
- **Editor**: format on save (with the formatter your project already uses), wrapping long lines,
  line numbers, indent guides, visible whitespace, tab width.
- **Integrations** (optional): where issues come from: ClickUp, GitHub Issues, Jira and Linear,
  each with its own Connect, any number at once. For ClickUp and Linear your API key, for Jira your
  site, email and API token, kept in a file only you can read. GitHub Issues uses `gh`'s own
  sign-in: its card says which account gh is signed in as, and Use turns it on. Not signed in, Sign in
  shows a one-time code: Copy and open GitHub, enter it there, and it connects by itself. Signing in
  also lets `git` clone and push with that account, which adds a line for github.com to your git
  settings; a credential helper you set for github.com yourself stays as it is. Without `gh`, Install
  gets it, with Homebrew if you have it, else GitHub's own release, checked and put in
  `~/.local/bin`.
- **Devices** (off until you press Connect): your iPhone, iPad and other Macs. Connect signs this Mac in
  to Tailscale in the browser; then there's a switch, and the account, with Sign out at the foot of the
  page. Your other Macs on the account are listed with Add, devices asking to be let in with Allow, and
  every device linked or allowed with its state and Remove. Add an iPhone or iPad opens the QR code it
  scans (Show code); Add a Mac and Paste a link from another Mac (Copy link, Paste link) do the same
  between Macs. Notify the phone after: your phone stays silent while you use this Mac, and each agent
  notifies once, until you look. It sets how long this Mac goes untouched (no key, click or pointer
  move, in any app) before your phone is notified again: 1 minute away, 5 minutes away (the default),
  15 or 30 minutes away, or Right away; a locked or sleeping Mac counts as away at once. Search finds
  it by phone, iPhone, iPad, Mac, Tailscale, remote, link or notifications. Also in the menu bar:
  Akyba → Devices….
- **Keyboard shortcuts**: click one and press the keys you want; a shortcut that had them gives them
  up.
