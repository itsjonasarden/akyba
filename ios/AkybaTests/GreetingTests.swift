import Foundation
import Testing
@testable import Akyba

/// What a Mac hears first from a phone it has allowed.
@MainActor struct GreetingTests {
    private let mac = SavedMac(name: "Studio", address: "studio.example.ts.net")

    /// A Mac that writes down what it's told, and answers when the test says.
    private actor ListeningMac: MacLink {
        nonisolated let events: AsyncStream<Socket.Event>
        private let continuation: AsyncStream<Socket.Event>.Continuation
        private(set) var opening = false
        private(set) var heard: [PhoneMessage] = []

        init() { (events, continuation) = AsyncStream.makeStream(of: Socket.Event.self) }

        func open() { opening = true }
        func send(_ message: PhoneMessage) { heard.append(message) }
        func send(bytes: Data) {}
        func close() { continuation.finish() }
        func say(_ event: Socket.Event) { continuation.yield(event) }
    }

    /// Waits for the Mac to have heard `count` messages, for at most two seconds.
    private func heard(_ count: Int, by link: ListeningMac) async throws -> [PhoneMessage] {
        for _ in 0..<200 {
            let heard = await link.heard
            if heard.count >= count { return heard }
            try await Task.sleep(for: .milliseconds(10))
        }
        return await link.heard
    }

    @Test func hearsTheTokenBeforeAnythingAScreenAsksFor() async throws {
        let tokens = MemoryTokenStore()
        tokens.save("made-up", for: mac.id)
        let link = ListeningMac()
        let session = MacSession(mac: mac, tokens: tokens, link: link)
        session.start()
        while await !link.opening { try await Task.sleep(for: .milliseconds(5)) }
        // A screen that shows the stats opens while the connection is still being made.
        session.watchStats(true)
        session.askAutomations()
        try await Task.sleep(for: .milliseconds(50))
        #expect(await link.heard.isEmpty)
        await link.say(.opened)
        #expect(try await heard(1, by: link) == [.hello(token: "made-up")])
        await link.say(.message(.welcome(mac: "Studio", machine: nil)))
        #expect(try await heard(3, by: link) == [.hello(token: "made-up"), .stats(watch: true), .assistant(.list)])
        #expect(tokens.token(for: mac.id) == "made-up")
        session.stop()
    }
}
