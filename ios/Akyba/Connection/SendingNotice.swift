import Foundation

/// Said once, before the first thing this device sends a real Mac: that messages and files go to that
/// Mac, and from there to whoever makes the agent. The demo Mac sends nothing anywhere, so it asks nothing.
@MainActor @Observable
final class SendingNotice {
    private enum Constants {
        static let acceptedKey = "sendingNoticeAccepted"
    }

    @ObservationIgnored private let defaults: UserDefaults
    /// What waits for the answer, in order: a message, files dropped together.
    @ObservationIgnored private var waiting: [() -> Void] = []

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
    }

    func isNeeded(for mac: SavedMac) -> Bool {
        !mac.isDemo && !defaults.bool(forKey: Constants.acceptedKey)
    }

    /// Does it now when nothing needs saying; else keeps it and asks with `ask`.
    func before(sendingTo mac: SavedMac, ask: () -> Void, send: @escaping () -> Void) {
        guard isNeeded(for: mac) else { return send() }
        waiting.append(send)
        ask()
    }

    /// Says where messages go, in Akyba's own question.
    func ask(with menus: Menus) {
        menus.confirm(
            String(localized: "Where your messages go"),
            words: String(localized: "Messages and files go to your own Mac. Your agent there may send them to its provider (Anthropic, OpenAI or Google), under your own account with them."),
            action: String(localized: "Continue"), destructive: false,
            cancelled: cancel, run: accept
        )
    }

    /// Understood: what waited goes, and it isn't said again.
    func accept() {
        defaults.set(true, forKey: Constants.acceptedKey)
        let sends = waiting
        waiting = []
        for send in sends { send() }
    }

    /// Not now: nothing goes, and it's said again next time.
    func cancel() {
        waiting = []
    }
}
