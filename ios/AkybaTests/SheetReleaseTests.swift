import CoreGraphics
import Testing
@testable import Akyba

/// Where a sheet goes when the finger lets it go.
@MainActor struct SheetReleaseTests {
    @Test(arguments: [
        (pulled: 40.0, velocity: 0.0, closes: false),
        (pulled: 120.0, velocity: 0.0, closes: true),
        (pulled: 20.0, velocity: 900.0, closes: true),
        (pulled: 120.0, velocity: -400.0, closes: false),
        (pulled: -30.0, velocity: 900.0, closes: false),
    ])
    func closesFarEnoughOrFastEnough(pulled: Double, velocity: Double, closes: Bool) {
        #expect(SheetRelease.closes(pulled: pulled, velocity: velocity, panel: 300) == closes)
    }

    @Test func aTallSheetIsPulledFurther() {
        #expect(!SheetRelease.closes(pulled: 120, velocity: 0, panel: 700))
        #expect(SheetRelease.closes(pulled: 240, velocity: 0, panel: 700))
    }

    @Test func oneTheSystemTookAwayGoesBack() {
        #expect(!SheetRelease.closes(pulled: 290, velocity: -.infinity, panel: 300))
    }
}
