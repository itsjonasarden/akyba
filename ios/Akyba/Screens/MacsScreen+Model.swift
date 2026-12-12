import SwiftUI

extension MacsScreen {
    @MainActor @Observable
    final class Model {
        var path = NavigationPath()
        var isAdding = false

        /// For runs driven by a script: `-akybaAddMac host:port` adds that Mac when there is none,
        /// and `-akybaOpenMac YES` opens the first one.
        func openForTesting(_ macs: MacList) {
            let defaults = UserDefaults.standard
            if macs.macs.isEmpty, let address = defaults.string(forKey: "akybaAddMac") {
                macs.add(name: String(localized: "This Mac"), address: address)
            }
            if defaults.bool(forKey: "akybaOpenMac"), path.isEmpty, let first = macs.macs.first {
                path.append(first)
            }
        }
    }
}
