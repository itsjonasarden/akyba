import SwiftUI

extension MacScreen {
    @MainActor @Observable
    final class Model {
        /// The repo a new pane is being opened in, while the sheet is up.
        var newPaneRepo: Repo?
        /// A pane opened without a tap: by a script (`-akybaOpenPane 1`, the second pane), or
        /// after this phone asked for a new one.
        var opened: PaneLink?
        private var openedForTesting = false

        func openForTesting(_ panes: [Pane]) {
            let index = UserDefaults.standard.integer(forKey: "akybaOpenPane")
            guard !openedForTesting, UserDefaults.standard.object(forKey: "akybaOpenPane") != nil, panes.indices.contains(index) else {
                return
            }
            openedForTesting = true
            opened = PaneLink(id: panes[index].id)
        }

        func noticeShown(_ session: MacSession) -> Binding<Bool> {
            Binding(get: { session.notice != nil }, set: { shown in if !shown { session.notice = nil } })
        }
    }
}
