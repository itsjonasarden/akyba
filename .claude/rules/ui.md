---
description: How a change to what Akyba draws is checked, on the Mac and the iPhone - the visual checklist, measured, in light and dark. Loaded with any view or design code.
paths:
  - crates/akyba/src/**
  - crates/akyba-design/**
  - crates/akyba-terminal/src/view*
  - design/**
  - ios/Akyba/**
  - ios/Widgets/**
  - ios/Notifications/**
---

# Changing what Akyba draws

The rules of the look live in [docs/design-system.md](../../docs/design-system.md) and the design
part of [AGENTS.md](../../AGENTS.md); read the sections your change touches. This file doesn't
repeat them. It adds how a change is checked, and the slips that keep coming back.

## See it, measured

- **A change you can see is rendered and looked at before anyone else sees it**, in light and dark,
  with [see-akyba](../skills/see-akyba/SKILL.md). Then it's shown to the maintainer, and committed only
  after their yes.
- **Measure, don't eyeball.** Crop at 2x (an offscreen frame is 3200x2000 for a 1600x1000 pt
  window) and count pixels: padding, centres, edges. A rule of thumb that works for another font
  doesn't hold for Oxanium. The report gives the numbers it measured.
- **The Mac and the iPhone match.** A pattern both draw is agreed for both and shown as a pair of
  screenshots, the Mac's and the phone's (the table in the design system's "Mac and iPhone").

## The checklist

Every crop passes all of these before it goes to anyone; the report says which were checked.

1. **Icons centred on their text**: on the capitals' visual centre, not the line box. A two-line
   row centres on both lines.
2. **One left edge per block**: the icon column, title, subtitle and buttons line up. A search
   field in a panel lines up with the panel's title and its rows' words on the left, with the same
   inset on the right.
3. **Even padding, measured**: a card's padding is the same on all four sides, title to top edge
   = last control to bottom edge = the sides.
4. **Edges are one stroke**: borders don't overlap by a pixel, dividers run between inner edges.
5. **Rows fill to the card's inner edges**: a hover or selected fill reaches the sides, the first
   row's top and the last row's bottom, and the row owns that room so hover and click cover it.
   The content doesn't move.
6. **Tags and second words sit on the name's baseline**, faint, the same size step.
7. **Floating surfaces** (menus, popovers, a dropdown's list) are one colour, never darker than
   what's under them, and hang 4px clear of what opened them.
8. **Quiet controls**: an icon or a word, not a boxed button, where that does. A choice of one
   value is a dropdown, never a segmented track or ◁ ▷ arrows.
9. **Buttons with an icon are optically balanced**: the text side gets more room than the icon
   side (the icon side about 0.75-0.8 of the text side, measured on ink), the icon on the capitals.
10. **Weights**: 350 for text, 400 for every control (the primary too: its blue sets it apart),
    450 for names and a headline's key words, nothing above 450. Tracking and line heights come
    from the tokens, never set by hand.
11. **Colour has a job**: blue working and the primary action, orange needs you, green your turn,
    red an error with words. Everything else is neutral. No glossy rims, glows or ornament.
12. **Icons over words**: a state is an icon and a colour, not an explaining label (a red pull
    request icon and "#158", not "#158 · checks failed"). An agent's state is always a square,
    told apart by its fill. Every mark can be explained in one sentence, or has a tooltip.
13. **Same size for the same role**, even spacing, nothing cramped or floating, sentence case.
14. **Dialogs, palettes and Settings open at once**: no entrance animation. A search field is a
    quiet fill with no blue focus ring, and shows recents until you type.
15. **Words as shipped**: short, no mention of the simulator, loopback, "for now" or how it's wired.
    Status words only when something's wrong.
16. **A setting's second line only when the title leaves a question**: what happens, in what
    order, what it doesn't do. Never the title again, the obvious or how it works inside.
17. **A visible way in**: a feature has a button where it applies and its line in the menu bar, not
    only a palette command.
18. **Light and dark**, both looked at.
19. **It looks like the rest of Akyba**: put it beside a screen that already shipped.

When a slip on this list happens twice, make it a check with [correct](../skills/correct/SKILL.md)
rather than another line here; `crates/akyba/tests/design_rules.rs` is where the Mac's live.
