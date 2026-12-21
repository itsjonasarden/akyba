import Foundation

/// A pane to open from outside the app: a notification's tap, a Live Activity's, or a No that goes
/// on in the app. Its link is `akyba://pane/<pane>?mac=<name>`; a link without the Mac is about the
/// only one, or the first.
nonisolated struct PaneRequest: Equatable, Sendable {
    let pane: String
    /// The Mac's name, as it says it (`welcome`), or nil.
    let mac: String?

    init(pane: String, mac: String?) {
        self.pane = pane
        self.mac = mac.flatMap { $0.isEmpty ? nil : $0 }
    }

    init?(_ url: URL) {
        guard url.scheme == "akyba", url.host == "pane", url.pathComponents.count > 1, let pane = url.pathComponents.last else { return nil }
        let mac = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "mac" }?.value
        self.init(pane: pane, mac: mac)
    }

    var url: URL? {
        var parts = URLComponents()
        parts.scheme = "akyba"
        parts.host = "pane"
        parts.path = "/" + pane
        if let mac { parts.queryItems = [URLQueryItem(name: "mac", value: mac)] }
        return parts.url
    }

    /// The assistant it's about, when it isn't a pane: its notifications carry `assistant:<id>` where a
    /// pane's id would be.
    var assistant: String? {
        pane.hasPrefix("assistant:") ? String(pane.dropFirst("assistant:".count)) : nil
    }

    /// What to do with it on its Mac's page: wait while the Mac hasn't sent its panes (it may still
    /// be connecting), open it, or say it's gone. `panes` are the assistants' ids for one of them.
    enum Outcome: Equatable {
        case wait, open, gone
    }

    func outcome(listed: Bool, panes: [String]) -> Outcome {
        if panes.contains(assistant ?? pane) { return .open }
        return listed ? .gone : .wait
    }
}
