import Foundation

/// One WebSocket ping, and what came of it. URLSession can call a ping's handler more than once
/// (again, with an error, when the connection is cancelled or closes), and resuming a wait twice
/// stops the app; a Mac that drops pings never calls it at all. So every ping goes through here:
/// the first of its answer and a deadline counts, and whatever comes after is ignored.
nonisolated enum Ping {
    enum Outcome: Equatable, Sendable {
        case answered
        case failed
        /// Neither an answer nor a failure came in time.
        case unanswered
    }

    /// Pings the other end of `task`, and returns the first of its answer and `within` passing.
    static func send(on task: URLSessionWebSocketTask, within: Duration) async -> Outcome {
        await send(within: within) { handler in task.sendPing(pongReceiveHandler: handler) }
    }

    /// The same for any way of sending a ping, so a test can answer twice, or never.
    static func send(
        within: Duration,
        _ ping: (@escaping @Sendable ((any Error)?) -> Void) -> Void
    ) async -> Outcome {
        await withCheckedContinuation { waiting in
            let outcome = Once(waiting)
            Task {
                try? await Task.sleep(for: within)
                outcome.give(.unanswered)
            }
            ping { error in outcome.give(error == nil ? .answered : .failed) }
        }
    }

    /// Hands the first outcome given to the wait, and drops the rest. Locked, because the ping's
    /// handler runs on URLSession's queue and the deadline on another thread.
    private final class Once: @unchecked Sendable {
        private let lock = NSLock()
        private var waiting: CheckedContinuation<Outcome, Never>?

        init(_ waiting: CheckedContinuation<Outcome, Never>) {
            self.waiting = waiting
        }

        func give(_ outcome: Outcome) {
            let waiting = lock.withLock {
                defer { self.waiting = nil }
                return self.waiting
            }
            waiting?.resume(returning: outcome)
        }
    }
}
