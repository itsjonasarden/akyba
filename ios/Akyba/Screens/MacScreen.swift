import SwiftUI

/// One Mac: its panes, grouped by repo. Tap a pane to open it; a repo's + starts an agent or a
/// terminal there.
struct MacScreen: View {
    @Environment(\.theme) private var theme
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var openURL
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(MacList.self) private var macs
    @Environment(Menus.self) private var menus
    @State private var model = Model()
    @State private var simulatorWanted = false
    @State private var simulator: Simulator?
    @State private var ticketsOf: Repo?
    @State private var naming: Naming?
    /// Every reading of this Mac, from its ⋯.
    @State private var statsShown = false
    /// Where the stats row is, for the card an iPad opens under it.
    @State private var statsRow = CGRect.zero
    /// Once, the first time a Mac's panes show: what each part of this screen is. Settings can show it again.
    @AppStorage("tourDone") private var tourDone = false
    @State private var touring = false
    /// Where the list is and how far it goes, for the tour to bring a part of it into view.
    @State private var listAt = ScrollPosition()
    @State private var listOffset: CGFloat = 0
    @State private var listEnd: CGFloat = 0
    /// On an iPad, the list folded away so the open pane has the whole width.
    @State private var listHidden = false
    /// Which groups are folded, and which pull request lists open, by repo: kept on this phone.
    @AppStorage("akybaFolded") private var foldedWords = ""
    let session: MacSession

    var body: some View {
        Group {
            if sizeClass == .regular { split } else { column }
        }
        .overlay { if sizeClass == .regular { StatsCard(shown: $statsShown, row: statsRow, session: session) } }
        .akybaScreen()
        .tour(Self.tourSteps(assistants: session.assistants.rows != nil), showing: $touring) { listAt.scrollTo(y: min(max(listOffset + $0, 0), listEnd)) }
        .onChange(of: touring) { _, now in if !now { tourDone = true } }
        .onChange(of: session.panes.isEmpty) { _, empty in if !empty { startTour() } }
        .onAppear { if !session.panes.isEmpty { startTour() } }
        .navigationDestination(item: shown) { destination in
            Opened(model: model, session: session, first: destination, routes: routes)
        }
        .modifier(MacScreenEvents(screen: self))
        .opensWhatsAsked(of: session, routes)
        #if DEBUG
        .onChange(of: session.assistants.rows, initial: true) { _, rows in model.openForTesting(rows ?? []) }
        #endif
    }

    /// What shows over this screen: one at a time, so a pane an automation opens takes its place. On an
    /// iPad the opened pane shows beside the list instead.
    enum Destination: Hashable {
        case automations
        case assistants
        case assistant(String)
        case pane(PaneLink)
    }

    private var shown: Binding<Destination?> {
        Binding {
            if let over = model.overPanes { return over }
            return sizeClass == .regular ? nil : model.opened.map(Destination.pane)
        } set: { destination in
            guard destination == nil else { return }
            if model.overPanes != nil { model.closeOver() } else { model.opened = nil }
        }
    }

    private var routes: MacRoutes {
        MacRoutes(pane: { open($0) }, assistant: { id in
            model.automationsShown = false
            // Back from it is this page, not a pane that was open before; an iPad keeps its pane beside the list.
            if sizeClass != .regular { model.opened = nil }
            model.assistantPage = nil
            model.assistant = id
        })
    }

    /// Goes to a pane, from the automations and the assistants too.
    fileprivate func open(_ pane: String) {
        Timing.opened()
        // Its conversation is asked for now, and its kept page is ready, before its screen is laid out.
        if session.pane(pane)?.agent != nil { session.follow(pane) }
        model.closeOver()
        model.opened = PaneLink(id: pane)
    }

    /// An iPad's width: the panes stay listed on the left, the opened one fills the rest; until one
    /// is opened, the first agent waiting for you (or the first pane) shows there.
    private var split: some View {
        HStack(spacing: 0) {
            if shownPane == nil, session.repos.isEmpty {
                column
            } else if !listHidden {
                column.frame(width: 380).environment(\.shownPaneID, shownPane)
                Rectangle().fill(Color.tone(Line.inside)).frame(width: 1).ignoresSafeArea()
            }
            // With no pane and no repository there's nothing to list either: one message, the whole width.
            if let shown = shownPane {
                PaneScreen(session: session, paneID: shown)
                    .environment(\.inSplit, true)
                    .environment(\.listToggle, ListToggle(hidden: listHidden) { listHidden.toggle() })
                    .id(shown)
                    .frame(maxWidth: .infinity)
            } else if !session.repos.isEmpty {
                Message(icon: "square-terminal", tint: theme.palette.inkFaint.color, title: String(localized: "No panes open"), words: String(localized: "Start an agent or a terminal with + beside a repository.")) {}
                    .frame(maxWidth: .infinity)
            }
        }
    }

    /// The pane beside the list on an iPad: the opened one, else the first waiting for you, else
    /// the first. None on a phone, where opening one covers the list.
    private var shownPane: String? {
        guard sizeClass == .regular else { return nil }
        return model.opened?.id ?? session.panes.first(where: { $0.state == .needsYou })?.id ?? session.panes.first?.id
    }

    private var column: some View {
        VStack(spacing: 0) {
            Header(title: session.macName ?? session.mac.name, subtitle: subtitle, titleMenu: nil) {
                MenuButton(testName: "more", accessibilityLabel: String(localized: "More")) { macMenu } label: {
                    AkybaIcon(name: "ellipsis", size: IconSize.control)
                        .foregroundStyle(theme.palette.ink.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .tourStop("more")
            }
            content
            // What the Mac couldn't do, at the foot, as under a pane; beside an open one, it's said there.
            if shownPane == nil, let notice = session.notice {
                BannerLine(banner: .init(icon: "circle-alert", words: notice, tint: .red))
                    .padding(.horizontal, Spacing.edge)
                    .padding(.top, Spacing.between)
                    .padding(.bottom, Spacing.between)
            }
        }
    }
}

/// What's open over the Mac screen now. SwiftUI keeps showing what a destination opened with, so this
/// looks by itself: a pane an automation starts takes the automations' place. On the way out nothing is
/// open anymore, and what's leaving stays as it was.
private struct Opened: View {
    let model: MacScreen.Model
    let session: MacSession
    let first: MacScreen.Destination
    let routes: MacRoutes

    var body: some View {
        switch model.overPanes ?? model.opened.map(MacScreen.Destination.pane) ?? first {
        case .automations:
            AutomationsScreen(session: session, open: routes.pane)
                .opensWhatsAsked(of: session, routes)
        case .assistants:
            AssistantsScreen(session: session, model: model, routes: routes)
                .opensWhatsAsked(of: session, routes)
        case .assistant(let id):
            OpenedAssistant(session: session, model: model, first: id, routes: routes)
        case .pane(let link):
            PaneScreen(session: session, paneID: link.id).id(link.id)
                .opensWhatsAsked(of: session, routes)
        }
    }
}

extension View {
    /// Goes where this phone or a notification asked to, from whatever shows over a Mac's page.
    func opensWhatsAsked(of session: MacSession, _ routes: MacRoutes) -> some View {
        modifier(OpensNewPane(session: session, open: routes.pane))
            .modifier(OpensWanted(session: session, routes: routes))
    }
}

/// Opens the pane or the assistant a notification or the Live Activity asked for, when it's on this Mac
/// and the Mac has said which it has: after connecting again, if it must. On whatever shows, as
/// `OpensNewPane`.
private struct OpensWanted: ViewModifier {
    @Environment(MacList.self) private var macs
    let session: MacSession
    let routes: MacRoutes

    func body(content: Content) -> some View {
        content
            .onChange(of: macs.wanted, initial: true) { _, _ in openWanted() }
            .onChange(of: session.listed) { _, _ in openWanted() }
            .onChange(of: session.panes) { _, _ in openWanted() }
            .onChange(of: session.assistants.listed) { _, _ in openWanted() }
            .onChange(of: session.assistants.rows) { _, _ in openWanted() }
    }

    private func openWanted() {
        guard let wanted = macs.wanted, macs.mac(named: wanted.mac)?.id == session.mac.id else { return }
        let assistants = session.assistants
        let listed = wanted.assistant == nil ? session.listed : assistants.listed
        let there = wanted.assistant == nil ? session.panes.map(\.id) : (assistants.rows ?? []).map(\.id)
        switch wanted.outcome(listed: listed && session.status == .connected, panes: there) {
        case .wait:
            return
        case .open:
            macs.wanted = nil
            if let assistant = wanted.assistant { routes.assistant(assistant) } else { routes.pane(wanted.pane) }
        case .gone:
            macs.wanted = nil
            let mac = session.macName ?? session.mac.name
            session.notice = wanted.assistant == nil ? String(localized: "That pane is closed on \(mac).") : String(localized: "That assistant isn't on \(mac) anymore.")
        }
    }
}

/// Goes to a pane this phone asked for (a new agent, an automation run now, another account carrying
/// on) when the Mac says it's there. On whatever shows: a screen that's covered hears of it too late.
private struct OpensNewPane: ViewModifier {
    let session: MacSession
    let open: (String) -> Void

    func body(content: Content) -> some View {
        content.onChange(of: session.openedPane) { _, pane in
            if let pane {
                session.openedPane = nil
                open(pane)
            }
        }
    }
}

/// The rest of the Mac screen's events, kept apart from its two layouts.
private struct MacScreenEvents: ViewModifier {
    let screen: MacScreen
    func body(content: Content) -> some View {
        screen.events(content)
    }
}

extension MacScreen {
    @ViewBuilder fileprivate func events(_ content: some View) -> some View {
        content
        // On an iPad the stats open as a popover from their row instead (`statsPopover`).
        .akybaSheet(isPresented: Binding { statsShown && sizeClass != .regular } set: { statsShown = $0 }) { MacStatsSheet(session: session) }
        .onChange(of: session.panes) { _, panes in model.openForTesting(panes) }
        .onAppear {
            session.start()
            // The list it was opened from stops asking once it's covered.
            session.watchStats(true)
        }
        .onDisappear { session.watchStats(false) }
        .onChange(of: session.notice) { _, notice in
            if notice != nil { Task { try? await Task.sleep(for: .seconds(4)); session.notice = nil } }
        }
        // One simulator opens at once; with several, they're listed; with none, it says so.
        .onChange(of: session.simulators) { _, list in
            guard simulatorWanted, let list else { return }
            simulatorWanted = false
            switch list.count {
            case 0: session.notice = String(localized: "No simulator is running on \(session.macName ?? session.mac.name).")
            case 1: simulator = list[0]
            default:
                menus.showSheet([.header(String(localized: "Simulators"))] + list.map { found in
                    .item(.init(icon: "smartphone", title: found.name, detail: [found.runtime, found.pane.flatMap(session.pane).map { String(localized: "\($0.name)'s agent uses it") }].compactMap { $0 }.joined(separator: " · ")) { simulator = found })
                })
            }
        }
        .fullScreenCover(item: $simulator) { SimulatorScreen(session: session, simulator: $0) }
        .akybaSheet(item: $naming) { naming in
            GroupNameSheet(naming: naming, session: session)
        }
        .akybaSheet(item: $ticketsOf, tall: true) { repo in
            TicketsSheet(repo: repo, session: session) { model.opened = PaneLink(id: $0) }
        }
        .task {
            #if DEBUG
            // For screenshots driven by a script.
            try? await Task.sleep(for: .seconds(3))
            if Scripted.opensSimulator {
                simulatorWanted = true
                session.askSimulators()
            }
            switch Scripted.menu {
            case "new", "more":
                menus.openOnAppear = Scripted.menu
            case "name":
                naming = session.repos.first.map { Naming(repo: $0.id) }
            case "automations":
                model.automationsShown = true
            case "assistants":
                model.assistantsShown = true
            case "stats":
                statsShown = true
            case "tickets":
                ticketsOf = session.repos.first { $0.tracker != nil }
            case "remove":
                for case .item(let item) in macMenu where item.role == .destructive { item.action() }
            default: break
            }
            #endif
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

    /// A new pane; an agent with several accounts on the Mac asks which one first, the default on top.
    private func startNew(in repo: String, agent: Agent?, group: String?) {
        guard let agent, let accounts = session.accounts[agent], accounts.count > 1 else {
            session.newPane(in: repo, agent: agent, group: group)
            return
        }
        let ordered = accounts.filter(\.isDefault) + accounts.filter { !$0.isDefault }
        menus.showSheet([.header(String(localized: "Start \(agent.displayName) as"))] + ordered.map { account in
            .item(.init(icon: agent.icon, title: account.name, detail: account.isDefault ? String(localized: "Default") : nil) {
                session.newPane(in: repo, agent: agent, group: group, account: account.id)
            })
        })
    }

    /// The first time panes show here, the tour starts, once the list has settled where it points.
    private func startTour() {
        guard !tourDone, !touring else { return }
        Task {
            try? await Task.sleep(for: .milliseconds(600))
            touring = true
        }
    }

    /// The tour's stops on this screen, in order, Yin saying each; one whose part isn't showing is left
    /// out, and the assistants' two with a Mac from before them.
    static func tourSteps(assistants: Bool) -> [TourStep] {
        [
            TourStep(id: "hello", title: String(localized: "Hi, I'm Yin"), words: String(localized: "I'm one of your assistants. Let me show you around your Mac from here."), pose: .glad, about: false),
            TourStep(id: "pane", title: String(localized: "Your panes"), words: String(localized: "Each row is a terminal on your Mac. Its square is the agent: blue while it works, orange when it needs you, green when it's your turn.")),
            TourStep(id: "needs", title: String(localized: "When an agent needs you"), words: String(localized: "Tap it to see what it asks. Allow it, choose, or write back.")),
            TourStep(id: "groups", title: String(localized: "Keep a task's panes together"), words: String(localized: "Tap a group to fold it. Hold a pane to move it to another group, or + to make one.")),
            TourStep(id: "new", title: String(localized: "New agent or terminal"), words: String(localized: "+ starts either, or an agent on one of your issues. Hold New agent to pick another agent.")),
        ] + (assistants ? [
            TourStep(id: "assistants", title: String(localized: "Your assistants"), words: String(localized: "We keep an eye on what you ask us to, in your own words, and tell you what matters. Tap here to meet us.")),
            TourStep(id: "sounds", title: String(localized: "We each have a sound"), words: String(localized: "You'll hear which of us has news, even with the app closed. Settings turns our sounds off."), pose: .news, about: false),
        ] : []) + [
            TourStep(id: "more", title: String(localized: "Automations and simulators"), words: String(localized: "Watch a simulator live and tap it yourself. In a pane, swipe left or right for the next one."), pose: .glad),
        ]
    }

    private var subtitle: String? {
        switch session.status {
        case .connected:
            let repos = Set(session.panes.map(\.repo)).count
            let panes = session.panes.count
            if panes == 0 { return session.repos.isEmpty ? nil : String(localized: "No panes open") }
            return panes == 1 && repos == 1 ? String(localized: "1 pane in 1 repository")
                : repos == 1 ? String(localized: "\(panes) panes in 1 repository")
                : String(localized: "\(panes) panes in \(repos) repositories")
        case .connecting: return String(localized: "Connecting…")
        // A Mac this phone hasn't reached yet has nothing known to show: a phone that's new on
        // the tailnet can take a minute before the Mac sees it.
        case .offline where session.panes.isEmpty && session.macName == nil:
            return String(localized: "Reaching this Mac…")
        case .offline: return String(localized: "Reconnecting · last known")
        case .waitingForAllow, .refused: return nil
        }
    }

    @ViewBuilder private var content: some View {
        switch session.status {
        case .waitingForAllow:
            Message(icon: "smartphone", tint: theme.palette.orange.color, title: String(localized: "Allow \(ThisDevice.name) on \(session.mac.name)"), words: String(localized: "Choose Allow on your Mac. Only once.")) {
                Button(String(localized: "Cancel")) { dismiss() }.buttonStyle(.akyba)
            }
        case .refused:
            Message(icon: "circle-alert", tint: theme.palette.red.color, title: String(localized: "\(session.mac.name) didn't allow \(ThisDevice.name)"), words: String(localized: "Choose Allow on your Mac when it asks.")) {
                Button(String(localized: "Ask again"), action: session.askAgain).buttonStyle(.akybaPrimary)
            }
        default:
            // A repo with nothing running still shows, with its +, so an agent can start there.
            if nothingKnown, case .offline(let reason) = session.status {
                Message(icon: "monitor", tint: theme.palette.inkFaint.color, title: String(localized: "Can't reach \(session.mac.name)"), words: session.unanswered ? String(localized: "Check that it's awake with Akyba open.") : reason) {
                    if !session.unanswered, case .needsLogin(let url) = Tailnet.shared.state {
                        Button(String(localized: "Sign in to Tailscale")) { openURL(url) }.buttonStyle(.akybaPrimary)
                    } else {
                        Button(String(localized: "Try now"), action: session.retryNow).buttonStyle(.akyba)
                    }
                }
            } else if nothingKnown, session.status == .connecting {
                Spacer()
            } else if session.panes.isEmpty, session.repos.isEmpty, session.status == .connected {
                Message(icon: "square-terminal", tint: theme.palette.inkFaint.color, title: String(localized: "No repository open on \(session.macName ?? session.mac.name)"), words: String(localized: "Open one in Akyba on your Mac.")) {
                    EmptyView()
                }
            } else {
                ScrollView {
                    VStack(spacing: Spacing.between) {
                        // A glance at the Mac's load; a tap opens every reading.
                        if let stats = session.stats {
                            SectionLabel(text: String(localized: "Stats"))
                            Button { statsShown = true } label: {
                                HStack(spacing: Spacing.iconGap) {
                                    AkybaIcon(name: "monitor", size: IconSize.inline)
                                        .foregroundStyle(theme.palette.inkMuted.color)
                                    StatsLine(stats: stats)
                                        .frame(maxWidth: .infinity, alignment: .leading)
                                    RowChevron()
                                }
                                .padding(.horizontal, Spacing.edge)
                                .padding(.vertical, Spacing.between)
                                .frame(minHeight: Size.row)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .panel()
                            .accessibilityLabel(Text("Stats"))
                            .accessibilityHint(String(localized: "Shows every reading"))
                            // On an iPad every reading opens in a card under the row (`StatsCard`).
                            .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { statsRow = $0 }
                        }
                        // Only with a Mac that has some; the ⋯ has them too, also to say there are none.
                        if let rows = session.assistants.rows, !rows.isEmpty {
                            SectionLabel(text: String(localized: "Assistants"))
                                .padding(.top, session.stats == nil ? 0 : Spacing.group - Spacing.between)
                            AssistantsWayIn(rows: rows) { model.assistantsShown = true }
                                .tourStop("assistants")
                        }
                        SectionLabel(text: String(localized: "Repositories"))
                            .padding(.top, session.stats == nil && session.assistants.rows?.isEmpty ?? true ? 0 : Spacing.group - Spacing.between)
                        ForEach(session.repos) { repo in
                            RepoCard(repo: repo, panes: session.panes.filter { $0.repo == repo.id }, defaultAgent: session.defaultAgent, otherAgents: session.otherAgents,
                                     session: session, open: { model.opened = PaneLink(id: $0) }, tickets: { ticketsOf = repo }, name: { naming = $0 }, new: { agent, group in
                                startNew(in: repo.id, agent: agent, group: group)
                            }, folded: foldedBinding)
                        }
                    }
                    .padding(.horizontal, Spacing.edge)
                    .padding(.top, Spacing.between)
                    .padding(.bottom, Spacing.group)
                }
                .scrollPosition($listAt)
                .onScrollGeometryChange(for: [CGFloat].self) { list in
                    [list.contentOffset.y + list.contentInsets.top,
                     max(0, list.contentSize.height + list.contentInsets.top + list.contentInsets.bottom - list.containerSize.height)]
                } action: { _, now in (listOffset, listEnd) = (now[0], now[1]) }
            }
        }
    }

    /// Nothing of this Mac to show yet: it hasn't answered since it was added or the app opened.
    private var nothingKnown: Bool {
        session.panes.isEmpty && session.repos.isEmpty && session.macName == nil
    }

    private var foldedBinding: Binding<Set<String>> {
        Binding {
            Set(foldedWords.split(separator: "\n").map(String.init))
        } set: {
            foldedWords = $0.sorted().joined(separator: "\n")
        }
    }

    private var macMenu: [Menus.Entry] {
        // A Mac from before assistants never lists them.
        let assistants: [Menus.Entry] = session.assistants.rows == nil ? []
            : [.item(.init(icon: "inbox", title: String(localized: "Assistants")) { model.assistantsShown = true })]
        return [
            .item(.init(icon: "monitor", title: String(localized: "Stats")) { statsShown = true }),
            .item(.init(icon: "calendar-clock", title: String(localized: "Automations")) { model.automationsShown = true }),
        ] + assistants + [
            .item(.init(icon: "smartphone", title: String(localized: "Simulator")) {
                simulatorWanted = true
                session.askSimulators()
            }),
            .item(.init(icon: "square-minus", title: String(localized: "Remove this Mac"), role: .destructive) {
                let name = session.macName ?? session.mac.name
                menus.confirm(String(localized: "Remove \(name)?"), words: String(localized: "\(ThisDevice.capitalized) forgets it. To come back, \(name) has to allow \(ThisDevice.name) again."), action: String(localized: "Remove")) {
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

/// A repo's panes, under its name and its +. The panes sit under their group's line, Ungrouped
/// first and always there (as on the Mac, a pane in no group is in Ungrouped), as the Mac's
/// sidebar lists them; its pull requests fold at the bottom.
private struct RepoCard: View {
    @Environment(\.theme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.shownPaneID) private var shownPaneID
    let repo: Repo
    let panes: [Pane]
    /// The agent New agent starts, and the others a long press offers.
    let defaultAgent: Agent
    let otherAgents: [Agent]
    let session: MacSession
    let open: (String) -> Void
    /// The repo's tickets, when a tracker is connected.
    let tickets: () -> Void
    /// Asks for a group's name: a new one (moving the pane given), or a new name for one.
    let name: (Naming) -> Void
    /// A new pane: its agent (nil is a terminal) and its group (nil is Ungrouped).
    let new: (Agent?, String?) -> Void
    @Binding var folded: Set<String>
    @Environment(Menus.self) private var menus
    /// The group a finger has lifted to put elsewhere, how far it has moved it, and where each
    /// group stands in the card.
    @State private var lifted: String?
    @State private var lift: CGFloat = 0
    @State private var frames: [String: CGRect] = [:]

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text(repo.name)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.ink.color)
                    .padding(.vertical, Spacing.between)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityAddTraits(.isHeader)
                NewButton(label: String(localized: "New in \(repo.name)"), testName: "new", defaultAgent: defaultAgent, otherAgents: otherAgents,
                          tickets: repo.tracker == nil ? nil : tickets) { new($0, nil) }
                    .tourStop("new")
            }
            .padding(.leading, Spacing.edge)
            // The + glyph's own edge in line with the rows' pull requests and counts under it.
            .padding(.trailing, Spacing.edge - (Size.target - IconSize.control) / 2 - 2)
            .frame(minHeight: 48)
            let ungrouped = panes.filter { pane in pane.group == nil || !repo.groups.contains { $0.id == pane.group } }
            section(id: nil, name: String(localized: "Ungrouped"), icon: "inbox", panes: ungrouped)
            ForEach(repo.groups) { group in
                // A group moves with what it holds, lifted above the others while a finger carries it.
                VStack(spacing: 0) {
                    section(id: group.id, name: group.name, icon: "layers", panes: panes.filter { $0.group == group.id })
                }
                .background(lifted == group.id ? theme.palette.surfaceRaised.color : .clear)
                .overlay { if lifted == group.id { Rectangle().strokeBorder(Color.tone(Line.control), lineWidth: 1).allowsHitTesting(false) } }
                .shadow(color: .black.opacity(lifted == group.id ? 0.3 : 0), radius: 12, y: 4)
                .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(cardSpace)) } action: { frames[group.id] = $0 }
                .offset(y: lifted == group.id ? lift : 0)
                .zIndex(lifted == group.id ? 1 : 0)
            }
            if repo.pullRequests {
                Hairline()
                PullRequestsSection(repo: repo, session: session, folded: foldBinding(Self.pullRequestsKey(repo)), open: open, otherAgents: otherAgents)
            }
        }
        .coordinateSpace(.named(cardSpace))
        #if DEBUG
        .onChange(of: frames.count) { _, count in
            guard let distance = Scripted.liftsGroup, lifted == nil, count == repo.groups.count, count > 1, session.movesGroups else { return }
            lifted = repo.groups.last?.id
            lift = -distance
        }
        #endif
        // Where a lifted group would land: a line in the gap.
        .overlay(alignment: .topLeading) {
            if let landing = landingLine {
                Rectangle()
                    .fill(theme.palette.ink.color)
                    .frame(height: 2)
                    .offset(y: landing - 1)
                    .allowsHitTesting(false)
            }
        }
        .panel()
    }

    private var cardSpace: String { "repo-" + repo.id }

    /// Where the lifted group would go, among the others, from 0.
    private var landing: Int? {
        guard let lifted, let frame = frames[lifted] else { return nil }
        let others = repo.groups.map(\.id).filter { $0 != lifted }
        return GroupOrder.landing(centre: frame.midY + lift, others: others.compactMap { frames[$0]?.midY })
    }

    /// The line's height in the card: the top of the group it would go before, or the bottom of the last.
    private var landingLine: CGFloat? {
        guard let lifted, let landing else { return nil }
        let others = repo.groups.map(\.id).filter { $0 != lifted }
        if landing < others.count { return frames[others[landing]]?.minY }
        return others.last.flatMap { frames[$0]?.maxY }
    }

    /// A long press lifts a group, and the finger carries it; let go, it goes where the line is.
    private func carry(_ group: String) -> GroupLine.Carry? {
        guard session.movesGroups, repo.groups.count > 1 else { return nil }
        return GroupLine.Carry(
            lifted: {
                UIImpactFeedbackGenerator(style: .medium).impactOccurred()
                lifted = group
                lift = 0
            },
            moved: { lift = $0 },
            dropped: {
                let from = repo.groups.firstIndex { $0.id == group }
                if let to = landing, to != from { session.moveGroup(group, to: to) }
                withAnimation(SoftMotion.animation(reduced: reduceMotion)) {
                    lifted = nil
                    lift = 0
                }
            })
    }

    /// The digits of the longest count among the card's group lines: each count gets that many digit
    /// slots, so a 12 in one line keeps every state's mark in line with a 1 in another.
    private var countDigits: Int {
        let groups = [panes.filter { pane in pane.group == nil || !repo.groups.contains { $0.id == pane.group } }]
            + repo.groups.map { group in panes.filter { $0.group == group.id } }
        return groups.flatMap(GroupMarks.counts).map { String($0.count).count }.max() ?? 1
    }

    /// Pull requests start folded, so their key marks them open rather than folded.
    static func pullRequestsKey(_ repo: Repo) -> String { repo.id + "\u{1}pull requests open" }

    private func foldBinding(_ key: String) -> Binding<Bool> {
        let isPullRequests = key == Self.pullRequestsKey(repo)
        return Binding {
            isPullRequests ? !(folded.contains(key) || Scripted.unfoldsPullRequests) : folded.contains(key)
        } set: { fold in
            if fold != isPullRequests { folded.insert(key) } else { folded.remove(key) }
        }
    }

    @ViewBuilder private func section(id: String?, name: String, icon: String, panes: [Pane]) -> some View {
        let key = repo.id + "\u{1}" + (id ?? "")
        let isFolded = folded.contains(key)
        Hairline()
        GroupLine(name: name, icon: icon, panes: panes, digits: countDigits, folded: isFolded, defaultAgent: defaultAgent, otherAgents: otherAgents,
                  toggle: { withAnimation(SoftMotion.animation(reduced: reduceMotion)) { foldBinding(key).wrappedValue.toggle() } },
                  hold: id.map { id in { menus.showSheet(groupMenu(id: id, name: name)) } },
                  carry: id.flatMap(carry),
                  new: { new($0, id) })
            .tourStop("groups")
        if !isFolded { rows(panes, in: id) }
    }

    @ViewBuilder private func rows(_ panes: [Pane], in group: String? = nil) -> some View {
        ForEach(panes) { pane in
            Hairline()
            PaneRow(pane: pane, selected: pane.id == shownPaneID, nested: true)
                .tapAndHold(tap: { open(pane.id) }, hold: { menus.showSheet(moveMenu(pane)) })
                // Which pane shows beside the list, on an iPad: a plain fill, square like the row.
                .background { if pane.id == shownPaneID { Rectangle().fill(Fill.selected).padding(.horizontal, 1) } }
                .modifier(PaneStops(pane: pane))
        }
    }

    /// A pane's long press: the groups it can move to, as its menu on the Mac offers.
    private func moveMenu(_ pane: Pane) -> [Menus.Entry] {
        var entries: [Menus.Entry] = [.header(String(localized: "Move \(pane.name) to"))]
        if pane.group != nil {
            entries.append(.item(.init(icon: "inbox", title: String(localized: "Ungrouped")) { session.movePane(pane.id, to: nil) }))
        }
        for other in repo.groups where other.id != pane.group {
            entries.append(.item(.init(icon: "layers", title: other.name) { session.movePane(pane.id, to: other.id) }))
        }
        entries.append(.item(.init(icon: "plus", title: String(localized: "New group…")) { name(Naming(repo: repo.id, pane: pane.id)) }))
        return entries
    }

    /// A group's long press: rename it, or delete it (its panes go to Ungrouped).
    private func groupMenu(id: String, name groupName: String) -> [Menus.Entry] {
        [
            .header(groupName),
            .item(.init(icon: "pencil", title: String(localized: "Rename")) { name(Naming(repo: repo.id, group: id, current: groupName)) }),
            .item(.init(icon: "trash", title: String(localized: "Delete group"), detail: String(localized: "Its panes go to Ungrouped."), role: .destructive) { session.deleteGroup(id) }),
        ]
    }
}

/// What a group's name is being asked for: a new group (with the pane to move into it), or a new
/// name for one.
struct Naming: Identifiable {
    let repo: String
    var group: String?
    var pane: String?
    var current = ""
    var id: String { repo + (group ?? "") + (pane ?? "") }
}

/// The + that starts something: the Mac's agents, a terminal, and an agent on a ticket when a
/// tracker is connected. The default agent starts without asking; a long press offers the others.
private struct NewButton: View {
    @Environment(\.theme) private var theme
    let label: String
    var testName: String?
    let defaultAgent: Agent
    let otherAgents: [Agent]
    var tickets: (() -> Void)?
    let new: (Agent?) -> Void

    var body: some View {
        MenuButton(testName: testName, accessibilityLabel: label) {
            var entries: [Menus.Entry] = [
                .item(.init(icon: defaultAgent.icon, title: String(localized: "New agent"),
                            more: otherAgents.map { agent in Menus.Tile(icon: agent.icon, label: String(localized: "New \(agent.displayName) agent")) { new(agent) } }) { new(defaultAgent) }),
                .item(.init(icon: "square-terminal", title: String(localized: "Terminal")) { new(nil) }),
            ]
            if let tickets {
                entries.append(.item(.init(icon: "tag", title: String(localized: "From an issue"), action: tickets)))
            }
            return entries
        } label: {
            AkybaIcon(name: "plus", size: IconSize.control)
                .foregroundStyle(theme.palette.ink.color)
                .frame(width: Size.target, height: Size.target)
        }
    }
}

/// A group's line: its chevron, icon and name, then its panes' states and how many, and its own +.
/// A tap folds or unfolds it.
private struct GroupLine: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    let name: String
    let icon: String
    let panes: [Pane]
    /// The digit slots each count gets, the same on every line of the card.
    let digits: Int
    let folded: Bool
    let defaultAgent: Agent
    let otherAgents: [Agent]
    let toggle: () -> Void
    /// A long press, for a group that can be renamed or deleted (not Ungrouped).
    var hold: (() -> Void)?
    /// A long press and a move carry the group elsewhere, when the Mac puts groups in another order.
    var carry: Carry?
    let new: (Agent?) -> Void

    struct Carry {
        let lifted: () -> Void
        let moved: (CGFloat) -> Void
        let dropped: () -> Void
    }

    var body: some View {
        HStack(spacing: 0) {
            Group {
                HStack(spacing: Spacing.iconGap) {
                    AkybaIcon(name: folded ? "chevron-right" : "chevron-down", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkFaint.color)
                    AkybaIcon(name: icon, size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                    // At the largest sizes the counts go under the name, which then has the line to
                    // itself: beside them a word like Ungrouped broke in the middle.
                    let named = Text(name)
                        .textStyle(.name)
                        .foregroundStyle(theme.palette.rowName())
                        .lineLimit(typeSize.isAccessibilitySize ? 3 : 1)
                        .framesScreen()
                    if typeSize.isAccessibilitySize {
                        VStack(alignment: .leading, spacing: Spacing.chip) {
                            named
                            GroupMarks(panes: panes, digits: digits).framesScreen()
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.vertical, Spacing.between)
                    } else {
                        named.frame(maxWidth: .infinity, alignment: .leading)
                        GroupMarks(panes: panes, digits: digits)
                            .framesScreen()
                    }
                }
                .padding(.leading, Spacing.edge)
                .frame(minHeight: Size.row)
            }
            .modifier(GroupPress(toggle: toggle, hold: hold, carry: carry))
            .accessibilityLabel(Text(folded ? String(localized: "\(name), \(panes.count) panes, folded") : String(localized: "\(name), \(panes.count) panes")))
            NewButton(label: String(localized: "New in \(name)"), defaultAgent: defaultAgent, otherAgents: otherAgents, new: new)
                .padding(.trailing, Spacing.edge - (Size.target - IconSize.control) / 2 - 2)
        }
    }
}

/// A group's panes at a glance, as the Mac's group rows show them: a mark and how many for each
/// state the group has, idle ones included, in the order they want you.
private struct GroupMarks: View {
    @Environment(\.theme) private var theme
    let panes: [Pane]
    /// How many digit slots each count gets (the card's longest count's digits).
    let digits: Int
    /// The secondary style's size as Dynamic Type sets it, to measure its digits at.
    @ScaledMetric(relativeTo: .subheadline) private var size: CGFloat = TextStyle.secondary.size

    private static let order: [AgentState] = [.error, .needsYou, .yourTurn, .working, .idle]

    /// A shell counts with the idle panes: both just wait.
    private static func bucket(_ state: AgentState) -> AgentState {
        state == .shell ? .idle : state
    }

    /// The widest digit in the theme's face at the secondary size.
    private var digitWidth: CGFloat {
        let font = UIFont(name: theme.fontName, size: size) ?? .systemFont(ofSize: size)
        return (0...9).map { (String($0) as NSString).size(withAttributes: [.font: font]).width }.max() ?? 0
    }

    /// Each state the panes are in, with how many, in the order they want you.
    static func counts(_ panes: [Pane]) -> [(state: AgentState, count: Int)] {
        order.map { state in (state, panes.filter { bucket($0.state) == state }.count) }.filter { $0.count > 0 }
    }

    var body: some View {
        HStack(spacing: Spacing.between) {
            ForEach(Self.counts(panes), id: \.state) { state, count in
                HStack(spacing: Spacing.chip) {
                    Mark(state: state)
                    // A widest digit's width per slot, whatever widths the face gives its digits, so
                    // a 1 and a 12 leave the marks after them in line, line to line.
                    Text(verbatim: String(count))
                        .frame(width: digitWidth * CGFloat(digits), alignment: .leading)
                }
            }
        }
        .textStyle(.secondary)
        .foregroundStyle(theme.palette.inkMuted.color)
    }
}

/// A pane in a list: its state's mark, its name, what it waits for (or its agent), and its pull
/// request and comments.
struct PaneRow: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    let pane: Pane
    /// The one showing, beside the list or in the switcher.
    var selected = false
    /// In an open group: a small step in from the group's own row.
    var nested = false

    var body: some View {
        let waiting = pane.waiting.map(\.text).flatMap { $0.isEmpty ? nil : $0 }
        // The mark and the work centred on the whole row, as the chevron on a Mac's card.
        HStack(spacing: Spacing.iconGap) {
            // As wide as a group's chevron, so the marks sit centred under it.
            Mark(state: pane.state)
                .frame(width: IconSize.inline)
            VStack(alignment: .leading, spacing: 1) {
                Text(pane.name)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.rowName())
                    .lineLimit(typeSize.isAccessibilitySize ? 3 : 1)
                // What it waits for; the agent itself isn't named: its pane shows which it is.
                if let line = waiting ?? (pane.agent == nil ? String(localized: "Terminal") : nil) {
                    Text(line)
                        .textStyle(.secondary)
                        // The colour is on the mark; the words are a second line's grey.
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .lineLimit(typeSize.isAccessibilitySize ? 3 : 1)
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
            .framesScreen()
        }
        .padding(.leading, nested ? Spacing.nested : 0)
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, 12)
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

extension View {
    /// A tap does one thing, a long press opens Akyba's own menu (not the system's), as a row
    /// does on the Mac with its right click. VoiceOver gets the menu as a named action.
    func tapAndHold(tap: @escaping () -> Void, hold: (() -> Void)?) -> some View {
        contentShape(Rectangle())
            .onTapGesture(perform: tap)
            .onLongPressGesture(minimumDuration: 0.45) { hold?() }
            .accessibilityAddTraits(.isButton)
            .accessibilityAction(named: Text("More")) { hold?() }
    }
}

/// Marks panes for the tour: the first agent at work for its first stop (its square says the most
/// there), the first one that needs you for the second.
private struct PaneStops: ViewModifier {
    let pane: Pane
    func body(content: Content) -> some View {
        if pane.state == .needsYou {
            content.tourStop("needs")
        } else if pane.agent != nil {
            content.tourStop("pane")
        } else {
            content
        }
    }
}

/// The pane showing beside the list on an iPad, so its row can show it's the one open.
private struct ShownPaneKey: EnvironmentKey {
    static let defaultValue: String? = nil
}

extension EnvironmentValues {
    var shownPaneID: String? {
        get { self[ShownPaneKey.self] }
        set { self[ShownPaneKey.self] = newValue }
    }
}

/// Every reading of the Mac, on an iPad: a square card just under the stats row it opened from, as a
/// popover would stand, in the app's own look. A tap anywhere else closes it.
private struct StatsCard: View {
    @Environment(\.theme) private var theme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Binding var shown: Bool
    let row: CGRect
    let session: MacSession

    var body: some View {
        GeometryReader { room in
            let here = room.frame(in: .global)
            ZStack(alignment: .topLeading) {
                if shown {
                    Color.black.opacity(0.001)
                        .ignoresSafeArea()
                        .onTapGesture { shown = false }
                        .accessibilityLabel(Text("Close"))
                        .accessibilityAddTraits(.isButton)
                    MacStatsSheet(session: session)
                        .frame(width: max(row.width, 420))
                        .fixedSize(horizontal: false, vertical: true)
                        .background(theme.palette.surfaceRaised.color)
                        .overlay { Rectangle().strokeBorder(Color.tone(Line.control), lineWidth: 1).allowsHitTesting(false) }
                        .shadow(color: .black.opacity(0.25), radius: 16, y: 6)
                        .offset(x: row.minX - here.minX, y: row.maxY - here.minY + Spacing.chip)
                        .transition(.opacity.combined(with: .offset(y: reduceMotion ? 0 : -6)))
                        .accessibilityAddTraits(.isModal)
                        .accessibilityAction(.escape) { shown = false }
                }
            }
            .animation(SoftMotion.animation(reduced: reduceMotion), value: shown)
        }
        .ignoresSafeArea(.keyboard)
    }
}

/// Where a group lifted out of its repo's list lands: before the first of the others whose middle is
/// below the finger's, else last.
nonisolated enum GroupOrder {
    static func landing(centre: CGFloat, others middles: [CGFloat]) -> Int {
        middles.firstIndex { $0 > centre } ?? middles.count
    }
}

/// A long press that, once it holds, follows the finger: a move carries the group, no move is the
/// press's own menu.
private struct CarryGesture: ViewModifier {
    let carry: GroupLine.Carry
    let hold: (() -> Void)?
    @State private var holding = false
    @State private var moved = false

    func body(content: Content) -> some View {
        content.gesture(
            LongPressGesture(minimumDuration: 0.45)
                .sequenced(before: DragGesture(minimumDistance: 0, coordinateSpace: .global))
                .onChanged { value in
                    guard case .second(true, let drag) = value else { return }
                    if !holding {
                        holding = true
                        moved = false
                        carry.lifted()
                    }
                    let distance = drag?.translation.height ?? 0
                    if abs(distance) > 4 { moved = true }
                    carry.moved(distance)
                }
                .onEnded { _ in
                    let wasMoved = moved
                    holding = false
                    moved = false
                    carry.dropped()
                    if !wasMoved { hold?() }
                }
        )
    }
}

/// A group line's tap folds it; its long press is its menu, or with `carry` lifts it to move.
private struct GroupPress: ViewModifier {
    let toggle: () -> Void
    let hold: (() -> Void)?
    let carry: GroupLine.Carry?

    func body(content: Content) -> some View {
        if let carry {
            content
                .contentShape(Rectangle())
                .onTapGesture(perform: toggle)
                .modifier(CarryGesture(carry: carry, hold: hold))
                .accessibilityAddTraits(.isButton)
                .accessibilityAction(named: Text("More")) { hold?() }
        } else {
            content.tapAndHold(tap: toggle, hold: hold)
        }
    }
}
