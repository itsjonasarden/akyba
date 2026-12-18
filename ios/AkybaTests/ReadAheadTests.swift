import Foundation
import Testing
@testable import Akyba

/// How a session has every pane's conversation on the phone before it's opened.
@MainActor struct ReadAheadTests {
    private let mac = SavedMac(name: "Studio", address: "studio.example.ts.net")

    /// A Mac that welcomes the phone, lists `count` Claude panes, and writes down what it's asked.
    private actor ListingMac: MacLink {
        nonisolated let events: AsyncStream<Socket.Event>
        private let continuation: AsyncStream<Socket.Event>.Continuation
        private let panes: [Pane]
        private(set) var heard: [PhoneMessage] = []

        init(panes: [Pane]) {
            self.panes = panes
            (events, continuation) = AsyncStream.makeStream(of: Socket.Event.self)
        }

        func open() {
            continuation.yield(.opened)
            continuation.yield(.message(.welcome(mac: "Studio", machine: nil)))
            continuation.yield(.message(.panes(repos: [], panes: panes, agents: nil, defaultAgent: nil)))
        }

        func send(_ message: PhoneMessage) { heard.append(message) }
        func send(bytes: Data) {}
        func close() { continuation.finish() }
        func say(_ message: MacMessage) { continuation.yield(.message(message)) }

        /// The panes whose newest page was asked for, in order.
        var asked: [String] {
            heard.compactMap { if case .conversation(let pane, nil, nil) = $0 { pane } else { nil } }
        }
    }

    private static func panes(_ count: Int) -> [Pane] {
        (1...count).map { Pane(id: "\($0)", repo: "/code/acme-web", name: "ABC-\($0)", state: $0 == count ? .needsYou : .idle, agent: .claude, waiting: nil, details: Details()) }
    }

    private static func page(_ pane: String) -> Conversation {
        Conversation(pane: pane, agent: .claude, turns: [.init(id: "u1", who: .you, text: "Fix the filter", at: nil)], earlier: nil, truncatedTurns: [])
    }

    private func session(_ link: ListingMac, cache: ConversationCache) -> MacSession {
        let tokens = MemoryTokenStore()
        tokens.save("made-up", for: mac.id)
        return MacSession(mac: mac, tokens: tokens, link: link, cache: cache)
    }

    private func until(_ done: () async -> Bool) async throws {
        for _ in 0..<300 where await !done() { try await Task.sleep(for: .milliseconds(10)) }
    }

    @Test func readsAheadEveryPaneAFewAtATime() async throws {
        let link = ListingMac(panes: Self.panes(8))
        let cache = ConversationCache(folder: FileManager.default.temporaryDirectory.appending(path: "ahead-\(UUID().uuidString)"))
        let session = session(link, cache: cache)
        session.start()
        try await until { await link.asked.count >= 3 }
        try await Task.sleep(for: .milliseconds(50))
        // The one that needs you first, and no more than three at once.
        #expect(await link.asked == ["8", "1", "2"])
        for answered in 0..<8 {
            let asked = await link.asked
            await link.say(.conversation(Self.page(asked[answered])))
            try await until { await link.asked.count >= min(8, answered + 4) }
        }
        #expect(Set(await link.asked) == Set((1...8).map { "\($0)" }))
        #expect(await link.asked.count == 8)
        try await until { session.conversations.count == 8 }
        #expect(session.conversations.count == 8)
        session.stop()
    }

    @Test func aKeptPageIsShownAsSoonAsThePanesAreListed() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "kept-\(UUID().uuidString)")
        let cache = ConversationCache(folder: folder)
        await cache.save(Self.page("1"), repo: "/code/acme-web", mac: mac.id)
        let link = ListingMac(panes: Self.panes(2))
        let session = session(link, cache: cache)
        session.start()
        try await until { session.listed && session.conversations["1"] != nil }
        // Before any page came from the Mac, and before the pane was opened.
        #expect(session.conversations["1"]?.turns.map(\.id) == ["u1"])
        #expect(session.conversations["2"] == nil)
        session.stop()
    }
}
