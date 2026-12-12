import SwiftUI

/// One Mac: whether it's connected, and its repos and panes. Tap a pane to open it.
struct MacScreen: View {
    @Environment(\.theme) private var theme
    @Environment(\.scenePhase) private var scenePhase
    @State private var model = Model()
    let session: MacSession

    var body: some View {
        List {
            ConnectionBanner(session: session)

            ForEach(session.repos) { repo in
                Section {
                    ForEach(session.panes.filter { $0.repo == repo.id }) { pane in
                        NavigationLink(value: PaneLink(id: pane.id)) {
                            PaneRow(pane: pane)
                        }
                        .listRowBackground(theme.palette.surfaceRaised.color)
                    }
                } header: {
                    RepoHeader(name: repo.name) { model.newPaneRepo = repo }
                }
            }
        }
        .scrollContentBackground(.hidden)
        .background(theme.palette.ground.color)
        .navigationTitle(session.macName ?? session.mac.name)
        .navigationDestination(for: PaneLink.self) { link in
            PaneScreen(session: session, paneID: link.id)
        }
        .navigationDestination(item: $model.opened) { link in
            PaneScreen(session: session, paneID: link.id)
        }
        .onChange(of: session.panes) { _, panes in model.openForTesting(panes) }
        // A tap on the Live Activity opens the pane it's about.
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
        .sheet(item: $model.newPaneRepo) { repo in
            NewPaneSheet(repo: repo) { agent in
                session.newPane(in: repo.id, agent: agent)
                model.newPaneRepo = nil
            }
        }
        .alert(String(localized: "Couldn't do that"), isPresented: model.noticeShown(session)) {
            Button(String(localized: "OK")) { session.notice = nil }
        } message: {
            Text(session.notice ?? "")
        }
        .onAppear { session.start() }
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
}

/// Where a pane row leads.
struct PaneLink: Hashable {
    let id: String
}

private struct ConnectionBanner: View {
    @Environment(\.theme) private var theme
    let session: MacSession

    var body: some View {
        switch session.status {
        case .connected:
            EmptyView()
        case .connecting:
            BannerText(text: String(localized: "Connecting to your Mac…"), tint: theme.palette.inkMuted.color)
        case .waitingForAllow:
            BannerText(text: String(localized: "Allow this phone on your Mac: Akyba is asking there."), tint: theme.palette.statusNeedsYou.color)
        case .refused:
            VStack(alignment: .leading, spacing: Space.step3) {
                BannerText(text: String(localized: "Your Mac didn't allow this phone."), tint: theme.palette.red.color)

                BarButton(title: String(localized: "Ask again"), primary: false, action: session.askAgain)
            }
        case .offline(let reason):
            BannerText(text: String(localized: "Can't reach your Mac (\(reason)). Trying again…"), tint: theme.palette.inkMuted.color)
        }
    }
}

private struct BannerText: View {
    let text: String
    let tint: Color

    var body: some View {
        Text(text)
            .textStyle(.body)
            .foregroundStyle(tint)
            .listRowBackground(Color.clear)
    }
}

private struct RepoHeader: View {
    @Environment(\.theme) private var theme
    let name: String
    let newPane: () -> Void

    var body: some View {
        HStack {
            Text(name)
                .textStyle(.meta)
                .foregroundStyle(theme.palette.inkMuted.color)

            Spacer()

            Button(String(localized: "New terminal or agent in \(name)"), systemImage: "plus", action: newPane)
                .labelStyle(.iconOnly)
        }
    }
}

private struct PaneRow: View {
    @Environment(\.theme) private var theme
    let pane: Pane

    var body: some View {
        HStack(spacing: Space.step3) {
            StatusDot(state: pane.state)

            VStack(alignment: .leading, spacing: Space.step0) {
                Text(pane.name)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.ink.color)
                    .lineLimit(1)

                Text(subtitle)
                    .textStyle(.meta)
                    .foregroundStyle(pane.state == .needsYou ? theme.palette.statusNeedsYou.color : theme.palette.inkMuted.color)
                    .lineLimit(2)
            }
        }
        .padding(.vertical, Space.step1)
    }

    private var subtitle: String {
        if let waiting = pane.waiting, !waiting.text.isEmpty {
            return waiting.text
        }
        var parts = [pane.agent?.displayName ?? String(localized: "Terminal"), pane.state.words]
        if let pullRequest = pane.details.pullRequest {
            parts.append("#\(pullRequest.number)")
        }
        return parts.joined(separator: " · ")
    }
}

/// Opens a terminal or starts an agent in a repo.
private struct NewPaneSheet: View {
    @Environment(\.theme) private var theme
    let repo: Repo
    let open: (Agent?) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Space.step4) {
            Text(String(localized: "New in \(repo.name)"))
                .textStyle(.title)
                .foregroundStyle(theme.palette.ink.color)

            ForEach(Agent.allCases, id: \.self) { agent in
                BarButton(title: String(localized: "Start \(agent.displayName)"), primary: agent == .claude) { open(agent) }
            }

            BarButton(title: String(localized: "Open a terminal"), primary: false) { open(nil) }
        }
        .padding(Space.step6)
        .presentationDetents([.height(280)])
    }
}

#Preview {
    NavigationStack {
        MacScreen(session: .preview(
            panes: [
                Pane(id: "1-1", repo: "/code/acme-web", name: "ABC-123", state: .needsYou, agent: .claude,
                     waiting: Waiting(kind: .permission, text: "Bash: pnpm db:migrate"), details: Details()),
                Pane(id: "1-2", repo: "/code/acme-web", name: "fix-login", state: .working, agent: .codex,
                     waiting: nil, details: Details()),
            ],
            repos: [Repo(id: "/code/acme-web", name: "acme-web")]
        ))
    }
}
