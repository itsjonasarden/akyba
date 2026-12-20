import SwiftUI

/// Under an agent's conversation, as Claude Code draws under its prompt: the model, how full the
/// context is, and the subagents still running. Tapping the subagents lists them.
struct AgentStatusLine: View {
    @Environment(\.theme) private var theme
    let pane: Pane
    let conversation: Conversation?
    let openAgents: () -> Void

    var body: some View {
        let agents = conversation?.agents ?? []
        let model = conversation?.model ?? pane.model
        let context = conversation?.context ?? pane.context
        let running = agents.filter { $0.status == .running }.count
        if model != nil || context != nil || running > 0 {
            HStack(spacing: Spacing.between) {
                if let model {
                    Text(model)
                }
                if let context {
                    if model != nil { Text(verbatim: "·") }
                    ContextBar(used: context)
                    Text(verbatim: "\(Int(context.rounded()))%")
                        .foregroundStyle(context >= 95 ? theme.palette.red.color : context >= 90 ? theme.palette.orange.color : theme.palette.inkFaint.color)
                }
                Spacer(minLength: 0)
                // Only while some run: finished ones are in the conversation, as cards.
                if running > 0 {
                    Button(action: openAgents) {
                        HStack(spacing: Spacing.chip) {
                            AkybaIcon(name: "bot", size: IconSize.inline)
                            Text(verbatim: "\(running)")
                        }
                        .foregroundStyle(theme.palette.blue.color)
                        .padding(.vertical, 6)
                        .padding(.leading, Spacing.edge)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .padding(.vertical, -6)
                    .accessibilityLabel(Text("^[\(running) subagent](inflect: true) running"))
                }
            }
            .font(.custom("JetBrainsMonoRoman-Regular", size: 13, relativeTo: .footnote))
            .foregroundStyle(theme.palette.inkFaint.color)
            .frame(minHeight: 20)
            .accessibilityElement(children: .contain)
        }
    }
}

/// How full the context is, as a short bar: neutral, orange from 90% and red from 95%, as the usage
/// meter and the Mac's status bar turn.
private struct ContextBar: View {
    @Environment(\.theme) private var theme
    let used: Double

    var body: some View {
        let fraction = min(max(used / 100, 0), 1)
        ZStack(alignment: .leading) {
            Rectangle().fill(Color.tone(Tone.pressed))
            Rectangle()
                .fill(used >= 95 ? theme.palette.red.color : used >= 90 ? theme.palette.orange.color : theme.palette.inkMuted.color)
                .frame(width: 56 * fraction)
        }
        .frame(width: 56, height: 8)
        .accessibilityHidden(true)
    }
}

/// The subagents a pane's agent started: running ones first, each opening its own conversation.
struct SubagentsSheet: View {
    let pane: String
    let agents: [Subagent]
    let session: MacSession
    let openFile: (String) -> Void
    /// The one whose conversation shows; kept by the screen, whose sheet is tall for one and only as
    /// tall as its rows for the list.
    @Binding var opened: Subagent?

    var body: some View {
        // Not a NavigationStack: one inside the app's own takes its place, and the screen under the
        // sheet goes back to the list of Macs.
        if let opened {
            SubagentScreen(pane: pane, agent: opened, session: session, openFile: openFile) { self.opened = nil }
        } else {
            VStack(spacing: 0) {
                let sorted = agents.filter { $0.status == .running } + agents.filter { $0.status != .running }
                ForEach(Array(sorted.enumerated()), id: \.element.id) { index, agent in
                    if index > 0 { Hairline() }
                    Button { opened = agent } label: { SubagentSummary(agent: agent).padding(Spacing.edge) }
                        .buttonStyle(.plain)
                }
            }
            .panel()
            .padding(.horizontal, Spacing.edge)
            .padding(.top, Spacing.between)
            .padding(.bottom, Spacing.edge)
        }
    }
}

/// A subagent in two lines: its kind and what it's for, then what it's doing or how it went.
struct SubagentSummary: View {
    @Environment(\.theme) private var theme
    let agent: Subagent
    /// Off where it heads its own conversation rather than opening it.
    var opens = true

    var body: some View {
        let tint: Color = switch agent.status {
        case .running: theme.palette.blue.color
        case .error: theme.palette.red.color
        case .ok: theme.palette.inkFaint.color
        }
        // The mark and the chevron in the middle of the whole row, as a pane's are.
        HStack(spacing: Spacing.iconGap) {
            AkybaIcon(name: "bot", size: IconSize.inline)
                .foregroundStyle(tint)
            VStack(alignment: .leading, spacing: 4) {
                // One line, cut at its end as the line under it is, so every card stands as tall.
                Text(agent.description.isEmpty ? agent.type : agent.description)
                    .textStyle(.body)
                    .foregroundStyle(theme.palette.ink.color)
                    .lineLimit(1)
                    .truncationMode(.tail)
                HStack(spacing: Spacing.between) {
                    if !agent.type.isEmpty, !agent.description.isEmpty {
                        Text(agent.type)
                        Text(verbatim: "·")
                    }
                    if agent.status == .error {
                        Text("failed").foregroundStyle(theme.palette.red.color)
                    } else if agent.status == .running, let last = agent.last {
                        Text(last).lineLimit(1)
                    } else {
                        Text("^[\(agent.steps) step](inflect: true)")
                    }
                }
                .font(.custom("JetBrainsMonoRoman-Regular", size: 13, relativeTo: .footnote))
                .foregroundStyle(theme.palette.inkMuted.color)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if opens {
                RowChevron(size: IconSize.inline)
            }
        }
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// One subagent's own conversation, read-only, asked again while it runs.
struct SubagentScreen: View {
    @Environment(\.theme) private var theme
    let pane: String
    let agent: Subagent
    let session: MacSession
    let openFile: (String) -> Void
    /// Back to the list it was opened from; none when the conversation opened it.
    var back: (() -> Void)?

    var body: some View {
        let live = session.conversations[pane]?.agents.first { $0.id == agent.id } ?? agent
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                if let back {
                    IconButton(icon: "chevron-left", label: String(localized: "Back"), action: back)
                }
                Text(live.type)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.ink.color)
                    .padding(.leading, back == nil ? Spacing.edge : 0)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityAddTraits(.isHeader)
            }
            .frame(minHeight: Size.target)
            conversation(live)
        }
    }

    private func conversation(_ live: Subagent) -> some View {
        let page = session.subagentPages[agent.id]
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: Spacing.edge) {
                SubagentSummary(agent: live, opens: false)
                if page?.earlier != nil {
                    Button(String(localized: "Earlier")) { session.askSubagent(agent.id, in: pane, earlier: true) }
                        .buttonStyle(.akyba)
                        .frame(maxWidth: .infinity)
                }
                if let page {
                    ChatTurns(turns: page.turns, agents: [:], pane: pane, session: session, openFile: openFile, openImage: { _, _ in }, openAgent: { _ in })
                } else {
                    Text("Reading its conversation…")
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkFaint.color)
                }
            }
            .padding(Spacing.edge)
        }
        // Opens at its newest, and a short one starts at the top, under its title.
        .defaultScrollAnchor(.bottom, for: .initialOffset)
        .defaultScrollAnchor(.bottom, for: .sizeChanges)
        .task(id: agent.id) {
            session.askSubagent(agent.id, in: pane)
            // Asked again while it works: the Mac sends a subagent's page when asked.
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(3))
                let status = session.conversations[pane]?.agents.first { $0.id == agent.id }?.status ?? agent.status
                guard status == .running else { break }
                session.askSubagent(agent.id, in: pane)
            }
            session.askSubagent(agent.id, in: pane)
        }
    }
}

extension Subagent: Hashable {
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
}
