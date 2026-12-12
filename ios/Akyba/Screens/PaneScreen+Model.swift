import SwiftUI

extension PaneScreen {
    @MainActor @Observable
    final class Model {
        /// The pane showing; the switcher changes it.
        var paneID: String
        var isComposing = false

        init(paneID: String) {
            self.paneID = paneID
        }
    }
}
