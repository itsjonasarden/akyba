import SwiftUI

/// A repo's tickets from the tracker the Mac has connected, as its Tickets panel lists them. A
/// ticket an agent already works on opens its pane; a tap on any other starts the agent the Mac
/// starts by default, a long press another.
struct TicketsSheet: View {
    @Environment(\.theme) private var theme
    @Environment(\.closeSheet) private var dismiss
    @Environment(\.openURL) private var openURL
    @State private var search = ""
    let repo: Repo
    let session: MacSession
    let openPane: (String) -> Void

    var body: some View {
        let list = session.tickets[repo.id]
        let found = (list?.tickets ?? []).filter {
            search.isEmpty || $0.key.localizedCaseInsensitiveContains(search) || $0.title.localizedCaseInsensitiveContains(search)
        }
        VStack(spacing: 0) {
            Field(text: $search, prompt: String(localized: "Search issues"))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .padding(Spacing.edge)
            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.between) {
                    if let error = list?.error {
                        Text(error)
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.red.color)
                    }
                    // Grouped by status, in the order the statuses come, as the Mac's panel shows them.
                    ForEach(Self.statuses(found), id: \.self) { status in
                        let rows = found.filter { $0.status == status }
                        SectionLabel(text: status).padding(.top, Spacing.between)
                        VStack(spacing: 0) {
                            ForEach(Array(rows.enumerated()), id: \.element.id) { index, ticket in
                                if index > 0 { Hairline() }
                                // A tap starts the agent the Mac would; a long press picks another.
                                Button { tapped(ticket) } label: { TicketRow(ticket: ticket, working: ticket.pane.flatMap(session.pane)) }
                                    .buttonStyle(.plain)
                                    .contextMenu {
                                        ForEach(session.otherAgents, id: \.self) { agent in
                                            Button { start(ticket, agent: agent) } label: { Label { Text("Start with \(agent.displayName)") } icon: { Image(agent.icon) } }
                                        }
                                        if let url = ticket.url {
                                            Button { openURL(url) } label: { Label(String(localized: "Open in \(list?.tracker ?? "")"), systemImage: "arrow.up.right.square") }
                                        }
                                    }
                            }
                        }
                        .panel()
                    }
                    if found.isEmpty, list == nil || list?.loading == true {
                        Text("Reading issues…")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                    } else if found.isEmpty, list?.error == nil {
                        Text(search.isEmpty ? "No open issues assigned to you." : "No issue matches.")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Spacing.edge)
                .padding(.bottom, Spacing.group)
            }
        }
        .onAppear {
            session.askTickets(repo.id)
        }
    }

    static func statuses(_ tickets: [TicketList.Item]) -> [String] {
        var seen: [String] = []
        for ticket in tickets where !seen.contains(ticket.status) { seen.append(ticket.status) }
        return seen
    }

    private func tapped(_ ticket: TicketList.Item) {
        if let pane = ticket.pane, session.pane(pane) != nil {
            dismiss()
            openPane(pane)
        } else {
            start(ticket, agent: nil)
        }
    }

    private func start(_ ticket: TicketList.Item, agent: Agent?) {
        session.startTicket(ticket.key, in: repo.id, agent: agent)
        dismiss()
    }
}

/// A ticket: its status's colour, its key and title, and the pane working on it if one does.
private struct TicketRow: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    let ticket: TicketList.Item
    let working: Pane?

    var body: some View {
        // The mark in the middle of the whole row, as a pane's is.
        HStack(spacing: Spacing.iconGap) {
            Rectangle()
                .fill(Color(hex: ticket.statusColor) ?? (ticket.stage == "doing" ? theme.palette.blue.color : theme.palette.inkFaint.color))
                .frame(width: Size.stateMark, height: Size.stateMark)
            VStack(alignment: .leading, spacing: 2) {
                Text(ticket.title)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.rowName())
                    .lineLimit(typeSize.isAccessibilitySize ? 4 : 2)
                // A line each, without the dot, at the sizes where they don't fit on one.
                let stacked = typeSize.isAccessibilitySize
                let line = stacked ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(spacing: Spacing.chip))
                line {
                    Text(ticket.key).foregroundStyle(theme.palette.rowQuiet)
                    if !stacked { Text(verbatim: "·") }
                    Text(ticket.status)
                }
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let working {
                StateMark(state: working.state)
                    .accessibilityLabel(Text("An agent works on it"))
            }
        }
        .padding(.horizontal, Spacing.edge)
        .padding(.top, 11)
        .padding(.bottom, 13)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}
