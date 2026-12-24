<div align="center">

<img src="docs/images/icon.png" width="112" alt="Akyba's icon" />

# Akyba

**Run many coding agents side by side, and see which one needs you.**

A native Mac workbench for [Claude Code](https://claude.com/claude-code),
[Codex](https://developers.openai.com/codex) and Antigravity, with an iPhone app to answer them
from anywhere.

<a href="https://github.com/itsjonasarden/akyba/releases/latest/download/Akyba-apple-silicon.dmg"><b>Download for Mac</b></a>
·
<a href="https://apps.apple.com/app/akyba/id6847043844">iPhone app</a>
·
<a href="https://akyba.dev">akyba.dev</a>
·
<a href="https://akyba.dev/docs/getting-started">Docs</a>

<a href="https://github.com/itsjonasarden/akyba/releases/latest"><img src="https://img.shields.io/github/v/release/itsjonasarden/akyba?label=release&color=3d9bff" alt="Latest release" /></a>
<img src="https://img.shields.io/badge/macOS-12%2B-555" alt="macOS 12 or newer" />
<a href="LICENSE"><img src="https://img.shields.io/github/license/itsjonasarden/akyba?color=555" alt="MIT licence" /></a>

</div>

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/akyba-window.png" />
  <img src="docs/images/agents.gif" alt="Akyba with four agents at work on itself: one rings orange because it needs you, then three ring green because they're done, and the title bar counts them" />
</picture>

One agent is a terminal. Five are a juggling act: which one finished, which one waits for a
permission, which one broke the build. Akyba puts them on one screen and tells you where to look.
It isn't an IDE; it's where the agents live.

## What it does

- **Who needs you.** A pane rings orange when its agent waits for you, green when it's done. `⇧⌘A` jumps to the next one.
- **A worktree per agent.** New agent (`⇧⌘N`) makes a branch and a worktree and starts the agent in it.
- **Review every change.** A branch on one page, like a pull request: a guide to read it by, a second
  agent's findings under their lines, and your comments back to the agent in one message. Also on the iPhone.
- **Your issues.** ClickUp, GitHub, Jira or Linear: click an issue to start an agent on it.
- **Several accounts.** When an account nears its limit, carry on in another, or in another agent. At
  the limit, agents go on in another account by themselves.
- **Your other Macs.** Their repositories and agents beside this Mac's, in one window.
- **Automations.** Agents on a schedule: every weekday morning, every few hours.
- **Assistants.** Say in your own words what to watch and when: your mail, chat, tracker or
  calendar, through the servers your agent already has. They tell you what came in their own words,
  with a reply ready for your yes, in Akyba or over every app on your Mac, each with its own sounds.
- **From your iPhone.** See every agent, allow a command or answer in one tap, wherever you are.

<img src="docs/images/review.png" alt="The Review page: a chapter's diff with a second agent's finding and a comment under their lines, and To send beside them" />

[Everything Akyba does →](https://akyba.dev/docs/getting-started)

## Install

1. Download for [Apple Silicon](https://github.com/itsjonasarden/akyba/releases/latest/download/Akyba-apple-silicon.dmg)
   or [Intel](https://github.com/itsjonasarden/akyba/releases/latest/download/Akyba-intel.dmg), open
   it and drag Akyba to Applications. macOS 12 or newer.
2. The first run installs and signs in your agents, adds a repository and, if you like, your
   tracker.
3. For your other Macs and your iPhone ([Akyba on the App Store](https://apps.apple.com/app/akyba/id6847043844)),
   press Connect in Settings → Devices.

<p align="center">
  <img src="docs/images/iphone.png" width="300" alt="The iPhone app: a Mac and its agents, one needing you" />
</p>

Akyba updates itself. Free, no account, and it collects nothing about you
([privacy](https://akyba.dev/privacy)).

## Build from source

```sh
git clone https://github.com/itsjonasarden/akyba.git && cd akyba
pnpm install && pnpm dev
```

You need [rustup](https://rustup.rs) and [pnpm](https://pnpm.io). See [Develop](docs/develop.md) and
[Contributing](.github/CONTRIBUTING.md).

## Learn more

- [Docs](https://akyba.dev/docs/getting-started): every feature, with pictures
- [Shortcuts](https://akyba.dev/docs/shortcuts) · [Settings](https://akyba.dev/docs/settings) · [FAQ](https://akyba.dev/docs/faq)
- [Release notes](https://github.com/itsjonasarden/akyba/releases): what changed in each version
- Found a bug? [Open an issue](https://github.com/itsjonasarden/akyba/issues/new/choose) · A security problem? [Report it privately](.github/SECURITY.md)

## Licence

[MIT](LICENSE), made by [Jonas Arden](https://jonasarden.com). Akyba bundles
[Oxanium](https://github.com/sevmeyer/oxanium) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/)
(SIL Open Font Licence), a few [Lucide](https://lucide.dev) icons (ISC), and
[Sparkle](https://sparkle-project.org) (MIT) for updates.
