# Working on Akyba for iPhone

Akyba for iPhone is the phone side of Akyba's Phone feature: the panes open on your Mac, live, on
your phone. It talks to Akyba on the Mac over Tailscale; it never reaches a terminal any other way.
The root [AGENTS.md](../AGENTS.md) applies here too (commits, words, design, docs). These rules add
what's particular to Swift and iOS.

## Rules to load

Always read [general.md](ai-rules/general.md). Then load what the task touches, and only that:

| Task                                        | Rules                                                                                      |
| ------------------------------------------- | ------------------------------------------------------------------------------------------ |
| Swift code of any kind                      | [coding-style.md](ai-rules/coding-style.md)                                                |
| Views and screens                           | [view.md](ai-rules/view.md), [view-model.md](ai-rules/view-model.md)                       |
| Networking, the connection, async work      | [swift-concurrency.md](ai-rules/swift-concurrency.md), [services.md](ai-rules/services.md) |
| Tests                                       | [testing.md](ai-rules/testing.md)                                                          |
| Words people see                            | [localization.md](ai-rules/localization.md)                                                |
| Tokens, the Keychain, logs, anything secret | [security.md](ai-rules/security.md)                                                        |

## The contract with the Mac

What the phone and Akyba say to each other is described in
[docs/phone-protocol.md](../docs/phone-protocol.md) and defined once, in Rust:
`crates/akyba-core/src/phone/protocol.rs` (messages) and `pairing.rs` (who may connect). The app
follows it; it doesn't invent messages. A change to the protocol changes both sides in the same
commit, with tests on both.
