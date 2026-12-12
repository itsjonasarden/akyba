import ActivityKit
import Foundation

/// The Live Activity: how the agents on one Mac are doing, on the Lock Screen and in the Dynamic
/// Island, and the one that needs you most.
struct AgentsActivity: ActivityAttributes {
    /// The Mac's name.
    let mac: String

    struct ContentState: Codable, Hashable, Sendable {
        var needsYou: Int
        var working: Int
        var yourTurn: Int
        /// The pane that needs you (else the latest your-turn one), to show and to open.
        var focus: Focus?
    }

    struct Focus: Codable, Hashable, Sendable {
        let paneID: String
        let name: String
        /// What it waits for, in words; empty when it says nothing.
        let text: String
        let needsYou: Bool
    }
}

extension AgentsActivity.ContentState {
    /// A one-line summary: "1 needs you · 2 working".
    var summary: String {
        var parts: [String] = []
        if needsYou > 0 { parts.append(String(localized: "\(needsYou) needs you")) }
        if working > 0 { parts.append(String(localized: "\(working) working")) }
        if yourTurn > 0 { parts.append(String(localized: "\(yourTurn) your turn")) }
        return parts.isEmpty ? String(localized: "No agents running") : parts.joined(separator: " · ")
    }

    /// Opens the pane the activity is about.
    var url: URL? {
        focus.flatMap { URL(string: "akyba://pane/\($0.paneID)") }
    }
}
