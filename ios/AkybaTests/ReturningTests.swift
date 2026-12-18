import Foundation
import Testing
@testable import Akyba

/// What a session does when the app comes back to the screen.
@MainActor struct ReturningTests {
    private let mac = SavedMac(name: "Studio", address: "studio.example.ts.net")

    /// How a made-up Mac's connection is when the app comes back.
    private nonisolated enum Connection: Equatable, Sendable {
        /// It answers what it's asked.
        case answers
        /// Gone, as one iOS took away: a ping fails at once.
        case gone
        /// Quiet: nothing comes back, and nothing fails either.
        case quiet
    }

    /// A Mac that counts how often it's opened.
    private actor CountingMac: MacLink {
        nonisolated let events: AsyncStream<Socket.Event>
        private let continuation: AsyncStream<Socket.Event>.Continuation
        private let connection: Connection
        private var welcomed = false
        private(set) var opened = 0

        init(_ connection: Connection) {
            self.connection = connection
            (events, continuation) = AsyncStream.makeStream(of: Socket.Event.self)
        }

        func open() {
            opened += 1
            continuation.yield(.opened)
            continuation.yield(.message(.welcome(mac: "Studio", machine: nil)))
            welcomed = true
        }

        func send(_ message: PhoneMessage) {
            if message == .list, connection == .answers { continuation.yield(.message(.welcome(mac: "Studio", machine: nil))) }
        }

        func send(bytes: Data) {}
        func close() {}
        func pingFails() -> Bool { connection == .gone }
    }

    private func connected(_ link: CountingMac) async throws -> MacSession {
        let tokens = MemoryTokenStore()
        tokens.save("made-up", for: mac.id)
        let session = MacSession(mac: mac, tokens: tokens, link: link)
        session.start()
        for _ in 0..<200 where session.status != .connected { try await Task.sleep(for: .milliseconds(10)) }
        #expect(session.status == .connected)
        return session
    }

    /// How often the Mac was opened once `within` has passed, or as soon as it's `count`.
    private func opened(_ count: Int, _ link: CountingMac, within: Duration) async throws -> Int {
        let deadline = ContinuousClock.now.advanced(by: within)
        while ContinuousClock.now < deadline, await link.opened < count { try await Task.sleep(for: .milliseconds(10)) }
        return await link.opened
    }

    @Test func connectsAgainAtOnceWhenTheConnectionIsGone() async throws {
        let link = CountingMac(.gone)
        let session = try await connected(link)
        session.returned()
        #expect(try await opened(2, link, within: .milliseconds(500)) == 2)
        session.stop()
    }

    @Test func connectsAgainWhenTheMacDoesntAnswer() async throws {
        let link = CountingMac(.quiet)
        let session = try await connected(link)
        session.returned()
        #expect(try await opened(2, link, within: .seconds(3)) == 2)
        session.stop()
    }

    @Test func keepsAConnectionThatAnswers() async throws {
        let link = CountingMac(.answers)
        let session = try await connected(link)
        session.returned()
        #expect(try await opened(2, link, within: .seconds(2)) == 1)
        #expect(session.status == .connected)
        session.stop()
    }
}
