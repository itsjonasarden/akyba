---
name: audit-refactor
description: Use before merging a substantial change - reviews maintainability - duplication, code in the wrong crate or folder, naming, type workarounds, dead code, comments and complexity. Quality only, not correctness (code-review) or the look (audit-ui). Best run by an instance that didn't write it.
---

# Audit refactor

Review a change for how easy it is to live with. Flag only what clearly improves clarity or removes
real duplication: no churn, no speculative sharing, no abstraction for its own sake. Correctness is
`/code-review` and the tests; how it looks is `audit-ui`.

## 1. Scope

Diff the change (`git diff main...HEAD`, or the range you're given). Read the changed code, and
the modules it touches, not only the changed lines.

## 2. Audit for

**Unneeded code.** Read [references/unneeded-code.md](references/unneeded-code.md) and report each
match. The builder reads the same list before calling a change done, so a match is a miss.

**Duplication, and search first.** Before accepting a new helper, look where shared code already
lives; a duplicate usually means the author didn't know.

- `akyba-core`: logic without UI (layout, agent states, git, imports, schemas, the LSP client, the
  phone protocol).
- `crates/akyba/src/chrome/` (`layout`, `primitives`, `blocks`) and `theme.rs`: every component and every token's way into GPUI.
- `akyba-terminal`: ptys, the terminal engine, Claude Code's signals.
- On the phone: `ios/Akyba/Design` (components named after `chrome`'s), `Connection` (services).
- The same logic in Rust and Swift that should come from one place: the protocol, the tokens
  (`scripts/ios-tokens.mjs` generates them; nobody writes them twice).
- The rule of three: extract when it's really repeated, not because it might be.

**In the wrong place** (AGENTS.md's crate table, and the neighbours):

- Logic that can be tested without a window living in `crates/akyba` instead of `akyba-core`.
- A view, a component or a token lookup outside where its kind lives; a file whose name doesn't say
  what it holds; one folder organised differently from its siblings for the same job.
- Something slow on the main thread: git, the file system, processes, language servers belong in
  `cx.background_spawn`.
- Agent-specific code where a feature should work the same for Claude Code, Codex and Antigravity
  (AGENTS.md, "Every agent alike"): a `match` on the agent where the agents' common shape would do.

**Inconsistency.** Two ways of doing the same job (two error shapes, two ways of spawning work, two
ways of reading settings); a new file that ignores the idioms of the files around it.

**Type workarounds.** `unwrap()` (an `expect()` that says what must be true instead), `as` casts
that can lose a value, `#[allow(clippy::…)]` without a line saying why, a `String` where the set of
values is ours (an enum), `unsafe` outside the AppKit calls that say why. In Swift: force unwraps,
`try!`, stringly typed APIs.

**What leaves the process.** Logs, errors and crash reports never carry secrets, tokens, a pane's
terminal contents, or a person's paths, repos or work. Flag a log line or an error message that
interpolates one, on the Mac and the iPhone alike.

**Dead code and complexity.** Unused items and parameters, commented-out code, unreachable branches;
functions doing too much, deep nesting, long parameter lists, and the opposite, indirection that
adds nothing.

**Comments.** Comments say why, in plain sentences (AGENTS.md). Flag a comment that restates the
code, a paragraph where a line would do, and a stale one that names something gone or contradicts
the code. Keep every comment that explains a real trap. Names are words, not abbreviations.

## 3. Report

Group the findings (Duplication / Wrong place / Inconsistency / Types / Dead code / Comments /
Complexity). Each one: `file:line`, why it matters, and the concrete change ("move to
`akyba-core::git`, which has `x`"; "this repeats `chrome::row`: use it"). Most valuable first; no
nitpicks. The audit proposes and never edits; a behaviour or security fix doesn't hide inside a
cleanup.
