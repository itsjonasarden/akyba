# Vendored GPUI

`gpui`, `gpui_platform_apple`, `gpui_platform_macos` and `gpui-macros` 0.3.0, and `gpui-pre-macros`
0.3.16, from crates.io (Apache-2.0, see each crate's `LICENSE-APACHE`): Zed's GPUI, the version
gpui-kit 1.0.0 builds on. Their patches: drop shadows that stay outside their element; lists that
keep their items' heights as hints when their width changes, so a diff review scrolls; an automated
run that keeps its clipboard to itself and never comes forward; files dragged in right after typing,
which land; letter spacing and capital-centred lines for the interface face; cached views that stay cached
inside one drawn again; a window kind for
an assistant over other apps; and two stand-ins for
standard library calls that Akyba's pinned Rust doesn't have yet. The root `Cargo.toml` points Akyba
at these copies with `[patch.crates-io]`; the workspace excludes them, so Akyba's lints and formatter
leave them alone. `gpui`'s examples were left out.

Every change is marked "Akyba's patch":

- `gpui/src/scene.rs`, `gpui/src/window.rs`, `gpui_platform_apple/src/shaders.metal`: a drop shadow
  carries its element's bounds (`Shadow::element_bounds`, with the element's corners in
  `corner_radii`), and `shadow_fragment` clips it to outside the element, as CSS does, so shadows
  don't tint translucent panels. The build script reads `gpui/src/scene.rs` from the sibling folder
  to generate the shader header, so the new field reaches the shader by itself.
- `gpui_platform_macos/src/platform.rs`: a run driven by a script (`AKYBA_SCREENSHOT` or
  `AKYBA_QUIT_AFTER`) keeps its clipboard in memory, so it never touches the person's, and never
  activates itself, which GPUI does for every dropped file.
- `gpui/src/window.rs`: files dragged in from another app count as the mouse, so they land also
  when the last thing done in Akyba was typing. Upstream ignored the drop until the mouse moved.
- `gpui/src/text_system.rs`, `gpui_platform_apple/src/text_system.rs`: `tune_family` gives one font
  family letter spacing by weight and size, added after every glyph but a line's last (so a line's
  width ends at its last letter, while a character measured alone, as the line wrapper measures,
  keeps its spacing), and lines centred on its capitals: its ascent and descent are split
  so half the cap height sits over the middle of the line, with the same height. GPUI's styles
  have no letter spacing, and centring on the font's ascent and descent left Oxanium's words off
  the middle of every button and row. Akyba tunes Oxanium from `type.tracking` in
  `design/tokens.json`; every other family is set as upstream sets it.
- `gpui/src/view.rs`, `gpui/src/window.rs`: a cached view drawn again leaves the cached views inside
  it cached. Upstream set `refreshing` while it drew one, so output in one terminal drew all of
  them and the file tree again. A cached view now reuses what it recorded only when it recorded it
  in the frame before this one (`Window::draws`, `ViewElementState::drawn_at`): inside a view
  that was reused whole, its ranges are from an older frame and point at other output. A window
  refresh still draws everything.
- `gpui/src/elements/list.rs`: when a list's width changes (its first frame included), items
  keep their last height as a hint instead of none. Unmeasured items without a hint count as zero
  high, which wiped the uniform row height gpui-component's diff gives before its first frame, so
  a review couldn't scroll past the rows already drawn.
- `gpui/src/app.rs`: `GpuiBorrow` holds its entity with a small drop guard of its own, the same as
  `std::mem::DropGuard`, which isn't stable in the Rust that `rust-toolchain.toml` pins.
- `gpui/src/platform.rs`, `gpui/src/window.rs`, `gpui_platform_macos/src/window.rs`: `WindowKind::Overlay`,
  the window an assistant stands in over other apps: a panel that never brings Akyba forward, at
  the floating level (a floating panel over other apps' windows, under the menu bar), on every
  Space but not over an app in full screen (no `FullScreenAuxiliary`, which `PopUp` has, at a
  level over the menu bar), out of the window cycle, still shown while another app is in front,
  with no frame or shadow, and key only when asked. With it, `Window::set_bounds` moves and sizes
  the window at once, `Window::take_keyboard` makes it the key window without activating the app,
  for a click into its text field, `Window::drag_from_press` has AppKit drag it from the press
  going on (`performWindowDragWithEvent:` with that press's mouse-down event, once GPUI has handled
  it, since the drag runs AppKit's own loop and moving the window calls back into GPUI) and says
  when that loop returned, which it does when the button comes up, and
  `origin_on_desktop` and `left_button_down` tell a drag from a click once it's over. The card
  beside an assistant is a child window of its window, attached by Akyba itself through the
  window's AppKit handle.
- `gpui/src/window.rs`, `gpui/src/taffy.rs`: profiler zones (the `profiling` crate GPUI already uses
  for its frame marks) around the draw's phases (`request_layout`, `prepaint`, `prepaint deferred`,
  `paint`, `paint deferred`, `scene finish`) and taffy's `compute_layout`, so `pnpm profile` can
  split a frame. They compile to nothing unless Akyba is built with its `profiling` feature.
- `gpui-macros/src/derive_inspector_reflection.rs`, `gpui-pre-macros/src/derive_inspector_reflection.rs`:
  `strip_prefix` in place of `str::trim_prefix`, for the same reason. Both of these go when the
  toolchain moves to a Rust that has them.

Fixed upstream, so no longer patched: glyphs sorted by small keys (GPUI's `Scene::finish` now sorts
`(key, index)` pairs itself; `crates/akyba-terminal/tests/scene_sort.rs` still holds it to stable
paint order), alpha that blends "over" in the Metal pipelines, open and save panels that macOS fails
to make reported as errors, and the deprecated `cocoa` crate's warnings (the macOS crate uses
`objc2` now).

Akyba once also had a backdrop blur primitive and a patched macOS window blur. Both were removed:
nothing drew the first, the theme's backdrop hid the second, and together they kept the layer off
macOS's fast path and gave WindowServer a blur pass on every frame.

## gpui-component

`gpui-component` 1.0.0 from crates.io (Apache-2.0, see its `LICENSE-APACHE`), which gpui-kit's
widgets are built on, copied here so its diff can take the review Akyba draws. The root
`Cargo.toml` points at it with `[patch.crates-io]` too. Its changes, each marked "Akyba's patch":

- `src/diff/mod.rs`: a review's add button sits in the line-number gutter, where comments start,
  instead of over the start of the line's code.
- `src/diff/mod.rs`: `set_change_tints` lets Akyba set how strongly a changed line and its changed
  words are tinted, from its tokens (`tone.diff-line`, `tone.diff-word`), stronger in light mode;
  upstream's fixed 12% and 30% stay until it does.
- `src/dialog/dialog.rs`: a dialog is painted at its place in the stack of open dialogs, as
  `root.rs` says it is, not at its id, which grows with every dialog opened: after a few, a dialog
  painted over the menus and lists opened inside it, and over the toasts.
- `src/diff/mod.rs`: `Diff::render_hunk_suffix`, content at the end of each hunk's `@@` line (the
  row is the `diff-hunk` group), so the review offers Revert there.
- `src/diff/mod.rs`: `Diff::render_hunk_label`, an element in place of each hunk's `@@` line, given
  the hunk and how many lines the patch leaves out before it, so the Review page shows the function
  a change is in and folds the unchanged lines above it.
- `src/diff/mod.rs`: `Diff::render_fold`, an element in place of each fold of unchanged lines
  between a hunk's changes, given how many lines it hides and a callback that shows them, so the
  Review page draws those folds as it draws the one above a hunk: one height, indent and size.
- `src/diff/mod.rs`: `Diff::pinned_header_background`, the colour of the header upstream pins at the
  top while its file's lines scroll under it, since Akyba's theme has a clear background.
- `src/diff/state.rs`: stepping to a change puts it below that pinned header, not under it.
- `src/diff/state.rs`, `src/diff/document.rs`: `DiffState::update_files` takes a newer reading of the
  same changes without moving what's being read or folding what was unfolded, and
  `DiffFile::line_in` and `range_in` say where a line is in it, so comments follow theirs.
- `src/diff/mod.rs`: a picked line is outlined in the focus colour, its text keeping its colours,
  instead of filled like a text selection.
- `src/diff/mod.rs`, `src/diff/state.rs`, `src/input/editor.rs`: `Diff::editor_text` draws the code at the
  editor's size and line height (the theme's monospace size, rows 1.5 times it) instead of a size
  relative to the interface's, so the Review page reads as the editor does; `DiffState::code_start`
  says how far in a line's code starts at that size, so cards under a line start where it does.
- `src/diff/mod.rs`: `set_change_text` lets Akyba redraw a syntax colour on a changed line, given the
  change's green or red, so every colour stays readable on the tint (`akyba_design::on_change`).
- `src/input/overlay.rs`, `src/input/popovers/`: an error under the pointer and its symbol's type are
  one card, the error first, instead of two over each other.

Upstream now pins the top file's header itself, reading which files are folded without the entity
(`crates/akyba/tests/review_scroll.rs` still holds that), and leaves the language label off a
card's code, so Akyba's own patches for both were dropped.

To move to a newer GPUI or gpui-component: copy the new crates here, then re-apply the changes above.
