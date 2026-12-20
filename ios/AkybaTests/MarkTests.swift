import Testing
@testable import Akyba

/// A ticket's status reads in Akyba's colours whatever colour its tracker gave it, as on the Mac
/// (akyba-core's `status_hue`, whose cases these are).
struct MarkTests {
    @Test func trackerColoursLandOnAkybas() {
        #expect(Mark.statusHue("#5f55ee", doing: false) == .blue)
        #expect(Mark.statusHue("#f8ae00", doing: false) == .orange)
        #expect(Mark.statusHue("#87909e", doing: true) == .grey)
        #expect(Mark.statusHue("#008844", doing: false) == .green)
        #expect(Mark.statusHue("#e50000", doing: false) == .red)
        #expect(Mark.statusHue("#ee5e99", doing: false) == .red)
        #expect(Mark.statusHue("#0f9d9f", doing: false) == .blue)
    }

    @Test func noColourFallsBackOnTheStage() {
        #expect(Mark.statusHue(nil, doing: true) == .blue)
        #expect(Mark.statusHue(nil, doing: false) == .grey)
        #expect(Mark.statusHue("purple", doing: false) == .grey)
        #expect(Mark.statusHue("#abc", doing: true) == .blue)
    }
}
