---
name: correct
description: Turn a mistake that happened twice into a check that fails it (types, a design rule, a lint, a test, prose last), proven on the past mistake; or review the memory notes for ones that can become checks or are stale. Proposes first and changes nothing without approval. Started only by a person.
argument-hint: '<the mistake> | prune'
disable-model-invocation: true
---

# /correct

A written rule is read and then skipped; a check fails every time. This moves a repeated mistake
from prose to a check. Two modes, both proposing before they change anything:

- `/correct <the mistake>`: the check for one mistake.
- `/correct prune`: review the memory notes. Once a month is enough.

## Fix a mistake

1. **Find two times it happened**: in the commits (`git log -S` or `-G` on the wrong code,
   `git log --grep` on the fix), the memory notes, and what the maintainer said. Name each by commit or note.
   With only one, say so and stop, unless the person asks to go on.
2. **Read what holds the rule today**: AGENTS.md, `ios/AGENTS.md`, `.claude/rules/`, the skills,
   `docs/design-system.md`. A rule that `design_rules.rs` or clippy already checks, and that was
   broken anyway, means the check has a gap: fix the check.
3. **Pick the highest level that works**, in this order, and say in a line why each one above it
   doesn't:
   1. **Design or types**: make the mistake impossible to write. One component draws the thing, a
      type has no room for the wrong value, a token is the only way to the number.
   2. **A design rule or a lint whose message names the fix**: a test in
      `crates/akyba/tests/design_rules.rs`, a clippy lint turned on in the workspace, a check in
      `scripts/` that `pnpm health` runs. The message says what to write instead.
   3. **A test**: an assertion that fails on the mistake, in the test of the whole where there is one
      (`.claude/rules/testing.md`).
   4. **Prose, last**: one line in the rule file closest to the code it governs. AGENTS.md loads
      into every session, so a line goes there only when every session needs it.
4. **Prove it before proposing it**, in a worktree of your own
   (`git worktree add --detach <folder> main`), never the main checkout, and only when a build is allowed (AGENTS.md's load limits).
   On the past mistake (the commit before the fix, or the wrong code copied into a fixture) the
   check must fail, with a message that names the fix. On today's tree it must pass, or list only
   real cases of the same mistake. Then remove the worktree.
5. **Propose**, in one short block: the mistake, the two times, the level and why nothing higher
   works, the check, and both runs with their commands and output.
6. **On approval**, make it one commit: the check, its own test, and any rule line it replaces
   removed. Without approval, change nothing.

## Prune the memory

The memory is this project's auto-memory folder. It's private: read it, quote no note outside this
session, and send none of it anywhere.

1. Read the index and every note.
2. Sort each note into one row:

   ```
   | Note | Proposal | Evidence |
   |---|---|---|
   | <file> | keep / make a check / delete / update | <one line> |
   ```

   - **Keep** a note only when a session would get it wrong without it, or the case is frequent or
     costly.
   - **Make a check**: a lesson a design rule, a test or a script could enforce. Name the check
     `/correct` would build; the note stays until the check is on main.
   - **Delete or update**: a state that has moved on (a merged branch, a released version, a fixed
     bug). Check it at its source first (`git log`, `gh`) and put what you found in the Evidence. A
     note that only says what the repo or the docs already hold is a delete.

3. Show the table and stop. Apply only the rows the person approves, one at a time, and keep the
   index in step with the notes.
