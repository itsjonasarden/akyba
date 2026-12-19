---
description: What's particular to the iPhone app's tests; the testing rules in ../testing.md hold too.
paths:
  - 'ios/AkybaTests/**'
  - 'ios/AkybaUITests/**'
---

# Testing

The rules in [../testing.md](../testing.md) hold here: which tests to write, hollow tests, proving a
test can fail. These add what's particular to Swift.

- Swift Testing (`import Testing`), in a test target that mirrors the app's folders.
- Tests are independent and deterministic: no network, no real Mac, no clock you don't control.
- Test the logic: models, services, the protocol's messages against the Rust side's examples.
- Fakes of a service are one shared type per protocol, extended when a test needs more, not a new
  one per test.
- Name a test for what it shows: `reconnectsAfterTheMacGoesAway`.
