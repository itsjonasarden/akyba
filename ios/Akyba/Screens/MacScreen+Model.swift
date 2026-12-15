import SwiftUI

extension MacScreen {
    @MainActor @Observable
    final class Model {
        /// A pane opened without a tap: by a script (`Scripted.openPane`), or
        /// after this phone asked for a new one.
        var opened: PaneLink?
        /// The Mac's automations, over its panes. Here rather than in the screen's own state, which a
        /// screen that's covered doesn't hand on.
        var automationsShown = false
        private var openedForTesting = false

        func openForTesting(_ panes: [Pane]) {
            guard !openedForTesting, let index = Scripted.openPane, panes.indices.contains(index) else { return }
            openedForTesting = true
            opened = PaneLink(id: panes[index].id)
        }
    }
}
