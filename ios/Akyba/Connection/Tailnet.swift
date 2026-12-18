import Foundation
import Network
import TailscaleKit
import UIKit

/// This phone's own place on the person's tailnet: Tailscale inside Akyba (TailscaleKit), so
/// nobody installs the Tailscale app. Signed in once in the browser, with the account Akyba on the
/// Mac uses; after that it starts with the app and Macs' tailnet names connect through it.
@MainActor @Observable
final class Tailnet {
    enum State: Equatable {
        case off
        case starting
        /// Waiting for the person to sign in at this address.
        case needsLogin(URL)
        /// Signed in, but the tailnet's admin has to approve this phone first.
        case needsApproval
        case running
        case failed(String)
    }

    static let shared = Tailnet()

    private enum Constants {
        /// How long the node stays up after the app leaves the screen: long enough for a glance at
        /// another app, inside the half minute or so iOS lets a background task run.
        static let linger = Duration.seconds(25)
    }

    /// iOS takes a suspended app's sockets away, the node's and its local proxy's, and they don't
    /// come back. So the node stops a little after the app leaves the screen and starts again, as
    /// the same machine, when it returns; connections wait for it in urlSession(). The little while
    /// is so that a quick switch to another app and back finds everything still connected.
    private init() {
        let center = NotificationCenter.default
        center.addObserver(forName: UIApplication.didEnterBackgroundNotification, object: nil, queue: .main) { _ in
            // Not while signing in: that happens in the browser, with Akyba in the background.
            MainActor.assumeIsolated {
                if Tailnet.shared.state == .running { Tailnet.shared.linger() }
            }
        }
        center.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { _ in
            MainActor.assumeIsolated {
                Tailnet.shared.stayUp()
                if Tailnet.shared.wanted { Tailnet.shared.start() }
            }
        }
        monitor.pathUpdateHandler = { path in
            let key = path.status == .satisfied
                ? path.availableInterfaces.map { "\($0.type)" }.joined(separator: ",")
                : "none"
            Task { @MainActor in Tailnet.shared.pathChanged(to: key) }
        }
        monitor.start(queue: .main)
    }

    /// A different network than before: start the node again on it, then let connections retry.
    private func pathChanged(to key: String) {
        defer { lastPath = key }
        guard let lastPath, lastPath != key, key != "none", state == .running else { return }
        stop()
        start()
        Task {
            _ = await urlSession()
            NotificationCenter.default.post(name: Self.networkChanged, object: nil)
        }
    }

    /// Posted when the phone moves between networks (Wi-Fi and mobile data) and the node has
    /// started again on the new one, so connections try at once instead of after their wait.
    static let networkChanged = Notification.Name("akyba.tailnet.networkChanged")

    /// Watches which network the phone is on: a switch leaves the node's sockets and its local
    /// proxy on a path that's gone, and Tailscale takes a long time to notice by itself.
    @ObservationIgnored private let monitor = NWPathMonitor()
    /// The last path seen: its interfaces, and whether it worked.
    @ObservationIgnored private var lastPath: String?

    /// Whether something asked for the node, so it comes back with the app.
    @ObservationIgnored private var wanted = false
    /// The node's last moments in the background, before it stops.
    @ObservationIgnored private var lingering: Task<Void, Never>?
    /// The time iOS gave the app to run in the background meanwhile.
    @ObservationIgnored private var backgroundTask = UIBackgroundTaskIdentifier.invalid
    /// Which start this is, so a start that a stop overtook doesn't come back to life.
    @ObservationIgnored private var generation = 0

    private(set) var state: State = .off
    /// The Macs on this tailnet that run Akyba with phones on, online first.
    private(set) var macs: [TailnetMac] = []
    @ObservationIgnored private var node: TailscaleNode?
    @ObservationIgnored private var processor: MessageProcessor?
    @ObservationIgnored private var client: LocalAPIClient?
    @ObservationIgnored private var session: URLSession?
    @ObservationIgnored private let bus = Bus()

    /// Starts the node if it isn't already; what it needs next shows in `state`.
    func start() {
        #if DEBUG
        if let scripted = Scripted.tailnet { return pretend(scripted) }
        #endif
        wanted = true
        switch state {
        case .off, .failed: break
        default: return
        }
        state = .starting
        generation += 1
        let generation = generation
        Task { await run(generation) }
    }

    /// The session that reaches tailnet names, once the node runs; nil while it's signing in or
    /// can't start. Waits a little for a node that's still starting.
    func urlSession() async -> URLSession? {
        start()
        for _ in 0..<40 {
            if let session { return session }
            switch state {
            case .needsLogin, .needsApproval, .failed: return nil
            default: try? await Task.sleep(for: .milliseconds(250))
            }
        }
        return session
    }

    /// Whether an address is a tailnet name, which only this node can reach.
    nonisolated static func isTailnet(_ host: String) -> Bool {
        host.hasSuffix(".ts.net") || host.hasSuffix(".ts.net.")
    }

    private func run(_ generation: Int) async {
        do {
            let support = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
            let directory = support.appending(path: "tailscale", directoryHint: .isDirectory)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            // Not ephemeral: the phone stays one machine on the tailnet across launches.
            let config = Configuration(hostName: Self.hostName, path: directory.path(), authKey: nil, controlURL: kDefaultControlURL, ephemeral: false)
            let node = try TailscaleNode(config: config, logger: nil)
            self.node = node
            await bus.handle { [weak self] notify in await self?.apply(notify) }
            // The bus has to listen before up(): a node waiting for its sign-in never finishes
            // up(), and the bus is where the sign-in address arrives.
            let client = LocalAPIClient(localNode: node, logger: nil)
            self.client = client
            processor = try await client.watchIPNBus(mask: [.initialState, .prefs], consumer: bus)
            try await node.up()
            let (configuration, _) = try await URLSessionConfiguration.tailscaleSession(node)
            guard generation == self.generation else { try? await node.close(); return }
            session = URLSession(configuration: configuration)
            state = .running
            await findMacs()
        } catch {
            guard generation == self.generation else { return }
            node = nil
            state = .failed(error.localizedDescription)
        }
    }

    /// The app left the screen: the node keeps running a little, in the time iOS gives, then stops.
    /// Stopped early when iOS wants that time back.
    private func linger() {
        stayUp()
        backgroundTask = UIApplication.shared.beginBackgroundTask(withName: "Tailscale") { [weak self] in
            MainActor.assumeIsolated { self?.letGo() }
        }
        lingering = Task { [weak self] in
            try? await Task.sleep(for: Constants.linger)
            guard !Task.isCancelled else { return }
            self?.letGo()
        }
    }

    /// The app is back, or iOS wants its time: nothing more waits to stop the node.
    private func stayUp() {
        lingering?.cancel()
        lingering = nil
        guard backgroundTask != .invalid else { return }
        UIApplication.shared.endBackgroundTask(backgroundTask)
        backgroundTask = .invalid
    }

    /// The background time is up: the node stops before iOS suspends the app and takes its sockets.
    private func letGo() {
        if state == .running || state == .starting { stop() }
        stayUp()
    }

    /// Stops the node and forgets its connections; start() brings it back.
    func stop() {
        generation += 1
        guard let node else {
            if state == .starting { state = .off }
            return
        }
        let processor = processor
        self.node = nil
        self.processor = nil
        self.client = nil
        session?.invalidateAndCancel()
        session = nil
        state = .off
        Task {
            await processor?.cancel()
            try? await node.close()
        }
    }

    /// Asks the tailnet which of its machines are Macs running Akyba: each one's node is named
    /// "akyba-" and the Mac's name, the way Akyba on the Mac names it.
    func findMacs() async {
        guard state == .running, let client, let status = try? await client.backendStatus() else { return }
        macs = (status.Peer ?? [:]).values
            .filter { $0.HostName.hasPrefix("akyba-") && $0.OS.lowercased().hasPrefix("mac") }
            .map { TailnetMac(name: TailnetMac.name(from: $0.HostName), host: $0.DNSName.trimmingCharacters(in: CharacterSet(charactersIn: ".")), online: $0.Online) }
            .sorted { ($0.online ? 0 : 1, $0.name) < ($1.online ? 0 : 1, $1.name) }
    }

    private func apply(_ notify: Ipn.Notify) {
        if let address = notify.BrowseToURL, let url = URL(string: address) {
            state = .needsLogin(url)
        }
        switch notify.State {
        case .NeedsMachineAuth: state = .needsApproval
        case .Starting where state != .running: state = .starting
        default: break
        }
    }

    #if DEBUG
    /// Shows where a script says Tailscale is, without starting it (`Scripted.tailnet`).
    private func pretend(_ scripted: Scripted.Tailnet) {
        switch scripted {
        case .starting: state = .starting
        case .login: if let url = URL(string: "https://example.com") { state = .needsLogin(url) }
        case .approval: state = .needsApproval
        case .failed: state = .failed("the control server didn't answer")
        case .alone: state = .running
        case .running:
            state = .running
            macs = [
                TailnetMac(name: "Studio", host: "studio.example.ts.net", online: true),
                TailnetMac(name: "Sam's MacBook Pro in the office", host: "akyba-sam-s-macbook-pro-in-the-office.example.ts.net", online: false),
            ]
        }
    }
    #endif

    /// How this phone is named on the tailnet: "akyba-iphone", "akyba-ipad".
    private static var hostName: String {
        "akyba-" + UIDevice.current.model.lowercased().replacingOccurrences(of: " ", with: "-")
    }
}

/// A Mac on the tailnet running Akyba, found without being on the same network.
nonisolated struct TailnetMac: Equatable, Identifiable, Sendable {
    let name: String
    /// Its tailnet name, which the phone connects to.
    let host: String
    let online: Bool
    var id: String { host }

    /// "akyba-jonas-s-macbook-pro" reads as "Jonas's MacBook Pro": the node's name is the Mac's
    /// own, with its punctuation lost.
    static func name(from hostName: String) -> String {
        var words: [String] = []
        for word in hostName.dropFirst("akyba-".count).split(separator: "-").map(String.init) {
            if word == "s", let last = words.popLast() {
                words.append(last + "'s")
            } else {
                words.append(word.prefix(1).uppercased() + word.dropFirst())
            }
        }
        let known = ["Macbook": "MacBook", "Imac": "iMac", "Mac": "Mac", "Studio": "Studio"]
        return words.map { known[$0] ?? $0 }.joined(separator: " ").replacingOccurrences(of: "Mac Mini", with: "Mac mini")
    }
}

/// Hands the tailnet's notices to Tailnet, in the order they come.
private actor Bus: MessageConsumer {
    private var handler: (@Sendable (Ipn.Notify) async -> Void)?

    func handle(_ handler: @escaping @Sendable (Ipn.Notify) async -> Void) {
        self.handler = handler
    }

    func notify(_ notify: Ipn.Notify) async {
        await handler?(notify)
    }

    func error(_ error: any Error) {}
}
