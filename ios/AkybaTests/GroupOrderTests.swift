import Foundation
import Testing
@testable import Akyba

/// Putting a repo's groups in another order.
@MainActor struct GroupOrderTests {
    @Test func aLiftedGroupLandsBeforeTheFirstOneBelowIt() {
        let middles: [CGFloat] = [100, 200, 300]
        #expect(GroupOrder.landing(centre: 40, others: middles) == 0)
        #expect(GroupOrder.landing(centre: 150, others: middles) == 1)
        #expect(GroupOrder.landing(centre: 400, others: middles) == 3)
        #expect(GroupOrder.landing(centre: 10, others: []) == 0)
    }

    @Test func aMacSaysItMovesGroupsAndHearsWhereTo() throws {
        let welcome = try JSONDecoder().decode(MacMessage.self, from: Data(#"{"type":"welcome","mac":"Studio","move_group":true}"#.utf8))
        #expect(welcome == .welcome(mac: "Studio", movesGroups: true))
        let older = try JSONDecoder().decode(MacMessage.self, from: Data(#"{"type":"welcome","mac":"Studio"}"#.utf8))
        #expect(older == .welcome(mac: "Studio", movesGroups: false))
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        let sent = String(decoding: try encoder.encode(PhoneMessage.moveGroup(group: "g2", to: 0)), as: UTF8.self)
        #expect(sent == #"{"group":"g2","to":0,"type":"move_group"}"#)
    }
}
