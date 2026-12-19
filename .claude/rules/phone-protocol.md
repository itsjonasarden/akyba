---
description: The Mac and the iPhone speak one protocol, defined once in Rust; both sides change together. Loaded with the protocol, the phone server and the iPhone's connection.
paths:
  - crates/akyba-core/src/phone/**
  - crates/akyba-phone/**
  - crates/akyba/src/phone/**
  - ios/Akyba/Connection/**
  - docs/phone-protocol.md
---

# The phone protocol

- **One definition**: `crates/akyba-core/src/phone/protocol.rs` (messages) and `pairing.rs` (who
  may connect), described for people in [docs/phone-protocol.md](../../docs/phone-protocol.md). The
  iPhone follows it and invents no message of its own.
- **Both sides in one commit.** A change to a message changes the Rust, the Swift
  (`ios/Akyba/Connection/Messages.swift`) and the doc together, with a test on each side. The
  Swift tests decode the Rust side's own examples, so a drift fails there.
- **An older app meets a newer Mac, and the other way round.** A new field is optional on the side
  that reads it, and an unknown message is skipped, not an error, unless the doc says the two must
  move together.
- **Pairing and tokens are security**: who may connect, the token in the Keychain, removing a Mac.
  Never loosened to make a test or a spike easier; a spike answers with `AKYBA_PHONE_ANSWER`.
- **Tests and spikes never reach your own running Akyba**: it holds 127.0.0.1:7377. Use
  `AKYBA_PHONE_ADDRESS=::1` and a free port, and point the simulator at `[::1]:<port>`. Never your
  tailnet, never `AKYBA_TAILNET` against it.
