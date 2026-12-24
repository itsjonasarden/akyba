import Foundation
import Testing
@testable import Akyba

/// The review's messages as docs/phone-protocol.md shows them and the Rust side reads them.
struct ReviewTests {
    /// The review exactly as the Mac writes it, every file kind and status, anchor, author, delivery
    /// and finding state in it: akyba-core's `the_phones_fixture_is_the_review_the_mac_sends` fails
    /// when this file falls behind what the Mac sends.
    private static func macReview() throws -> Data {
        try Data(contentsOf: URL(fileURLWithPath: #filePath).deletingLastPathComponent().appending(path: "Fixtures/review.json"))
    }

    private func read(_ json: String) throws -> MacMessage {
        try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8))
    }

    private func review() throws -> Review {
        guard case .review(let review) = try JSONDecoder().decode(MacMessage.self, from: Self.macReview()) else {
            throw CocoaError(.coderReadCorrupt)
        }
        return review
    }

    @Test func readsTheReviewAsTheMacWritesIt() throws {
        let review = try review()
        #expect(review.pane == "4294967297-2")
        #expect(review.scope == .branch)
        #expect(review.branch == "abc-123-retry-uploads")
        #expect(review.base == "main")
        #expect(review.pullRequest == 166)
        #expect(review.left == 3 && review.total == 5)
        #expect(review.lastLooked == 1)

        #expect(review.files.map(\.path) == ["src/upload.ts", "tests/upload.test.ts", "src/api.generated.ts", "src/retry.ts", "pnpm-lock.yaml"])
        #expect(review.files.map(\.kind) == [.code, .test, .generated, .code, .lockfile])
        #expect(review.files.map(\.status) == [.modified, .added, .deleted, .moved, .modified])
        #expect(review.files.map(\.added) == [2, 2, 0, 1, 1])
        #expect(review.files.map(\.removed) == [1, 0, 1, 1, 1])
        #expect(review.files.map(\.reviewed) == [false, false, false, true, false])
        #expect(review.files.map(\.from) == [nil, nil, nil, "src/backoff.ts", nil])
        #expect(review.codeFiles.map(\.path) == ["src/upload.ts", "src/retry.ts"])
        #expect(review.foldedFiles.map(\.path) == ["tests/upload.test.ts", "src/api.generated.ts", "pnpm-lock.yaml"])

        #expect(review.turns.map(\.number) == [1, 2])
        #expect(review.turns.map(\.agent) == [.claude, .antigravity])
        #expect(review.turns.map(\.ended) == [Date(timeIntervalSince1970: 1_798_000_600), Date(timeIntervalSince1970: 1_798_001_200)])
        #expect(review.turns.map(\.asked) == ["Retry failed uploads", nil])
        #expect(review.turns.map(\.files) == [2, 1])
        // The commit no turn made, listed under Commits.
        #expect(review.commits.map(\.hash) == ["c0ffee1234567890c0ffee1234567890c0ffee12"])
        #expect(review.commits.map(\.shortHash) == ["c0ffee1"])
        #expect(review.commits.map(\.subject) == ["Bump the lock file"])
        #expect(review.commits.map(\.time) == [Date(timeIntervalSince1970: 1_798_000_900)])
        #expect(review.commits.map(\.files) == [1])
        #expect(review.commits.map(\.added) == [1] && review.commits.map(\.removed) == [1])
        #expect(review.commit == nil)

        let comments = review.comments
        #expect(comments.map(\.id) == ["c1", "c2", "c3", "c4", "c5", "c6", "c7"])
        #expect(comments.map(\.author) == [.you, .github, .finding, .you, .you, .you, .you])
        #expect(comments.map(\.by) == [nil, "sam-acme", "codex", nil, nil, nil, nil])
        #expect(comments.map(\.anchor) == [.lines, .lines, .lines, .file, .commit, .turn, .note])
        #expect(comments.map(\.path) == ["src/upload.ts", "src/upload.ts", "src/upload.ts", "tests/upload.test.ts", nil, nil, nil])
        #expect(comments.map(\.line) == [3, 2, 4, nil, nil, nil, nil])
        #expect(comments.map(\.end) == [4, 2, 4, nil, nil, nil, nil])
        #expect(comments.map(\.removed) == [false, true, false, false, false, false, false])
        #expect(comments.map(\.commit) == [nil, nil, nil, nil, "a1b2c3d4e5f6a7b8c9d0", nil, nil])
        #expect(comments.map(\.turn) == [nil, nil, nil, nil, nil, 1, nil])
        #expect(comments.map(\.text) == [
            "Wait longer each time.", "Why did this go?", "A failed upload is never reported", "Test the third failure too.",
            "Split this commit.", "Keep the old name.", "Squash before merging.",
        ])
        #expect(comments.map(\.delivery) == [.queued, .sent, .queued, .waiting, .addressed, .queued, .queued])
        #expect(comments.map(\.to) == [nil, .claude, nil, .antigravity, nil, nil, nil])
        #expect(comments.map(\.deliveryWords) == [
            "In To send", "Sent to Claude", "In To send", "Waits until Antigravity finishes", "Addressed", "In To send", "In To send",
        ])
        // What waits for a busy agent has its own group in To send, never among the sent.
        let groups = review.toSendGroups
        #expect(groups.queued.map(\.id) == ["c1", "c3", "c6", "c7"])
        #expect(groups.waiting.map(\.id) == ["c4"])
        #expect(groups.sent.map(\.id) == ["c2"])
        #expect(comments.map(\.place) == ["upload.ts:3", "upload.ts:2", "upload.ts:4", "upload.test.ts", "a1b2c3d", "Turn 1", "The whole change"])
        #expect(review.toSend.map(\.id) == ["c1", "c3", "c6", "c7"])
        // An addressed comment isn't shown in its file any more.
        #expect(review.comments(on: "src/upload.ts").map(\.id) == ["c1", "c2", "c3"])

        let findings = review.findings
        #expect(findings.map(\.id) == ["f1", "f2", "f3", "f4"])
        #expect(findings.map(\.agent) == [.codex, .claude, .antigravity, .claude])
        #expect(findings.allSatisfy { $0.path == "src/upload.ts" })
        #expect(findings.map(\.line) == [4, 3, 1, 5])
        #expect(findings.map(\.severity) == [.high, .medium, .low, .low])
        #expect(findings.map(\.confidence) == [.proven, .worthChecking, .worthChecking, .proven])
        #expect(findings.map(\.headline) == [
            "A failed upload is never reported", "The retry never gives up", "The import is unused", "The default export is new",
        ])
        #expect(findings.map(\.scenario) == ["Seen on line 4.", "Seen on line 3.", "Seen on line 1.", "Seen on line 5."])
        #expect(findings.map(\.state) == [.queued, .open, .dismissed, .dismissed])
        #expect(findings.map(\.reason) == [nil, nil, "Not reachable", nil])
        // A dismissed finding isn't shown in its file.
        #expect(review.findings(on: "src/upload.ts").map(\.id) == ["f1", "f2"])
    }

    @Test func readsWhatANewerMacKnowsAsSomethingItKnows() throws {
        let newer = """
        {"type":"review","pane":"1-2","scope":"branch","branch":"abc-123","base":"main",
         "files":[{"path":"src/a.ts","kind":"schema","status":"copied","added":1,"removed":0,"reviewed":false}],
         "left":1,"total":1,"turns":[],
         "comments":[{"id":"c1","author":"bot","anchor":"range","text":"Split it","delivery":"teleported"}],
         "findings":[{"id":"f1","agent":"other","path":"src/a.ts","line":1,"severity":"critical","confidence":"sure",
                      "headline":"x","scenario":"y","state":"snoozed"}]}
        """
        guard case .review(let review) = try read(newer) else {
            Issue.record("not a review")
            return
        }
        // A kind a newer Mac knows is counted, as code is: better read than hidden.
        #expect(review.files[0].kind == .code && review.files[0].status == .modified)
        // A state a newer Mac knows reads as on its way, not in To send.
        #expect(review.comments[0].delivery == .sent && review.comments[0].author == .you && review.comments[0].anchor == .note)
        #expect(review.toSend.isEmpty)
        #expect(review.findings[0].agent == nil && review.findings[0].severity == .medium && review.findings[0].confidence == .worthChecking)
        #expect(review.findings[0].state == .open)
        #expect(review.pullRequest == nil && review.lastLooked == nil)
    }

    @Test func readsTheNewScopesInADiff() throws {
        let diff = try read(#"{"type":"diff","pane":"1-2","path":"a.ts","scope":"last_turn","hunks":[],"binary":false,"truncated":false}"#)
        guard case .diff(let file) = diff else {
            Issue.record("not a diff")
            return
        }
        #expect(file.scope == .lastTurn)
        #expect(file.commit == nil)
        let inCommit = try read(#"{"type":"diff","pane":"1-2","path":"a.ts","scope":"branch","commit":"c0ffee1","hunks":[],"binary":false,"truncated":false}"#)
        guard case .diff(let one) = inCommit else {
            Issue.record("not a diff")
            return
        }
        #expect(one.commit == "c0ffee1")
    }

    @Test func readsOneCommitsFilesApartFromTheBranch() throws {
        let json = #"{"type":"review","pane":"1-2","scope":"branch","branch":"abc-123","base":"main","files":[{"path":"pnpm-lock.yaml","kind":"lockfile","status":"modified","added":1,"removed":1,"reviewed":false}],"left":0,"total":0,"turns":[],"commits":[{"hash":"c0ffee1234","subject":"Bump the lock file","time":1798000900,"files":1,"added":1,"removed":1}],"comments":[],"findings":[],"commit":"c0ffee1234"}"#
        guard case .review(let review) = try read(json) else {
            Issue.record("not a review")
            return
        }
        #expect(review.commit == "c0ffee1234")
        #expect(review.files.map(\.path) == ["pnpm-lock.yaml"])
        #expect(review.commits.map(\.subject) == ["Bump the lock file"])
    }

    @Test func aTickShowsAtOnceAndCountsOnlyCode() throws {
        let review = try review()
        let ticked = review.marking("src/upload.ts", reviewed: true)
        #expect(ticked.files[0].reviewed)
        #expect(ticked.left == 0)
        // The test file isn't counted, ticked or not.
        #expect(ticked.marking("tests/upload.test.ts", reviewed: true).left == 0)
        #expect(ticked.marking("src/retry.ts", reviewed: false).left == 2)
        #expect(review.marking("nowhere.ts", reviewed: true) == review)
    }

    @Test func listsCodeByPathAndFoldsTestsAndGeneratedBelowIt() throws {
        let review = try review()
        let said = { (rows: [Review.FileRow]) in
            rows.map { row in
                switch row {
                case .file(let file, let quiet): (quiet ? "  " : "") + file.path
                case .group(let group, let files, let added, let removed, let open): "\(group.rawValue) \(files) +\(added) -\(removed)" + (open ? " open" : "")
                }
            }
        }
        #expect(said(review.fileRows(opened: [:])) == ["src/retry.ts", "src/upload.ts", "tests 1 +2 -0", "generated 2 +1 -2"])
        #expect(said(review.fileRows(opened: [.generated: true])).suffix(3) == ["generated 2 +1 -2 open", "  pnpm-lock.yaml", "  src/api.generated.ts"])
        // With no code, the groups are what there is to read, so they open; closing one holds.
        var tests = review
        tests.files = review.files.filter { !$0.counted }
        #expect(said(tests.fileRows(opened: [.tests: false])) == ["tests 1 +2 -0", "generated 2 +1 -2 open", "  pnpm-lock.yaml", "  src/api.generated.ts"])
    }

    @Test func countsFitTheirColumn() {
        #expect(Review.added(0) == "0" && Review.removed(0) == "0")
        #expect(Review.added(412) == "+412" && Review.removed(88) == "\u{2212}88")
        #expect(Review.added(9999) == "+9999" && Review.added(10_000) == "+10k")
        #expect(Review.added(10_499) == "+10k" && Review.added(10_500) == "+11k" && Review.added(13_874) == "+14k")
        #expect([0, 7, 9999, 10_000, 99_999, 999_999].allSatisfy { Review.added($0).count <= Review.countWidth })
    }

    @Test func writesWhatTheMacReads() throws {
        let write = { (message: PhoneMessage) in
            String(decoding: try JSONSerialization.data(
                withJSONObject: try JSONSerialization.jsonObject(with: JSONEncoder().encode(message)),
                options: [.sortedKeys, .withoutEscapingSlashes]
            ), as: UTF8.self)
        }
        #expect(try write(.review(pane: "1-2", scope: .lastTurn)) == #"{"pane":"1-2","scope":"last_turn","type":"review"}"#)
        #expect(try write(.review(pane: "1-2", scope: .branch, commit: "c0ffee1"))
            == #"{"commit":"c0ffee1","pane":"1-2","scope":"branch","type":"review"}"#)
        #expect(try write(.diff(pane: "1-2", path: "src/a.ts", scope: .branch, commit: "c0ffee1"))
            == #"{"commit":"c0ffee1","pane":"1-2","path":"src/a.ts","scope":"branch","type":"diff"}"#)
        #expect(try write(.diff(pane: "1-2", path: "src/a.ts", scope: .sinceLastLooked))
            == #"{"pane":"1-2","path":"src/a.ts","scope":"since_last_looked","type":"diff"}"#)
        #expect(try write(.reviewComment(pane: "1-2", path: "src/a.ts", line: 12, removed: true, text: "Why?", scope: .branch))
            == #"{"line":12,"pane":"1-2","path":"src/a.ts","removed":true,"scope":"branch","text":"Why?","type":"review_comment"}"#)
        #expect(try write(.reviewComment(pane: "1-2", path: "src/a.ts", line: nil, removed: false, text: "Split it", scope: .uncommitted))
            == #"{"pane":"1-2","path":"src/a.ts","scope":"uncommitted","text":"Split it","type":"review_comment"}"#)
        #expect(try write(.reviewMark(pane: "1-2", path: "src/a.ts", reviewed: true, scope: .branch))
            == #"{"pane":"1-2","path":"src/a.ts","reviewed":true,"scope":"branch","type":"review_mark"}"#)
        #expect(try write(.reviewFinding(pane: "1-2", id: "f1", action: .dismiss, reason: "Not reachable", scope: .branch))
            == #"{"action":"dismiss","id":"f1","pane":"1-2","reason":"Not reachable","scope":"branch","type":"review_finding"}"#)
        #expect(try write(.reviewFinding(pane: "1-2", id: "f1", action: .send, reason: nil, scope: .branch))
            == #"{"action":"send","id":"f1","pane":"1-2","scope":"branch","type":"review_finding"}"#)
        #expect(try write(.reviewRemove(pane: "1-2", id: "c3", scope: .branch)) == #"{"id":"c3","pane":"1-2","scope":"branch","type":"review_remove"}"#)
        #expect(try write(.reviewSend(pane: "1-2", scope: .branch)) == #"{"pane":"1-2","scope":"branch","type":"review_send"}"#)
    }
}
