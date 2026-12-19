---
description: Concurrency in the iPhone app: the main actor, tasks tied to their screen, cancellation, the connection actor.
paths:
  - 'ios/Akyba/Connection/**'
  - 'ios/Akyba/Screens/**'
---

# Concurrency

- UI state is changed on the main actor. Models are `@MainActor`.
- Async work is tied to what it's for: `.task` on the view that needs it, or a `Task` the owner
  keeps and cancels. Nothing runs on after its screen is gone.
- Every loop that waits (reading the connection, retrying) checks for cancellation and stops.
- Wait with `Task.sleep(for: .seconds(…))` or a clock, never nanosecond arithmetic. Prefer
  structured concurrency (`AsyncStream`, task groups) to timers; a `Timer` only when the UI needs one.
- The connection to the Mac is an `actor`. It reconnects after a drop on its own, waiting longer each
  time, and the UI shows that it's reconnecting.
