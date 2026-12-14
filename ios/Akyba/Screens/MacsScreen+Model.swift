import SwiftUI

extension MacsScreen {
    @MainActor @Observable
    final class Model {
        var path = NavigationPath()
        /// The Mac whose card shows over the list, from a tap on its stats.
        var statsOf: SavedMac?

        /// For runs driven by a script: `-akybaAddMac host:port` adds that Mac when there is none,
        /// `-akybaOpenMac YES` opens the first one, `-akybaOpen settings|addMac` opens a screen.
        func openForTesting(_ macs: MacList) {
            let defaults = UserDefaults.standard
            if macs.macs.isEmpty, let address = defaults.string(forKey: "akybaAddMac") {
                macs.add(name: String(localized: "Studio"), address: address)
            }
            guard path.isEmpty else { return }
            if defaults.bool(forKey: "akybaOpenMac"), let first = macs.macs.first {
                path.append(Route.mac(first))
            }
            // `-akybaShowStats YES`: the first Mac's card.
            if defaults.bool(forKey: "akybaShowStats"), let first = macs.macs.first {
                statsOf = first
            }
            switch defaults.string(forKey: "akybaOpen") {
            case "settings": path.append(Route.settings)
            case "addMac": path.append(Route.addMac)
            default: break
            }
        }
    }
}
