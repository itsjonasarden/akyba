import Foundation
import Security

/// The assistants' own sounds: each persona has one for being petted, picked up and put down, a job
/// done, news, needing you and a digest (`akyba-<persona>-<event>.caf`, the Mac's files). Whether they
/// play, and which persona each assistant wears, are kept in the Keychain group the app and its
/// notification extension share, so a push can sound like the assistant it's from.
nonisolated enum AssistantSounds {
    enum Event: String, Sendable {
        case pet, pickup, land, done, notification
        case needsYou = "needs-you"
        case briefReady = "brief-ready"
    }

    private enum Constants {
        static let service = "dev.akyba.phone.assistant-sounds"
        static let account = "assistant-sounds"
        static var group: String? {
            Bundle.main.object(forInfoDictionaryKey: "AkybaKeychainGroup") as? String
        }
        /// The personas there are files for; any other wears Yin's.
        static let personas: Set<String> = ["yin", "spool", "ping", "cache", "tab", "socket", "byte", "relay", "reel", "chip", "amp", "null"]
    }

    /// What's kept: the switch, and each assistant's persona by its id.
    struct Kept: Codable, Equatable, Sendable {
        var on = true
        var personas: [String: String] = [:]
    }

    /// A persona's sound for `event`, as its file is named.
    static func file(persona: String, _ event: Event) -> String {
        let persona = Constants.personas.contains(persona.lowercased()) ? persona.lowercased() : "yin"
        return "akyba-\(persona)-\(event.rawValue).caf"
    }

    /// Whether a name is one of these files: a sealed push names its sound, and only these play.
    static func isOurs(_ name: String) -> Bool {
        let parts = name.split(separator: "-", maxSplits: 2).map(String.init)
        guard name.hasSuffix(".caf"), parts.count == 3, parts[0] == "akyba", Constants.personas.contains(parts[1]) else { return false }
        return !name.contains("/")
    }

    /// The sound a notification plays, from what it carried: the file the Mac named, or for an
    /// assistant's push from a Mac that names none, its persona's news. Nil keeps the system's own:
    /// the sounds are off, or it isn't an assistant's.
    static func forNotification(pane: String, named: String?, kept: Kept) -> String? {
        guard kept.on, pane.hasPrefix("assistant:") else { return nil }
        if let named, isOurs(named) { return named }
        let assistant = String(pane.dropFirst("assistant:".count))
        return kept.personas[assistant].map { file(persona: $0, .notification) }
    }

    // MARK: The Keychain

    static func read() -> Kept {
        for group in [Constants.group, nil] {
            var query = query(group: group)
            query[kSecReturnData as String] = true
            query[kSecMatchLimit as String] = kSecMatchLimitOne
            var result: AnyObject?
            if SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data,
               let kept = try? JSONDecoder().decode(Kept.self, from: data) {
                return kept
            }
        }
        return Kept()
    }

    /// Changes what's kept, and saves it when it changed.
    static func change(_ change: (inout Kept) -> Void) {
        let before = read()
        var kept = before
        change(&kept)
        guard kept != before, let data = try? JSONEncoder().encode(kept) else { return }
        // In the shared group when the app is signed with it; else in the app's own Keychain.
        for group in [Constants.group, nil] {
            let query = query(group: group)
            if SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary) == errSecSuccess { return }
            var item = query
            item[kSecValueData as String] = data
            item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            if SecItemAdd(item as CFDictionary, nil) == errSecSuccess { return }
        }
    }

    private static func query(group: String?) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Constants.service,
            kSecAttrAccount as String: Constants.account,
        ]
        if let group { query[kSecAttrAccessGroup as String] = group }
        return query
    }
}
