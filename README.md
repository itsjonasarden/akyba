<div align="center">

<img src="docs/images/icon.png" width="128" alt="Akyba's icon" />

# Akyba

**Run many coding agents side by side, and see which one needs you.**

A native macOS workbench for [Claude Code](https://claude.com/claude-code),
[Codex](https://developers.openai.com/codex) and Antigravity: a grid of terminals, a light editor, a
diff review, and a clear signal when an agent needs you.

<b>Download for macOS:</b> <a href="https://github.com/itsjonasarden/akyba/releases/latest/download/Akyba-apple-silicon.dmg"><b>Apple Silicon</b></a> or <a href="https://github.com/itsjonasarden/akyba/releases/latest/download/Akyba-intel.dmg">Intel</a>
·
<a href="https://akyba.dev">Website and docs</a>
·
<a href="docs/features.md">Everything it does</a>
·
<a href="docs/shortcuts.md">Shortcuts</a>
·
<a href="docs/faq.md">FAQ</a>

<a href="https://github.com/itsjonasarden/akyba/releases/latest"><img src="https://img.shields.io/github/v/release/itsjonasarden/akyba?label=release&color=2f6bff" alt="Latest release" /></a>
<img src="https://img.shields.io/badge/macOS-12%2B-555" alt="macOS 12 or newer" />
<a href="LICENSE"><img src="https://img.shields.io/github/license/itsjonasarden/akyba?color=555" alt="MIT licence" /></a>

</div>

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/akyba-window.png" />
  <img src="docs/images/agents.gif" alt="Akyba with four agents at work on itself: one rings orange because it needs you, then three ring green because they're done, and the title bar counts them" />
</picture>

## Why

One agent is a terminal. Five are a juggling act: which one finished, which one waits for a
permission, which one broke the build. Akyba puts them on one screen, tells you where to look, and
keeps the files and diffs they touch one click away. It isn't an IDE; it's where the agents live.

## What you get

- **Who needs you.** A pane rings orange when its agent waits for you and green when it's done. The
  title bar counts them on every Mac, and ⌘⇧A jumps to the next one.
- **Claude Code, Codex and Antigravity.** Pick one per agent, or give the same task to several and
  compare (Best of N). Each resumes after a restart, as it was.
- **Groups and worktrees.** New agent (⌘⇧N) makes a worktree on its own branch and starts the agent;
  groups keep a task's panes together.
- **Your issues.** ClickUp, GitHub, Jira or Linear in the side panel (⌘I): click one to start an
  agent on it.
- **Review and pull requests.** Every change with its diff, comments that go straight to the agent,
  one change staged or reverted at a time. Each pane shows its pull request and its checks; a merge
  conflict is resolved by the agent in one click.
- **Several accounts.** More than one Claude or Codex account; when one hits its limit, carry on in
  another.
- **Other Macs.** Link your other Macs: their repositories and agents show beside this Mac's, with
  their load in the status bar.
- **A simulator for your app.** Give a pane an iPhone simulator: its agent taps and types in it, and
  you watch it live.
- **Automations.** Agents on a schedule: every morning, on weekdays, every few hours.
- **A light editor**, with search, language servers and the project's own formatter.
- **A first run that sets you up**: your agents installed and logged in, a repository, your
  tracker, then a short tour of the window.

| ![Release 0.7, a group of four agents: one working, one waiting for an answer, two done](docs/images/akyba-window.png) |    ![Another Mac's repository, and its load](docs/images/other-macs.png)    |
| :--------------------------------------------------------------------------------------------------------------------: | :-------------------------------------------------------------------------: |
|                    ![An iPhone simulator beside the agent that uses it](docs/images/simulator.png)                     | ![Automations: an agent every weekday morning](docs/images/automations.png) |

[Everything Akyba does →](docs/features.md)

## Install

Download Akyba for your Mac:
[Apple Silicon](https://github.com/itsjonasarden/akyba/releases/latest/download/Akyba-apple-silicon.dmg)
(M1 and later) or [Intel](https://github.com/itsjonasarden/akyba/releases/latest/download/Akyba-intel.dmg).
Open the disk image and drag Akyba to Applications. It runs on macOS 12 (Monterey) or newer, with
[Claude Code](https://claude.com/claude-code), [Codex](https://developers.openai.com/codex) or
Antigravity; setup installs the one you pick if it isn't there. [Getting started](https://akyba.dev/docs/getting-started) walks through it.

Akyba updates itself: once a day it looks for a new release and downloads it quietly, and the
status bar offers **Restart to update**. To build it from the code, see [Develop](docs/develop.md).

## The shortcuts that matter

| Keys     | Does                                  |
| -------- | ------------------------------------- |
| ⌘⇧N      | New agent, in a worktree of its own   |
| ⌘⇧A      | Jump to the next agent that needs you |
| ⌘D / ⌘⇧D | Split right / down                    |
| ⌘⇧↩      | Maximise the focused pane             |
| ⌘I       | Show or hide your issues              |
| ⌘P       | Go to a file                          |
| ⌘⇧P      | Every command, by name                |

[All shortcuts →](docs/shortcuts.md)

## More

- [Everything Akyba does](docs/features.md)
- [Claude Code, Codex and Antigravity](docs/agents.md): how Akyba works with each, and what differs
- [Worktree recipe](docs/worktree-recipe.md): set up, run and check a worktree
- [Settings](docs/settings.md) · [Shortcuts](docs/shortcuts.md) · [FAQ](docs/faq.md)
- [Develop](docs/develop.md): build it, change it, [the rules](AGENTS.md)

## Licence

[MIT](LICENSE). Akyba bundles [Rajdhani](https://github.com/itfoundry/rajdhani) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (SIL Open Font Licence), a few
[Lucide](https://lucide.dev) icons (ISC), and [Sparkle](https://sparkle-project.org) (MIT) for updates.
