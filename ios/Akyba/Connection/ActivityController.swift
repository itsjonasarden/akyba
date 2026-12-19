import ActivityKit
import Foundation

/// Settings' Live Activity switch, as kept on the phone: on until turned off. Off, the phone starts
/// none, ends a running one, and the Macs are told to forget its handles, so none starts or updates
/// one while the app is closed.
nonisolated enum LiveActivitySwitch {
    static let key = "liveActivity"

    static var isOn: Bool { read(UserDefaults.standard) }

    static func read(_ defaults: UserDefaults) -> Bool {
        defaults.object(forKey: key) as? Bool ?? true
    }
}

/// Keeps the agents' Live Activity in step with a Mac's panes while the app runs: started when an
/// agent is working or waiting, updated as they change, ended when none is or the switch is off.
@MainActor
final class ActivityController {
    /// What to do with the Live Activity.
    enum Step: Equatable {
        case start, update, end, nothing
    }

    /// The step for an activity `running` or not, agents `active` or not, and the switch: off ends
    /// one and starts none.
    nonisolated static func step(running: Bool, active: Bool, switchedOn: Bool) -> Step {
        switch (running, active && switchedOn) {
        case (false, true): .start
        case (true, true): .update
        case (true, false): .end
        case (false, false): .nothing
        }
    }

    private var activity: Activity<AgentsActivity>?
    /// Told the running activity's push token, so Macs can update it while the app is closed.
    weak var pushes: PushRegistrar?

    func update(mac: String, panes: [Pane]) {
        // A scripted run asks nothing: a Live Activity with a push token has iOS ask about notifications.
        guard ActivityAuthorizationInfo().areActivitiesEnabled, !Scripted.asksNothing else { return }
        let state = Self.state(for: panes)
        let active = state.needsYou + state.working + state.yourTurn > 0
        let content = ActivityContent(state: state, staleDate: nil)
        switch Self.step(running: activity != nil, active: active, switchedOn: LiveActivitySwitch.isOn) {
        case .start:
            // With a push token when the app may receive pushes; without, it still runs while
            // the app does.
            let attributes = AgentsActivity(mac: mac)
            let started = (try? Activity.request(attributes: attributes, content: content, pushType: .token))
                ?? (try? Activity.request(attributes: attributes, content: content))
            activity = started
            if let started {
                Task { [weak self] in
                    for await token in started.pushTokenUpdates {
                        self?.pushes?.activityToken(token)
                    }
                }
            }
        case .update:
            if let current = activity { Task { await current.update(content) } }
        case .end:
            if let current = activity {
                activity = nil
                Task { await current.end(content, dismissalPolicy: .immediate) }
            }
        case .nothing:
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
                needsYou: pane.state == .needsYou || pane.state == .error,
                permission: pane.waiting?.kind == .permission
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
