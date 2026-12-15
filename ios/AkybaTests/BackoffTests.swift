import Foundation
import Testing
@testable import Akyba

/// The waits between tries to reach a Mac.
struct BackoffTests {
    @Test func waitsLongerEachTryUpToTenSeconds() {
        var backoff = Backoff()
        let waits = (0..<7).map { _ in backoff.next() }
        #expect(waits == [.seconds(1), .seconds(2), .seconds(4), .seconds(8), .seconds(10), .seconds(10), .seconds(10)])
    }

    @Test func startsOverAfterAConnectionThatWorked() {
        var backoff = Backoff()
        _ = backoff.next()
        _ = backoff.next()
        _ = backoff.next()
        backoff.reset()
        #expect(backoff.next() == .seconds(1))
    }
}
