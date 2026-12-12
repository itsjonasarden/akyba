import ActivityKit
import Foundation

/// Keeps the agents' Live Activity in step with a Mac's panes while the app runs: started when an
/// agent is working or waiting, updated as they change, ended when none is.
@MainActor
final class ActivityController {
    private var activity: Activity<AgentsActivity>?

    func update(mac: String, panes: [Pane]) {
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        let state = Self.state(for: panes)
        let active = state.needsYou + state.working + state.yourTurn > 0
        let content = ActivityContent(state: state, staleDate: nil)
        switch (activity, active) {
        case (nil, true):
            activity = try? Activity.request(attributes: AgentsActivity(mac: mac), content: content)
        case (let current?, true):
            Task { await current.update(content) }
        case (let current?, false):
            activity = nil
            Task { await current.end(content, dismissalPolicy: .immediate) }
        case (nil, false):
            break
        }
    }

    /// The counts, and the pane to show: the first that needs you, else the first whose turn it is.
    static func state(for panes: [Pane]) -> AgentsActivity.ContentState {
        let needing = panes.filter { $0.state == .needsYou || $0.state == .error }
        let focusPane = needing.first ?? panes.first { $0.state == .yourTurn }
        let focus = focusPane.map { pane in
            AgentsActivity.Focus(
                paneID: pane.id,
                name: pane.name,
                text: pane.waiting?.text ?? pane.state.words,
                needsYou: pane.state == .needsYou || pane.state == .error
            )
        }
        return AgentsActivity.ContentState(
            needsYou: needing.count,
            working: panes.count { $0.state == .working },
            yourTurn: panes.count { $0.state == .yourTurn },
            focus: focus
        )
    }
}
