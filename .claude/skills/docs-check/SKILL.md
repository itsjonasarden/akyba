---
name: docs-check
description: For a diff, list which docs must change - features, shortcuts, settings, the README, agents, the phone protocol, the design system, the menu bar - and which screenshots are stale; and check that every shortcut, setting and menu line the docs name exists in the code, and the other way round. Reports; edits only when asked.
---

# Check the docs

A change people can see updates the docs in the same commit (AGENTS.md, "Docs"). The docs fell
behind for several releases once, and screenshots showed old UI. This finds what's missing before
that happens.

## 1. What the change touches

Diff the range (`git diff main...HEAD`, or the last tag for a release:
`git diff $(git describe --tags --abbrev=0)..HEAD`). Sort each change by what a person notices:
a new or changed feature, a shortcut, a setting, a menu line, words on screen, an agent's support, the
phone, how it looks. Internal changes need no docs.

## 2. Which docs owe a change

| The change                                               | The docs                                                                 |
| -------------------------------------------------------- | ------------------------------------------------------------------------ |
| A feature added, changed or removed                      | `docs/features.md`; the README when it changes what Akyba is about       |
| A shortcut                                               | `docs/shortcuts.md`, and the menu line that shows it                     |
| A setting                                                | `docs/settings.md`                                                       |
| A way in (a button, a menu)                              | the menu bar (`set_menus` in `crates/akyba/src/main.rs`) and features.md |
| What an agent can do, or can't                           | `docs/agents.md` (and `agent-screens.md` for what its screens show)      |
| A message between the Mac and the phone                  | `docs/phone-protocol.md`                                                 |
| A token, a component, a pattern the Mac and iPhone share | `docs/design-system.md`                                                  |
| Anything in a picture                                    | the screenshots below                                                    |
| A release                                                | `docs/releases/<version>.md`, written for people                         |

## 3. Stale pictures

From the diff, which pictures show something that changed: `docs/images` (each one is referenced
from a doc, so find where with `rg`), the README's `docs/images/agents.gif`,
`docs/images/social-preview.png` (from `design/social-preview.html`), the disk image's background
(`design/dmg-background.html`), the App Store sets, and the website's pictures. List each with what
in it is stale. They're remade with [see-akyba](../see-akyba/SKILL.md) over the demo set, never a real
checkout.

## 4. The docs against the code

Both ways:

- Every shortcut in `docs/shortcuts.md` is bound in the code to what the doc says, and every
  default binding in the code is in the doc.
- Every setting in `docs/settings.md` exists in `crates/akyba/src/settings.rs` (and its section in
  Settings), and every setting a person can change is in the doc.
- Every menu line the docs name is in `set_menus`, and every feature in the menu bar is in
  `docs/features.md`.
- Every agent claim in `docs/agents.md` matches the agents test's `unsupported` list in
  `crates/akyba-phone/examples/agents_test.rs`.

Before trusting an empty search, run the same pattern on something you know is there.

## 5. Report

Two lists: what the change owes (doc, what to add or change, in a line each) and where the docs and
the code disagree (`file:line` on both sides). Stale pictures with what's stale. Edit nothing unless
asked; when asked, the docs go in the same commit as the change.
