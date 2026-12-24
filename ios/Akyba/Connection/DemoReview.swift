import Foundation

/// The demo Mac's review of its first pane's branch: four files, two of the agent's turns and a
/// commit made by hand, a comment from GitHub, one sent before and one waiting for the busy agent,
/// and two findings of a second agent, changed by what's done on the phone the way a real Mac
/// changes its saved review.
nonisolated struct DemoReview {
    private struct Comment {
        let id: String
        var author = "you"
        var by: String?
        let path: String
        var line: Int?
        var removed = false
        let text: String
        var delivery = "queued"
        /// The finding it came from.
        var finding: String?
    }

    private struct Finding {
        let id: String
        let path: String
        let line: Int
        let severity: String
        let confidence: String
        let headline: String
        let scenario: String
        var state = "open"
        var reason: String?
    }

    /// What the files are and what each changed, with their lines.
    private static var files: [(path: String, kind: String, status: String, lines: [[String: Any]])] { [
        ("src/upload.ts", "code", "modified", [
            line("context", 1, 1, "import { send } from './send'"),
            line("added", nil, 2, "import { retry } from './retry'"),
            line("context", 2, 3, ""),
            line("context", 3, 4, "export async function upload(file: File) {"),
            line("removed", 4, nil, "  return send(file)"),
            line("added", nil, 5, "  const sent = await retry(() => send(file), 3)"),
            line("added", nil, 6, "  if (!sent) {"),
            line("added", nil, 7, "    return"),
            line("added", nil, 8, "  }"),
            line("added", nil, 9, "  return sent"),
            line("context", 5, 10, "}"),
        ]),
        ("src/retry.ts", "code", "added", [
            "export async function retry<T>(work: () => Promise<T>, tries: number) {",
            "  for (let attempt = 1; attempt <= tries; attempt++) {",
            "    try {",
            "      return await work()",
            "    } catch {",
            "      await wait(attempt * 200)",
            "    }",
            "  }",
            "  return undefined",
            "}",
        ].enumerated().map { line("added", nil, $0.offset + 1, $0.element) }),
        ("tests/upload.test.ts", "test", "added", [
            "test('an upload is tried three times', async () => {",
            "  const send = failing(2)",
            "  await upload(file, send)",
            "  expect(send.calls).toBe(3)",
            "})",
        ].enumerated().map { line("added", nil, $0.offset + 1, $0.element) }),
        ("pnpm-lock.yaml", "lockfile", "modified", [
            line("removed", 1, nil, "lockfileVersion: '9.0'"),
            line("added", nil, 1, "lockfileVersion: '9.1'"),
        ]),
    ] }

    private var reviewed: Set<String> = []
    private var comments: [Comment] = [
        Comment(id: "c1", author: "github", by: "sam-acme", path: "src/upload.ts", line: 5, text: String(localized: "Could the wait grow each time?")),
        Comment(id: "c2", path: "src/retry.ts", line: 9, text: String(localized: "Say why it gave up."), delivery: "sent"),
        Comment(id: "c3", path: "src/upload.ts", line: 9, text: String(localized: "Return what send() gave back."), delivery: "waiting"),
    ]
    private var findings: [Finding] = [
        Finding(id: "f1", path: "src/upload.ts", line: 7, severity: "high", confidence: "proven",
                headline: String(localized: "A failed upload is never reported"),
                scenario: String(localized: "send() fails three times, upload() returns undefined, and the page says it uploaded.")),
        Finding(id: "f2", path: "src/retry.ts", line: 6, severity: "medium", confidence: "worth_checking",
                headline: String(localized: "The first retry starts at once after a timeout"),
                scenario: String(localized: "A request that timed out after 30 seconds is tried again 200 ms later.")),
    ]
    private var counter = 3

    /// The commit no turn made: the lock file, bumped by hand.
    private static let byHand = "4e1d2a9c7b3f8e6d5a4c3b2a1f0e9d8c7b6a5f4e"
    private static let byHandFiles: Set<String> = ["pnpm-lock.yaml"]

    /// The review as the demo Mac sends it; with `commit`, the files of that commit.
    func message(pane: String, scope: ChangeScope, commit: String? = nil) -> [String: Any] {
        let files = Self.files.filter { commit == nil || Self.byHandFiles.contains($0.path) }.map { file -> [String: Any] in
            let added = file.lines.filter { $0["kind"] as? String == "added" }.count
            let removed = file.lines.filter { $0["kind"] as? String == "removed" }.count
            return ["path": file.path, "kind": file.kind, "status": file.status, "added": added, "removed": removed, "reviewed": reviewed.contains(file.path)]
        }
        let counted = files.filter { $0["kind"] as? String == "code" }
        let lines = { (file: [String: Any]) in (file["added"] as? Int ?? 0) + (file["removed"] as? Int ?? 0) }
        let now = Date().timeIntervalSince1970
        var message: [String: Any] = [
            "type": "review", "pane": pane, "scope": scope.rawValue, "branch": "abc-123-retry-uploads", "base": "main", "pull_request": 166,
            "files": files,
            "left": counted.filter { $0["reviewed"] as? Bool != true }.map(lines).reduce(0, +),
            "total": counted.map(lines).reduce(0, +),
            "turns": [
                ["number": 1, "agent": "claude", "ended": now - 3_600, "asked": String(localized: "Retry failed uploads three times"), "files": 3],
                ["number": 2, "agent": "claude", "ended": now - 600, "asked": String(localized: "Wait a little between tries"), "files": 1],
            ],
            "commits": [
                ["hash": Self.byHand, "subject": String(localized: "Bump the lock file"), "time": now - 1_800, "files": 1, "added": 1, "removed": 1],
            ],
            "comments": comments.map { comment -> [String: Any] in
                var row: [String: Any] = ["id": comment.id, "author": comment.author, "anchor": comment.line == nil ? "file" : "lines", "path": comment.path, "text": comment.text, "delivery": comment.delivery]
                if let by = comment.by { row["by"] = by }
                if comment.delivery == "waiting" || comment.delivery == "sent" { row["to"] = "claude" }
                if let line = comment.line { row["line"] = line; row["end"] = line }
                if comment.removed { row["removed"] = true }
                return row
            },
            "findings": findings.map { finding -> [String: Any] in
                var row: [String: Any] = ["id": finding.id, "agent": "codex", "path": finding.path, "line": finding.line, "severity": finding.severity,
                                          "confidence": finding.confidence, "headline": finding.headline, "scenario": finding.scenario, "state": finding.state]
                if let reason = finding.reason { row["reason"] = reason }
                return row
            },
            "last_looked": 1,
        ]
        if let commit { message["commit"] = commit }
        return message
    }

    /// A file's diff, for one of the review's files, or of the commit's.
    func diff(pane: String, path: String, scope: ChangeScope, commit: String? = nil) -> [String: Any]? {
        guard commit == nil || Self.byHandFiles.contains(path), let file = Self.files.first(where: { $0.path == path }) else { return nil }
        let first = file.lines.first
        let header = "@@ -\(first?["old"] as? Int ?? 0) +\(first?["new"] as? Int ?? 0) @@"
        var diff: [String: Any] = ["type": "diff", "pane": pane, "path": path, "scope": scope.rawValue, "binary": false, "truncated": false,
                                   "hunks": [["header": header, "lines": file.lines]]]
        if let commit { diff["commit"] = commit }
        return diff
    }

    mutating func comment(path: String, line: Int?, removed: Bool, text: String) {
        counter += 1
        comments.append(Comment(id: "c\(counter)", path: path, line: line, removed: removed, text: text))
    }

    mutating func remove(_ id: String) {
        comments.removeAll { $0.id == id && $0.delivery == "queued" }
        for index in findings.indices where findings[index].state == "queued" && !comments.contains(where: { $0.finding == findings[index].id }) {
            findings[index].state = "open"
        }
    }

    mutating func mark(_ path: String, reviewed: Bool) {
        if reviewed { self.reviewed.insert(path) } else { self.reviewed.remove(path) }
    }

    mutating func finding(_ id: String, action: Review.FindingAction, reason: String?) {
        guard let index = findings.firstIndex(where: { $0.id == id }) else { return }
        switch action {
        case .send:
            guard findings[index].state != "queued" else { return }
            counter += 1
            let found = findings[index]
            comments.append(Comment(id: "c\(counter)", author: "finding", by: "codex", path: found.path, line: found.line, text: found.headline + "\n" + found.scenario, finding: id))
            findings[index].state = "queued"
        case .dismiss:
            comments.removeAll { $0.finding == id && $0.delivery == "queued" }
            findings[index].state = "dismissed"
            findings[index].reason = reason
        }
    }

    /// Sends To send: true when there was something in it.
    mutating func send() -> Bool {
        guard comments.contains(where: { $0.delivery == "queued" }) else { return false }
        for index in comments.indices where comments[index].delivery == "queued" {
            comments[index].delivery = "sent"
        }
        return true
    }

    private static func line(_ kind: String, _ old: Int?, _ new: Int?, _ text: String) -> [String: Any] {
        ["kind": kind, "old": old.map { $0 as Any } ?? NSNull(), "new": new.map { $0 as Any } ?? NSNull(), "text": text]
    }
}
