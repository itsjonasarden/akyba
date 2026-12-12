import Foundation

// What the phone and Akyba on the Mac say to each other. The contract is
// docs/phone-protocol.md, defined in crates/akyba-core/src/phone/protocol.rs; this mirrors it.

/// What the phone asks of the Mac.
enum PhoneMessage: Equatable, Sendable {
    case hello(token: String)
    case pair(name: String)
    case list
    case attach(pane: String, cols: Int, rows: Int)
    case detach(pane: String)
    case resize(pane: String, cols: Int, rows: Int)
    case release(pane: String)
    case paste(pane: String, text: String)
    case answer(pane: String, allow: Bool)
    case fixCI(pane: String)
    case sendReviewComments(pane: String)
    case sendCheckFailure(pane: String, check: String)
    case newPane(repo: String, agent: Agent?)
    case registerPush(device: String?, activity: String?, activityStart: String?, key: String?)
    case away
    case here
}

extension PhoneMessage: Encodable {
    private enum Keys: String, CodingKey {
        case type, token, name, pane, cols, rows, text, allow, check, repo, agent
        case device, activity, key
        case activityStart = "activity_start"
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: Keys.self)
        switch self {
        case .hello(let token):
            try container.encode("hello", forKey: .type)
            try container.encode(token, forKey: .token)
        case .pair(let name):
            try container.encode("pair", forKey: .type)
            try container.encode(name, forKey: .name)
        case .list:
            try container.encode("list", forKey: .type)
        case .attach(let pane, let cols, let rows):
            try container.encode("attach", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(cols, forKey: .cols)
            try container.encode(rows, forKey: .rows)
        case .detach(let pane):
            try container.encode("detach", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .resize(let pane, let cols, let rows):
            try container.encode("resize", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(cols, forKey: .cols)
            try container.encode(rows, forKey: .rows)
        case .release(let pane):
            try container.encode("release", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .paste(let pane, let text):
            try container.encode("paste", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(text, forKey: .text)
        case .answer(let pane, let allow):
            try container.encode("answer", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(allow, forKey: .allow)
        case .fixCI(let pane):
            try container.encode("fix_ci", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .sendReviewComments(let pane):
            try container.encode("send_review_comments", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .sendCheckFailure(let pane, let check):
            try container.encode("send_check_failure", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(check, forKey: .check)
        case .newPane(let repo, let agent):
            try container.encode("new_pane", forKey: .type)
            try container.encode(repo, forKey: .repo)
            try container.encode(agent?.rawValue, forKey: .agent)
        case .registerPush(let device, let activity, let activityStart, let key):
            try container.encode("register_push", forKey: .type)
            try container.encodeIfPresent(device, forKey: .device)
            try container.encodeIfPresent(activity, forKey: .activity)
            try container.encodeIfPresent(activityStart, forKey: .activityStart)
            try container.encodeIfPresent(key, forKey: .key)
        case .away:
            try container.encode("away", forKey: .type)
        case .here:
            try container.encode("here", forKey: .type)
        }
    }
}

/// What the Mac tells the phone.
enum MacMessage: Equatable, Sendable {
    case welcome(mac: String)
    case paired(token: String)
    case refused
    case unpaired
    case panes(repos: [Repo], panes: [Pane])
    case attached(pane: String, cols: Int, rows: Int, yours: Bool)
    case resized(pane: String, cols: Int, rows: Int, yours: Bool)
    case closed(pane: String)
    case opened(pane: String)
    case failed(message: String)
    /// A message this app doesn't know: a newer Akyba. Ignored.
    case unknown
}

extension MacMessage: Decodable {
    private enum Keys: String, CodingKey {
        case type, mac, token, repos, panes, pane, cols, rows, yours, message
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Keys.self)
        switch try container.decode(String.self, forKey: .type) {
        case "welcome":
            self = .welcome(mac: try container.decode(String.self, forKey: .mac))
        case "paired":
            self = .paired(token: try container.decode(String.self, forKey: .token))
        case "refused":
            self = .refused
        case "unpaired":
            self = .unpaired
        case "panes":
            self = .panes(
                repos: try container.decode([Repo].self, forKey: .repos),
                panes: try container.decode([Pane].self, forKey: .panes)
            )
        case "attached":
            self = .attached(
                pane: try container.decode(String.self, forKey: .pane),
                cols: try container.decode(Int.self, forKey: .cols),
                rows: try container.decode(Int.self, forKey: .rows),
                yours: try container.decode(Bool.self, forKey: .yours)
            )
        case "resized":
            self = .resized(
                pane: try container.decode(String.self, forKey: .pane),
                cols: try container.decode(Int.self, forKey: .cols),
                rows: try container.decode(Int.self, forKey: .rows),
                yours: try container.decode(Bool.self, forKey: .yours)
            )
        case "closed":
            self = .closed(pane: try container.decode(String.self, forKey: .pane))
        case "opened":
            self = .opened(pane: try container.decode(String.self, forKey: .pane))
        case "failed":
            self = .failed(message: try container.decode(String.self, forKey: .message))
        default:
            self = .unknown
        }
    }
}

/// An agent Akyba knows.
enum Agent: String, Codable, Equatable, Sendable, CaseIterable {
    case claude
    case codex

    var displayName: String {
        switch self {
        case .claude: "Claude Code"
        case .codex: "Codex"
        }
    }
}

/// A repo open on the Mac.
struct Repo: Decodable, Equatable, Sendable, Identifiable {
    let id: String
    let name: String
}

/// One pane on the Mac.
struct Pane: Decodable, Equatable, Sendable, Identifiable {
    let id: String
    let repo: String
    let name: String
    let state: AgentState
    let agent: Agent?
    let waiting: Waiting?
    let details: Details
}

/// What a pane's agent is doing.
enum AgentState: String, Decodable, Equatable, Sendable {
    case shell
    case idle
    case working
    case needsYou = "needs_you"
    case yourTurn = "your_turn"
    case error

    init(from decoder: Decoder) throws {
        let value = try decoder.singleValueContainer().decode(String.self)
        self = AgentState(rawValue: value) ?? .idle
    }
}

/// What an agent waits for.
struct Waiting: Decodable, Equatable, Sendable {
    let kind: Kind
    let text: String

    enum Kind: String, Decodable, Equatable, Sendable {
        case permission
        case question
        case done
        case failed
    }
}

/// What the Mac shows beside a pane.
struct Details: Decodable, Equatable, Sendable {
    var ticket: Ticket?
    var pullRequest: PullRequest?
    var checks: [CheckRun] = []
    var reviewComments: Int = 0

    private enum Keys: String, CodingKey {
        case ticket
        case pullRequest = "pull_request"
        case checks
        case reviewComments = "review_comments"
    }

    init(ticket: Ticket? = nil, pullRequest: PullRequest? = nil, checks: [CheckRun] = [], reviewComments: Int = 0) {
        self.ticket = ticket
        self.pullRequest = pullRequest
        self.checks = checks
        self.reviewComments = reviewComments
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Keys.self)
        ticket = try container.decodeIfPresent(Ticket.self, forKey: .ticket)
        pullRequest = try container.decodeIfPresent(PullRequest.self, forKey: .pullRequest)
        checks = try container.decodeIfPresent([CheckRun].self, forKey: .checks) ?? []
        reviewComments = try container.decodeIfPresent(Int.self, forKey: .reviewComments) ?? 0
    }
}

struct Ticket: Decodable, Equatable, Sendable {
    let key: String
    let title: String
    let status: String
    let statusColor: String?
    let url: URL

    private enum CodingKeys: String, CodingKey {
        case key, title, status, url
        case statusColor = "status_color"
    }
}

struct PullRequest: Decodable, Equatable, Sendable {
    let number: Int
    let title: String
    let url: URL
    let state: String
    let checks: CheckState?
    let failed: [String]
    let preview: Preview?

    private enum CodingKeys: String, CodingKey {
        case number, title, url, state, checks, failed, preview
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        number = try container.decode(Int.self, forKey: .number)
        title = try container.decode(String.self, forKey: .title)
        url = try container.decode(URL.self, forKey: .url)
        state = try container.decode(String.self, forKey: .state)
        checks = try container.decodeIfPresent(CheckState.self, forKey: .checks)
        failed = try container.decodeIfPresent([String].self, forKey: .failed) ?? []
        preview = try container.decodeIfPresent(Preview.self, forKey: .preview)
    }
}

struct Preview: Decodable, Equatable, Sendable {
    let name: String
    let url: URL?
}

struct CheckRun: Decodable, Equatable, Sendable {
    let name: String
    let state: CheckState
}

enum CheckState: String, Decodable, Equatable, Sendable {
    case passed
    case running
    case failed
}
