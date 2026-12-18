import Foundation
import Observation
import UIKit

/// A Mac this phone connects to.
struct SavedMac: Codable, Equatable, Hashable, Identifiable, Sendable {
    let id: UUID
    var name: String
    /// `host:port`.
    var address: String
    /// The one-time code from the Mac's QR code, which allows this phone without asking.
    var code: String?

    init(id: UUID = UUID(), name: String, address: String, code: String? = nil) {
        self.id = id
        self.name = name
        self.address = address
        self.code = code
    }

    /// The demo Mac inside the app has this address instead of a real one.
    static let demoAddress = "demo"

    /// Whether this is the made-up Mac, for trying Akyba without one.
    var isDemo: Bool { address == Self.demoAddress }

    /// Where its Akyba listens for phones.
    var socketURL: URL? {
        let trimmed = address.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return nil }
        let hostAndPort = trimmed.contains(":") ? trimmed : "\(trimmed):\(Constants.defaultPort)"
        return URL(string: "ws://\(hostAndPort)/socket")
    }

    private enum Constants {
        /// The port Akyba listens on for phones.
        static let defaultPort = 7377
    }
}

/// The Macs this phone knows, and a session to each, kept between launches.
@MainActor @Observable
final class MacList {
    private enum Constants {
        /// Where the list is kept. Tokens aren't: they're in the Keychain.
        static let storageKey = "macs"
    }

    private(set) var macs: [SavedMac] = []
    /// A pane to open from a notification or the Live Activity, until its Mac's page opens it.
    var wanted: PaneRequest?
    @ObservationIgnored private var sessions: [UUID: MacSession] = [:]
    @ObservationIgnored private let tokens: TokenStoring
    @ObservationIgnored private let defaults: UserDefaults
    /// Registers this phone for pushes, for every session.
    @ObservationIgnored let pushes = PushRegistrar()

    init(tokens: TokenStoring = KeychainTokenStore(), defaults: UserDefaults = .standard) {
        self.tokens = tokens
        self.defaults = defaults
        if let data = defaults.data(forKey: Constants.storageKey),
           let saved = try? JSONDecoder().decode([SavedMac].self, from: data) {
            macs = saved
        }
        // After a switch between Wi-Fi and mobile data, every Mac tries again at once; a
        // connection that was up drops on its own when its heartbeat goes unanswered.
        NotificationCenter.default.addObserver(forName: Tailnet.networkChanged, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.sessions.values.forEach { $0.retryNow() }
            }
        }
        // Back on the screen, a Mac that couldn't be reached is tried at once, not after its wait,
        // and one that seems reachable is asked whether it still is.
        NotificationCenter.default.addObserver(forName: UIApplication.willEnterForegroundNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                Timing.returned()
                self?.sessions.values.forEach { $0.returned() }
            }
        }
    }

    func session(for mac: SavedMac) -> MacSession {
        if let session = sessions[mac.id] { return session }
        let session = MacSession(mac: mac, tokens: tokens)
        session.pushes = pushes
        session.named = { [weak self] name in self?.learn(name, of: mac.id) }
        sessions[mac.id] = session
        return session
    }

    /// Keeps the name a Mac added by its address says it has, so it's called that while it's away too.
    func learn(_ name: String, of id: UUID) {
        guard let index = macs.firstIndex(where: { $0.id == id }) else { return }
        // The address, or its first part, is what adding it without a name called it.
        let address = macs[index].address
        guard [address, address.split(separator: ".").first.map(String.init)].contains(macs[index].name) else { return }
        macs[index].name = name
        save()
    }

    /// The Mac a notification or the Live Activity names: by the name it says, or the one it was
    /// saved under; else the first, as a link from an older Mac doesn't name one.
    func mac(named name: String?) -> SavedMac? {
        guard let name, !name.isEmpty else { return macs.first }
        return macs.first { session(for: $0).macName == name || $0.name == name } ?? macs.first
    }

    /// Answers a pane's agent from outside the app (the Live Activity, a notification): connects to
    /// the Mac it's on, by name, and allows or refuses, waiting a little for the connection.
    func answer(mac name: String, pane: String, allow: Bool) async {
        guard let mac = mac(named: name) else { return }
        let connection = session(for: mac)
        connection.start()
        for _ in 0..<40 where connection.status != MacSession.Status.connected {
            try? await Task.sleep(for: .milliseconds(250))
        }
        guard connection.status == MacSession.Status.connected else { return }
        connection.answer(pane, allow: allow)
        // Give the message time to leave before iOS suspends the app again.
        try? await Task.sleep(for: .milliseconds(500))
    }

    /// Adds a Mac, or, for an address already here, gives that one the new name and code.
    @discardableResult
    func add(name: String, address: String, code: String? = nil) -> SavedMac {
        let host = { (address: String) in address.split(separator: ":").first.map(String.init)?.lowercased() }
        if let index = macs.firstIndex(where: { host($0.address) == host(address) }) {
            macs[index].name = name
            if let code {
                macs[index].code = code
                sessions[macs[index].id]?.pairingCode = code
            }
            save()
            return macs[index]
        }
        let mac = SavedMac(name: name, address: address, code: code)
        // A real Mac takes the demo's place: it was only there to try Akyba without one.
        if !mac.isDemo {
            for demo in macs where demo.isDemo { remove(demo) }
        }
        macs.append(mac)
        save()
        return mac
    }

    /// Adds the made-up Mac, to try everything without a real one; Remove takes it away again.
    @discardableResult
    func addDemo() -> SavedMac {
        add(name: String(localized: "Demo Mac"), address: SavedMac.demoAddress)
    }

    /// Adds the Mac an `akyba://add` link names, from its QR code or the camera.
    @discardableResult
    func add(_ link: AddLink) -> SavedMac {
        add(name: link.name, address: link.address, code: link.code)
    }

    /// Forgets a Mac and its token at once.
    func remove(_ mac: SavedMac) {
        session(for: mac).forget()
        sessions[mac.id] = nil
        tokens.delete(for: mac.id)
        macs.removeAll { $0.id == mac.id }
        save()
    }

    private func save() {
        if let data = try? JSONEncoder().encode(macs) {
            defaults.set(data, forKey: Constants.storageKey)
        }
    }
}
