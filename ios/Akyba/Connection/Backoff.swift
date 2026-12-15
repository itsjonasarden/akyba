import Foundation

/// How long a session waits before it tries its Mac again: a second at first, twice as long after
/// each failed try, never more than ten seconds, so a Mac back from sleep is found soon. A
/// connection that worked starts it over.
nonisolated struct Backoff: Equatable, Sendable {
    static let first = Duration.seconds(1)
    static let longest = Duration.seconds(10)

    private var wait = Backoff.first

    /// The wait before this try; the next one is longer.
    mutating func next() -> Duration {
        defer { wait = min(wait * 2, Self.longest) }
        return wait
    }

    /// After a connection that worked: the next wait is the first again.
    mutating func reset() {
        wait = Self.first
    }
}
