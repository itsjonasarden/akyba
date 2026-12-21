import SwiftUI

/// A Mac's automations, as its Automations window lists them: each one's name, when it runs and
/// where, and whether its last run was missed or it's paused. A tap opens what can be done with it:
/// run it now, pause or resume it, open the pane its last run is in.
struct AutomationsScreen: View {
    @Environment(\.theme) private var theme
    @Environment(Menus.self) private var menus
    let session: MacSession
    let open: (String) -> Void

    var body: some View {
        VStack(spacing: 0) {
            Header(title: String(localized: "Automations"), subtitle: session.macName ?? session.mac.name)
            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.between) {
                    if let items = session.automations {
                        if items.isEmpty {
                            Text("No automations on \(session.macName ?? session.mac.name). Make one in Akyba there.")
                                .textStyle(.secondary)
                                .foregroundStyle(theme.palette.inkFaint.color)
                        } else {
                            VStack(spacing: 0) {
                                ForEach(Array(items.enumerated()), id: \.element.id) { index, automation in
                                    if index > 0 { Hairline() }
                                    AutomationRow(automation: automation, repo: repoName(automation.repo), run: runState(automation))
                                        .tapAndHold(tap: { menus.showSheet(actions(automation)) }, hold: { menus.showSheet(actions(automation)) })
                                }
                            }
                            .panel()
                        }
                    } else {
                        Text(session.status == .connected ? "Reading automations…" : "Waiting for \(session.macName ?? session.mac.name)…")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Spacing.edge)
                .padding(.top, Spacing.between)
                .padding(.bottom, Spacing.group)
            }
            .refreshable { session.askAutomations() }
        }
        .akybaScreen(readable: true)
        .onAppear { session.askAutomations() }
        // Opened while the Mac was away, or kept open through it: read once it's back.
        .onChange(of: session.status) { _, status in
            if status == .connected { session.askAutomations() }
        }
    }

    private func repoName(_ id: String) -> String {
        session.repos.first { $0.id == id }?.name ?? URL(fileURLWithPath: id).lastPathComponent
    }

    /// What can be done with one automation, in Akyba's own menu.
    private func actions(_ automation: Automation) -> [Menus.Entry] {
        var entries: [Menus.Entry] = [
            .header(automation.name),
            .item(.init(icon: "square-arrow-right", title: String(localized: "Run now")) { session.runAutomation(automation.id) }),
        ]
        if let pane = automation.last?.pane, session.pane(pane) != nil {
            entries.append(.item(.init(icon: "square-terminal", title: String(localized: "Open the last run")) { open(pane) }))
        }
        entries.append(automation.on
            ? .item(.init(icon: "stop", title: String(localized: "Pause")) { session.pauseAutomation(automation.id, on: false) })
            : .item(.init(icon: "rotate-ccw", title: String(localized: "Resume")) { session.pauseAutomation(automation.id, on: true) }))
        return entries
    }
}

extension AutomationsScreen {
    /// What became of the last run, as the agent state mark a pane shows, as the Mac's run mark: the
    /// pane it ran in, while that's open, says how it's going; a missed run waits for you; a run
    /// with nothing to tell has no mark.
    func runState(_ automation: Automation) -> AgentState? {
        guard let last = automation.last else { return nil }
        if last.state == .missed { return .needsYou }
        guard let pane = last.pane.flatMap(session.pane) else { return nil }
        return [.shell, .idle].contains(pane.state) ? nil : pane.state
    }
}

/// An automation: its agent's mark, its name, and when and where it runs, with "missed" when its
/// last run didn't happen and "paused" faint while it's off; how its last run went is the agent
/// state mark at its end.
private struct AutomationRow: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    let automation: Automation
    let repo: String
    let run: AgentState?

    /// "Mon 14 Dec 09:00", as the Mac writes when an automation runs next.
    static let when: DateFormatter = {
        let formatter = DateFormatter()
        formatter.dateFormat = "EEE d MMM HH:mm"
        return formatter
    }()

    var body: some View {
        // The agent in the middle of the whole row, as a pane's mark is.
        HStack(spacing: Spacing.iconGap) {
            if let agent = automation.agent {
                AkybaIcon(name: agent.icon, size: IconSize.inline)
                    .foregroundStyle(theme.palette.inkMuted.color)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(automation.name)
                    .textStyle(.name)
                    .foregroundStyle(automation.on ? theme.palette.rowName() : theme.palette.inkMuted.color)
                    .lineLimit(typeSize.isAccessibilitySize ? 4 : 2)
                // A line each, without the dots, at the sizes where they don't fit on one.
                let stacked = typeSize.isAccessibilitySize
                let line = stacked ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(spacing: Spacing.chip))
                line {
                    Text(automation.schedule)
                    if !stacked { Text(verbatim: "·") }
                    Text(repo)
                    if !automation.on {
                        if !stacked { Text(verbatim: "·") }
                        Text("paused").foregroundStyle(theme.palette.inkFaint.color)
                    } else if automation.last?.state == .missed {
                        if !stacked { Text(verbatim: "·") }
                        Text("missed")
                    }
                }
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
                .lineLimit(stacked ? 3 : 1)
                if automation.on, let next = automation.next {
                    Text("Next: \(Self.when.string(from: next))")
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkFaint.color)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let run {
                Mark(state: run)
            }
        }
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, 12)
        .accessibilityElement(children: .combine)
    }
}
