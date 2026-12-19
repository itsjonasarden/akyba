---
name: parity-check
description: For a change, the table of how it works for Claude Code, Codex and Antigravity, on the Mac and the iPhone - how each is detected, driven and shown, the test fixtures for each, and every unsupported case written down. A report that tested one agent fails. Use before calling a change that touches agents done.
---

# Check every agent alike

A feature works the same for Claude Code, Codex and Antigravity, on the Mac and the iPhone (AGENTS.md,
"Every agent alike"). A difference is allowed only where an agent's CLI gives no way, and then it's
written down. This check makes that table for a change and finds the gaps.

## 1. What the change does with agents

Diff the range (`git diff main...HEAD`). Find every place it starts, reads, answers or shows an
agent: how the agent is detected (`claude auth status`, `codex login status`, `agy login --status`),
started or resumed, how its state is read (hooks, transcripts, the screen), how it's answered, what
the phone gets. A `match` on the agent, or code that names one agent, is where parity breaks.

## 2. The table

One row per thing the change does; a cell per agent and side:

```
|                    | Claude Code (Mac / iPhone) | Codex (Mac / iPhone) | Antigravity (Mac / iPhone) |
|--------------------|----------------------------|----------------------|----------------------------|
| <what it does>     | how / how                  | how / how            | how / how                  |
```

Each cell says how it works for that agent (the file and function), `unsupported` with the reason,
or `missing`. Read the code for each cell; don't infer one agent's from another's.

## 3. The evidence

- **Tests**: each supported cell has a fixture or a made-up session for that agent in a unit test or
  spike (made-up Claude transcripts, Codex rollouts under a made-up Codex home, Antigravity
  transcripts). One agent's fixture doesn't stand for the others.
- **Unsupported, written down**: each `unsupported` cell is in `docs/agents.md` (its table, in words
  for people) and in `unsupported()` in `crates/akyba-phone/examples/agents_test.rs`, with the same
  reason. "We didn't get to it" isn't a reason; "the CLI has no way to …" is.
- **Live**: `pnpm agents-test all` runs each scenario against the real agents. It spends real tokens,
  so only after the maintainer agrees. Without it, say which cells rest on fixtures alone.

## 4. Report

The table, then the gaps: each `missing` cell, each supported cell without a test for its agent,
each `unsupported` not written down in both places, each difference in how the agents look or behave
that the docs don't explain. A change is at parity only when every cell is supported and tested, or
unsupported and written down. A report that looked at one agent is INCONCLUSIVE, never a pass.
