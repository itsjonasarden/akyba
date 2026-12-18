# Vendored GPUI

`gpui-pre`, `gpui-pre-apple` and `gpui-pre-macos` 0.3.9 from crates.io (Apache-2.0, see each
crate's `LICENSE-APACHE`), with eight patches: drop shadows that stay outside their element;
translucent layers that stack instead of adding up; lists that keep their items' heights as hints
when their width changes, so a diff review scrolls; and glyphs sorted by small keys instead of
moving each 112-byte glyph, which is cheaper on most frames; and open and save panels that
macOS fails to make reported as errors instead of crashing; and an automated run that keeps
its clipboard to itself and never comes forward; and files dragged in right after typing, which
land; and letter spacing and capital-centred lines for the interface face.
The root `Cargo.toml` points Akyba at these copies with `[patch.crates-io]`; the workspace
excludes them, so Akyba's lints and formatter leave them alone. `gpui-pre`'s examples were left
out.

Every change is marked "Akyba's patch":

- `gpui-pre/src/scene.rs`: monochrome glyphs are sorted by cached keys, in the same stable paint
  order, and a frame already in order isn't sorted at all. The same file is copied to
  `gpui-pre-apple/vendor/gpui/src/`, where the build script reads it to generate the shader
  header. The test that holds it to the original order, and a benchmark to run by hand, are in
  `crates/akyba-terminal/tests/scene_sort.rs`.
- `gpui-pre-apple/src/metal_renderer.rs`: the pipelines blend alpha "over"
  (`OneMinusSourceAlpha`) instead of adding it.
- `gpui-pre-apple/src/shaders.metal`: `shadow_fragment` clips a drop shadow to outside its
  element, as CSS does, so shadows don't tint translucent panels.
- `gpui-pre-macos/src/platform.rs`: `prompt_for_paths` and `prompt_for_new_path` ask macOS for its
  open and save panels so that nil is an answer (an error) rather than a panic. Right after the Mac
  wakes, its file dialog service can fail to start; upstream's call panicked under a dispatch
  callback, which aborted Akyba.
- `gpui-pre-macos/src/platform.rs`: a run driven by a script (`AKYBA_SCREENSHOT` or
  `AKYBA_QUIT_AFTER`) keeps its clipboard in memory, so it never touches the person's, and never activates
  itself, which GPUI does for every dropped file.
- `gpui-pre-macos/src/gpui_macos.rs`: `#![allow(deprecated, dead_code)]`, so upstream's use of the
  deprecated `cocoa` crate doesn't print a thousand warnings on every build.
- `gpui-pre/src/window.rs`: files dragged in from another app count as the mouse, so they land also
  when the last thing done in Akyba was typing. Upstream ignored the drop until the mouse moved.
- `gpui-pre/src/text_system.rs`, `gpui-pre-apple/src/text_system.rs`: `tune_family` gives one font
  family letter spacing by weight and size, added after every glyph but a line's last (so a line's
  width ends at its last letter, while a character measured alone, as the line wrapper measures,
  keeps its spacing), and lines centred on its capitals: its ascent and descent are split
  so half the cap height sits over the middle of the line, with the same height. GPUI's styles
  have no letter spacing, and centring on the font's ascent and descent left Oxanium's words off
  the middle of every button and row. Akyba tunes Oxanium from `type.tracking` in
  `design/tokens.json`; every other family is set as upstream sets it.
- `gpui-pre/src/elements/list.rs`: when a list's width changes (its first frame included), items
  keep their last height as a hint instead of none. Unmeasured items without a hint count as zero
  high, which wiped the uniform row height gpui-component's diff gives before its first frame, so
  a review couldn't scroll past the rows already drawn.

Akyba once also had a backdrop blur primitive and a patched macOS window blur. Both were removed:
nothing drew the first, the theme's backdrop hid the second, and together they kept the layer off
macOS's fast path and gave WindowServer a blur pass on every frame.

## gpui-component

`gpui-component` 0.7.3 from crates.io (Apache-2.0, see its `LICENSE-APACHE`), which gpui-kit's
widgets are built on, copied here so its diff can take the review Akyba draws. The root
`Cargo.toml` points at it with `[patch.crates-io]` too. Its changes, each marked "Akyba's patch":

- `src/diff/mod.rs`: a review's add button sits in the line-number gutter, where comments start,
  instead of over the start of the line's code.
- `src/diff/mod.rs`: `Diff::render_hunk_suffix`, content at the end of each hunk's `@@` line (the
  row is the `diff-hunk` group), so the review offers Revert there.
- `src/diff/mod.rs`: the header of the file at the top of a review stays there while its lines
  scroll under it. Which files are folded is read once for the frame, since that header is built
  while the diff's state is held and reading it there panics; `crates/akyba/tests/review_scroll.rs`
  holds it to that. `Diff::pinned_header_background` is its colour, since Akyba's theme has a clear
  background, and the lines under it take no pointer.
- `src/diff/state.rs`: stepping to a change puts it below that header, not under it.
- `src/diff/state.rs`, `src/diff/document.rs`: `DiffState::update_files` takes a newer reading of the
  same changes without moving what's being read or folding what was unfolded, and
  `DiffFile::line_in` and `range_in` say where a line is in it, so comments follow theirs.
- `src/diff/mod.rs`: a picked line is outlined in the focus colour, its text keeping its colours,
  instead of filled like a text selection.
- `src/input/overlay.rs`, `src/input/popovers/`: an error under the pointer and its symbol's type are
  one card, the error first, instead of two over each other; and a card's code has no language label
  over the end of its first line.

To move to a newer GPUI or gpui-component: copy the new crates here, then re-apply the changes above.
