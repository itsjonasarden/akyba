---
name: audit-ui
description: Use before a change to what Akyba draws is shown or committed, Mac or iPhone - reviews the rendered result against the design system and the checklist in .claude/rules/ui.md, measured at 2x in light and dark, and the code against the design rules. Reports findings; changes nothing unless asked. Best run by an instance that didn't build it.
---

# Audit the UI

Akyba's UI breaks in ways the code doesn't show: an icon a pixel high, padding 40 on top and 15
below, a fill that stops short of the card's edge, dark mode forgotten. So this audit looks at the
picture first and the code second.

## 1. Scope

The diff (`git diff main...HEAD`, or the range you're given) and the screens it changes. List
each screen or component that draws differently, on the Mac and the iPhone. A change to a shared
pattern (one in the design system's "Mac and iPhone" table) covers both, even when the diff
touches one side.

## 2. Read the standard

- [.claude/rules/ui.md](../../rules/ui.md): the checklist.
- The sections of [docs/design-system.md](../../../docs/design-system.md) the change touches:
  which grey, what colour means, density, fonts and weights, Mac and iPhone.
- The design part of [AGENTS.md](../../../AGENTS.md).

A finding cites one of these. Taste that isn't written down is a question for the maintainer, not a finding.

## 3. Look

Get the crops with [see-akyba](../see-akyba/SKILL.md): each changed screen, light and dark, at 2x,
with hover and open states where the change has them, and the iPhone's pair for a shared pattern.
Then put each beside the same screen on `main` when you can build both; a change nobody asked for
is a finding.

Go through every point of the checklist on every crop, and **measure**: padding on all four sides,
the icon's centre against the capitals' centre, left edges, the gap a floating surface hangs at,
the icon and text sides of a button. Write the numbers down. A point you couldn't check is said, not
passed.

When no build is allowed, say the audit is code-only and INCONCLUSIVE for the picture.

## 4. Read the code

- Every size, space, corner, tone and icon comes from the scales; anything off them says why after
  `// off-scale:`. `design_rules.rs` catches most of this in `pnpm health`; look for what it can't
  see (a value computed from a literal, a new helper that draws its own shape).
- Views use the components in `chrome.rs` (on the phone, `Design/Chrome.swift`) and never ask
  which theme is on. A view that draws a button, a dropdown or a row of its own is a finding.
- Colours come from tokens, never hex; a colour without a job is a finding.
- Icon buttons have one tooltip (`chrome::tip`, or `tip_for` when a shortcut does the same).
- Only what can be clicked reacts to the pointer.
- A new feature has its visible way in and its menu-bar line (`set_menus` in `main.rs`).
- Words: sentence case, short, as shipped, buttons say what happens.
- The docs moved with it: features, shortcuts, settings, and screenshots from the demo set.

## 5. Report

Findings, most visible first, each with the crop (path and the area in it), what's wrong in pixels
("padding 12 top, 6 bottom: the checklist's even padding"), the rule it breaks, and the fix with the
file and line. Then the checklist, point by point: passed with its numbers, failed, or not checked
and why. A PASS names the crops it looked at. The audit proposes; it doesn't edit.
