import Foundation

/// What a script asks for at launch, for screenshots of what only a tap or a real limit shows:
/// `-akybaDemoMac YES` adds the demo Mac, `-akybaFakeTickets YES` gives it issues,
/// `-akybaFakeLimit near|hit` has its first pane's account nearly or wholly used up,
/// `-akybaTourStop 3` starts the tour at its third card. Debug builds only: a release has none.
nonisolated enum Scripted {
    static var demoMac: Bool { word("akybaDemoMac") == "YES" }
    static var tickets: Bool { word("akybaFakeTickets") == "YES" }
    static var limit: String? { word("akybaFakeLimit") }
    /// The tour's first card, from 0.
    static var tourStop: Int { max((word("akybaTourStop").flatMap(Int.init) ?? 1) - 1, 0) }

    private static func word(_ name: String) -> String? {
        #if DEBUG
        UserDefaults.standard.string(forKey: name)
        #else
        nil
        #endif
    }
}
