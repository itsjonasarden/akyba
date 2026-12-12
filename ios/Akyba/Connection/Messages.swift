import Foundation

// What the phone and Akyba on the Mac say to each other. The contract is
// docs/phone-protocol.md, defined in crates/akyba-core/src/phone/protocol.rs; this mirrors it.

/// What the phone asks of the Mac.
nonisolated enum PhoneMessage: Equatable, Sendable {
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
    case choose(pane: String, key: String)
    /// A pane's changed files, uncommitted or since its branch left its base.
    case changes(pane: String, scope: ChangeScope)
    /// One file's diff.
    case diff(pane: String, path: String, scope: ChangeScope)
    /// A page of a pane's conversation: the newest with nil, else the page before `before`.
    case conversation(pane: String, before: String?)
    case away
    case here
}

nonisolated extension PhoneMessage: Encodable {
    private enum Keys: String, CodingKey {
        case type, token, name, pane, cols, rows, text, allow, check, repo, agent
        case device, activity, key, scope, path, before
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
        case .choose(let pane, let key):
            try container.encode("choose", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(key, forKey: .key)
        case .changes(let pane, let scope):
            try container.encode("changes", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(scope, forKey: .scope)
        case .diff(let pane, let path, let scope):
            try container.encode("diff", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(path, forKey: .path)
            try container.encode(scope, forKey: .scope)
        case .conversation(let pane, let before):
            try container.encode("conversation", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(before, forKey: .before)
        case .away:
            try container.encode("away", forKey: .type)
        case .here:
            try container.encode("here", forKey: .type)
        }
    }
}

/// What the Mac tells the phone.
nonisolated enum MacMessage: Equatable, Sendable {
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
    /// The agents' plan limits, as the Mac's status bar shows them.
    case usage([UsageLimit])
    case changes(Changes)
    case diff(FileDiff)
    case conversation(Conversation)
    /// A message this app doesn't know: a newer Akyba. Ignored.
    case unknown
}

nonisolated extension MacMessage: Decodable {
    private enum Keys: String, CodingKey {
        case type, mac, token, repos, panes, pane, cols, rows, yours, message, limits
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
        case "usage":
            self = .usage(try container.decode([UsageLimit].self, forKey: .limits))
        case "changes":
            self = .changes(try Changes(from: decoder))
        case "diff":
            self = .diff(try FileDiff(from: decoder))
        case "conversation":
            self = .conversation(try Conversation(from: decoder))
        default:
            self = .unknown
        }
    }
}

/// An agent Akyba knows.
nonisolated enum Agent: String, Codable, Equatable, Sendable, CaseIterable {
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
nonisolated struct Repo: Decodable, Equatable, Sendable, Identifiable {
    let id: String
    let name: String
}

/// One pane on the Mac.
nonisolated struct Pane: Decodable, Equatable, Sendable, Identifiable {
    let id: String
    let repo: String
    let name: String
    let state: AgentState
    let agent: Agent?
    let waiting: Waiting?
    let details: Details
}

/// What a pane's agent is doing.
nonisolated enum AgentState: String, Decodable, Equatable, Sendable {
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
nonisolated struct Waiting: Decodable, Equatable, Sendable {
    let kind: Kind
    let text: String
    /// The answers the agent shows, in its words and order; picked by their key.
    var choices: [Choice] = []

    struct Choice: Decodable, Equatable, Sendable, Hashable {
        let key: String
        let label: String
    }

    private enum CodingKeys: String, CodingKey {
        case kind, text, choices
    }

    init(kind: Kind, text: String, choices: [Choice] = []) {
        self.kind = kind
        self.text = text
        self.choices = choices
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        kind = try container.decode(Kind.self, forKey: .kind)
        text = try container.decode(String.self, forKey: .text)
        choices = try container.decodeIfPresent([Choice].self, forKey: .choices) ?? []
    }

    enum Kind: String, Decodable, Equatable, Sendable {
        case permission
        case question
        case done
        case failed
    }
}

/// What the Mac shows beside a pane.
nonisolated struct Details: Decodable, Equatable, Sendable {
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

nonisolated struct Ticket: Decodable, Equatable, Sendable {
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

nonisolated struct PullRequest: Decodable, Equatable, Sendable {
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

nonisolated struct Preview: Decodable, Equatable, Sendable {
    let name: String
    let url: URL?
}

nonisolated struct CheckRun: Decodable, Equatable, Sendable {
    let name: String
    let state: CheckState
}

nonisolated enum CheckState: String, Decodable, Equatable, Sendable {
    case passed
    case running
    case failed
}

/// Uncommitted changes, or everything since the branch left its base: the Changes tab's two views.
nonisolated enum ChangeScope: String, Codable, Equatable, Sendable {
    case uncommitted
    case branch
}

/// One limit of an agent's plan: its label as the Mac shows it ("Session", "Week"), how much is used,
/// and when it resets.
nonisolated struct UsageLimit: Decodable, Equatable, Sendable {
    let agent: Agent?
    let label: String
    /// Percent, 0 to 100.
    let used: Double
    let resetsAt: Date?

    private enum CodingKeys: String, CodingKey {
        case agent, label, used
        case resetsAt = "resets_at"
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        agent = try? container.decodeIfPresent(Agent.self, forKey: .agent)
        label = try container.decode(String.self, forKey: .label)
        used = try container.decode(Double.self, forKey: .used)
        resetsAt = try container.decodeIfPresent(Double.self, forKey: .resetsAt).map(Date.init(timeIntervalSince1970:))
    }
}

/// A pane's changed files.
nonisolated struct Changes: Decodable, Equatable, Sendable {
    let pane: String
    let scope: ChangeScope
    let branch: String?
    let files: [ChangedFile]
    /// More files changed than were sent.
    let truncated: Bool

    private enum CodingKeys: String, CodingKey {
        case pane, scope, branch, files, truncated
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        scope = try container.decodeIfPresent(ChangeScope.self, forKey: .scope) ?? .uncommitted
        branch = try container.decodeIfPresent(String.self, forKey: .branch)
        files = try container.decode([ChangedFile].self, forKey: .files)
        truncated = try container.decodeIfPresent(Bool.self, forKey: .truncated) ?? false
    }
}

nonisolated struct ChangedFile: Decodable, Equatable, Sendable, Identifiable {
    enum State: String, Decodable, Sendable {
        case added, modified, deleted, renamed, untracked
    }

    let path: String
    let state: State
    let added: Int
    let removed: Int
    /// Where a renamed file was.
    let from: String?
    let binary: Bool

    var id: String { path }

    private enum CodingKeys: String, CodingKey {
        case path, state, added, removed, from, binary
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        path = try container.decode(String.self, forKey: .path)
        state = (try? container.decode(State.self, forKey: .state)) ?? .modified
        added = try container.decodeIfPresent(Int.self, forKey: .added) ?? 0
        removed = try container.decodeIfPresent(Int.self, forKey: .removed) ?? 0
        from = try container.decodeIfPresent(String.self, forKey: .from)
        binary = try container.decodeIfPresent(Bool.self, forKey: .binary) ?? false
    }
}

/// One file's diff, in hunks.
nonisolated struct FileDiff: Decodable, Equatable, Sendable {
    let pane: String
    let path: String
    let scope: ChangeScope
    let hunks: [Hunk]
    let binary: Bool
    /// Cut at a hunk: the file changed more than was sent.
    let truncated: Bool

    struct Hunk: Decodable, Equatable, Sendable {
        let header: String
        let lines: [Line]
    }

    struct Line: Decodable, Equatable, Sendable {
        enum Kind: String, Decodable, Sendable {
            case context, added, removed
        }

        let kind: Kind
        let old: Int?
        let new: Int?
        let text: String
    }

    private enum CodingKeys: String, CodingKey {
        case pane, path, scope, hunks, binary, truncated
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        path = try container.decode(String.self, forKey: .path)
        scope = try container.decodeIfPresent(ChangeScope.self, forKey: .scope) ?? .uncommitted
        hunks = try container.decodeIfPresent([Hunk].self, forKey: .hunks) ?? []
        binary = try container.decodeIfPresent(Bool.self, forKey: .binary) ?? false
        truncated = try container.decodeIfPresent(Bool.self, forKey: .truncated) ?? false
    }
}

/// A page of a pane's conversation, oldest first.
nonisolated struct Conversation: Decodable, Equatable, Sendable {
    let pane: String
    let agent: Agent?
    let turns: [Turn]
    /// What to ask with for the page before this one; nil at the start.
    let earlier: String?
    /// Turns whose text was cut.
    let truncatedTurns: [String]

    struct Turn: Decodable, Equatable, Sendable, Identifiable {
        enum Who: String, Decodable, Sendable {
            case you, agent, tool
        }

        let id: String
        let who: Who
        let text: String
        let at: Date?

        private enum CodingKeys: String, CodingKey {
            case id, who, text, at
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            id = try container.decode(String.self, forKey: .id)
            who = (try? container.decode(Who.self, forKey: .who)) ?? .agent
            text = try container.decode(String.self, forKey: .text)
            at = try container.decodeIfPresent(Double.self, forKey: .at).map(Date.init(timeIntervalSince1970:))
        }
    }

    private enum CodingKeys: String, CodingKey {
        case pane, agent, turns, earlier
        case truncatedTurns = "truncated_turns"
    }

    init(pane: String, agent: Agent?, turns: [Turn], earlier: String?, truncatedTurns: [String]) {
        self.pane = pane
        self.agent = agent
        self.turns = turns
        self.earlier = earlier
        self.truncatedTurns = truncatedTurns
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        agent = try? container.decodeIfPresent(Agent.self, forKey: .agent)
        turns = try container.decodeIfPresent([Turn].self, forKey: .turns) ?? []
        earlier = try container.decodeIfPresent(String.self, forKey: .earlier)
        truncatedTurns = try container.decodeIfPresent([String].self, forKey: .truncatedTurns) ?? []
    }
}
