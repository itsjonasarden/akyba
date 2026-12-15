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


    let mac: SavedMac
    private(set) var status: Status = .connecting
    /// Whether it's offline because the Mac itself didn't answer, rather than for something to set
    /// right here (a sign-in, an address), which the reason already says.
    private(set) var unanswered = false
    /// The Mac's own name, once it said.
    private(set) var macName: String?
    private(set) var repos: [Repo] = []
    private(set) var panes: [Pane] = []
    private(set) var sizes: [String: PaneSize] = [:]
    /// Each pane's changed files, as last asked for.
    private(set) var changes: [String: Changes] = [:]
    /// The diff of the file last opened, by pane and path.
    private(set) var diffs: [String: FileDiff] = [:]
    /// Each pane's conversation so far, its pages joined, oldest first.
    private(set) var conversations: [String: Conversation] = [:]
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
    /// Each repo's open pull requests, by repo id, as last read.
    private(set) var pullRequests: [String: PullRequestList] = [:]
    /// The agents installed on the Mac, in its order.
    private(set) var agents: [Agent] = Agent.allCases
    /// The agent the Mac starts when nobody says which (Settings → New agents start).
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
    @ObservationIgnored private let activity = ActivityController()
    /// Registers this phone for pushes; told when the Mac welcomes it.
    @ObservationIgnored weak var pushes: PushRegistrar?
    /// Told the Mac's own name when it says it.
    @ObservationIgnored var named: ((String) -> Void)?
    @ObservationIgnored private var socket: (any MacLink)?
    /// What to connect through instead of the network, for tests.
    @ObservationIgnored private let link: (any MacLink)?
    @ObservationIgnored private var loop: Task<Void, Never>?
    /// Who draws each open pane's bytes.
    @ObservationIgnored private var outputs: [String: (Data) -> Void] = [:]
    /// The panes open and the size asked for, to open again after a reconnect.
    @ObservationIgnored private var open: [String: (cols: Int, rows: Int)] = [:]

    init(mac: SavedMac, tokens: TokenStoring, link: (any MacLink)? = nil) {
        self.mac = mac
        self.link = link
        self.tokens = tokens
        pairingCode = mac.code
        attachments.send = { [weak self] message in self?.send(message) }
        // Bytes go only to a Mac that has welcomed this phone.
        attachments.link = { [weak self] in self?.status == .connected ? self?.socket : nil }
    }

    // MARK: Connecting

    func start() {
        guard loop == nil else { return }
        loop = Task { [weak self] in await self?.run() }
    }

    func stop() {
        loop?.cancel()
        loop = nil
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

    /// Asks again after the Mac said no.
    func askAgain() {
        stop()
        status = .connecting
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
            self.socket = socket
            await socket.open()
            var welcomed = false
            for await event in socket.events {
                switch event {
                case .opened:
                    await greet(socket)
                case .message(let message):
                    if case .welcome = message { welcomed = true }
                    handle(message)
                    if status == .refused { return }
                case .bytes(let pane, let bytes):
                    outputs[pane]?(bytes)
                case .closed(let reason):
                    unanswered = true
                    status = .offline(reason: reason)
                    attachments.connectionLost()
                }
            }
            if Task.isCancelled { return }
            if welcomed { backoff.reset() }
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
        case .welcome(let name, let machine):
            macName = name
            named?(name)
            self.machine = machine
            status = .connected
            if statsWatchers > 0 { send(.stats(watch: true)) }
            pushes?.connected(self)
            activity.pushes = pushes
            // Open again what was open before the connection dropped.
            for (pane, size) in open {
                send(.attach(pane: pane, cols: size.cols, rows: size.rows))
            }
            for pane in following { send(.chat(pane: pane, follow: true)) }
            attachments.connected()
        case .paired(let token):
            tokens.save(token, for: mac.id)
        case .refused:
            status = .refused
            stop()
        case .unpaired:
            tokens.delete(for: mac.id)
            status = .waitingForAllow
            if let socket { Task { await greet(socket) } }
        case .panes(let repos, let panes, let agents, let defaultAgent, let accounts):
            self.repos = repos
            self.accounts = accounts
            // An older Mac doesn't say: both are offered, Claude Code first.
            self.agents = agents ?? Agent.allCases
            self.defaultAgent = defaultAgent ?? self.agents.first ?? .claude
            // For the agents test: `-akybaDefaultAgent codex` starts that one from New agent.
            if let forced = UserDefaults.standard.string(forKey: "akybaDefaultAgent").flatMap(Agent.init(rawValue:)) { self.defaultAgent = forced }
            self.panes = MacSession.dressedForTesting(panes)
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
        case .stats(let stats):
            self.stats = stats
        case .simTouch(let touch):
            touches.append(TimedTouch(touch: touch, at: .now))
            touches.removeAll { $0.at.timeIntervalSinceNow < -2 }
        case .failed(let message):
            notice = message
        case .changes(let changes):
            self.changes[changes.pane] = changes
        case .diff(let diff):
            diffs[diff.pane + "\u{0}" + diff.path] = diff
        case .conversation(let page):
            if let id = page.agentID {
                let earlier = askedEarlier.remove(page.pane + "\u{0}" + id) != nil
                subagentPages[id] = earlier ? MacSession.joined(subagentPages[id], before: page) : page
                return
            }
            let earlier = askedEarlier.remove(page.pane) != nil
            var joined = earlier ? MacSession.joined(conversations[page.pane], before: page) : page
            if earlier, let known = conversations[page.pane] {
                joined.agents = known.agents
                joined.model = known.model
                joined.context = known.context
            }
            conversations[page.pane] = joined
        case .chat(let page):
            conversations[page.pane] = page
        case .chatUpdate(let pane, let turns, let agents, let model, let context):
            if var known = conversations[pane] {
                if !turns.isEmpty { known = known.upserting(turns) }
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
        return joined
    }

    // MARK: Chat, files and commands

    /// Follows a pane's conversation: its newest turns now, then each new one as it comes.
    func follow(_ pane: String) {
        if UserDefaults.standard.bool(forKey: "akybaFakeChat") {
            conversations[pane] = MacSession.madeUpChat(pane)
            return
        }
        following.insert(pane)
        send(.chat(pane: pane, follow: true))
    }

    func unfollow(_ pane: String) {
        following.remove(pane)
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
            notice = String(localized: "That file couldn't be opened.")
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
        if UserDefaults.standard.bool(forKey: "akybaFakeChat") {
            let json = #"{"pane":"\#(pane)","commands":[{"name":"/compact","description":"Clear the conversation but keep a summary in context","source":"builtin"},{"name":"/plan","description":"Plan before making changes","source":"builtin"},{"name":"/review","description":"Review a pull request","source":"builtin"},{"name":"/model","description":"Set the model","source":"builtin"},{"name":"/start","description":"Start work on a ticket","source":"project"},{"name":"/ship","description":"Commit, push and open a pull request","source":"user"},{"name":"/standup","description":"(team-notes) Write a standup update","source":"plugin"}]}"#
            commands[pane] = try? JSONDecoder().decode(SlashCommands.self, from: Data(json.utf8))
            return
        }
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

    func askDiff(_ pane: String, path: String, scope: ChangeScope = .uncommitted) {
        send(.diff(pane: pane, path: path, scope: scope))
    }

    func diff(_ pane: String, path: String) -> FileDiff? {
        diffs[pane + "\u{0}" + path]
    }

    /// A subagent's newest turns, or with `earlier` the page before what's here.
    func askSubagent(_ id: String, in pane: String, earlier: Bool = false) {
        if UserDefaults.standard.bool(forKey: "akybaFakeChat") {
            subagentPages[id] = MacSession.madeUpSubagent(id, pane: pane)
            return
        }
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
        guard let socket, status == .connected else { return }
        Task { await socket.send(message) }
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
    func registerPush(device: String?, activity: String?, activityStart: String?, key: Data?) {
        send(.registerPush(device: device, activity: activity, activityStart: activityStart, key: key?.base64EncodedString()))
    }

    /// The app went to the background: the Mac pushes to it from now on.
    func away() {
        send(.away)
    }

    func here() {
        send(.here)
    }

    func type(_ bytes: some Collection<UInt8>, into pane: String) {
        guard let socket, open[pane] != nil else { return }
        let frame = Frame.make(pane: pane, bytes: bytes)
        Task { await socket.send(bytes: frame) }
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
    func message(_ text: String, to pane: String) {
        send(.paste(pane: pane, text: text, submit: true, uploads: attachments.take(for: pane)))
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
}
#endif

extension MacSession {
    /// For scripted screenshots (`-akybaFakeWaiting YES`): the first pane asks a permission with
    /// Claude Code's own answers, and the first two carry tickets, so every part of a pane shows.
    static func dressedForTesting(_ panes: [Pane]) -> [Pane] {
        var panes = panes
        // `-akybaFakeChat YES` alone: the first pane is Claude, with its model and context.
        if UserDefaults.standard.bool(forKey: "akybaFakeChat"), !panes.isEmpty {
            panes[0] = Pane(id: panes[0].id, repo: panes[0].repo, name: panes[0].name, state: panes[0].state, agent: .claude, waiting: panes[0].waiting, details: panes[0].details, servers: panes[0].servers)
            panes[0].model = "Opus 5.5"
            panes[0].context = 34
        }
        guard UserDefaults.standard.bool(forKey: "akybaFakeWaiting"),
              let link = URL(string: "https://example.com/ABC-123") else { return panes }
        return panes.enumerated().map { index, pane in
            var details = pane.details
            var waiting = pane.waiting
            switch index {
            case 0:
                waiting = Waiting(kind: .permission, text: "Bash: pnpm db:migrate", choices: [
                    .init(key: "1", label: "Yes"),
                    .init(key: "2", label: "Yes, and don't ask again for pnpm db:* commands"),
                    .init(key: "esc", label: "No, and tell Claude what to do differently"),
                ])
                details.ticket = Ticket(key: "ABC-123", title: "Round VAT half up", status: "In progress", statusColor: "#3b82f6", url: link)
            case 1:
                details.ticket = Ticket(key: "ABC-124", title: "Invoice totals", status: "In review", statusColor: "#a855f7", url: link)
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

extension MacSession {
    /// For scripted screenshots (`-akybaFakeChat YES`): a conversation as an agent writes one.
    nonisolated static func madeUpChat(_ pane: String) -> Conversation {
        func turn(_ id: String, _ who: Conversation.Turn.Who, _ text: String, tool: String? = nil, path: String? = nil, added: Int? = nil, removed: Int? = nil, status: Conversation.Turn.Status? = .ok, output: String? = nil) -> Conversation.Turn {
            var turn = Conversation.Turn(id: id, who: who, text: text)
            turn.tool = tool
            turn.title = who == .tool ? text : nil
            turn.path = path
            turn.added = added
            turn.removed = removed
            turn.status = who == .tool ? status : nil
            turn.output = output
            return turn
        }
        var turns = [
            turn("u1", .you, "The filter on the invoices page drops archived rows. Can you fix it and add a test?"),
            turn("t1", .tool, "Read src/invoices/filter.ts", tool: "Read", path: "src/invoices/filter.ts"),
            turn("t2", .tool, "Grep \"archived\" in src", tool: "Grep"),
            turn("t3", .tool, "Read src/invoices/filter.test.ts", tool: "Read", path: "src/invoices/filter.test.ts"),
            turn("a1", .agent, "Found it. `keep()` treats **archived** as hidden even when the toggle is on:\n\n```ts\nreturn rows.filter((row) => !row.archived)\n```\n\nThe plan:\n\n1. Respect `showArchived` in `keep()`.\n2. Add a test for both states.\n3. Run the suite."),
            turn("t4", .tool, "Edit src/invoices/filter.ts", tool: "Edit", path: "src/invoices/filter.ts", added: 4, removed: 1),
            turn("t5", .tool, "Edit src/invoices/filter.test.ts", tool: "Edit", path: "src/invoices/filter.test.ts", added: 18, removed: 0),
            turn("t6", .tool, "pnpm test invoices", tool: "Bash", status: .error, output: "FAIL src/invoices/filter.test.ts\n  ✕ keeps archived rows when shown (4 ms)\n    Expected: 3\n    Received: 2"),
            turn("t7", .tool, "Edit src/invoices/filter.ts", tool: "Edit", path: "src/invoices/filter.ts", added: 1, removed: 1),
            turn("t8", .tool, "pnpm test invoices", tool: "Bash", status: .running),
            turn("a2", .agent, "## Done\n\nArchived rows now stay when **Show archived** is on. The test covers both states, and the suite passes. See [the preview](http://localhost:5173/invoices)."),
        ]
        if let edit = turns.firstIndex(where: { $0.id == "t4" }) {
            turns[edit].diff = [
                .init(kind: .context, text: "export function keep(rows: Invoice[], options: FilterOptions) {"),
                .init(kind: .removed, text: "  return rows.filter((row) => !row.archived)"),
                .init(kind: .added, text: "  if (options.showArchived) {"),
                .init(kind: .added, text: "    return rows"),
                .init(kind: .added, text: "  }"),
                .init(kind: .added, text: "  return rows.filter((row) => !row.archived)"),
                .init(kind: .context, text: "}"),
            ]
        }
        var subagent = turn("t9", .tool, "Task: Check other filters for the same bug", tool: "Task", status: .running)
        subagent.subagent = "sa1"
        var chat = Conversation(pane: pane, agent: .claude, turns: turns.dropLast() + [subagent, turns[turns.count - 1]], earlier: nil, truncatedTurns: [])
        chat.agents = [
            Subagent(id: "sa1", type: "Explore", description: "Check other filters for the same bug", status: .running, steps: 7, last: "Grep \"archived\" in src/reports"),
        ]
        return chat
    }

    /// For scripted screenshots: what a subagent did.
    nonisolated static func madeUpSubagent(_ id: String, pane: String) -> Conversation {
        func tool(_ id: String, _ text: String, _ name: String, status: Conversation.Turn.Status = .ok) -> Conversation.Turn {
            var turn = Conversation.Turn(id: id, who: .tool, text: text)
            turn.tool = name
            turn.title = text
            turn.status = status
            return turn
        }
        var page = Conversation(pane: pane, agent: .claude, turns: [
            Conversation.Turn(id: "s0", who: .you, text: "Look through src for other filters that hide archived rows the same way. Report file and line; don't edit."),
            tool("s1", "Glob src/**/filter*.ts", "Glob"),
            tool("s2", "Read src/reports/filter.ts", "Read"),
            tool("s3", "Grep \"archived\" in src/reports", "Grep", status: .running),
        ], earlier: nil, truncatedTurns: [])
        page.agentID = id
        return page
    }
}

/// An agent's touch on a simulator, and when it arrived.
struct TimedTouch: Equatable, Identifiable {
    let id = UUID()
    let touch: SimTouch
    let at: Date
}
