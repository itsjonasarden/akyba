import Foundation
import Testing
@testable import Akyba

/// A ping's wait ends once, whatever URLSession does with its handler.
struct PingTests {
    private struct Lost: Error {}

    @Test func anAnswerThenAFailureCountsTheAnswerOnly() async {
        // URLSession calls a ping's handler again, with an error, when the connection closes.
        let outcome = await Ping.send(within: .seconds(5)) { handler in
            handler(nil)
            handler(Lost())
        }
        #expect(outcome == .answered)
    }

    @Test func aHandlerCalledLaterAgainIsIgnored() async {
        let late = Late()
        let outcome = await Ping.send(within: .seconds(5)) { handler in
            handler(Lost())
            late.keep(handler)
        }
        #expect(outcome == .failed)
        late.call()
        late.call()
    }

    @Test func aPingNobodyAnswersEndsByTheClock() async {
        let late = Late()
        let outcome = await Ping.send(within: .milliseconds(50)) { handler in late.keep(handler) }
        #expect(outcome == .unanswered)
        // The answer that comes after the deadline changes nothing.
        late.call()
    }

    /// A ping handler kept to be called after the wait is over.
    private final class Late: @unchecked Sendable {
        private let lock = NSLock()
        private var handler: (@Sendable ((any Error)?) -> Void)?

        func keep(_ handler: @escaping @Sendable ((any Error)?) -> Void) {
            lock.withLock { self.handler = handler }
        }

        func call() {
            lock.withLock { handler }?(nil)
        }
    }
}
