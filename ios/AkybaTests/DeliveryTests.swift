import Foundation
import Testing
@testable import Akyba

/// What the app shows of a message on its way to a pane's agent, with a Mac that says what came of
/// it and with an older one that doesn't.
@MainActor struct DeliveryTests {
    private let mac = SavedMac(name: "Studio", address: "studio.example.ts.net")

    /// A Mac that answers every message with an id with `answer`, or nothing; it keeps what it got.
    private actor ConfirmingMac: MacLink {
        nonisolated let events: AsyncStream<Socket.Event>
        private let continuation: AsyncStream<Socket.Event>.Continuation
        private let confirms: Bool
        private let answer: DeliveryState?
        private(set) var got: [PhoneMessage] = []

        init(confirms: Bool, answer: DeliveryState?) {
            self.confirms = confirms
            self.answer = answer
            (events, continuation) = AsyncStream.makeStream(of: Socket.Event.self)
        }

        func open() {
            continuation.yield(.opened)
            continuation.yield(.message(.welcome(mac: "Studio", confirmsDelivery: confirms)))
        }

        func send(_ message: PhoneMessage) {
            got.append(message)
            if case .paste(let pane, _, _, _, let id) = message, let id, let answer {
                continuation.yield(.message(.delivery(id: id, pane: pane, state: answer)))
            }
        }

        func send(bytes: Data) {}
        func close() {}
        func pingFails() -> Bool { false }
    }

    private func connected(_ link: ConfirmingMac) async throws -> MacSession {
        let tokens = MemoryTokenStore()
        tokens.save("made-up", for: mac.id)
        let session = MacSession(mac: mac, tokens: tokens, link: link)
        session.start()
        for _ in 0..<200 where session.status != .connected { try await Task.sleep(for: .milliseconds(10)) }
        #expect(session.status == .connected)
        return session
    }

    private func settled(_ session: MacSession, _ pane: String, until done: (MacSession.Delivery?) -> Bool) async throws {
        for _ in 0..<200 where !done(session.deliveries[pane]) { try await Task.sleep(for: .milliseconds(10)) }
    }

    @Test func aMacThatConfirmsSaysTheAgentTookIt() async throws {
        let link = ConfirmingMac(confirms: true, answer: .delivered)
        let session = try await connected(link)
        #expect(session.message("Fix the login redirect", to: "1-2"))
        try await settled(session, "1-2") { $0?.state != .sending }
        #expect(session.deliveries["1-2"]?.state == .answered(.delivered))
        #expect(session.deliveries["1-2"]?.text == "Fix the login redirect")
        guard case .paste(_, _, true, _, let id)? = await link.got.last else {
            Issue.record("no message with Return")
            return
        }
        #expect(id == session.deliveries["1-2"]?.id)
    }

    @Test func aMessageThatDidntGoSaysWhy() async throws {
        for state in [DeliveryState.lost, .elsewhere, .asking, .queued] {
            let session = try await connected(ConfirmingMac(confirms: true, answer: state))
            session.message("Yes, go ahead", to: "1-2")
            try await settled(session, "1-2") { $0?.state != .sending }
            #expect(session.deliveries["1-2"]?.state == .answered(state))
        }
    }

    @Test func anOlderMacOnlyTakesIt() async throws {
        let link = ConfirmingMac(confirms: false, answer: nil)
        let session = try await connected(link)
        #expect(session.message("Fix it", to: "1-2"))
        #expect(session.deliveries.isEmpty)
        for _ in 0..<200 where await link.got.last.map({ if case .paste = $0 { true } else { false } }) != true {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(await link.got.last == .paste(pane: "1-2", text: "Fix it", submit: true))
    }

    @Test func nothingGoesWhileTheMacCantBeReached() {
        let session = MacSession(mac: mac, tokens: MemoryTokenStore(), link: ConfirmingMac(confirms: true, answer: .delivered))
        #expect(!session.message("Fix it", to: "1-2"))
        #expect(session.notice != nil)
        #expect(session.deliveries.isEmpty)
    }

    @Test func eachStateHasItsMarkAndColour() {
        let banner = { (state: MacSession.Delivery.State) in
            PaneScreen.Model.Banner.of(MacSession.Delivery(id: "m1", text: "Fix it", state: state), mac: "Studio")
        }
        #expect(banner(.answered(.queued)).icon == "inbox")
        #expect(banner(.answered(.queued)).tint == .blue)
        #expect(banner(.answered(.waiting)) == banner(.answered(.queued)))
        #expect(banner(.answered(.delivered)).icon == "check")
        #expect(banner(.answered(.delivered)).tint == .quiet)
        #expect(banner(.answered(.asking)).tint == .orange)
        for state: MacSession.Delivery.State in [.answered(.lost), .answered(.elsewhere), .unreached] {
            #expect(banner(state).tint == .red)
            #expect(banner(state).words.contains("back in the box"))
        }
        #expect(banner(.unreached).words.hasPrefix("Studio"))
        #expect(PaneScreen.Model.Banner.lasts(.sending) == nil)
        #expect(PaneScreen.Model.Banner.lasts(.answered(.queued)) == nil, "a queued message stays until it's taken")
        #expect(PaneScreen.Model.Banner.lasts(.answered(.delivered)) == .seconds(2))
    }
}
