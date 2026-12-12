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
        /// The first wait before reconnecting; it doubles up to `longestWait`.
        static let firstWait = Duration.seconds(1)
        static let longestWait = Duration.seconds(30)
    }

    let mac: SavedMac
    private(set) var status: Status = .connecting
    /// The Mac's own name, once it said.
    private(set) var macName: String?
    private(set) var repos: [Repo] = []
    private(set) var panes: [Pane] = []
    private(set) var sizes: [String: PaneSize] = [:]
    /// The last thing the Mac couldn't do, in its words, until it's read.
    var notice: String?
    /// The pane opened last at this phone's request, to go to.
    var openedPane: String?

    @ObservationIgnored private let tokens: TokenStoring
    @ObservationIgnored private let activity = ActivityController()
    /// Registers this phone for pushes; told when the Mac welcomes it.
    @ObservationIgnored weak var pushes: PushRegistrar?
    @ObservationIgnored private var socket: Socket?
    @ObservationIgnored private var loop: Task<Void, Never>?
    /// Who draws each open pane's bytes.
    @ObservationIgnored private var outputs: [String: (Data) -> Void] = [:]
    /// The panes open and the size asked for, to open again after a reconnect.
    @ObservationIgnored private var open: [String: (cols: Int, rows: Int)] = [:]

    init(mac: SavedMac, tokens: TokenStoring) {
        self.mac = mac
        self.tokens = tokens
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

    /// Asks again after the Mac said no.
    func askAgain() {
        stop()
        status = .connecting
        start()
    }

    private func run() async {
        var wait = Constants.firstWait
        while !Task.isCancelled {
            guard let url = mac.socketURL else {
                status = .offline(reason: String(localized: "That address isn't one Akyba can reach."))
                return
            }
            status = .connecting
            let socket = Socket(url: url)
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
                    status = .offline(reason: reason)
                }
            }
            if Task.isCancelled { return }
            if welcomed { wait = Constants.firstWait }
            try? await Task.sleep(for: wait)
            wait = min(wait * 2, Constants.longestWait)
        }
    }

    private func greet(_ socket: Socket) async {
        if let token = tokens.token(for: mac.id) {
            await socket.send(.hello(token: token))
        } else {
            status = .waitingForAllow
            await socket.send(.pair(name: UIDevice.current.name))
        }
    }

    private func handle(_ message: MacMessage) {
        switch message {
        case .welcome(let name):
            macName = name
            status = .connected
            pushes?.connected(self)
            activity.pushes = pushes
            // Open again what was open before the connection dropped.
            for (pane, size) in open {
                send(.attach(pane: pane, cols: size.cols, rows: size.rows))
            }
        case .paired(let token):
            tokens.save(token, for: mac.id)
        case .refused:
            status = .refused
            stop()
        case .unpaired:
            tokens.delete(for: mac.id)
            status = .waitingForAllow
            send(.pair(name: UIDevice.current.name))
        case .panes(let repos, let panes):
            self.repos = repos
            self.panes = panes
            activity.update(mac: macName ?? mac.name, panes: panes)
        case .attached(let pane, let cols, let rows, let yours), .resized(let pane, let cols, let rows, let yours):
            sizes[pane] = PaneSize(cols: cols, rows: rows, yours: yours)
        case .closed(let pane):
            open[pane] = nil
            sizes[pane] = nil
        case .opened(let pane):
            openedPane = pane
        case .failed(let message):
            notice = message
        case .unknown:
            break
        }
    }

    private func send(_ message: PhoneMessage) {
        guard let socket else { return }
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

    func fixCI(_ pane: String) {
        send(.fixCI(pane: pane))
    }

    func sendReviewComments(_ pane: String) {
        send(.sendReviewComments(pane: pane))
    }

    func sendCheckFailure(_ pane: String, check: String) {
        send(.sendCheckFailure(pane: pane, check: check))
    }

    func newPane(in repo: String, agent: Agent?) {
        send(.newPane(repo: repo, agent: agent))
    }

    func pane(_ id: String) -> Pane? {
        panes.first { $0.id == id }
    }
}

#if DEBUG
extension MacSession {
    /// A session with made-up panes, for previews.
    static func preview(panes: [Pane], repos: [Repo]) -> MacSession {
        let session = MacSession(mac: SavedMac(name: "Studio", address: "127.0.0.1:7377"), tokens: MemoryTokenStore())
        session.repos = repos
        session.panes = panes
        session.status = .connected
        session.macName = "Studio"
        return session
    }
}
#endif
