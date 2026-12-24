# Working on Akyba

Akyba is a native macOS workbench for running many Claude Code agents side by side: a grid of
terminals, a light editor, a diff review, and a clear signal when an agent needs you. It's Rust on
GPUI, macOS only. Read the [README](README.md) for what it does, and
[the design system](docs/design-system.md) and [the Rust stack](docs/rust-stack.md) before
changing how it looks or what it's built on.

These rules are for anyone changing Akyba, people and coding agents alike.

## Before you commit

```sh
pnpm install          # once: the commit hooks and the Markdown/JSON formatter
pnpm health           # format check, clippy, tests, unused dependencies, licences
```

`pnpm health` must pass. The pre-commit hook runs it, and formats staged files first.

- **Conventional Commits**, checked by commitlint: `type(scope): subject`, the subject in lowercase,
  the header at most 100 characters, body lines too. The scope is the area you touched: `app`,
  `editor`, `design`, `grid`, `files`, `git`, `pty`, `clickup`.
- One change per commit. A fix found on the way gets its own.
- No secrets, tokens or personal paths in code, tests, docs or screenshots.

## The code

| Crate                   | What belongs there                                                           |
| ----------------------- | ---------------------------------------------------------------------------- |
| `crates/akyba-core`     | Logic without UI: layout, agent states, git, imports, schemas, LSP client    |
| `crates/akyba`          | The app: window, views, editor panel, settings, everything GPUI              |
| `crates/akyba-terminal` | Shells in ptys, alacritty's engine, Claude Code's signals, the terminal view |
| `crates/akyba-design`   | Design tokens, compiled from `design/tokens.json`                            |
| `crates/akyba-bridge`   | Where the Claude Code plugin's hooks reach Akyba                             |

- **Logic goes in `akyba-core`, with tests.** If it can be tested without a window, it lives there.
- **Clippy pedantic is on** and warnings fail the build. No `unwrap()`; an `expect()` says what
  must be true. `unsafe` is denied outside a few AppKit calls that say why.
- **Nothing slow on the main thread.** Git, the file system, processes and language servers run in
  `cx.background_spawn`; the UI updates when they answer.
- **Comments say why**, in plain sentences, on items and on anything surprising. Match the density
  and voice of the code around you. Names are words, not abbreviations.
- **Every agent alike.** A feature works the same for Claude Code, Codex and Antigravity, on the Mac
  and the iPhone: same behaviour, same speed, same look. Build it for all three at once, not for
  Claude first. A difference is allowed only where an agent's CLI really gives us no way, and then
  it's written down in [docs/agents.md](docs/agents.md) and marked `unsupported` in the agents test.
  Test all three: fixtures or made-up sessions for each in unit tests and spikes, and
  `pnpm agents-test all` when a change touches how Akyba starts, reads or answers an agent. A
  report that tested one agent isn't done.
- **Stay generic.** Akyba is for anyone running agents: no company's workflow, ticket prefix or
  commands built in. Examples use `acme-web`, `ABC-123` and `/start`. Integrations (ClickUp, `gh`)
  are optional and invisible when unused.
- **Learn from other editors, don't copy them.** Zed and other GPL code can be read for ideas,
  never pasted. New dependencies must pass `cargo deny` (see `deny.toml`).
- **`vendor/` holds GPUI with Akyba's patches.** Change it only when there's no other way, mark the
  change "Akyba's patch", and list it in `vendor/README.md`. Its formatting stays upstream's.

## Rules and skills for agents

`.claude/` holds what a coding agent loads while it works here, kept short and pointing back to
this file and the docs rather than repeating them:

- **Rules** (`.claude/rules`), loaded by the files they govern: `ui.md` (the visual checklist,
  measured at 2x in light and dark), `testing.md` (which tests to write, and how to know one can
  fail), `phone-protocol.md`, and the iPhone's rules in `ios/`.
- **Skills** (`.claude/skills`): `see-akyba` (the one way to look at a change, Mac and iPhone),
  `audit-ui`, `audit-refactor`, `audit-qa`, `docs-check`, `parity-check` (every agent alike),
  `phone-crashes`, `release-check`, and two only a person starts: `/release` and `/correct`, which
  turns a mistake made twice into a check.
- **Agents** (`.claude/agents`): `auditor` and `qa-runner`, read-only reviewers that never saw the
  work.

A rule lives in one place. When a mistake keeps coming back, it becomes a check (`/correct`), not
another line.

## The design

Akyba has a design system, and the code follows it. Full rules in
[docs/design-system.md](docs/design-system.md); the ones that matter most:

- **Colours come from tokens** (`akyba_design::color`, through `theme::color`), never hex in code.
  Strokes and control fills are relative (`theme::overlay`, `separator`, `fill_*`): black in light
  mode, white in dark, at a low alpha.
- **Colour has a job or it isn't there.** Blue: working, and the primary action; a pane's blue ring
  means its agent works, never where the keyboard is (that ring is ink). Orange: needs you. Green: your turn. Red: errors, always with words. Everything else is neutral.
- **One theme, Cyberdeck, and the setup for more.** Square panels, opaque, true greys. The sidebar,
  panes and editor are cards (`chrome::panel`, `chrome::card`); controls that belong together sit
  in a `chrome::track`. A component draws the version its theme asks for, so a new theme is one
  more entry in `design/tokens.json`; see the design system.
- **Density:** controls are 28px tall (`chrome::CONTROL_HEIGHT`), cards 4px apart, padded 4px.
  Weights 350 for text, 400 for every button, the primary one too; 450 for names and headlines' key
  words; nothing above 450 (`theme::text_weight`, `theme::weight(text::LABEL)`, `theme::name_weight`).
- **Icon buttons have a tooltip** saying what they do: `chrome::tip(..)`, or `chrome::tip_for(..,
Action)` when a shortcut does the same, so the shortcut shows. A button that says what it does
  in words needs one only for its shortcut: no glyph or shortcut is drawn in a button. One tooltip per element (GPUI panics on two).
- **Only what can be clicked reacts to the pointer.** A mark or a label gets no hover.
- **Every feature has a way in you can see**, not only the command palette: a button where it
  applies (the arrow beside New agent, a pane's ⋯, the repo's ⋯, a chip) and its line in the menu
  bar (`set_menus` in `main.rs`). A feature found only by typing its name is a feature nobody finds.
- **Words:** sentence case, no emoji, buttons say what happens ("Add repo", not "OK").
- Both appearances, always: Cyberdeck in light and dark (`pnpm gallery`).

- **Sizes, spacing, corners, tones and icons come from the scales**: `.text_scale(text::LABEL)`,
  `len(space::SPACE_3)`, `theme::corner(radius::RADIUS_SM)`, `theme::tone(tone::HOVER)`, `icon::SM`,
  `size::ROW`. Views use the components in `chrome/` (its `layout`, `primitives` and `blocks`)
  and never ask which theme is on; a component asks the theme (`chrome::look()`) which version to
  draw. `crates/akyba/tests/design_rules.rs` checks this in `pnpm health`. `pnpm gallery` shows
  every component in the current theme.

`design/tokens.json` is the single source of the tokens, the themes included. The browsable design system (an artifact
linked from the design doc) is kept in step with it.

## Trying a change

Run it with `pnpm dev`. To see it without touching the keyboard or the mouse, Akyba's spikes drive it from
environment variables and save what the window draws, without capturing the screen
(see the top of `crates/akyba/src/spike.rs` for the full list):

```sh
cargo run -p akyba --features capture
# with, for example:
AKYBA_PROJECT=/path/to/repo AKYBA_PANES=2 AKYBA_HISTORY=1 \
AKYBA_SCREENSHOT=/tmp/shot.png AKYBA_SCREENSHOT_AFTER=5 AKYBA_QUIT_AFTER=7
```

- `AKYBA_USER_DATA=<dir>` keeps a test's settings out of your own.
- An automated run opens a real window, behind the others, and closes itself: it never comes forward
  or takes the keyboard, so whoever is at the Mac keeps typing into their own app. Don't add anything
  that activates a window in a spike. When someone is presenting or in a meeting, run nothing without
  `AKYBA_HIDDEN=1`: no window, Dock icon or menu bar item, no sound, no notification.
- Never capture the real screen (`screencapture`): it shows whatever else is open. Use
  `AKYBA_SCREENSHOT`, which renders Akyba's window alone.
- Language servers: `AKYBA_LSP_DEBUG=1` prints every message a server sends;
  `AKYBA_LSP_PROBE=line:col` asks the open file's server about a place and prints the answers.

### Agent tests

`pnpm agents-test [claude|codex|all]` checks every feature against the real agents, driven the way
the phone drives them: it starts a spike Akyba (its own settings, a port of its own on `::1`) over
a made-up repo in a temp folder, and runs each scenario (start, idle, reply, permission, picker, message,
conversation, subagent, picture, file, changes, review, name, scroll, ticket) with small prompts. It prints a
table of pass, fail and not supported, keeps its logs in the temp folder, and exits non-zero on a
failure. When it ends it takes the temp folder out of each agent's trusted folders, and nothing else. It spends real tokens, so it isn't part of `pnpm health`; run it after changing how
Akyba starts, reads or answers an agent. A scenario an agent can't do is marked in
`crates/akyba-phone/examples/agents_test.rs` (`unsupported`), not left to fail.

## Docs

A change people can see updates the docs in the same commit: [docs/features.md](docs/features.md),
[shortcuts](docs/shortcuts.md) and [settings](docs/settings.md), and the [README](README.md) when it
changes what Akyba is about. The README stays short: what Akyba is, a few lines per area, install. Screenshots in `docs/images` come from spikes over the demo set, never a real
checkout: made-up copies of Akyba's own repos (`akyba`, `akyba-phone`, `akyba-site`, and
`akyba-relay` on a linked Mac named Studio) that `scripts/demo/make-project.sh` builds in a temp
folder, with made-up AKY- issues, pull requests and panes; examples in code and tests stay
generic (`acme-web`, `ABC-123`). The README's animation, `docs/images/agents.gif`, is four
such screenshots with `AKYBA_FAKE_AGENTS=1` and `AKYBA_FAKE_STATES` set to the panes' states, joined
with ffmpeg after the window buttons are drawn on (an offscreen render has none); `docs/images/social-preview.png` is the card GitHub shows when the repo is linked (uploaded in
the repo's settings). It isn't a screenshot: it's drawn from `design/social-preview.html` with headless
Chrome at 1280x640, scale 2 (`--headless --disable-gpu --window-size=1280,640 --force-device-scale-factor=2 --screenshot`).

## Building the app

A release always brings its docs: `docs/releases/<version>.md` written for people, and the README,
features, settings, shortcuts and screenshots updated for what changed. `pnpm release` refuses
without the notes, and when there are new features but the docs haven't moved.

```sh
pnpm install-app      # Akyba.app in /Applications, for this Mac
pnpm test-app         # Akyba Test.app, to run beside it before a release (--install puts it there too)
pnpm dist:dmg         # a disk image each for Apple Silicon and Intel, to share
pnpm release 0.2.0    # publish a version: installed copies offer it within a day
```

The disk image's window (a background and Akyba's icon on the disk) is laid out by dmgbuild, run
through `uv`, so no Finder window opens while it builds; without `uv` the image is a plain one.
Its sources are `design/dmg-background.html` and `scripts/dmg.py`.

**Akyba Test** is a second app, tried for a day beside the released one before each release, so a bug in
it can't stop the day's work. `akyba_core::channel` reads which app is running from its bundle, never
from an environment variable (the panes' shells would inherit it), and holds what must differ: the
name, the data folder (`~/Library/Application Support/Akyba Test`), the phone's loopback port (7378)
and the names used in places both write (`akyba-test`: the Codex profile, git refs, temporary files).
Anything new that both apps could touch goes through it. Akyba Test has no updates, leaves Claude
Code's status line and Antigravity's MCP list to the released app, and on its first start offers a copy
of that app's settings (`channel::copy`). The accounts in the copy are borrowed: used at the released
app's path, where the agents find their logins, and never logged in to, logged out of, furnished or deleted.

`sh scripts/bundle.sh --test --from <folder>` bundles and signs an `akyba` and `akyba-mcp` already
built, on another Mac say, without building.

Releasing needs the Sparkle signing key in the publisher's keychain; updates signed with any other
key are refused by every installed Akyba.

The app is code-signed with the publisher's self-signed "Akyba Code Signing" certificate when
it's in the keychain (`scripts/bundle.sh` finds it), so every version has the same identity. Without it, builds are
signed ad hoc.

With the publisher's "Developer ID Application" certificate in the keychain and the `akyba-notary`
notarytool profile (`xcrun notarytool store-credentials akyba-notary`), `pnpm dist:dmg` signs
every piece with the hardened runtime and has each disk image notarised and stapled. Without
them, builds fall back to the self-signed certificate, and the disk image explains Open Anyway.
