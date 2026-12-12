import Foundation
import Security

/// Where each Mac's token is kept.
nonisolated protocol TokenStoring: Sendable {
    func token(for mac: UUID) -> String?
    func save(_ token: String, for mac: UUID)
    func delete(for mac: UUID)
}

/// Tokens in the Keychain, this device only, readable after the first unlock (so the app can
/// reconnect in the background).
nonisolated struct KeychainTokenStore: TokenStoring {
    private enum Constants {
        /// The Keychain service every Mac's token is kept under.
        static let service = "dev.akyba.phone.mac-token"
    }

    private func query(for mac: UUID) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: Constants.service,
            kSecAttrAccount as String: mac.uuidString,
        ]
    }

    func token(for mac: UUID) -> String? {
        var query = query(for: mac)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: AnyObject?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess, let data = result as? Data else {
            return nil
        }
        return String(data: data, encoding: .utf8)
    }

    func save(_ token: String, for mac: UUID) {
        delete(for: mac)
        var item = query(for: mac)
        item[kSecValueData as String] = Data(token.utf8)
        item[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(item as CFDictionary, nil)
    }

    func delete(for mac: UUID) {
        SecItemDelete(query(for: mac) as CFDictionary)
    }
}

/// Tokens in memory, for previews and tests.
nonisolated final class MemoryTokenStore: TokenStoring, @unchecked Sendable {
    private let lock = NSLock()
    private var tokens: [UUID: String] = [:]

    func token(for mac: UUID) -> String? {
        lock.withLock { tokens[mac] }
    }

    func save(_ token: String, for mac: UUID) {
        lock.withLock { tokens[mac] = token }
    }

    func delete(for mac: UUID) {
        lock.withLock { tokens[mac] = nil }
    }
}
