# Design system

Akyba has one theme, **Cyberdeck**: square panels on an opaque near-black ground, true greys, neon signals, Oxanium. Grey almost everywhere, and colour only where it has a job. It comes in light and dark. Themes are described in the tokens rather than written in code, so another can be added later as one more entry (see [Adding a theme](#adding-a-theme)).

- **Browsable reference:** the Akyba Design System artifact, https://claude.ai/artifact/T1AStNjEW6sEdXwrDB2XRm: brand book, tokens, the type, and the mark. Its `tokens.json` is generated from `design/tokens.json`.
- **In this repo:** `design/tokens.json` (the tokens; the artifact's are generated from it) and `design/components.css` (the component classes the previews use). `crates/akyba-design` compiles the tokens into Rust constants with a dark and a light value each, so a token changes in one place.

![The Akyba main window](images/akyba-window.png)

## How it's built

Four layers, each using only the one below it:

1. **Tokens**, `design/tokens.json`: colours (a dark and a light value each), tones (how strong a relative fill or stroke is), the spacing scale, radii, shadows, fonts, the type scale, icon sizes, sizes (controls, rows, dots, the title bar, dialogs), and the themes.
2. **`crates/akyba-design`** compiles them into constants: `color::INK`, `tone::EDGE`, `space::SPACE_3`, `text::LABEL`, `icon::SM`, `size::ROW`, `THEMES`. Nothing in it is written by hand.
3. **Components**, `crates/akyba/src/chrome/`, in three layers of their own, each using the ones before it: `layout/` (surfaces, stacks, card lists, scrolling, splits), `primitives/` (controls and marks, each drawing its own states) and `blocks/` (whole parts: dialogs, choices, the sidebar, empty areas). Views name every one as `chrome::…`. They are `button`, `split_button` (a button with other ways of doing the same behind a chevron at its end: Merge, then squash, a merge commit or rebase), the quiet buttons (`quiet_button`, `quiet_toggle` for one that's on or off, `quiet_icon_button`, `quiet_menu_button` for one that opens a menu), `fold_line` (every fold of unchanged lines in a diff), `icon_button`, `corner_button`, `track` and `track_item`, `tab` and `tab_row`, `choice` (a dropdown of values, built on `dropdown`, `dropdown_list` and `dropdown_row`), `field_list` (what a search field finds, hung off its bottom edge as wide as it is, up to eight rows), `switch`, `toggle_chip` (one of several things each on or off, side by side in a `chip_row`: a schedule's days), `input`, `panel` and `card`, `floating`, `dialog`, the lines of every menu, dropdown and search list (`menu_list`, `menu_row`, `menu_label`, `menu_separator`, `menu_shortcut`), and the menu in `shell/menu.rs`, built from them. A component reads the theme (`chrome::look()`) and draws the version it asks for.
4. **Views** put components together. A view never writes a size, a spacing or a radius of its own, and never asks which theme is on.

`crates/akyba/tests/design_rules.rs` holds the views to that, in `pnpm health`:

- text sizes come from the type scale: `.text_scale(text::META)`, not `.text_size(px(12.))`;
- spacing comes from the spacing scale: `.gap(len(space::SPACE_1))`, not `.gap(px(4.))`;
- line heights come from the type scale: `.line_height(px(text::META.line_height))`;
- corners come from the theme: `.rounded(theme::corner(radius::RADIUS_SM))` (square in Cyberdeck: nothing cut, nothing rounded);
- fills and strokes come in the tones: `theme::tone(tone::HOVER)`, not `overlay(0.06)`;
- icons come in the icon sizes: `chrome::icon(name, icon::SM, …)`;
- nothing compares theme names.

A value off a scale that a shape needs (a dot lined up with the first line of text, a badge's padding) says why on its line, after `// off-scale:`. Components and `theme.rs` draw shapes, so they may write pixels.

**The gallery** shows every component in every state, in the appearance Settings has: `pnpm gallery`. With `AKYBA_GALLERY=1 AKYBA_SCREENSHOT=…` it is pictured offscreen like any spike, so a component's change can be seen in light and dark side by side before it ships.

## Which grey words are

| Ink         | Dark / light          | What                                                 |
| ----------- | --------------------- | ---------------------------------------------------- |
| `ink`       | `#ececec` / `#0b0b0c` | Titles, the active tab, the selected row's name      |
| `ink-body`  | `#d4d4d4` / `#222223` | The name of every row in a list, running text        |
| `ink-muted` | `#a8a8a8` / `#555555` | Icons, inactive tabs, section headings, second lines |
| `ink-faint` | `#8c8c8c` / `#666666` | Counts, times, placeholders, idle marks              |
| `ink-quiet` | `#7d7d7d` / `#707070` | Files git ignores, an issue's id                     |

What you read and click is never secondary text: a list's names lead, over their icons. A view doesn't pick these itself: `chrome::row_name(selected)` colours a row's name in every list and `chrome::row_quiet()` what steps back in it (the phone: `palette.rowName(selected:)` and `palette.rowQuiet`); `design_rules.rs` checks it. `ink-quiet` is 4.6:1 on `surface`, in both appearances, and falls under 4.5:1 anywhere else, so on a hovered row or a raised surface `chrome::row_quiet_lit()` (`ink-faint`) takes its place. Each ink's contrast on every ground is written in `tokens.json`, and a test measures it.

A setting's grey second line is there only when its title alone leaves a real question or would surprise: what happens, in what order, what it doesn't do. "Sort panes by state" says "Needs you first. The pane you're typing in stays put."; "Keep the Mac awake while agents work" says "The display can still sleep." A title that says it all ("Ask before quitting while agents work") has none. The line never says the title again in other words, never the obvious, never how it works inside. The iPhone's settings keep the same rule.

## Which grey a line is

Every line has a stated reason for its grey: three greys, lighter the further a line sits from the ground.

| Line    | Where                                                                                                          | Component               |
| ------- | -------------------------------------------------------------------------------------------------------------- | ----------------------- |
| Inside  | The hairline between rows or parts within a card                                                               | `chrome::line::inside`  |
| Card    | A card's own edge, where it meets the ground: panes, panels, the sidebar, settings groups                      | `chrome::line::card`    |
| Control | The edge of what you press or what floats above the rest: buttons, fields, switches, dropdowns, menus, dialogs | `chrome::line::control` |

A state's colour (blue working, orange needs you, green your turn) replaces a card's edge. The pane with the keyboard is ringed in ink at the `focus` tone instead (55%, the same in dark and light: white in dark, black in light, softer than full ink; `chrome::keyboard_ring`, the one place that decides it): blue never means focus. Orange and green win over it; it wins over blue. Text fields keep their own focus look. Nothing else picks its own grey; `design_rules.rs` checks that no view strokes with a tone of its own. The iPhone follows the same rule.

## What colour means

| Colour | Means                                                  | Where                                            |
| ------ | ------------------------------------------------------ | ------------------------------------------------ |
| Blue   | Alive: an agent working, the action                    | Working dots, a working pane, the primary button |
| Orange | **Needs you**: a question, a permission prompt, a stop | Pane ring, the tab's dot, the title-bar count    |
| Green  | **Your turn**: the turn finished with nothing pending  | Pane ring, the tab's dot, the title-bar count    |
| Red    | An error, in its own words                             | The tab's dot; the pane counts as needing you    |

Orange and green split "come back" in two: orange is waiting on you, green is done and safe to read.

The colour is on the mark and the words beside it are ink, in light and in dark: a count's square, an error's red alert icon, a dot before "Unread" (`theme::word` gives ink, `theme::marks_only` draws the marks). Primary and danger buttons keep their coloured words in both.

An agent's state is a square in its colour, and each state has its own fill, so colour is never the only sign (`chrome::state_mark`, the same on the iPhone): needs you filled, working filled in its bottom half, your turn outlined, an error outlined round a dot, idle a faint outline. Squares mean an agent's state and nothing else (a ticket's status, beside its words, is the one other square, drawn in the nearest of Akyba's blue, orange, green, red or grey whatever colour its tracker gave it: `akyba_core::grid::status_hue`). A pane shows its state as its edge: orange, green, or blue while its agent works.

## Cyberdeck

True-grey neutrals on an opaque near-black ground (near-white in light mode); saturated signal colours, neon on the dark ground and deep on the light, meaning what Akyba's mean (blue working, orange needs you, green your turn, red errors). Square panels, buttons, selections and menus, every corner square, nothing cut and nothing rounded, with a 1px edge that takes the status ring's colour; cards 4px apart. A selection is an ink outline round a faint fill, and buttons are the same outline (the primary one blue, its words blue too), their words alone: no arrow, return or icon drawn in them (a shortcut shows in a tooltip or beside a menu line). Tabs are words over a bar; every choice of one value is a dropdown, a field with a chevron over a list hung 4px below it, the chosen value filled as a picked group is and checked at the row's right end (no column kept for the check on the left: the values start at a menu's inset), the one under the pointer a fainter fill, no outline round either, each fill running the list's full width with the values flush one under another (a list of many, like repositories, scrolls and has a search field); every menu, right click's menu and submenu, and every list that picks one (Settings' sections, `chrome::list_item`), draws its lines the same way, as the file tree's rows are: the line under the pointer a faint fill from the menu's edge to its edge, the picked line or the one the keyboard is on the stronger fill, never an outline or an inset box (`chrome::menu_row` in a `chrome::menu_list`, a 1px in from the floating edge so the edge stays one stroke; icons and words 12px in, section labels small and faint over their lines, separators from the words' edge to as far in on the right with the rows on either side meeting them, so a fill runs up to the line, a shortcut faint at the right end, a two-line entry centred on both lines). `design_rules.rs` keeps outlines out of them; only on and off is a switch; a switch is the word and a square box. Several things each on or off side by side (a schedule's days, Mo to Su) are toggle chips in a row of their own: 28 by 28 and 2 apart (a week is 208 by 28), no stroke and no ground round them, so the first starts where the words above it do; drawn as group rows are, the picked fill while on, a fainter fill under the pointer, plain words in the row's colour while off, at 450 like every control. Everything that floats (menus, popovers, a dropdown's list) stands on the raised surface of the dialogs and the usage card, never darker than what's under it, and hangs 4px clear of what opened it; an icon beside words is centred on the capitals, or on both lines of a two-line entry. A small word after a name ("Default") is the name's size on its baseline, faint (`chrome::tag`). Focus is ink, not blue; the editor's current line is marked by its number alone. Each setting is its own slab, agent and usage cards are grey slabs, usage meters are rows of low slanted segments. An empty area is plain, with Akyba's mark above its words. The title bar's controls stand bare, as tall as the tabs.

Its icons are Akyba's own Lucide icons drawn sharp: square line ends, mitred joins, square corners and square dots, made from the same drawings as they load (`akyba_core::files::sharp_icon`). Where Lucide has an angular icon that means the same as a round one, Cyberdeck draws that instead (`iconSwaps`): the square key, the stacked server for a table, square checks and crosses, the bracketed magnifier, and brackets for Follow. Its dots, badges and handles are square too (`chrome::pill`). Its dialogs are Akyba's own square frame with a sharp close (`chrome::dialog`); every dialog opens through it.

## Themes

A theme is a description in `design/tokens.json` (under `themes`), not code: its name, font, corners (`square` today), the gap between cards, the colour of focus, the width of a setting's control, and which version of each control it draws: icons, title bar, tabs, selection, choices, switch, buttons, menus, setting rows, meters, empty areas, agent cards and the editor's current line. `themes.options` lists every version that exists, with what it looks like. Today each control has one version, Cyberdeck's.

In Rust, `Look` holds a theme's choices and each control is an enum (`akyba_design::Tabs`, `Buttons`, …) with a variant per version. A component asks for its version with an irrefutable `let` while there is only one (`let Tabs::Underline = look().tabs;` in `chrome::tab`), so a new version stops the build at exactly the components that must learn to draw it.

### Adding a theme

1. Add an entry to `themes.themes` in `design/tokens.json` with a new `id`, choosing a version of each control.
2. Give the colours that differ an `<id>-dark` and an `<id>-light` value (and the shadows, if they differ); the rest borrow the first theme's plain `dark` and `light` values. `crates/akyba-design/build.rs` and `scripts/ios-tokens.mjs` read the same keys; add the theme to the list at the top of the latter for the iPhone.
3. If it needs a font, add its family under `type.families` and its files to `crates/akyba/assets/fonts` (loaded in `main.rs`).
4. For a version of a control that doesn't exist yet (rounded corners, tabs in a track, a filled button): add it to `themes.options`, add the variant to its enum in `crates/akyba-design/src/lib.rs`, and build. Each `let` the build stops at becomes a `match` with the new version's drawing beside Cyberdeck's, in that one component. Rounded corners are already scaled: the radius tokens nest from the macOS window inward (window about 16, cards 10, controls 6, chips 4), and `theme::corner` returns them once a theme's `corners` is round.
5. The theme row in Settings → Appearance appears by itself once there are two themes.
6. Look at it with `pnpm gallery`, in light and dark, then in the app.

## The iPhone's scales

The iPhone app uses the same colours, tones and theme, from the same file. Being touched rather than pointed at, it has its own scales under `phone` in `design/tokens.json`: spacing on Apple's 4-point grid (`tight` 4, `gap` 8, `row` 12, `edge` 16, `group` 24, `section` 32), type (title 19, name 16, body 15, secondary 13, label 12 in capitals; weights, letter spacing and line heights as the Mac's, below), icons (16 inline, 20 in buttons, 56 for a screen's one picture) and heights (header 52, rows, buttons and touch targets 44, compact buttons 32). `scripts/ios-tokens.mjs` writes them as Swift, and the phone's components are named after `chrome`'s.

## Mac and iPhone

The Mac and the iPhone draw the same things the same way: one pattern, a component on each side.
Before either side builds a new piece of UI, its pattern (component, sizes, states, words) is agreed
for both, and it's shown as a pair of screenshots, the Mac's and the phone's. The phone column is
kept by whoever changes the phone.

| Pattern                                                                                                                                                                                                                     | Mac                                                            | iPhone                                                                                                        |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Agent choice: a dropdown of the ready agents, each by its mark and name. Only where an agent is chosen for later (Settings, automations); starting one uses the default, the other by ⌥Return (Mac) or a long press (phone) | `chrome::choice` with `Choice::agent` (`agent_choice::switch`) | `MenuButton` + `Menus.Item.more` (New agent with the default's mark; a long press offers the other)           |
| Agent mark: the maker's logo in one colour, never its brand colour                                                                                                                                                          | `chrome::agent_mark`, `chrome::AGENT_MARK` (16pt)              | `AkybaIcon(name: agent.icon)`, `IconSize.control` (20pt)                                                      |
| Agent state: a square in the state's colour                                                                                                                                                                                 | `chrome::state_mark`                                           | `Mark(state:)`                                                                                                |
| Pull request: its icon in its state's colour and its number; red when checks failed                                                                                                                                         | `workspace::pull_request_chip`                                 | `PullRequestMark`                                                                                             |
| Ticket: its status's square and its key                                                                                                                                                                                     | `ticket_picker::status_dot`, `workspace::ticket_chip`          | `TicketRow`, the details row's ticket chip                                                                    |
| Ticket list: grouped by status, key and title per row                                                                                                                                                                       | `tickets_view`, `ticket_picker`                                | `TicketsSheet` (a tap starts the default agent)                                                               |
| Menu: lines with an icon and words, facts above the actions                                                                                                                                                                 | `menu`                                                         | `MenuButton`, `Menus`                                                                                         |
| Question before something that can't be undone: what it costs, Cancel and the action in red; Return confirms                                                                                                                | `chrome::confirm`                                              | `menus.confirm` (`ConfirmSheet`)                                                                              |
| Dialog or sheet: a title, a close button in its top right corner (a question has none: its answers say no)                                                                                                                  | `chrome::dialog`                                               | `.sheet`, square and opaque (`presentationCornerRadius(0)`)                                                   |
| Assistants' way in: the inbox, with the square of whoever needs you, has news, works or can't read a source                                                                                                                 | the title bar's inbox (`assistants`)                           | `AssistantsWayIn`, on the Mac's page, with the words the Mac has in its tooltip                               |
| Assistant in a list: its portrait, name and state's square, "paused" when it is                                                                                                                                             | `assistants::window`                                           | `AssistantLine` (its next digest or what went wrong under the name)                                           |
| Persona: pixel art at a whole multiple of its 64-pixel grid, never smoothed; still with Reduce Motion                                                                                                                       | `assistants::sprites`                                          | `PersonaPortrait`, `PersonaPicture`                                                                           |
| Held reply or call: the question on a bar, what it would send on the wash, numbered answers, an orange edge                                                                                                                 | `chrome::ask_bar`, `conversation_view::answer_row`             | `QuestionBar`, `ChoiceRowStyle`, shared with a pane's question card; a call's inputs in rows (`HeldCallView`) |
| What an assistant learned: each on a slab with a switch, reword and delete                                                                                                                                                  | `assistants::learned`                                          | `LearnedScreen` (`SettingRow`, reword and delete in its ⋯)                                                    |
| Telling: the assistant's message under a quiet line of where it came from, "Needs your answer" in orange only when it waits, Open in links, an Also line                                                                    | `conversation::render_telling`                                 | `Telling` (`AssistantScreen`)                                                                                 |
| What it noticed: a question card answered line by line, and all at once while more than one waits                                                                                                                           | `conversation::render_noticed`                                 | `NoticedCard`                                                                                                 |
| A job: its words and when; unfolded, its last runs, Try it now, Runs by itself and Stop                                                                                                                                     | `jobs::render_job`                                             | `JobRow` (`AssistantSettingsScreen`)                                                                          |
| A version: what changed and when; unfolded, green for what going back brings, red struck out for what it takes, Restore                                                                                                     | `versions::render_version`                                     | `VersionRow` (`VersionsScreen`)                                                                               |

## Density

Development tools need room for content, so controls and list rows are 28px tall (`size::CONTROL`, `size::ROW`), cards sit 4px apart and pad 4px. A list on a card (the groups, files, changes, pull requests, your issues) reaches past that padding to the card's inner edge (`chrome::card_list`, by `chrome::card_bleed`: the padding less the card's 1px edge), and its rows take that much more padding (`chrome::card_row_inset`): a row's hover or selection fills the card from edge to edge, as the section lines do, while its icons and words stay where the padding put them. Top and bottom, a list keeps its own room under the line it starts at and over the one it ends at: no row takes it on, so every row's fill is a row tall with its words in its middle, the first and last as much as the rest. Rows in a list touch, each a row tall whatever the list (`chrome::group_row` is a file row's height), and a row's words go through `chrome::row_words`, a point over where the text system sets them, so the x-height sits in the middle of the fill rather than the capitals: at 2x, 21px from the fill's top to the x-height and 22px from the baseline to the fill's bottom, in every row; icons stay centred on the row, and a menu's rows meet its separators and its edges. The iPhone's rows already fill their cards to the inner edge. Dialogs come in three widths, `size::DIALOG_SMALL` (a field and a few words), `DIALOG_MEDIUM` (a list) and `DIALOG_LARGE` (two panes or a table); the buttons at the foot of a card or dialog stand 24px clear of the last line's letters (`chrome::over_buttons`; on the phone `Spacing.overButtons`), so they read as a group of their own; marks are `size::DOT`, and `DOT_LARGE` for an agent's state. Tones run from `wash` (3%) to `outline-strong` (40%), each named for its job; icons are 11, 13, 14 or 16px.

## Fonts

Oxanium for the interface and JetBrains Mono for terminals and code, bundled so Akyba never loads fonts from the network. GPUI draws a variable font only at its default weight, so `crates/akyba/assets/fonts` holds one static file per weight in use, as each project releases them: Oxanium Light, Regular, Medium, SemiBold and Bold (300 to 700), and JetBrains Mono 400 and 700. Two more are instances of Oxanium's variable font (its axis runs 200 to 800), made by `scripts/fonts/oxanium-instance.py` (see the fonts folder's README): Oxanium Text 350 for running text and Oxanium Button 450 for names. The iPhone bundles the same files. Both are OFL 1.1 with no Reserved Font Name.

Weights: 350 for running text, 400 for every control, the primary action included (a touch firmer than the words beside it; its blue sets it apart, not its weight), 450 for names, titles and the key words of a headline, 300 for big headlines with their point in 450 ("No terminals **yet**"). Each step is 50 lighter than it was until 0.7, when Oxanium read too thick at 400/450/500: the hierarchy is the same, a step apart each. A view names a role, never a number: `theme::text_weight()` (what every window, dialog and floating surface sets for its lines), `theme::weight(text::LABEL)` for controls, `theme::name_weight()` for names. Nothing is set above 450 on the Mac: Medium, SemiBold and Bold are bundled for Bold Text on the phone, which stays at 400/450/500: held in the hand, the firmer words read right. Light (300) is for display sizes only, 26px and up: smaller, its stems fall under a point.

### How the type was set

Every value comes from measuring Oxanium itself, drawn at 2× in headless Chrome (CoreText, as on the Mac and the iPhone): each weight's stems and ink, the gap between its letters against the counters of its n and o, and its cap height, x-height and descenders at each size. The working order follows the typography guide: body text first, then the scale, then display, then the details.

- **Sizes.** Oxanium's letters average 0.475em, and its capitals stand 0.69em, its x-height 0.52em: a wide face with a large x-height. The scale sits a step below the old one so names, tabs and rows keep their room (body 13, controls 12).
- **Weight.** Stems at 2×, Regular to SemiBold, are 0.134, 0.158 and 0.188 of the cap height: each step darkens a line by a sixth. Running text at 13px has 2.4 device pixels of stem; Light keeps a clean pixel from 10px up but only reads as light from 26px.
- **Letter spacing** keeps the mean gap between letters at 0.76 of the n and o counters, Oxanium Regular's own rhythm at body size, everywhere. Measured from 8px to 120px it depends on the weight and hardly on the size (within ±0.005em), because a heavier weight narrows its counters faster than its spacing: 300 +0.01em, 350 +0.005em (between its neighbours), 400 0, 450 −0.005em, 500 −0.01em, 600 −0.02em, 700 −0.03em. At that spacing the closest pair of letters never comes nearer than a point at 8px, nor touches at 120px in 600. Words in capitals take 0.05em: Oxanium's capitals are open by themselves (the same texture needs only 0.012em), and the guide's floor for capitals is 0.05em. `type.tracking` in `design/tokens.json` holds it, and the Mac's text system adds it to every line of the face (`akyba_design::sans_tracking`, "Akyba's patch" in `vendor/`). From 22px up a headline is set 0.025em closer than its weight's spacing (`type.tracking.display`): 500 at −0.035em, 300 at −0.015em. That puts a headline's gap between letters at 0.67 of its counters, the share a portfolio's Helvetica headline keeps against its body text, so the line reads as one shape at a distance.
- **Line height** keeps the gap between one line's descenders and the next line's capitals at a share of the x-height: 1.2 for body text, 1 for large text, 0.6 for titles, 0.4 for headlines, a quarter for the hero, then the nearest line on the 4px grid. A single line in a control (a button, a tab, a row) is centred on its capitals, not its ascent and descent: the text system splits each line of the face so half the cap height sits over the middle. Measured on the gallery at 2×, a button's words sit within 0.3pt of its middle.

| Role       | Size | Weight | Letter spacing | Line height   |
| ---------- | ---- | ------ | -------------- | ------------- |
| hero       | 104  | 300    | −0.015em       | 108 (1.04)    |
| hero-small | 60   | 300    | −0.015em       | 60 (1.0)      |
| hero-large | 120  | 300    | −0.015em       | 124 (1.03)    |
| display    | 41   | 300    | −0.015em       | 44 (1.07)     |
| headline   | 26   | 300    | −0.015em       | 32 (1.23)     |
| title      | 19   | 400    | 0              | 24 (1.26)     |
| lead       | 19   | 400    | 0              | 28 (1.47)     |
| action     | 17   | 450    | −0.005em       | 24, one line  |
| subtitle   | 14   | 500    | −0.01em        | 20, one line  |
| body       | 13   | 400    | 0              | 20 (1.54)     |
| label      | 12   | 450    | −0.005em       | 16, one line  |
| meta       | 11   | 400    | 0              | 16 (1.45)     |
| micro      | 10   | 400    | 0              | 16, one line  |
| badge      | 8    | 400    | 0              | 14, its badge |

The key words of a headline take their own weight's display spacing (500: −0.035em). The iPhone: headline 22/28 and title 19/24 in 500, name 16/20 in 500, body 15/24 and secondary 13/20 in 400, label 12/16 in 500 capitals at 0.05em; its buttons are all 450. The website uses the same weights and spacing, on its own sizes: headings 500 at −0.035em, buttons 450, text and links 400.
