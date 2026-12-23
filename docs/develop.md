# Develop

## Build from source

You need [rustup](https://rustup.rs) and [pnpm](https://pnpm.io) as well.

```sh
git clone https://github.com/itsjonasarden/akyba.git
cd akyba
pnpm install
pnpm install-app      # builds Akyba.app and puts it in /Applications
```

Rust's version is pinned in `rust-toolchain.toml`, and rustup installs it on the first build.
`pnpm dist:dmg` builds a disk image for Apple Silicon and Intel to share, and
`pnpm release 0.2.0` publishes a version: it tags it, builds the disk image, signs it with the
Sparkle key in your keychain, and puts it on GitHub with the feed.

```sh
pnpm demo             # Akyba on a made-up project, to look around or show it off
pnpm dev              # build, sign and run Akyba from the code
pnpm health           # format check, clippy, tests, unused deps, licences
pnpm dist             # build Akyba.app in target/bundle.noindex
pnpm test-app         # build Akyba Test.app there: a second app with its own data, to run beside Akyba
```

Node is only used for commit hooks and for formatting Markdown and JSON. Commits follow
[Conventional Commits](https://www.conventionalcommits.org).

| Crate                   | What it holds                                                                |
| ----------------------- | ---------------------------------------------------------------------------- |
| `crates/akyba`          | The app: window, title bar, grid, sidebar, editor, views, settings           |
| `crates/akyba-terminal` | Shells in ptys, alacritty's engine, Claude Code's signals, the terminal view |
| `crates/akyba-core`     | Logic without UI: layout, agents, git, imports, schemas, the LSP client      |
| `crates/akyba-design`   | Design tokens compiled from [`design/tokens.json`](../design/tokens.json)    |
| `crates/akyba-bridge`   | Where the plugin's hooks reach Akyba: a small HTTP server on a Unix socket   |

More reading: [the design system](design-system.md) and [the Rust stack](rust-stack.md).
Want to change something? [AGENTS.md](../AGENTS.md) has the rules, for people and coding agents alike.

## Profiling

Two tools, both kept out of `pnpm health`:

```sh
pnpm bench                  # akyba-core's hot paths with divan: layout, git and transcript parsing, matching
pnpm bench fuzzy            # only the benchmarks whose name has "fuzzy"
pnpm profile                # Akyba with Tracy's zones, idle, busy and interaction runs (45 s each)
pnpm profile busy 60        # one run, for 60 s
pnpm profile samply busy    # the same run under samply, for a CPU flame view
pnpm profile soak busy      # the busy grid for 10 minutes without Tracy: CPU and memory over time
```

`pnpm profile` builds the `profiling` profile (release with symbols) with the `profiling` feature,
which turns on Tracy: zones in Akyba's views, the terminal (parse, layout, paint), git, files, the
editor and diff, transcripts, the assistants, the phone server and language servers, GPUI's frame
marks and the draw's phases, plots (panes, heap, allocations, terminal output) and allocation
tracking. Without the feature every zone compiles to nothing. Each run opens behind your windows, over
the demo projects, with its own settings and a made-up `HOME`, and writes to `target/profile/<date>/`:
the `.tracy` capture, the zones as CSV, and `<run>.report.md` with frame times, startup, allocations
and the zones that cost most per frame. With `AKYBA_HIDDEN=1` nothing shows, but a hidden window is
drawn about 9 times a second on a timer of its own: its frame times hold, its frame rate doesn't.

It needs Tracy 0.14's `tracy-capture` and `tracy-csvexport` on the `PATH` (or `TRACY_CAPTURE` and
`TRACY_CSVEXPORT`); build them from Tracy's `v0.14.0` tag (`cmake -S capture -B capture/build`,
the same for `csvexport`). The client speaks Tracy 0.14's protocol, the newest the `profiling`
crate's Tracy client allows. Open a `.tracy` file in the Tracy app, 0.14 or newer (`brew install
tracy`, then `tracy file.tracy`), for the timeline, each zone's statistics (Find zone), the plots
and the Memory view. A build with the feature keeps every event in memory until a capture connects,
so run it only under `pnpm profile`. `samply` (or `SAMPLY`) records without the feature; open its
file with `samply load`. A soak writes CPU, memory and CPU time every 30 seconds to `<run>.soak.csv`.

## Spikes and screenshots

`AKYBA_PANES=12 AKYBA_COMMAND="node scripts/tui-load.mjs 30 14" AKYBA_PERF=1 cargo run -p akyba --release`
opens a busy grid and prints frame timings. With `--features capture`, `AKYBA_SCREENSHOT=out.png`
saves what the window draws. The window opens behind the others; `AKYBA_HIDDEN=1` shows nothing at all.
