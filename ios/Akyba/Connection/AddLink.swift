import Foundation

/// What a Mac's QR code says: `akyba://add?host=…&port=7377&name=…&code=…`. Where the Mac is on
/// the tailnet, what it's called, and a one-time code that allows this phone without asking.
nonisolated struct AddLink: Equatable, Sendable {
    let host: String
    let port: Int
    let name: String
    let code: String?

    /// `host:port`, as a saved Mac keeps it.
    var address: String { "\(host):\(port)" }

    init?(_ url: URL) {
        guard url.scheme == "akyba", url.host == "add",
              let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems else { return nil }
        func value(_ key: String) -> String? {
            items.first { $0.name == key }?.value?.trimmingCharacters(in: .whitespaces).nilIfEmpty
        }
        // Only a name, never a path or another scheme: it becomes a ws:// address.
        guard let host = value("host"), host.allSatisfy({ $0.isLetter || $0.isNumber || ".-:".contains($0) }) else { return nil }
        self.host = host
        port = value("port").flatMap(Int.init).flatMap { (1...65535).contains($0) ? $0 : nil } ?? 7377
        name = value("name") ?? host.split(separator: ".").first.map(String.init) ?? host
        code = value("code")
    }

    init?(_ text: String) {
        guard let url = URL(string: text) else { return nil }
        self.init(url)
    }
}

private extension String {
    nonisolated var nilIfEmpty: String? { isEmpty ? nil : self }
}
