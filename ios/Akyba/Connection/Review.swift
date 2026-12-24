import Foundation

/// A pane's branch read as a review (`review`): what it goes into, its files with what's ticked,
/// the lines of code left to read, the author's turns and the commits none of them made, the
/// comments for the agent and what a second agent's review found. The Mac's Review page reads the
/// same state, so the two always agree. With `commit`, the files are that one commit's.
nonisolated struct Review: Decodable, Equatable, Sendable {
    let pane: String
    let scope: ChangeScope
    let branch: String
    let base: String
    var pullRequest: Int?
    var files: [File]
    /// Lines of code not ticked yet, and all of them: tests, generated files and lock files don't count.
    var left: Int
    var total: Int
    var turns: [Turn]
    /// The commits no kept turn made: every commit past the base on a branch without turns.
    var commits: [Commit]
    var comments: [Comment]
    var findings: [Finding]
    /// The turn the review was last marked looked at.
    var lastLooked: Int?
    /// The commit whose files these are, when one was asked for.
    var commit: String?

    private enum CodingKeys: String, CodingKey {
        case pane, scope, branch, base, files, left, total, turns, commits, comments, findings, commit
        case pullRequest = "pull_request"
        case lastLooked = "last_looked"
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        scope = (try? container.decode(ChangeScope.self, forKey: .scope)) ?? .branch
        branch = try container.decodeIfPresent(String.self, forKey: .branch) ?? ""
        base = try container.decodeIfPresent(String.self, forKey: .base) ?? ""
        pullRequest = try? container.decodeIfPresent(Int.self, forKey: .pullRequest)
        files = try container.decodeIfPresent([File].self, forKey: .files) ?? []
        left = try container.decodeIfPresent(Int.self, forKey: .left) ?? 0
        total = try container.decodeIfPresent(Int.self, forKey: .total) ?? 0
        turns = try container.decodeIfPresent([Turn].self, forKey: .turns) ?? []
        commits = try container.decodeIfPresent([Commit].self, forKey: .commits) ?? []
        comments = try container.decodeIfPresent([Comment].self, forKey: .comments) ?? []
        findings = try container.decodeIfPresent([Finding].self, forKey: .findings) ?? []
        lastLooked = try? container.decodeIfPresent(Int.self, forKey: .lastLooked)
        commit = try container.decodeIfPresent(String.self, forKey: .commit)
    }

    /// What's in To send, not sent yet.
    var toSend: [Comment] { comments.filter { $0.delivery == .queued } }

    /// To send's groups, as the Mac's: what's still to send and what waits for a busy agent, oldest
    /// first, and what the agent was given, newest first. A comment waiting for its agent isn't sent
    /// yet, so it's never among the sent.
    var toSendGroups: (queued: [Comment], waiting: [Comment], sent: [Comment]) {
        (toSend, comments.filter { $0.delivery == .waiting }, comments.filter { $0.delivery == .sent }.reversed())
    }

    /// The code, read first; the tests, generated files and lock files are folded away after it.
    var codeFiles: [File] { files.filter(\.counted) }
    var foldedFiles: [File] { files.filter { !$0.counted } }

    /// A group of files at the bottom of the file list, left out of what's left to read, as the
    /// Mac's `file_list::Group`.
    enum FileGroup: String, CaseIterable, Sendable {
        case tests, generated

        var label: String {
            switch self {
            case .tests: String(localized: "Tests")
            case .generated: String(localized: "Generated")
            }
        }
    }

    /// One row of the file list, as the Mac's `file_list::Row`.
    enum FileRow: Equatable, Identifiable {
        /// A file; `quiet` for one in a group: faint, with no tick.
        case file(File, quiet: Bool)
        /// A group's header: how many files, what they add and remove together, and whether they show.
        case group(FileGroup, files: Int, added: Int, removed: Int, open: Bool)

        var id: String {
            switch self {
            case .file(let file, _): "file:" + file.path
            case .group(let group, _, _, _, _): "group:" + group.rawValue
            }
        }
    }

    /// The files in the list's order, folded or not: the code sorted by path, then the tests, then
    /// the generated files, each sorted by path, as the Mac's `file_list::order`.
    var orderedFiles: [File] {
        let rank = { (file: File) -> Int in
            switch file.group {
            case nil: 0
            case .tests: 1
            case .generated: 2
            }
        }
        return files.sorted { a, b in
            if rank(a) != rank(b) { return rank(a) < rank(b) }
            let (lowerA, lowerB) = (a.path.lowercased(), b.path.lowercased())
            return lowerA != lowerB ? lowerA < lowerB : a.path < b.path
        }
    }

    /// The file list's rows, as the Mac's `file_list::rows`: the code flat, then each group under its
    /// header. `opened` holds the groups a person opened or closed; the rest are closed, unless the
    /// tests and generated files are all that changed.
    func fileRows(opened: [FileGroup: Bool]) -> [FileRow] {
        let ordered = orderedFiles
        let onlyGroups = !files.contains(where: \.counted)
        var rows: [FileRow] = ordered.filter(\.counted).map { .file($0, quiet: false) }
        for group in FileGroup.allCases {
            let members = ordered.filter { $0.group == group }
            guard !members.isEmpty else { continue }
            let open = opened[group] ?? onlyGroups
            rows.append(.group(group, files: members.count, added: members.reduce(0) { $0 + $1.added }, removed: members.reduce(0) { $0 + $1.removed }, open: open))
            if open { rows += members.map { .file($0, quiet: true) } }
        }
        return rows
    }

    /// The most characters a count at a row's end takes, "+9999" up to "+1000k", as the Mac's
    /// `file_list::COUNT_WIDTH`.
    static let countWidth = 6

    /// A number of lines as a row shows it: whole up to 9999, then in thousands, "12k".
    static func figure(_ lines: Int) -> String {
        lines >= 10_000 ? "\((lines + 500) / 1000)k" : String(lines)
    }

    /// Lines added as a row shows them: "+412", or a bare "0" for none.
    static func added(_ lines: Int) -> String { lines == 0 ? "0" : "+" + figure(lines) }

    /// Lines removed as a row shows them: "−88" with a true minus, or a bare "0" for none.
    static func removed(_ lines: Int) -> String { lines == 0 ? "0" : "\u{2212}" + figure(lines) }

    /// The comments on a file, To send and sent, in the order they were written.
    func comments(on path: String) -> [Comment] {
        comments.filter { $0.path == path && $0.delivery != .addressed }
    }

    /// What the second agent found in a file that's still to decide on or in To send.
    func findings(on path: String) -> [Finding] {
        findings.filter { $0.path == path && $0.state != .dismissed }
    }

    /// The review with `path` ticked or not, as it will be once the Mac has it, so the tick shows
    /// at once.
    func marking(_ path: String, reviewed: Bool) -> Review {
        var marked = self
        guard let index = marked.files.firstIndex(where: { $0.path == path }) else { return self }
        marked.files[index].reviewed = reviewed
        marked.left = marked.files.filter { $0.counted && !$0.reviewed }.reduce(0) { $0 + $1.added + $1.removed }
        return marked
    }
}

nonisolated extension Review {
    /// One file of the review.
    struct File: Decodable, Equatable, Sendable, Identifiable {
        enum Kind: String, Decodable, Sendable { case code, test, generated, lockfile }
        enum Status: String, Decodable, Sendable { case added, modified, deleted, moved }

        let path: String
        /// Where a moved file was.
        var from: String?
        var kind: Kind
        var status: Status
        var added: Int
        var removed: Int
        var reviewed: Bool

        var id: String { path }
        /// Counted in the lines left.
        var counted: Bool { kind == .code }
        /// The group it's listed in; none for code. A lock file is made by a tool, so it's generated.
        var group: FileGroup? {
            switch kind {
            case .code: nil
            case .test: .tests
            case .generated, .lockfile: .generated
            }
        }
        var name: String { (path as NSString).lastPathComponent }
        /// The folder it's in, or nothing at the top.
        var folder: String? {
            let folder = (path as NSString).deletingLastPathComponent
            return folder.isEmpty ? nil : folder
        }

        private enum CodingKeys: String, CodingKey { case path, from, kind, status, added, removed, reviewed }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            path = try container.decode(String.self, forKey: .path)
            from = try container.decodeIfPresent(String.self, forKey: .from)
            // A kind a newer Mac knows is counted, as code is: better read than hidden.
            kind = (try? container.decode(Kind.self, forKey: .kind)) ?? .code
            status = (try? container.decode(Status.self, forKey: .status)) ?? .modified
            added = try container.decodeIfPresent(Int.self, forKey: .added) ?? 0
            removed = try container.decodeIfPresent(Int.self, forKey: .removed) ?? 0
            reviewed = try container.decodeIfPresent(Bool.self, forKey: .reviewed) ?? false
        }
    }

    /// One of the author agent's turns on the branch.
    struct Turn: Decodable, Equatable, Sendable, Identifiable {
        let number: Int
        var agent: Agent?
        var ended: Date
        var asked: String?
        var files: Int

        var id: Int { number }

        private enum CodingKeys: String, CodingKey { case number, agent, ended, asked, files }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            number = try container.decode(Int.self, forKey: .number)
            agent = (try? container.decodeIfPresent(String.self, forKey: .agent)).flatMap { $0.flatMap(Agent.init(rawValue:)) }
            ended = Date(timeIntervalSince1970: try container.decodeIfPresent(Double.self, forKey: .ended) ?? 0)
            asked = try container.decodeIfPresent(String.self, forKey: .asked)
            files = try container.decodeIfPresent(Int.self, forKey: .files) ?? 0
        }
    }

    /// A commit on the branch that no kept turn made.
    struct Commit: Decodable, Equatable, Sendable, Identifiable {
        let hash: String
        /// The first line of its message.
        var subject: String
        var time: Date
        var files: Int
        var added: Int
        var removed: Int

        var id: String { hash }
        var shortHash: String { String(hash.prefix(7)) }

        private enum CodingKeys: String, CodingKey { case hash, subject, time, files, added, removed }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            hash = try container.decode(String.self, forKey: .hash)
            subject = try container.decodeIfPresent(String.self, forKey: .subject) ?? ""
            time = Date(timeIntervalSince1970: try container.decodeIfPresent(Double.self, forKey: .time) ?? 0)
            files = try container.decodeIfPresent(Int.self, forKey: .files) ?? 0
            added = try container.decodeIfPresent(Int.self, forKey: .added) ?? 0
            removed = try container.decodeIfPresent(Int.self, forKey: .removed) ?? 0
        }
    }

    /// A comment for the agent.
    struct Comment: Decodable, Equatable, Sendable, Identifiable {
        enum Author: String, Decodable, Sendable { case you, github, finding }
        enum Anchor: String, Decodable, Sendable { case lines, file, commit, turn, note }
        /// In To send; sent, its agent still busy; pasted; or a later turn changed its lines.
        enum Delivery: String, Decodable, Sendable { case queued, waiting, sent, addressed }

        let id: String
        var author: Author
        /// The GitHub login, or the agent whose review found it.
        var by: String?
        var anchor: Anchor
        var path: String?
        var line: Int?
        var end: Int?
        var removed: Bool
        var commit: String?
        var turn: Int?
        var text: String
        var delivery: Delivery
        /// The agent it waits for or was sent to.
        var to: Agent?

        private enum CodingKeys: String, CodingKey { case id, author, by, anchor, path, line, end, removed, commit, turn, text, delivery, to }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            id = try container.decode(String.self, forKey: .id)
            author = (try? container.decode(Author.self, forKey: .author)) ?? .you
            by = try container.decodeIfPresent(String.self, forKey: .by)
            anchor = (try? container.decode(Anchor.self, forKey: .anchor)) ?? .note
            path = try container.decodeIfPresent(String.self, forKey: .path)
            line = try container.decodeIfPresent(Int.self, forKey: .line)
            end = try container.decodeIfPresent(Int.self, forKey: .end)
            removed = try container.decodeIfPresent(Bool.self, forKey: .removed) ?? false
            commit = try container.decodeIfPresent(String.self, forKey: .commit)
            turn = try container.decodeIfPresent(Int.self, forKey: .turn)
            text = try container.decodeIfPresent(String.self, forKey: .text) ?? ""
            // A state a newer Mac knows is at least on its way.
            delivery = (try? container.decode(Delivery.self, forKey: .delivery)) ?? .sent
            to = (try? container.decodeIfPresent(String.self, forKey: .to)).flatMap { $0.flatMap(Agent.init(rawValue:)) }
        }

        /// Where it points, in a few words: "upload.ts:5", "upload.ts", "Turn 2".
        var place: String {
            let file = path.map { ($0 as NSString).lastPathComponent }
            switch anchor {
            case .lines: return [file, line.map(String.init)].compactMap { $0 }.joined(separator: ":")
            case .file: return file ?? ""
            case .commit: return String((commit ?? "").prefix(7))
            case .turn: return turn.map { String(localized: "Turn \($0)") } ?? ""
            case .note: return String(localized: "The whole change")
            }
        }
    }

    /// Something a second agent's review found.
    struct Finding: Decodable, Equatable, Sendable, Identifiable {
        enum Severity: String, Decodable, Sendable { case high, medium, low }
        enum Confidence: String, Decodable, Sendable {
            case proven
            case worthChecking = "worth_checking"
        }
        enum State: String, Decodable, Sendable { case open, queued, dismissed }

        let id: String
        var agent: Agent?
        var path: String
        var line: Int
        var severity: Severity
        var confidence: Confidence
        var headline: String
        var scenario: String
        var state: State
        var reason: String?

        private enum CodingKeys: String, CodingKey { case id, agent, path, line, severity, confidence, headline, scenario, state, reason }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            id = try container.decode(String.self, forKey: .id)
            agent = (try? container.decodeIfPresent(String.self, forKey: .agent)).flatMap { $0.flatMap(Agent.init(rawValue:)) }
            path = try container.decode(String.self, forKey: .path)
            line = try container.decodeIfPresent(Int.self, forKey: .line) ?? 0
            severity = (try? container.decode(Severity.self, forKey: .severity)) ?? .medium
            confidence = (try? container.decode(Confidence.self, forKey: .confidence)) ?? .worthChecking
            headline = try container.decodeIfPresent(String.self, forKey: .headline) ?? ""
            scenario = try container.decodeIfPresent(String.self, forKey: .scenario) ?? ""
            state = (try? container.decode(State.self, forKey: .state)) ?? .open
            reason = try container.decodeIfPresent(String.self, forKey: .reason)
        }
    }

    /// What the phone does to a finding: into To send, or away for good.
    enum FindingAction: String, Encodable, Equatable, Sendable {
        case send, dismiss
    }
}
