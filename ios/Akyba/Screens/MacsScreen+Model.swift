import SwiftUI

extension MacsScreen {
    @MainActor @Observable
    final class Model {
        var path = NavigationPath()

        /// For runs driven by a script: the Mac it adds and the screen it opens (`Scripted`).
        func openForTesting(_ macs: MacList) {
            if macs.macs.isEmpty, let address = Scripted.addedMac {
                macs.add(name: String(localized: "Studio"), address: address)
            }
            if macs.macs.isEmpty, Scripted.demoMac { macs.addDemo() }
            guard path.isEmpty else { return }
            if Scripted.opensMac, let first = macs.macs.first {
                path.append(Route.mac(first))
            }
            switch Scripted.screen {
            case "settings": path.append(Route.settings)
            case "addMac": path.append(Route.addMac)
            default: break
            }
        }
    }
}
