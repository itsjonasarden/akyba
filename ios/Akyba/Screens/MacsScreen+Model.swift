import SwiftUI

extension MacsScreen {
    @MainActor @Observable
    final class Model {
        var path = NavigationPath()

        /// For runs driven by a script: `-akybaAddMac host:port` adds that Mac when there is none,
        /// `-akybaOpenMac YES` opens the first one, `-akybaOpen settings|addMac` opens a screen.
        func openForTesting(_ macs: MacList) {
            let defaults = UserDefaults.standard
            if macs.macs.isEmpty, let address = defaults.string(forKey: "akybaAddMac") {
                macs.add(name: String(localized: "Studio"), address: address)
            }
            if macs.macs.isEmpty, Scripted.demoMac { macs.addDemo() }
            guard path.isEmpty else { return }
            if defaults.bool(forKey: "akybaOpenMac"), let first = macs.macs.first {
                path.append(Route.mac(first))
            }
            switch defaults.string(forKey: "akybaOpen") {
            case "settings": path.append(Route.settings)
            case "addMac": path.append(Route.addMac)
            default: break
            }
        }
    }
}
