import SwiftUI

/// One Mac: its panes, grouped by repo. Tap a pane to open it; a repo's + starts an agent or a
/// terminal there.
struct MacScreen: View {
    @Environment(\.theme) private var theme
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.dismiss) private var dismiss
    @Environment(MacList.self) private var macs
    @Environment(Menus.self) private var menus
    @State private var model = Model()
    @State private var simulatorWanted = false
    @State private var simulator: Simulator?
    @State private var ticketsOf: Repo?
    let session: MacSession

    var body: some View {
        VStack(spacing: 0) {
            Header(title: session.macName ?? session.mac.name, subtitle: subtitle, titleMenu: nil) {
                MenuButton(accessibilityLabel: String(localized: "More")) { macMenu } label: {
                    AkybaIcon(name: "ellipsis", size: IconSize.control)
                        .foregroundStyle(theme.palette.ink.color)
                        .frame(width: Size.target, height: Size.target)
                }
            }
            content
        }
        .akybaScreen()
        .navigationDestination(item: $model.opened) { link in
            PaneScreen(session: session, paneID: link.id)
        }
        .onChange(of: session.panes) { _, panes in model.openForTesting(panes) }
        // A tap on the Live Activity or a notification opens the pane it's about.
        .onOpenURL { url in
            if url.scheme == "akyba", url.host == "pane", let pane = url.pathComponents.last, session.pane(pane) != nil {
                model.opened = PaneLink(id: pane)
            }
        }
        .onChange(of: session.openedPane) { _, pane in
            if let pane {
                model.opened = PaneLink(id: pane)
                session.openedPane = nil
            }
        }
        .onAppear { session.start() }
        // One simulator opens at once; with several, they're listed; with none, it says so.
        .onChange(of: session.simulators) { _, list in
            guard simulatorWanted, let list else { return }
            simulatorWanted = false
            switch list.count {
            case 0: session.notice = String(localized: "No simulator is running on \(session.macName ?? session.mac.name).")
            case 1: simulator = list[0]
            default:
                menus.showSheet([.header(String(localized: "Simulators"))] + list.map { found in
                    .item(.init(icon: "smartphone", title: found.name, detail: found.runtime ?? "") { simulator = found })
                })
            }
        }
        .fullScreenCover(item: $simulator) { SimulatorScreen(session: session, simulator: $0) }
        .sheet(item: $ticketsOf) { repo in
            TicketsSheet(repo: repo, session: session) { model.opened = PaneLink(id: $0) }
        }
        .task {
            // For screenshots driven by a script: `-akybaShowMenu new|mac|remove`.
            try? await Task.sleep(for: .seconds(3))
            if UserDefaults.standard.bool(forKey: "akybaOpenSimulator") {
                simulatorWanted = true
                session.askSimulators()
            }
            switch UserDefaults.standard.string(forKey: "akybaShowMenu") {
            case "new":
                menus.openOnAppear = "new"
            case "tickets":
                ticketsOf = session.repos.first { $0.tracker != nil }
            case "remove":
                if case .item(let item) = macMenu.first { item.action() }
            default: break
            }
        }
        .onChange(of: scenePhase) { _, phase in
            // In the background the panes are the Mac's again; back in front, this phone's.
            switch phase {
            case .background:
                session.releaseAll()
                session.away()
            case .active:
                session.reclaimAll()
                session.here()
            default:
                break
            }
        }
    }

    private var subtitle: String? {
        switch session.status {
        case .connected:
            let repos = Set(session.panes.map(\.repo)).count
            let panes = session.panes.count
            return panes == 1 && repos == 1 ? String(localized: "1 pane in 1 repository")
                : repos == 1 ? String(localized: "\(panes) panes in 1 repository")
                : String(localized: "\(panes) panes in \(repos) repositories")
        case .connecting: return String(localized: "Connecting…")
        case .offline: return String(localized: "Reconnecting · last known")
        case .waitingForAllow, .refused: return nil
        }
    }

    @ViewBuilder private var content: some View {
        switch session.status {
        case .waitingForAllow:
            Message(icon: "smartphone", tint: theme.palette.orange.color, title: String(localized: "Allow this phone on \(session.mac.name)"), words: String(localized: "Akyba on \(session.mac.name) is asking, in front of its other windows. You only do this once.")) {
                Button(String(localized: "Cancel")) { dismiss() }.buttonStyle(.akyba)
            }
        case .refused:
            Message(icon: "square-x", tint: theme.palette.red.color, title: String(localized: "\(session.mac.name) didn't allow this phone"), words: String(localized: "Ask again, and choose Allow on your Mac.")) {
                Button(String(localized: "Ask again"), action: session.askAgain).buttonStyle(.akybaPrimary)
            }
        default:
            // A repo with nothing running still shows, with its +, so an agent can start there.
            if session.panes.isEmpty, session.repos.isEmpty, session.status == .connected {
                Message(icon: "square-terminal", tint: theme.palette.inkFaint.color, title: String(localized: "No repository open on \(session.macName ?? session.mac.name)"), words: String(localized: "Open one in Akyba on your Mac to start agents in it from here.")) {
                    EmptyView()
                }
            } else {
                ScrollView {
                    VStack(spacing: Spacing.between) {
                        SectionLabel(text: String(localized: "Panes"))
                        ForEach(session.repos) { repo in
                            RepoCard(repo: repo, panes: session.panes.filter { $0.repo == repo.id }, defaultAgent: session.defaultAgent, otherAgents: session.otherAgents, open: { model.opened = PaneLink(id: $0) }, tickets: { ticketsOf = repo }) { agent in
                                session.newPane(in: repo.id, agent: agent)
                            }
                        }
                    }
                    .padding(.horizontal, Spacing.edge)
                    .padding(.top, Spacing.between)
                }
            }
        }
    }

    private var macMenu: [Menus.Entry] {
        [
            .item(.init(icon: "smartphone", title: String(localized: "Simulator")) {
                simulatorWanted = true
                session.askSimulators()
            }),
            .item(.init(icon: "square-minus", title: String(localized: "Remove this Mac"), role: .destructive) {
                let name = session.macName ?? session.mac.name
                menus.confirm(String(localized: "Remove \(name)?"), words: String(localized: "This phone forgets it. To come back, \(name) has to allow it again."), action: String(localized: "Remove")) {
                    macs.remove(session.mac)
                    dismiss()
                }
            }),
        ]
    }
}

/// Where a pane row leads.
struct PaneLink: Hashable {
    let id: String
}

/// A repo's panes, under its name and its +.
private struct RepoCard: View {
    @Environment(\.theme) private var theme
    let repo: Repo
    let panes: [Pane]
    /// The agent New agent starts, and the others a long press offers.
    let defaultAgent: Agent
    let otherAgents: [Agent]
    let open: (String) -> Void
    /// The repo's tickets, when a tracker is connected.
    let tickets: () -> Void
    let new: (Agent?) -> Void

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(repo.name)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.ink.color)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityAddTraits(.isHeader)
                // Everything that starts something, under one +: the Mac's agents, a terminal, and
                // an agent on a ticket when a tracker is connected.
                MenuButton(testName: "new", accessibilityLabel: String(localized: "New in \(repo.name)")) {
                    // The default agent starts without asking; a long press offers the other.
                    var entries: [Menus.Entry] = [
                        .item(.init(icon: defaultAgent.icon, title: String(localized: "New agent"),
                                    more: otherAgents.map { agent in Menus.Tile(icon: agent.icon, label: String(localized: "New \(agent.displayName) agent")) { new(agent) } }) { new(defaultAgent) }),
                        .item(.init(icon: "square-terminal", title: String(localized: "Terminal")) { new(nil) }),
                    ]
                    if repo.tracker != nil {
                        entries.append(.item(.init(icon: "tag", title: String(localized: "From a ticket"), action: tickets)))
                    }
                    return entries
                } label: {
                    AkybaIcon(name: "plus", size: IconSize.control)
                        .foregroundStyle(theme.palette.ink.color)
                        .frame(width: Size.target, height: Size.target)
                }
            }
            .padding(.leading, Spacing.edge)
            // The + glyph's own edge in line with the rows' pull requests and counts under it.
            .padding(.trailing, Spacing.edge - (Size.target - IconSize.control) / 2 - 2)
            .frame(minHeight: 48)
            ForEach(panes) { pane in
                Hairline()
                Button { open(pane.id) } label: { PaneRow(pane: pane) }
                    .buttonStyle(.plain)
            }
        }
        .panel()
    }
}

/// A pane in a list: its state's mark, its name, what it waits for (or its agent), and its pull
/// request and comments.
struct PaneRow: View {
    @Environment(\.theme) private var theme
    let pane: Pane

    var body: some View {
        let waiting = pane.waiting.map(\.text).flatMap { $0.isEmpty ? nil : $0 }
        // The mark and the work centred on the whole row, as the chevron on a Mac's card.
        HStack(spacing: Spacing.iconGap) {
            StateMark(state: pane.state)
            VStack(alignment: .leading, spacing: 1) {
                Text(pane.name)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.ink.color)
                    .lineLimit(1)
                // What it waits for; the agent itself isn't named: its pane shows which it is.
                if let line = waiting ?? (pane.agent == nil ? String(localized: "Terminal") : nil) {
                    Text(line)
                        .textStyle(.secondary)
                        .foregroundStyle(pane.state == .needsYou && waiting != nil ? theme.palette.orange.color : theme.palette.inkMuted.color)
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: Spacing.between) {
                if let pullRequest = pane.details.pullRequest {
                    PullRequestMark(pullRequest: pullRequest, size: 14)
                }
                if pane.details.reviewComments > 0 {
                    HStack(spacing: 6) {
                        AkybaIcon(name: "message-square", size: 14)
                        Text("\(pane.details.reviewComments)")
                    }
                }
            }
            .textStyle(.secondary)
            .foregroundStyle(theme.palette.inkMuted.color)
            .frame(minHeight: 22)
        }
        // Rajdhani's line box holds more room above its capitals than its plain words need below,
        // so equal padding looks taller on top: give the bottom the difference.
        .padding(.horizontal, Spacing.edge)
        .padding(.top, 11)
        .padding(.bottom, 13)
        .contentShape(Rectangle())
        .accessibilityElement(children: .combine)
        .accessibilityLabel(Text(accessibility))
    }

    private var accessibility: String {
        var words = [pane.name, pane.state.words]
        if let waiting = pane.waiting, !waiting.text.isEmpty { words.append(waiting.text) }
        if let pullRequest = pane.details.pullRequest {
            words.append(String(localized: "pull request \(pullRequest.number)") + (pullRequest.checks == .failed ? ", " + String(localized: "checks failed") : ""))
        }
        return words.joined(separator: ", ")
    }
}

/// A pull request: its icon says its state and its number stays grey. Open green, draft grey,
/// merged purple, closed red with its crossed icon, and an open one whose checks failed red.
struct PullRequestMark: View {
    @Environment(\.theme) private var theme
    let pullRequest: PullRequest
    var size: CGFloat = IconSize.inline

    var body: some View {
        let (icon, tint) = Self.look(pullRequest, palette: theme.palette)
        HStack(spacing: 6) {
            AkybaIcon(name: icon, size: size).foregroundStyle(tint)
            Text(verbatim: "#\(pullRequest.number)").foregroundStyle(theme.palette.inkMuted.color)
        }
    }

    /// The icon and its colour, the one rule every place that shows a pull request follows.
    static func look(_ pullRequest: PullRequest, palette: Palette) -> (icon: String, tint: Color) {
        switch pullRequest.state {
        case "draft": ("git-pull-request-draft", pullRequest.checks == .failed ? palette.red.color : palette.inkFaint.color)
        case "merged": ("git-merge", palette.termMagenta.color)
        case "closed": ("git-pull-request-closed", palette.red.color)
        default: ("git-pull-request", pullRequest.checks == .failed ? palette.red.color : palette.termGreen.color)
        }
    }

    /// "1 check failed", "3 checks failed".
    static func failedWords(_ pullRequest: PullRequest) -> String {
        let count = max(pullRequest.failed.count, 1)
        return count == 1 ? String(localized: "1 check failed") : String(localized: "\(count) checks failed")
    }
}
