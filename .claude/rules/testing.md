---
description: Which tests to write and which not, how to remove one, and how to know a test can fail. Rust and Swift. Loaded with any test file; read it before writing a test in a source file's tests module too.
paths:
  - crates/*/tests/**
  - ios/AkybaTests/**
  - ios/AkybaUITests/**
  - relay/test/**
  - scripts/*.test.mjs
---

# Tests

Rust's tests sit in each file's `mod tests` as well as in `crates/*/tests`; this file holds for
both, and for Swift. [ios/testing.md](ios/testing.md) adds what's particular to Swift.

## Whether to write one

- **Before you write a test, name the realistic bug it catches, and why types, clippy,
  `design_rules.rs` or an existing test would miss it.** No answer, no test.
  - Does the code branch, or is it easy to get wrong (state changes, parsing, layout maths)? A
    small test.
  - Would a broken flow stop a person, lose their work or answer an agent wrongly? A test of the
    whole.
  - Neither? No test.
- **Test the whole first.** A feature in `akyba-core` has one test per outcome a person would
  notice: it worked, there was nothing, it failed. Add an assertion to that test before writing a
  new one, a bug fix included.
- **A small test is only for hard logic**: agent states and what moves them, the phone protocol and
  pairing, git and worktrees, parsing an agent's output or transcript, layout maths, retries and
  timing, anything with many cases. The many cases of one rule go here.
- **Simple code gets no test of its own**: a mapping, a default, a label, a colour, a list of
  fields, a function that only calls another. A small slip there is accepted. A bug that really
  happened keeps one test, even in simple code.
- **Every agent alike.** A test of something Claude Code, Codex and Antigravity all do has a case
  for each, from fixtures or made-up sessions (AGENTS.md, "Every agent alike").
- **Malformed data only where it enters**: an agent's output, a transcript, a file, the network,
  the phone. Inside, data has the type it declares. Empty and missing values the type allows are
  normal data; test them where they change the result.

## Hollow tests

Each of these passes and proves nothing:

- **Tautological**: the expected value comes from the code under test, or the same formula written
  again. Write the expected value by hand.
- **Fake drift**: a fake or fixture returns a shape the real thing no longer sends (an agent's
  transcript, a protocol message). Take fixtures from real output, and parse them through the real
  types.
- **Coupled to the implementation**: it asserts private calls, call order or internal state, so it
  breaks on a refactor and passes on a bug. Assert what a caller sees.
- **Asserting the request, not the outcome**: a test that checks what was sent also checks what
  changes for the person.
- **Not checking that a fake was called**, or how often, unless the call is the result: a message
  sent, a file written, no second send.

## Proving a test can fail

These cost a build. Do them when the Mac has room for one (AGENTS.md's load limits, and none at
all when the maintainer has said no builds); otherwise say in the report that they weren't run.

- **A new test fails on the code before the change.** Keep the test, put the source back, run it,
  watch it fail. One that passes there guards nothing this change did, unless it pins behaviour the
  change must keep; say which.
- **Mutation-check what you add.** Break what the test guards, watch it fail, put it back. Say in
  the commit what you broke. Check that the mutation applied (an edit that matched nothing looks
  like a test that survived), and that the tests ran ("0 tests" is not "0 failures").
- **A test edited together with the code under it is suspect**: check it still fails on the old
  behaviour.
- **A test that depends on the environment proves the hazard is live where it runs**: a time zone,
  the clock, `HOME`, a git config. Pin them in the test, and give them back after.
- **A green `cargo test` isn't the gate**: clippy and the build of every target are part of it
  (`pnpm health`).

## Removing a test

- **Remove a test of hard logic only with proof**: break the code it guards; it and the test you say
  covers it must both fail. If the covering one passes, the old test stays.
- Never remove a test of pairing, tokens, the phone's access, permission answers or anything that
  types into a shell because it looks repeated.
- A test of simple code needs no proof; the commit says in one line what it checked.

## Running tests safely

- Tests that run git unset the hook's environment (see `.husky/pre-push`) and work in a temp
  folder, never this repository.
- Nothing in a test reaches the real `~/.claude`, `~/.codex`, the Keychain, the network or your own
  running Akyba (127.0.0.1:7377). Ports are `::1` and free ones.
- Searching for whether something is already tested: an empty search proves nothing until the
  pattern has found a case you know exists.
