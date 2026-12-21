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
        /// The Mac's assistants, over its panes, and the one whose conversation is open: over their list,
        /// or by itself when a notification asked for it.
        var assistantsShown = false
        var assistant: String?
        /// The page of it over its conversation.
        var assistantPage: AssistantScreen.Page?
        private var openedForTesting = false

        /// What shows over the panes, one at a time.
        var overPanes: Destination? {
            if automationsShown { return .automations }
            if assistantsShown { return .assistants }
            return assistant.map(Destination.assistant)
        }

        /// Back to the panes, or on to another screen in their place.
        func closeOver() {
            assistantPage = nil
            automationsShown = false
            assistantsShown = false
            assistant = nil
        }

        func openForTesting(_ assistants: [AssistantRow]) {
            guard !openedForTesting, let wanted = Scripted.opensAssistant, !assistants.isEmpty || wanted == "list" else { return }
            openedForTesting = true
            if wanted == "list" { assistantsShown = true } else { assistant = wanted }
            guard let page = Scripted.assistantPage.flatMap(AssistantScreen.Page.init(rawValue:)) else { return }
            Task {
                try? await Task.sleep(for: .seconds(1))
                assistantPage = page
            }
        }

        func openForTesting(_ panes: [Pane]) {
            guard !openedForTesting, let index = Scripted.openPane, panes.indices.contains(index) else { return }
            openedForTesting = true
            opened = PaneLink(id: panes[index].id)
        }
    }
}
