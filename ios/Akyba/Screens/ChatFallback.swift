import Foundation

/// When a pane shows its agent's terminal instead of the conversation: only while the Mac hasn't sent
/// the conversation after a fair wait (an older Akyba never does). A long session can take the Mac a
/// while to read, so the conversation shows the moment it comes, also after the wait.
nonisolated enum ChatFallback {
    /// How long the conversation may take before the terminal shows meanwhile.
    static let wait: Duration = .seconds(20)

    static func showsTerminal(agent: Bool, arrived: Bool, waitedOut: Bool) -> Bool {
        agent && !arrived && waitedOut
    }
}
