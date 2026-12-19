---
description: Services in the iPhone app: a protocol and an implementation, passed in, with their own errors.
paths:
  - 'ios/Akyba/Connection/**'
---

# Services

- Something that talks to the outside (the connection to the Mac, the Keychain, notifications) is
  a service: a protocol (`…Servicing`) and an implementation. Usually an `actor`.
- Services are passed in, through `init` or the environment, so a preview or a test can hand in a
  fake. No globals or singletons for them.
- A service that can fail has its own error enum (`…ServiceError`: `LocalizedError`, `Sendable`,
  `Equatable`) whose `errorDescription` says what went wrong in words for the person, localized.
- Each public method and property has a line saying what it's for.
- A service has tests (see [testing.md](testing.md)).
