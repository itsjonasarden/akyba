import Foundation
import Testing
@testable import Akyba

/// Said once, before the first thing sent to a real Mac.
@MainActor struct SendingNoticeTests {
    private let real = SavedMac(name: "Studio", address: "studio.example.ts.net")
    private let demo = SavedMac(name: "Demo Mac", address: SavedMac.demoAddress)

    private func makeNotice() throws -> SendingNotice {
        SendingNotice(defaults: try #require(UserDefaults(suiteName: UUID().uuidString)))
    }

    @Test func waitsForTheAnswerThenSendsInOrderAndNeverAsksAgain() throws {
        let notice = try makeNotice()
        var asked = 0
        var sent: [String] = []
        notice.before(sendingTo: real, ask: { asked += 1 }, send: { sent.append("first") })
        notice.before(sendingTo: real, ask: { asked += 1 }, send: { sent.append("second") })
        #expect(sent.isEmpty)
        notice.accept()
        #expect(sent == ["first", "second"])
        notice.before(sendingTo: real, ask: { asked += 1 }, send: { sent.append("third") })
        #expect(sent == ["first", "second", "third"])
        #expect(asked == 2)
    }

    @Test func cancelSendsNothingAndAsksNextTime() throws {
        let notice = try makeNotice()
        var asked = 0
        var sent = 0
        notice.before(sendingTo: real, ask: { asked += 1 }, send: { sent += 1 })
        notice.cancel()
        notice.before(sendingTo: real, ask: { asked += 1 }, send: { sent += 1 })
        #expect(asked == 2)
        #expect(sent == 0)
    }

    @Test func theDemoMacNeverAsks() throws {
        let notice = try makeNotice()
        var sent = 0
        notice.before(sendingTo: demo, ask: { Issue.record("asked for the demo Mac") }, send: { sent += 1 })
        #expect(sent == 1)
        #expect(notice.isNeeded(for: real))
    }
}
