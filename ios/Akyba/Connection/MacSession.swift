import CryptoKit
import Foundation
import Observation
import UIKit

/// The live connection to one Mac: whether it's connected and allowed, its repos and panes, and the
/// panes this phone has open. Reconnects on its own after a drop, waiting longer each time.
@MainActor @Observable
final class MacSession {
    enum Status: Equatable {
        case connecting
        /// Asked the Mac to allow this phone; the person at the Mac decides.
        case waitingForAllow
        /// The person at the Mac said no.
        case refused
        case connected
        /// Lost, and trying again.
        case offline(reason: String)
    }

    /// The size the Mac draws an open pane at, and whether it's this phone's.
    struct PaneSize: Equatable {
        let cols: Int
        let rows: Int
        let yours: Bool
    }


    private enum Constants {
        /// How long a connection has to answer when the app comes back: an answer over the tailnet
        /// takes a fraction of this, and a connection that's gone usually fails at once.
        static let returnAnswer = Duration.milliseconds(1500)
        /// How many panes' pages are asked for ahead at once.
        static let aheadAtOnce = 3
        /// How long a Mac that confirms messages has to say anything of one before it counts as not
        /// reached: it answers within a second when the message got there.
        static let deliveryAnswer = Duration.seconds(10)
    }

    let mac: SavedMac
    private(set) var status: Status = .connecting
    /// Whether it's offline because the Mac itself didn't answer, rather than for something to set
    /// right here (a sign-in, an address), which the reason already says.
    private(set) var unanswered = false
    /// The Mac's own name, once it said.
    private(set) var macName: String?
    private(set) var repos: [Repo] = []
    private(set) var panes: [Pane] = []
    /// Whether the Mac has sent its panes since this session connected, so a pane missing from them
    /// is gone rather than not heard of yet.
    private(set) var listed = false
    /// Whether this Mac puts groups in another order (`move_group`).
    private(set) var movesGroups = false
    /// Whether the Mac says what came of a message (`delivery`); an older one only takes it.
    private(set) var confirmsDelivery = false
    /// The last message sent to each pane and what came of it, while there's something to show.
    private(set) var deliveries: [String: Delivery] = [:]

    /// A message on its way to a pane's agent: sent, then what the Mac says of it, or not reached
    /// when the Mac says nothing in time.
    struct Delivery: Equatable {
        enum State: Equatable {
            case sending
            case answered(DeliveryState)
            case unreached
        }

        let id: String
        let text: String
        var state: State
    }
    private(set) var sizes: [String: PaneSize] = [:]
    /// Each pane's changed files, as last asked for.
    private(set) var changes: [String: Changes] = [:]
    /// The diffs of the files opened, by pane, scope and path.
    private(set) var diffs: [String: FileDiff] = [:]
    /// Each pane's review, as last read.
    private(set) var reviews: [String: Review] = [:]
    /// One commit of a pane's branch read as a review, by `commitKey`.
    private(set) var commitReviews: [String: Review] = [:]
    /// Each pane's conversation so far, its pages joined, oldest first.
    private(set) var conversations: [String: Conversation] = [:]
    /// Runs of steps opened or closed by hand, by `<pane>/<first step's id>`: kept while the session
    /// lives, as the Mac keeps them while a pane does.
    var chosenSteps: [String: Bool] = [:]
    /// Each repo's tickets, by repo id, as last read.
    private(set) var tickets: [String: TicketList] = [:]
    /// An agent's recent touches on simulators, newest last, for the fading rings.
    private(set) var touches: [TimedTouch] = []
    /// Each agent's accounts on the Mac, when it has several: what a new agent can start on.
    private(set) var accounts: [Agent: [PaneAccount]] = [:]
    /// Which machine the Mac is, when it said.
    private(set) var machine: Machine?
    /// The Mac's stats while something on screen shows them; nil when it hasn't sent any.
    private(set) var stats: MachineStats?
    /// How many views show the stats; they're asked for while there's at least one.
    private var statsWatchers = 0
    /// The Mac's automations, as last read; nil before the first answer.
    private(set) var automations: [Automation]?
    /// The Mac's assistants, and what's asked of them.
    let assistants = AssistantsClient()
    /// Each repo's open pull requests, by repo id, as last read.
    private(set) var pullRequests: [String: PullRequestList] = [:]
    /// The agents installed on the Mac, in its order.
    private(set) var agents: [Agent] = Agent.allCases
    /// The agent the Mac starts when nobody says which (Settings → Default agent).
    private(set) var defaultAgent: Agent = .claude
    /// The other ready agents, offered on a long press.
    var otherAgents: [Agent] { agents.filter { $0 != defaultAgent } }
    /// Subagents' conversations, by the subagent's id.
    private(set) var subagentPages: [String: Conversation] = [:]
    /// The file last opened, waiting to be shown.
    var openedFile: PaneFile?
    /// Each pane's agent's slash commands.
    private(set) var commands: [String: SlashCommands] = [:]
    /// Pictures from the conversation, by id, as they arrive.
    private(set) var images: [String: Data] = [:]
    /// A big file coming in parts, and how far along.
    private(set) var receiving: Sending?
    /// A big file that has all come, to show.
    var openedURL: URL?
    @ObservationIgnored private var downloads: [String: URL] = [:]

    struct Sending: Equatable {
        let id: String
        let name: String
        var progress: Double
    }

    /// The simulators running on the Mac, as last asked for; nil until it answers.
    var simulators: [Simulator]?
    /// Whether the Mac can pass touches to them.
    private(set) var simulatorsControl = false
    /// The last thing the Mac couldn't do, in its words, until it's read.
    var notice: String?
    /// The pane opened last at this phone's request, to go to.
    var openedPane: String?

    /// Pictures asked for and not yet come.
    @ObservationIgnored private var askedImages: Set<String> = []
    /// Files waiting to go with each pane's next message.
    let attachments = Attachments()
    /// Panes whose conversation this phone follows, to follow again after a reconnect.
    @ObservationIgnored private var following: Set<String> = []
    /// Panes whose next conversation page is an earlier one, to put before the rest.
    @ObservationIgnored private var askedEarlier: Set<String> = []
    /// The Mac's one-time code, sent when asking to be allowed: with it the Mac doesn't ask.
    @ObservationIgnored var pairingCode: String?
    @ObservationIgnored private let tokens: TokenStoring
    /// Each pane's newest page as last seen, kept between launches.
    @ObservationIgnored private let cache: ConversationCache
    /// Panes whose newest page is to be asked for ahead of opening, in turn, and those asked.
    @ObservationIgnored private var ahead: [String] = []
    @ObservationIgnored private var askedAhead: Set<String> = []
    /// Whether this connection has listed what to ask for ahead, and has asked.
    @ObservationIgnored private var lookedAhead = false
    @ObservationIgnored private var aheadReady = false
    /// The panes read ahead or followed on this connection, so a pane that comes later is too.
    @ObservationIgnored private var aheadSeen: Set<String> = []
    /// Whether the Mac takes `chats`: then every pane's conversation is followed, not only read once.
    @ObservationIgnored private var followsChats = false
    /// Panes whose conversation grew since it was last kept on the phone.
    @ObservationIgnored private var unsaved: Set<String> = []
    /// What the cache held for this Mac when the session started, by pane, until the Mac lists its
    /// panes and the ones still there show it (`adoptKept`).
    @ObservationIgnored private var cached: [String: ConversationCache.Entry] = [:]
    @ObservationIgnored private let activity = ActivityController()
    /// Registers this phone for pushes; told when the Mac welcomes it.
    @ObservationIgnored weak var pushes: PushRegistrar?
    /// Told the Mac's own name when it says it.
    @ObservationIgnored var named: ((String) -> Void)?
    @ObservationIgnored private var socket: (any MacLink)?
    /// How many times the Mac has said something on this connection, to tell it still answers.
    @ObservationIgnored private var heard = 0
    /// When the app last came back to the screen.
    @ObservationIgnored private var returnedAt: ContinuousClock.Instant?
    /// What's on its way to the Mac, in order (`outbox(to:)`).
    @ObservationIgnored private var outbox: AsyncStream<Outgoing>.Continuation?
    /// What to connect through instead of the network, for tests.
    @ObservationIgnored private let link: (any MacLink)?
    @ObservationIgnored private var loop: Task<Void, Never>?
    /// Who draws each open pane's bytes.
    @ObservationIgnored private var outputs: [String: (Data) -> Void] = [:]
    /// The panes open and the size asked for, to open again after a reconnect.
    @ObservationIgnored private var open: [String: (cols: Int, rows: Int)] = [:]

    init(mac: SavedMac, tokens: TokenStoring, link: (any MacLink)? = nil, cache: ConversationCache = ConversationCache()) {
        self.mac = mac
        self.link = link
        self.tokens = tokens
        self.cache = cache
        pairingCode = mac.code
        attachments.send = { [weak self] message in self?.send(message) }
        // Bytes go only to a Mac that has welcomed this phone.
        attachments.link = { [weak self] in self?.status == .connected ? self?.socket : nil }
        assistants.send = { [weak self] request in self?.send(.assistant(request)) }
    }

    // MARK: Connecting

    func start() {
        guard loop == nil else { return }
        loop = Task { [weak self] in await self?.run() }
        Task { [weak self, cache, id = mac.id] in
            let entries = await cache.entries(of: id)
            guard let self else { return }
            // What a screen already shows is newer.
            self.cached = entries.filter { self.conversations[$0.key] == nil }
            self.adoptKept()
        }
    }

    /// The Mac is being forgotten: so is what it said.
    func forget() {
        stop()
        cached = [:]
        Task { [cache, id = mac.id] in await cache.remove(id) }
    }

    func stop() {
        loop?.cancel()
        loop = nil
        outbox?.finish()
        outbox = nil
        let socket = socket
        self.socket = nil
        Task { await socket?.close() }
    }

    /// Tries again at once, for a connection that's lost or waiting to retry: after the phone
    /// changed networks, or came back to the screen, there's no point waiting out the back-off.
    func retryNow() {
        guard loop != nil, status != .connected, status != .refused, status != .waitingForAllow else { return }
        stop()
        start()
    }

    /// Back on the screen. A connection that still says it's up may be one iOS took away while the
    /// app was in the background, and a dead one goes unnoticed for seconds: so it's asked, briefly,
    /// and opened again at once when it doesn't answer. One that's down is tried again at once.
    func returned() {
        returnedAt = .now
        guard loop != nil, status == .connected, let socket else { return retryNow() }
        // Any Mac answers `list`; a ping only tells when the connection is gone, but quicker. What
        // comes in may have waited since before the app left, so only a ping that fails is trusted
        // at once; an answer counts at the end.
        let before = heard
        let check = ReturnCheck()
        send(.list)
        Task { if await socket.pingFails() { check.failed = true } }
        Task { [weak self] in
            let deadline = ContinuousClock.now.advanced(by: Constants.returnAnswer)
            var answered = false
            while ContinuousClock.now < deadline, !check.failed {
                // Only for the connection it asked: another may have taken its place meanwhile.
                guard let self, self.socket === socket, self.status == .connected else { return }
                if !answered, self.heard != before {
                    answered = true
                    Timing.current()
                }
                try? await Task.sleep(for: .milliseconds(10))
            }
            guard let self, self.socket === socket, self.status == .connected, check.failed || !answered else { return }
            self.stop()
            self.start()
        }
    }

    /// Whether the ping sent on coming back found the connection gone.
    @MainActor private final class ReturnCheck {
        var failed = false
    }

    /// Asks again after the Mac said no.
    func askAgain() {
        stop()
        status = .connecting
        listed = false
        start()
    }

    /// Connects, and after every drop or failed try connects again, waiting a little longer each
    /// time (`Backoff`), for as long as the session runs: a Mac that slept or a node that failed
    /// comes back without the app being opened again.
    private func run() async {
        var backoff = Backoff()
        while !Task.isCancelled {
            let socket: any MacLink
            if let link {
                socket = link
            } else if mac.isDemo {
                socket = DemoMac()
            } else {
                guard let url = mac.socketURL else {
                    unanswered = false
                    status = .offline(reason: String(localized: "That address isn't one Akyba can reach."))
                    return
                }
                if let host = url.host(), Tailnet.isTailnet(host) {
                    // Only Akyba's own Tailscale reaches a tailnet name. A node that isn't up yet
                    // (signing in, or failed while the phone slept) is tried again with the Mac.
                    guard let session = await Tailnet.shared.urlSession() else {
                        unanswered = false
                        if case .needsLogin = Tailnet.shared.state {
                            status = .offline(reason: String(localized: "Sign in to Tailscale to reach this Mac."))
                        } else {
                            status = .offline(reason: String(localized: "Tailscale isn't running yet."))
                        }
                        try? await Task.sleep(for: backoff.next())
                        continue
                    }
                    socket = Socket(url: url, session: session)
                } else {
                    socket = Socket(url: url)
                }
            }
            status = .connecting
            listed = false
            self.socket = socket
            outbox?.finish()
            outbox = MacSession.outbox(to: socket)
            await socket.open()
            var welcomed = false
            for await event in socket.events {
                switch event {
                case .opened:
                    await greet(socket)
                case .message(let message):
                    heard += 1
                    if case .welcome = message { welcomed = true }
                    handle(message)
                    if status == .refused { return }
                case .bytes(let pane, let bytes):
                    heard += 1
                    outputs[pane]?(bytes)
                case .closed(let reason):
                    unanswered = true
                    status = .offline(reason: reason)
                    attachments.connectionLost()
                    assistants.forgetAsked()
                }
            }
            if Task.isCancelled { return }
            if welcomed { backoff.reset() }
            // Dropped just as the app came back: it was iOS's doing, not the Mac's, so no wait.
            if let returnedAt, returnedAt.duration(to: .now) < Constants.returnAnswer {
                self.returnedAt = nil
                continue
            }
            try? await Task.sleep(for: backoff.next())
        }
    }

    private func greet(_ socket: any MacLink) async {
        if let token = tokens.token(for: mac.id) {
            await socket.send(.hello(token: token))
        } else {
            status = .waitingForAllow
            await socket.send(.pair(name: UIDevice.current.name, code: pairingCode))
        }
    }

    private func handle(_ message: MacMessage) {
        switch message {
        case .welcome(let name, let machine, let movesGroups, let answersPings, let followsChats, let confirmsDelivery):
            macName = name
            self.movesGroups = movesGroups
            self.confirmsDelivery = confirmsDelivery
            self.followsChats = followsChats
            if answersPings, let socket { Task { await socket.answersPings() } }
            named?(name)
            self.machine = machine
            status = .connected
            Timing.connected()
            lookedAhead = false
            aheadReady = false
            aheadSeen = []
            ahead = []
            askedAhead = []
            if statsWatchers > 0 { send(.stats(watch: true)) }
            pushes?.connected(self)
            activity.pushes = pushes
            // Open again what was open before the connection dropped.
            for (pane, size) in open {
                send(.attach(pane: pane, cols: size.cols, rows: size.rows))
            }
            for pane in following { send(.chat(pane: pane, follow: true)) }
            attachments.connected()
            assistants.connected()
        case .paired(let token):
            tokens.save(token, for: mac.id)
        case .refused:
            status = .refused
            stop()
            forgetConversations()
        case .unpaired:
            tokens.delete(for: mac.id)
            forgetConversations()
            status = .waitingForAllow
            if let socket { Task { await greet(socket) } }
        case .panes(let repos, let panes, let agents, let defaultAgent, let accounts):
            self.repos = repos
            self.accounts = accounts
            // An older Mac doesn't say: both are offered, Claude Code first.
            self.agents = agents ?? Agent.allCases
            self.defaultAgent = defaultAgent ?? self.agents.first ?? .claude
            self.panes = panes
            listed = true
            let kept = Set(panes.filter { $0.agent != nil }.map(\.id))
            cached = cached.filter { kept.contains($0.key) }
            Task { [cache, id = mac.id] in await cache.keep(only: kept, of: id) }
            adoptKept()
            if !lookedAhead {
                lookedAhead = true
                Task { [weak self, cache, id = mac.id] in
                    let recent = await cache.recent(of: id)
                    guard let self else { return }
                    self.aheadReady = true
                    self.readAhead(MacSession.readAhead(self.panes, recent: recent))
                }
            } else if aheadReady {
                // Panes that came since, as they come.
                readAhead(MacSession.readAhead(panes, recent: []))
            }
            #if DEBUG
            if let forced = Scripted.defaultAgent { self.defaultAgent = forced }
            self.panes = MacSession.dressedForTesting(panes)
            #endif
            activity.update(mac: macName ?? mac.name, panes: panes)
        case .attached(let pane, let cols, let rows, let yours), .resized(let pane, let cols, let rows, let yours):
            sizes[pane] = PaneSize(cols: cols, rows: rows, yours: yours)
        case .closed(let pane):
            open[pane] = nil
            sizes[pane] = nil
        case .opened(let pane):
            openedPane = pane
        case .tickets(let list):
            tickets[list.repo] = list
        case .pullRequests(let list):
            pullRequests[list.repo] = list
        case .automations(let list):
            automations = list
        case .assistant(let update):
            assistants.take(update)
        case .stats(let stats):
            self.stats = stats
        case .simTouch(let touch):
            touches.append(TimedTouch(touch: touch, at: .now))
            touches.removeAll { $0.at.timeIntervalSinceNow < -2 }
        case .failed(let message):
            notice = message
            assistants.forgetAsked()
        case .delivery(let id, let pane, let state):
            if deliveries[pane]?.id == id { deliveries[pane]?.state = .answered(state) }
        case .changes(let changes):
            self.changes[changes.pane] = changes
        case .diff(let diff):
            diffs[MacSession.diffKey(diff.pane, path: diff.path, scope: diff.scope, commit: diff.commit)] = diff
        case .review(let review):
            if let commit = review.commit {
                commitReviews[MacSession.commitKey(review.pane, commit: commit)] = review
            } else {
                reviews[review.pane] = review
            }
        case .conversation(let page):
            if let id = page.agentID {
                let earlier = askedEarlier.remove(page.pane + "\u{0}" + id) != nil
                subagentPages[id] = earlier ? MacSession.joined(subagentPages[id], before: page) : page
                return
            }
            let earlier = askedEarlier.remove(page.pane) != nil
            if !earlier {
                // The newest page: kept, and shown, unless it was asked for ahead and the pane's
                // own stream has shown it since (the demo Mac answers a follow with this too).
                let ahead = askedAhead.remove(page.pane) != nil
                if ahead { askAhead() }
                keep(page)
                guard !(ahead && following.contains(page.pane)) else { return }
                conversations[page.pane] = MacSession.merged(conversations[page.pane], with: page, keepingLive: true)
                if following.contains(page.pane) { Timing.turnsShown(fresh: true) }
                return
            }
            var joined = MacSession.joined(conversations[page.pane], before: page)
            if let known = conversations[page.pane] {
                joined.agents = known.agents
                joined.model = known.model
                joined.context = known.context
            }
            conversations[page.pane] = joined
        case .chat(let page):
            // A followed pane's page, or one the Mac sends for a pane that isn't open (`chats`).
            conversations[page.pane] = MacSession.merged(conversations[page.pane], with: page)
            keep(page)
            if following.contains(page.pane) { Timing.turnsShown(fresh: true) }
        case .chatUpdate(let pane, let turns, let agents, let model, let context):
            if var known = conversations[pane] {
                if !turns.isEmpty {
                    known = known.upserting(turns)
                    unsaved.insert(pane)
                }
                if let agents { known.agents = agents }
                if let model { known.model = model }
                if let context { known.context = context }
                conversations[pane] = known
            }
        case .file(let file):
            received(file)
        case .commands(let list):
            commands[list.pane] = list
        case .image(let image):
            if let data = image.data { images[image.id] = data }
        case .uploadReady(let upload):
            attachments.macReady(upload)
        case .uploaded(let upload, _, _):
            attachments.arrived(upload)
        case .uploadFailed(let upload, let message):
            attachments.failed(upload, message: message)
        case .simulators(let list, let control):
            simulators = list
            simulatorsControl = control
        case .unknown:
            break
        }
    }

    /// An earlier page put before what's there, without the turns already here.
    nonisolated static func joined(_ known: Conversation?, before page: Conversation) -> Conversation {
        guard let known else { return page }
        let have = Set(known.turns.map(\.id))
        var joined = Conversation(
            pane: page.pane,
            agent: page.agent ?? known.agent,
            turns: page.turns.filter { !have.contains($0.id) } + known.turns,
            earlier: page.earlier,
            truncatedTurns: page.truncatedTurns + known.truncatedTurns
        )
        joined.agents = known.agents
        joined.agentID = page.agentID ?? known.agentID
        joined.model = known.model
        joined.context = known.context
        joined.session = known.session ?? page.session
        return joined
    }

    /// The newest page after what was shown: when they share turns, the earlier pages already here
    /// stay before it, so nothing shown moves. With `keepingLive` (a page without its live parts)
    /// the subagents, model and context known stay. A page from another of the pane's sessions
    /// (after `/clear`) takes the place of what's here: its ids may be the old ones' too.
    nonisolated static func merged(_ known: Conversation?, with page: Conversation, keepingLive: Bool = false) -> Conversation {
        guard let known else { return page }
        if let session = page.session, let had = known.session, session != had { return page }
        var merged = page
        if let first = page.turns.first, let overlap = known.turns.firstIndex(where: { $0.id == first.id }), overlap > 0 {
            let before = Array(known.turns[..<overlap])
            let ids = Set(before.map(\.id))
            merged = Conversation(pane: page.pane, agent: page.agent ?? known.agent, turns: before + page.turns, earlier: known.earlier,
                                  truncatedTurns: known.truncatedTurns.filter(ids.contains) + page.truncatedTurns)
            merged.agents = page.agents
            merged.agentID = page.agentID
            merged.model = page.model
            merged.context = page.context
            merged.session = page.session ?? known.session
        }
        if keepingLive {
            if merged.agents.isEmpty { merged.agents = known.agents }
            merged.model = merged.model ?? known.model
            merged.context = merged.context ?? known.context
        }
        return merged
    }

    /// Every agent pane, in the order its newest page is worth having before it's opened: those that
    /// need you, then those at work or just done (the most recent), then the ones read here last,
    /// then the rest as the Mac lists them.
    nonisolated static func readAhead(_ panes: [Pane], recent: [String]) -> [String] {
        let agents = panes.filter { $0.agent != nil }
        let known = Set(agents.map(\.id))
        var order = agents.filter { $0.state == .needsYou || $0.state == .error }.map(\.id)
        order += agents.filter { $0.state == .working || $0.state == .yourTurn }.map(\.id)
        order += recent.filter(known.contains)
        order += agents.map(\.id)
        var seen: Set<String> = []
        return order.filter { seen.insert($0).inserted }
    }

    /// Has the conversations of these panes on the phone before they're opened, in this order: a Mac
    /// that takes `chats` follows them all, sending each what the phone lacks and then what's new;
    /// an older one is asked for each pane's newest page.
    private func readAhead(_ order: [String]) {
        let fresh = order.filter { aheadSeen.insert($0).inserted }
        guard !fresh.isEmpty else { return }
        guard followsChats else {
            ahead += fresh
            return askAhead()
        }
        send(.chats(follow: true, panes: fresh.map { pane in
            let known = conversations[pane]
            return ChatsPane(pane: pane, since: known.flatMap(MacSession.since), session: known?.session)
        }))
    }

    /// The turn the phone has a conversation up to, for the Mac to send only what comes after it:
    /// the newest, or the one before the oldest tool call still running, whose result is yet to
    /// come. Nil, for the newest page instead, when there's nothing to go on.
    nonisolated static func since(_ conversation: Conversation) -> String? {
        let turns = conversation.turns
        guard let running = turns.firstIndex(where: { $0.status == .running }) else { return turns.last?.id }
        return running > 0 ? turns[running - 1].id : nil
    }

    /// Asks for the next pages ahead, a few at a time (`Constants.aheadAtOnce`), so the Mac reads
    /// only a few transcripts at once and a pane opened meanwhile isn't kept waiting behind them; a
    /// pane that's open has its own.
    private func askAhead() {
        guard status == .connected else { return }
        while askedAhead.count < Constants.aheadAtOnce, let pane = ahead.first {
            ahead.removeFirst()
            guard !following.contains(pane) else { continue }
            askedAhead.insert(pane)
            send(.conversation(pane: pane, before: nil))
        }
    }

    /// Keeps a pane's newest page on this phone, for the next time it opens.
    private func keep(_ page: Conversation) {
        guard let repo = pane(page.pane)?.repo else { return }
        Task { [cache, id = mac.id] in await cache.save(page, repo: repo, mac: id) }
    }

    /// This Mac doesn't know this phone anymore: what it said isn't kept.
    private func forgetConversations() {
        cached = [:]
        Task { [cache, id = mac.id] in await cache.remove(id) }
    }

    // MARK: Chat, files and commands

    /// Shows each pane's conversation as it was kept, once the Mac has listed its panes and the pane
    /// is still the one it was kept for: ready before its screen's first frame, so a pane that has
    /// something never opens onto "Reading the conversation…". The Mac's page takes its place when
    /// it comes, without moving what's shown.
    private func adoptKept() {
        guard listed else { return }
        for (id, entry) in cached where conversations[id] == nil {
            guard let known = pane(id), known.repo == entry.repo, known.agent == entry.agent else { continue }
            conversations[id] = entry.page
        }
        cached = [:]
    }

    /// Follows a pane's conversation: its newest turns now, then each new one as it comes.
    func follow(_ pane: String) {
        #if DEBUG
        if Scripted.chat {
            conversations[pane] = DemoWork.of(pane).conversation(in: pane, asking: false)
            return
        }
        #endif
        // Already asked for when the pane was tapped.
        guard following.insert(pane).inserted else { return }
        send(.chat(pane: pane, follow: true))
    }

    func unfollow(_ pane: String) {
        following.remove(pane)
        // As it is now, with what came since its page.
        if let shown = conversations[pane] { keep(shown) }
        unsaved.remove(pane)
        send(.chat(pane: pane, follow: false))
    }

    func openFile(_ path: String, in pane: String) { send(.file(pane: pane, path: path)) }

    /// A file too big for one message comes in parts of 4 MB, written to a file as they come.
    private func received(_ file: PaneFile) {
        let key = file.pane + "\u{0}" + file.path
        if file.error == "too_big", file.offset == nil {
            let url = FileManager.default.temporaryDirectory.appending(path: "opened", directoryHint: .isDirectory)
            try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
            let target = url.appending(path: (file.path as NSString).lastPathComponent)
            FileManager.default.createFile(atPath: target.path, contents: nil)
            downloads[key] = target
            receiving = Sending(id: key, name: (file.path as NSString).lastPathComponent, progress: 0)
            send(.file(pane: file.pane, path: file.path, offset: 0, length: 4 << 20))
            return
        }
        guard let offset = file.offset, let target = downloads[key] else {
            openedFile = file
            return
        }
        guard let data = file.data, file.error == nil, let handle = try? FileHandle(forWritingTo: target) else {
            downloads[key] = nil
            receiving = nil
            notice = String(localized: "Akyba couldn't open \((file.path as NSString).lastPathComponent).")
            return
        }
        handle.seekToEndOfFile()
        handle.write(data)
        try? handle.close()
        let next = offset + data.count
        let size = file.size ?? next
        receiving?.progress = Double(next) / Double(max(size, 1))
        if next < size, !data.isEmpty {
            send(.file(pane: file.pane, path: file.path, offset: next, length: 4 << 20))
        } else {
            downloads[key] = nil
            receiving = nil
            openedURL = target
        }
    }

    func askCommands(_ pane: String) {
        #if DEBUG
        if Scripted.chat {
            commands[pane] = ScriptedMac.commands(in: pane)
            return
        }
        #endif
        send(.commands(pane: pane))
    }

    // MARK: Pictures

    func askImage(_ id: String, in pane: String) {
        guard images[id] == nil, !askedImages.contains(id) else { return }
        askedImages.insert(id)
        send(.image(pane: pane, id: id))
    }

    // MARK: Simulators

    func askSimulators() {
        simulators = nil
        send(.simulators)
    }

    /// Shows a simulator's screen: each frame, a JPEG, goes to `frame` until `unwatch`.
    func watch(_ simulator: Simulator, width: Int, frame: @escaping (Data) -> Void) {
        outputs["sim:" + simulator.udid] = frame
        send(.sim(udid: simulator.udid, watch: true, width: width))
    }

    func unwatch(_ simulator: Simulator) {
        outputs["sim:" + simulator.udid] = nil
        send(.sim(udid: simulator.udid, watch: false, width: 0))
    }

    func input(_ input: SimInput) {
        send(.simInput(input))
    }

    // MARK: Changes and conversation

    func askChanges(_ pane: String, scope: ChangeScope = .uncommitted) {
        send(.changes(pane: pane, scope: scope))
    }

    func askDiff(_ pane: String, path: String, scope: ChangeScope = .uncommitted, commit: String? = nil) {
        send(.diff(pane: pane, path: path, scope: scope, commit: commit))
    }

    func diff(_ pane: String, path: String, scope: ChangeScope = .uncommitted, commit: String? = nil) -> FileDiff? {
        diffs[MacSession.diffKey(pane, path: path, scope: scope, commit: commit)]
    }

    /// A diff's place among the ones read: the same file differs between scopes, and in each commit.
    private static func diffKey(_ pane: String, path: String, scope: ChangeScope, commit: String?) -> String {
        [pane, scope.rawValue, commit ?? "", path].joined(separator: "\u{0}")
    }

    private static func commitKey(_ pane: String, commit: String) -> String {
        [pane, commit].joined(separator: "\u{0}")
    }

    // MARK: Review

    func askReview(_ pane: String, scope: ChangeScope) {
        send(.review(pane: pane, scope: scope))
    }

    /// Asks for the files one commit of the pane's branch changed.
    func askCommit(_ pane: String, commit: String, scope: ChangeScope) {
        send(.review(pane: pane, scope: scope, commit: commit))
    }

    /// One commit of the pane's branch, as last read.
    func commitReview(_ pane: String, commit: String) -> Review? {
        commitReviews[MacSession.commitKey(pane, commit: commit)]
    }

    /// A comment on a line of the review, or the whole file without one, into To send.
    func commentOnReview(_ pane: String, path: String, line: Int?, removed: Bool, text: String, scope: ChangeScope) {
        send(.reviewComment(pane: pane, path: path, line: line, removed: removed, text: text, scope: scope))
    }

    func removeReviewComment(_ pane: String, id: String, scope: ChangeScope) {
        send(.reviewRemove(pane: pane, id: id, scope: scope))
    }

    /// Ticks a file or unticks it; the tick shows at once, before the Mac answers.
    func markReviewed(_ pane: String, path: String, reviewed: Bool, scope: ChangeScope) {
        reviews[pane] = reviews[pane]?.marking(path, reviewed: reviewed)
        send(.reviewMark(pane: pane, path: path, reviewed: reviewed, scope: scope))
    }

    func answerFinding(_ pane: String, id: String, action: Review.FindingAction, reason: String?, scope: ChangeScope) {
        send(.reviewFinding(pane: pane, id: id, action: action, reason: reason, scope: scope))
    }

    /// Sends To send to the pane's agent: the Mac pastes it once the agent is idle.
    func sendReview(_ pane: String, scope: ChangeScope) {
        send(.reviewSend(pane: pane, scope: scope))
    }

    /// A subagent's newest turns, or with `earlier` the page before what's here.
    func askSubagent(_ id: String, in pane: String, earlier: Bool = false) {
        #if DEBUG
        if Scripted.chat {
            subagentPages[id] = DemoWork.of(pane).subagent(id, in: pane)
            return
        }
        #endif
        let before = earlier ? subagentPages[id]?.earlier : nil
        if before != nil { askedEarlier.insert(pane + "\u{0}" + id) }
        send(.conversation(pane: pane, before: before, agent: id))
    }

    /// The newest turns, or with `earlier` the page before what's here.
    func askConversation(_ pane: String, earlier: Bool = false) {
        let before = earlier ? conversations[pane]?.earlier : nil
        if before != nil { askedEarlier.insert(pane) }
        send(.conversation(pane: pane, before: before))
    }

    /// Only a Mac that has welcomed this phone hears it: said before the token is, anything else is
    /// answered as from a stranger, and the token would be thrown away for nothing.
    private func send(_ message: PhoneMessage) {
        guard socket != nil, status == .connected else { return }
        outbox?.yield(.message(message))
    }

    /// What goes to the Mac, in the order it was said.
    private enum Outgoing: Sendable {
        case message(PhoneMessage)
        case bytes(Data)
    }

    /// Sends what's put in it to the socket, in order, without waiting for the main thread: a
    /// pane's first page is asked for while its screen is still being laid out, not after.
    private nonisolated static func outbox(to socket: any MacLink) -> AsyncStream<Outgoing>.Continuation {
        let (stream, outbox) = AsyncStream.makeStream(of: Outgoing.self)
        Task.detached {
            for await item in stream {
                switch item {
                case .message(let message): await socket.send(message)
                case .bytes(let bytes): await socket.send(bytes: bytes)
                }
            }
        }
        return outbox
    }

    // MARK: Panes

    /// Opens a pane at this phone's size; `output` draws its screen, then everything after.
    func attach(_ pane: String, cols: Int, rows: Int, output: @escaping (Data) -> Void) {
        outputs[pane] = output
        open[pane] = (cols, rows)
        send(.attach(pane: pane, cols: cols, rows: rows))
    }

    func detach(_ pane: String) {
        outputs[pane] = nil
        open[pane] = nil
        sizes[pane] = nil
        send(.detach(pane: pane))
    }

    /// The phone's size changed, or it's back in front: the pane takes it.
    func resize(_ pane: String, cols: Int, rows: Int) {
        guard open[pane] != nil else { return }
        open[pane] = (cols, rows)
        send(.resize(pane: pane, cols: cols, rows: rows))
    }

    /// The app went to the background: every open pane has the Mac's size again.
    func releaseAll() {
        for pane in open.keys {
            send(.release(pane: pane))
        }
    }

    /// Back in front: every open pane takes this phone's size again.
    func reclaimAll() {
        for (pane, size) in open {
            send(.resize(pane: pane, cols: size.cols, rows: size.rows))
        }
    }

    /// Where this Mac pushes to while the app isn't open, and the key that seals what it says.
    /// The Live Activity again, after its switch changed: started if agents work, ended if off.
    func refreshActivity() {
        activity.update(mac: macName ?? mac.name, panes: panes)
    }

    func registerPush(device: String?, activity: String?, activityStart: String?, key: Data?) {
        send(.registerPush(device: device, activity: activity, activityStart: activityStart, key: key?.base64EncodedString()))
    }

    /// Which notifications this Mac pushes: the kinds Settings switched on.
    func sendNotificationSwitches(_ switches: NotificationSwitches) {
        send(.notificationSwitches(needsYou: switches.needsYou, yourTurn: switches.yourTurn, assistants: switches.assistants))
    }

    /// The app went to the background: the Mac pushes to it from now on. What came for panes that
    /// aren't open is kept, for the next launch to start from.
    func away() {
        send(.away)
        for pane in unsaved {
            if let conversation = conversations[pane] { keep(conversation) }
        }
        unsaved = []
    }

    func here() {
        send(.here)
        assistants.returned()
    }

    /// Does what only the Mac can do, or says it can't be reached now; whether it did.
    @discardableResult
    func whenConnected(_ work: () -> Void) -> Bool {
        guard status == .connected else {
            notice = String(localized: "\(macName ?? mac.name) can't be reached now.")
            return false
        }
        work()
        return true
    }

    func type(_ bytes: some Collection<UInt8>, into pane: String) {
        guard socket != nil, open[pane] != nil else { return }
        outbox?.yield(.bytes(Frame.make(pane: pane, bytes: bytes)))
    }

    func paste(_ text: String, into pane: String) {
        send(.paste(pane: pane, text: text))
    }

    func answer(_ pane: String, allow: Bool) {
        send(.answer(pane: pane, allow: allow))
    }

    /// Picks one of the answers the pane's agent shows.
    func choose(_ pane: String, key: String) {
        send(.choose(pane: pane, key: key))
    }

    /// Interrupts the pane: Esc for an agent (it stops its turn), Ctrl-C for a shell.
    func stop(_ pane: String) {
        let agent = self.pane(pane)?.agent
        type(agent == nil ? [0x03] : [0x1b], into: pane)
    }

    /// Sends what was written as a message to the pane's agent (or a command to its shell).
    /// What you write to the agent, with the pictures attached since: the Mac pastes it and
    /// presses Return, from the conversation as from the terminal.
    /// A Mac that confirms messages says what came of it (`deliveries`), and one that says nothing
    /// in time didn't get it. Whether it went: not while the Mac can't be reached.
    @discardableResult
    func message(_ text: String, to pane: String) -> Bool {
        guard whenConnected({}) else { return false }
        guard confirmsDelivery else {
            send(.paste(pane: pane, text: text, submit: true, uploads: attachments.take(for: pane)))
            return true
        }
        let id = UUID().uuidString
        deliveries[pane] = Delivery(id: id, text: text, state: .sending)
        send(.paste(pane: pane, text: text, submit: true, uploads: attachments.take(for: pane), id: id))
        Task { [weak self] in
            try? await Task.sleep(for: Constants.deliveryAnswer)
            guard let self, self.deliveries[pane]?.id == id, self.deliveries[pane]?.state == .sending else { return }
            self.deliveries[pane]?.state = .unreached
        }
        return true
    }

    /// Stops showing what came of a pane's last message.
    func forgetDelivery(_ pane: String, id: String) {
        if deliveries[pane]?.id == id { deliveries[pane] = nil }
    }

    /// Starts the pane's agent again on another account of the same agent.
    func continueOn(_ pane: String, account: String) {
        send(.continueOn(pane: pane, account: account))
    }

    /// Puts the pane's offer to continue elsewhere away, on every pane of its account.
    func limitNotNow(_ pane: String) {
        send(.limitNotNow(pane: pane))
    }

    /// Hands the pane's git conflicts to its agent.
    func resolveConflicts(_ pane: String) {
        send(.resolveConflicts(pane: pane))
    }

    /// Closes a pane on the Mac.
    func closePane(_ pane: String) {
        send(.closePane(pane: pane))
    }

    func fixCI(_ pane: String) {
        send(.fixCI(pane: pane))
    }

    func sendReviewComments(_ pane: String) {
        send(.sendReviewComments(pane: pane))
    }

    func sendCheckFailure(_ pane: String, check: String) {
        send(.sendCheckFailure(pane: pane, check: check))
    }

    func runCheck(_ pane: String, check: String?) {
        send(.runCheck(pane: pane, check: check))
    }

    func newPane(in repo: String, agent: Agent?, group: String? = nil, account: String? = nil) {
        send(.newPane(repo: repo, agent: agent, group: group, account: account))
    }

    /// Makes a group, and moves `pane` into it when one is given; the Mac answers with the panes.
    func newGroup(_ name: String, in repo: String, moving pane: String? = nil) {
        send(.newGroup(repo: repo, name: name, pane: pane))
    }

    func renameGroup(_ group: String, to name: String) {
        send(.renameGroup(group: group, name: name))
    }

    func deleteGroup(_ group: String) {
        send(.deleteGroup(group: group))
    }

    func moveGroup(_ group: String, to index: Int) {
        send(.moveGroup(group: group, to: index))
    }

    /// Moves a pane to a group; nil is Ungrouped.
    func movePane(_ pane: String, to group: String?) {
        send(.movePane(pane: pane, group: group))
    }

    /// Shows the Mac's stats on one more view, or one fewer; they flow while any shows them.
    func watchStats(_ on: Bool) {
        let before = statsWatchers
        statsWatchers = max(0, statsWatchers + (on ? 1 : -1))
        if before == 0, statsWatchers > 0 { send(.stats(watch: true)) }
        if before > 0, statsWatchers == 0 { send(.stats(watch: false)) }
    }

    /// Reads the Mac's automations again; what was read before shows meanwhile.
    func askAutomations() {
        send(.automations)
    }

    /// Runs an automation now; its pane opens when the Mac says it's there, and the list is read
    /// again so its last run shows.
    func runAutomation(_ id: String) {
        send(.runAutomation(id: id))
        send(.automations)
    }

    /// Pauses or resumes an automation; the Mac answers with the list.
    func pauseAutomation(_ id: String, on: Bool) {
        send(.pauseAutomation(id: id, on: on))
    }

    /// Reads a repo's pull requests again; what was read before shows meanwhile.
    func askPullRequests(_ repo: String) {
        send(.pullRequests(repo: repo))
    }

    /// Starts an agent on a pull request; the new pane opens when the Mac says it's there.
    func startPullRequest(_ number: Int, in repo: String, agent: Agent? = nil, group: String? = nil) {
        send(.startPullRequest(repo: repo, number: number, agent: agent, group: group))
    }

    /// Reads a repo's tickets again; what was read before shows meanwhile.
    func askTickets(_ repo: String) {
        send(.tickets(repo: repo))
    }

    /// Starts an agent on a ticket; the new pane opens when the Mac says it's there.
    func startTicket(_ key: String, in repo: String, agent: Agent? = nil) {
        send(.startTicket(repo: repo, key: key, agent: agent))
    }

    func pane(_ id: String) -> Pane? {
        panes.first { $0.id == id }
    }
}

#if DEBUG
extension MacSession {
    /// A session with made-up panes, for previews.
    static func preview(panes: [Pane], repos: [Repo], stats: MachineStats? = nil) -> MacSession {
        let session = MacSession(mac: SavedMac(name: "Studio", address: "127.0.0.1:7377"), tokens: MemoryTokenStore())
        session.repos = repos
        session.panes = panes
        session.stats = stats
        session.status = .connected
        session.macName = "Studio"
        return session
    }

    /// For scripted screenshots (`Scripted.waiting`): the first pane asks a permission with
    /// Claude Code's own answers, and the first two carry tickets, so every part of a pane shows.
    static func dressedForTesting(_ panes: [Pane]) -> [Pane] {
        var panes = panes
        // `Scripted.chat` alone: the first pane is Claude, with its model and context.
        if Scripted.chat, !panes.isEmpty {
            panes[0] = Pane(id: panes[0].id, repo: panes[0].repo, name: panes[0].name, state: panes[0].state, agent: .claude, waiting: panes[0].waiting, details: panes[0].details, servers: panes[0].servers)
            panes[0].model = "Opus 5.5"
            panes[0].context = 34
        }
        guard Scripted.waiting, let link = URL(string: "https://example.com/ABC-123") else { return panes }
        return panes.enumerated().map { index, pane in
            var details = pane.details
            var waiting = pane.waiting
            switch index {
            case 0:
                waiting = Waiting(kind: .permission, text: "Bash: pnpm test uploads", choices: [
                    .init(key: "1", label: "Yes"),
                    .init(key: "2", label: "Yes, and don't ask again for pnpm test:* commands"),
                    .init(key: "esc", label: "No, and tell Claude what to do differently"),
                ])
                details.ticket = Ticket(key: "ABC-123", title: "Retry failed uploads", status: "In progress", statusColor: "#3b82f6", url: link)
            case 1:
                details.ticket = Ticket(key: "ABC-124", title: "Flaky login test", status: "In review", statusColor: "#a855f7", url: link)
            default:
                break
            }
            var dressed = Pane(id: pane.id, repo: pane.repo, name: pane.name, state: pane.state, agent: pane.agent, waiting: waiting, details: details)
            dressed.model = pane.model
            dressed.context = pane.context
            return dressed
        }
    }
}
#endif

/// An agent's touch on a simulator, and when it arrived.
struct TimedTouch: Equatable, Identifiable {
    let id = UUID()
    let touch: SimTouch
    let at: Date
}
