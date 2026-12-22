import CryptoKit
import Foundation
import Security

/// A notification's words as the Mac sealed them (AES-256-GCM, nonce + ciphertext + tag), opened
/// with this phone's push key. The relay and Apple carry only what kind of thing happened.
nonisolated struct SealedAlert: Decodable, Equatable, Sendable {
    let pane: String
    let kind: String
    let title: String
    let body: String
    /// An assistant's sound, by its file's name; a Mac from before sounds names none.
    var sound: String?

    /// Opens `sealed` (base64) with `key` (32 bytes); `nil` when it won't open.
    static func open(_ sealed: String, key: Data) -> SealedAlert? {
        guard let combined = Data(base64Encoded: sealed),
              let box = try? AES.GCM.SealedBox(combined: combined),
              let plain = try? AES.GCM.open(box, using: SymmetricKey(data: key)) else {
            return nil
        }
        return try? JSONDecoder().decode(SealedAlert.self, from: plain)
    }
}

/// This phone's push key: made once, kept in the Keychain where the notification extension can read
/// it too, given to every Mac it trusts.
nonisolated enum PushKey {
    private enum Constants {
        static let service = "dev.akyba.phone.push-key"
        static let account = "push-key"
        /// Shared by the app and its notification extension (keychain-access-groups), with the
        /// team's prefix as the build wrote it into the Info.plist.
        static var group: String? {
            Bundle.main.object(forInfoDictionaryKey: "AkybaKeychainGroup") as? String
        }
    }

    /// The key, made the first time it's asked for.
    static func current() -> Data? {
        if let key = read() { return key }
        let key = SymmetricKey(size: .bits256).withUnsafeBytes { Data($0) }
        save(key)
        return read() ?? key
    }

    static func read() -> Data? {
        for group in [Constants.group, nil] {
            var query = query(group: group)
            query[kSecReturnData as String] = true
            query[kSecMatchLimit as String] = kSecMatchLimitOne
            var result: AnyObject?
            if SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data {
                return data
            }
        }
        return nil
    }

    private static func save(_ key: Data) {
        // In the shared group when the app is signed with it; without (an unsigned simulator
        // build) in the app's own Keychain, where only the app can read it.
        for group in [Constants.group, nil] {
            var item = query(group: group)
            item[kSecValueData as String] = key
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
