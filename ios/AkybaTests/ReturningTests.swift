import Foundation
import Testing
@testable import Akyba

/// What a session does when the app comes back to the screen.
@MainActor struct ReturningTests {
    private let mac = SavedMac(name: "Studio", address: "studio.example.ts.net")

    /// A Mac that counts how often it's opened, and answers pings as the test says.
    private actor CountingMac: MacLink {
        nonisolated let events: AsyncStream<Socket.Event>
        private let continuation: AsyncStream<Socket.Event>.Continuation
        private let answers: Bool
        private(set) var opened = 0

        init(answers: Bool) {
            self.answers = answers
            (events, continuation) = AsyncStream.makeStream(of: Socket.Event.self)
        }

        func open() {
            opened += 1
            continuation.yield(.opened)
            continuation.yield(.message(.welcome(mac: "Studio", machine: nil)))
        }

        func send(_ message: PhoneMessage) {}
        func send(bytes: Data) {}
        func close() {}
        func ping(within: Duration) -> Bool { answers }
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

    private func opened(_ count: Int, _ link: CountingMac) async throws -> Int {
        for _ in 0..<100 where await link.opened < count { try await Task.sleep(for: .milliseconds(10)) }
        return await link.opened
    }

    @Test func connectsAgainAtOnceWhenTheConnectionDoesntAnswer() async throws {
        let link = CountingMac(answers: false)
        let session = try await connected(link)
        session.returned()
        #expect(try await opened(2, link) == 2)
        session.stop()
    }

    @Test func keepsAConnectionThatAnswers() async throws {
        let link = CountingMac(answers: true)
        let session = try await connected(link)
        session.returned()
        try await Task.sleep(for: .milliseconds(200))
        #expect(await link.opened == 1)
        #expect(session.status == .connected)
        session.stop()
    }
}
