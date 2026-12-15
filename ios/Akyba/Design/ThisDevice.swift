import UIKit

/// What to call the device Akyba runs on, in words people read: an iPad isn't a phone.
enum ThisDevice {
    private static var isPad: Bool { UIDevice.current.userInterfaceIdiom == .pad }

    /// Within a sentence: "Allow this phone on Studio".
    static var name: String { isPad ? String(localized: "this iPad") : String(localized: "this phone") }
    /// Where a sentence starts: "This phone forgets it."
    static var capitalized: String { isPad ? String(localized: "This iPad") : String(localized: "This phone") }
    /// "Your agents, on your phone".
    static var yours: String { isPad ? String(localized: "your iPad") : String(localized: "your phone") }
}
