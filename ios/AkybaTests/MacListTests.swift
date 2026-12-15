import Foundation
import Testing
@testable import Akyba

/// The Macs a phone remembers.
@MainActor struct MacListTests {
    @Test(arguments: ["100.64.0.7:7377", "100", "studio"]) func aMacAddedByItsAddressKeepsTheNameItSays(called: String) throws {
        let defaults = try #require(UserDefaults(suiteName: UUID().uuidString))
        let list = MacList(tokens: MemoryTokenStore(), defaults: defaults)
        let mac = list.add(name: called, address: called == "studio" ? "studio.example.ts.net" : "100.64.0.7:7377")
        list.learn("Studio", of: mac.id)
        #expect(MacList(tokens: MemoryTokenStore(), defaults: defaults).macs.map(\.name) == ["Studio"])
    }

    @Test func aMacWithANameKeepsIt() throws {
        let defaults = try #require(UserDefaults(suiteName: UUID().uuidString))
        let list = MacList(tokens: MemoryTokenStore(), defaults: defaults)
        let mac = list.add(name: "Desk", address: "studio.example.ts.net")
        list.learn("Studio", of: mac.id)
        #expect(list.macs.map(\.name) == ["Desk"])
    }
}
