---
name: audit-qa
description: Use after a feature is built, before calling it done - checks that its tests mean something and that the real flow works in the running app, on the Mac and the iPhone, for every agent it touches. Best run by an instance that didn't build it.
---

# Audit QA

A feature is done when the real flow works, not when its tests pass. Tests go green while the
feature is broken when they fake the exact place that fails for real: an agent's actual output, a
hook from the Claude Code plugin, the pty, git, the phone's connection, a permission answer, a
notification. This audit checks both halves: the tests are worth having, and the flow works live.

## 1. Scope

The diff (`git diff main...HEAD`, or the range you're given) and, from it, each flow a person
goes through that it adds or changes. Read the code to know what each flow should do and where it
touches an agent, the terminal, git, the file system, the phone or another Mac.

## 2. The tests

Against [.claude/rules/testing.md](../../rules/testing.md):

- **Missing**: a flow with no test of its whole result, hard logic with no test, pairing or a token
  with no test. A missing test is a finding only when it answers the rule's first question (which
  real bug would it catch?).
- **Surplus**: a test in this diff that doesn't answer that question, or repeats another. Name the
  covering test and the proof the rule asks for before removing one.
- **Hollow**: tautological, fake drift, coupled to the implementation, asserting the request but not
  the outcome. Name which.
- **Faked away**: where a fake stands in for what really ships (an agent's transcript, a hook, the
  pty, the phone socket). That's where "tests pass, feature broken" lives; mark it **must check live**
  in step 3.
- **Every agent**: a flow that touches agents has a case for Claude Code, Codex and Antigravity, or
  an `unsupported` entry in `docs/agents.md` and the agents test.

## 3. The flow, live

Run it; don't pass a feature on green tests.

- **Choose the cheapest check that's enough**, and say why the next one up adds nothing: a test
  run, then a spike, then a spike with the iPhone, then `pnpm agents-test` (it spends real tokens:
  ask the maintainer first).
- **Run the app with [see-akyba](../see-akyba/SKILL.md)**: its world, its made-up `HOME`, its ports.
  Never against your own running Akyba, your real projects or your agents' real sessions.
- **Drive each flow and observe the real outcome**: the pane's state that changed, the file written,
  the commit made, the message the phone got, what the screen shows. Not a log line that says it
  should have.
- **Trigger and observe** for what reacts: an agent asking for permission shows orange; its turn
  ending shows green; an answer from the phone reaches the agent; a dropped connection comes back.
- **Check what the tests faked** (from step 2). That's where the bugs are.
- **Before trusting a run**: the binary is yours (`strings` on your copy, as see-akyba says); the
  port answering is your spike's, not another session's; the made-up data could make the check go
  red at all (a fixture the change can't reach can't fail).
- **What only a person can do** (a real sign-in, a real iPhone): ask the maintainer; without them, the flow
  is INCONCLUSIVE, never passed.

## 4. Report

- The level where the check stopped, and why the next wasn't needed.
- Per flow: what it is, what you did, what you saw, **PASS / FAIL / INCONCLUSIVE**, and the evidence
  (a crop, a log line, a file, a command and its output). A FAIL means not done, whatever the tests
  say; a live FAIL with a green test means the test was hollow, so say which.
- Test findings: `file:line`, what's missing, surplus or hollow, and the fix.
- Done only when every flow works live and the hard parts have tests that mean something.
