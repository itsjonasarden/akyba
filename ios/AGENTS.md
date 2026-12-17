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

## Building and running

```sh
cd ios && xcodegen        # the Xcode project, from project.yml (not checked in)
node ../scripts/ios-tokens.mjs   # after changing design/tokens.json
xcodebuild -project Akyba.xcodeproj -scheme Akyba -skipPackagePluginValidation \
  -destination 'platform=iOS Simulator,name=…' test
```

- Against a real Akyba on this Mac: run Akyba with `AKYBA_PHONE=1` (it listens on 127.0.0.1 only;
  `AKYBA_PHONE_ANSWER=allow` allows the phone by itself), then launch the app in the simulator
  with `-akybaAddMac 127.0.0.1:7377 -akybaOpenMac YES` (and `-akybaOpenPane 0` to open a pane).
  Launch arguments work in debug builds only, and are all read in `Akyba/Connection/Scripted.swift`;
  `pnpm health` fails on one read anywhere else.
  Use `AKYBA_FAKE_AGENTS=1` and a made-up project for screenshots, never a real one.
- Look at it with `xcrun simctl io <device> screenshot`: the simulator's screen only. Boot the
  simulator with `simctl`, not Simulator.app, so no window takes the keyboard.
- SwiftTerm runs a small build plugin; `-skipPackagePluginValidation` lets command-line builds
  run it (Xcode asks once).

## The contract with the Mac

What the phone and Akyba say to each other is described in
[docs/phone-protocol.md](../docs/phone-protocol.md) and defined once, in Rust:
`crates/akyba-core/src/phone/protocol.rs` (messages) and `pairing.rs` (who may connect). The app
follows it; it doesn't invent messages. A change to the protocol changes both sides in the same
commit, with tests on both.
