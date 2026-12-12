import Foundation
import Observation

/// A Mac this phone connects to.
struct SavedMac: Codable, Equatable, Hashable, Identifiable, Sendable {
    let id: UUID
    var name: String
    /// `host:port`.
    var address: String

    init(id: UUID = UUID(), name: String, address: String) {
        self.id = id
        self.name = name
        self.address = address
    }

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
    }

    func session(for mac: SavedMac) -> MacSession {
        if let session = sessions[mac.id] { return session }
        let session = MacSession(mac: mac, tokens: tokens)
        session.pushes = pushes
        sessions[mac.id] = session
        return session
    }

    /// Answers a pane's agent from outside the app (the Live Activity, a notification): connects to
    /// the Mac it's on, by name, and allows or refuses, waiting a little for the connection.
    func answer(mac name: String, pane: String, allow: Bool) async {
        let mac = macs.first { session(for: $0).macName == name || $0.name == name } ?? macs.first
        guard let mac else { return }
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

    @discardableResult
    func add(name: String, address: String) -> SavedMac {
        let mac = SavedMac(name: name, address: address)
        macs.append(mac)
        save()
        return mac
    }

    /// Forgets a Mac and its token at once.
    func remove(_ mac: SavedMac) {
        sessions[mac.id]?.stop()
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
