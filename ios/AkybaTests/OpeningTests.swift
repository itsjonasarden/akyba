import Foundation
import Testing
@testable import Akyba

/// Opening a pane from outside the app: a notification, the Live Activity.
@MainActor struct OpeningTests {
    @Test func aPaneLinkNamesItsPaneAndMac() throws {
        let url = try #require(PaneRequest(pane: "1-2", mac: "Studio Mac").url)
        #expect(url.absoluteString == "akyba://pane/1-2?mac=Studio%20Mac")
        #expect(PaneRequest(url) == PaneRequest(pane: "1-2", mac: "Studio Mac"))
        #expect(PaneRequest(try #require(URL(string: "akyba://pane/1-2"))) == PaneRequest(pane: "1-2", mac: nil))
        #expect(PaneRequest(try #require(URL(string: "akyba://add?host=a"))) == nil)
        #expect(PaneRequest(try #require(URL(string: "akyba://pane"))) == nil)
    }

    @Test func aPaneOpensOnceItsMacHasListedIt() {
        let asked = PaneRequest(pane: "1-2", mac: nil)
        #expect(asked.outcome(listed: false, panes: []) == .wait, "still connecting")
        #expect(asked.outcome(listed: false, panes: ["1-2"]) == .open)
        #expect(asked.outcome(listed: true, panes: ["1-2", "1-3"]) == .open)
        #expect(asked.outcome(listed: true, panes: ["1-3"]) == .gone)
    }

    @Test func anAssistantsNotificationOpensItsConversation() throws {
        let asked = PaneRequest(pane: "assistant:asst-1", mac: "Studio")
        #expect(asked.assistant == "asst-1")
        #expect(PaneRequest(try #require(asked.url)) == asked)
        #expect(asked.outcome(listed: true, panes: ["asst-1"]) == .open)
        #expect(asked.outcome(listed: true, panes: ["asst-2"]) == .gone)
        #expect(PaneRequest(pane: "1-2", mac: nil).assistant == nil)
    }

    @Test func aLinkFindsItsMacByTheNameItSaysOrWasSavedUnder() throws {
        let defaults = try #require(UserDefaults(suiteName: UUID().uuidString))
        let list = MacList(tokens: MemoryTokenStore(), defaults: defaults)
        let desk = list.add(name: "Desk", address: "desk.example.ts.net")
        let studio = list.add(name: "Studio", address: "studio.example.ts.net")
        #expect(list.mac(named: "Studio")?.id == studio.id)
        #expect(list.mac(named: "Desk")?.id == desk.id)
        #expect(list.mac(named: nil)?.id == desk.id, "an older Mac's link: the first")
    }
}
