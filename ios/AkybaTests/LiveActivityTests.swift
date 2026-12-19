import Foundation
import Testing
@testable import Akyba

/// Settings' Live Activity switch: off, no activity starts and a running one ends; on, one starts
/// once agents work.
struct LiveActivityTests {
    @Test func switchedOffStartsNoneAndEndsARunningOne() {
        #expect(ActivityController.step(running: false, active: true, switchedOn: false) == .nothing)
        #expect(ActivityController.step(running: true, active: true, switchedOn: false) == .end)
    }

    @Test func switchedOnStartsOneWhileAgentsWork() {
        #expect(ActivityController.step(running: false, active: true, switchedOn: true) == .start)
        #expect(ActivityController.step(running: true, active: true, switchedOn: true) == .update)
        #expect(ActivityController.step(running: true, active: false, switchedOn: true) == .end)
        #expect(ActivityController.step(running: false, active: false, switchedOn: true) == .nothing)
    }

    @Test func isOnUntilTurnedOff() throws {
        let defaults = try #require(UserDefaults(suiteName: "live-activity-switch-test"))
        defaults.removePersistentDomain(forName: "live-activity-switch-test")
        #expect(LiveActivitySwitch.read(defaults))
        defaults.set(false, forKey: LiveActivitySwitch.key)
        #expect(!LiveActivitySwitch.read(defaults))
        defaults.removePersistentDomain(forName: "live-activity-switch-test")
    }
}
