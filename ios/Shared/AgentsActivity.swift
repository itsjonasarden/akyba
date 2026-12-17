import ActivityKit
import AppIntents
import Foundation

/// The Live Activity: how the agents on one Mac are doing, on the Lock Screen and in the Dynamic
/// Island, and the one that needs you most. Lives while agents work; ends when none does.
nonisolated struct AgentsActivity: ActivityAttributes {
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
        /// Whether it asks for a permission, which No and Yes answer; an error or a question with
        /// its own answers isn't. A Mac's push that doesn't say is taken as asking.
        var permission: Bool?
    }
}

nonisolated extension AgentsActivity.ContentState {
    /// Opens the pane the activity is about, on its Mac.
    func url(mac: String) -> URL? {
        focus.flatMap { PaneRequest(pane: $0.paneID, mac: mac).url }
    }

    /// The pane No and Yes answer, when one asks for a permission.
    var asking: AgentsActivity.Focus? {
        focus.flatMap { $0.needsYou && $0.permission ?? true ? $0 : nil }
    }

    /// What stands beside No and Yes: the name, and how many more. The orange square says the rest.
    var short: String {
        guard let focus else { return sentence }
        return needsYou > 1 ? String(localized: "\(focus.name) + \(needsYou - 1)") : focus.name
    }

    /// The whole activity in one short sentence: who needs you, else how many work and wait.
    var sentence: String {
        if let focus, focus.needsYou {
            return needsYou > 1 ? String(localized: "\(focus.name) and \(needsYou - 1) more need you") : String(localized: "\(focus.name) needs you")
        }
        if working > 0, yourTurn > 0 { return String(localized: "\(working) working, \(yourTurn) your turn") }
        // Inflected through AttributedString: a plain String keeps the markup as text.
        if working > 0 { return String(AttributedString(localized: "^[\(working) agent](inflect: true) working").characters) }
        if let focus { return String(localized: "\(focus.name): your turn") }
        return String(localized: "Nothing running")
    }

}

/// Answers the pane the Live Activity (or a notification) is about, from outside the app: Yes or No.
/// iOS runs it in the app, after the person unlocks; the app connects to the Mac and answers.
struct AnswerIntent: LiveActivityIntent {
    static let title: LocalizedStringResource = "Answer an agent"
    static let openAppWhenRun = false

    @Parameter(title: "Mac") var mac: String
    @Parameter(title: "Pane") var pane: String
    @Parameter(title: "Allow") var allow: Bool

    init() {}

    init(mac: String, pane: String, allow: Bool) {
        self.mac = mac
        self.pane = pane
        self.allow = allow
    }

    func perform() async throws -> some IntentResult {
        await Answering.answer(mac: mac, pane: pane, allow: allow)
        return .result()
    }
}

/// Where the app answers from outside: set by the app at launch; the widget never runs it.
enum Answering {
    @MainActor static var handler: ((String, String, Bool) async -> Void)?

    static func answer(mac: String, pane: String, allow: Bool) async {
        await handler?(mac, pane, allow)
    }
}
