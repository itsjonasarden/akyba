import Foundation
import Testing
@testable import Akyba

/// The review's messages as docs/phone-protocol.md shows them and the Rust side reads them.
struct ReviewTests {
    private static let example = """
    {"type":"review","pane":"4294967297-2","scope":"branch","branch":"abc-123-retry-uploads","base":"main",
     "pull_request":166,
     "files":[{"path":"src/upload.ts","kind":"code","status":"modified","added":4,"removed":1,"reviewed":false},
              {"path":"tests/upload.test.ts","kind":"test","status":"added","added":18,"removed":0,"reviewed":false},
              {"path":"src/old.ts","from":"src/older.ts","kind":"code","status":"moved","added":0,"removed":0,"reviewed":true}],
     "left":5,"total":5,
     "turns":[{"number":1,"agent":"claude","ended":1798000000,"asked":"Retry failed uploads","files":2}],
     "comments":[{"id":"c1","author":"you","anchor":"lines","path":"src/upload.ts","line":5,"end":5,
                  "text":"Wait a little longer each time.","delivery":"queued"},
                 {"id":"c2","author":"github","by":"sam-acme","anchor":"lines","path":"src/upload.ts","line":2,"end":2,
                  "removed":true,"text":"Why?","delivery":"sent"},
                 {"id":"c3","author":"finding","by":"codex","anchor":"file","path":"src/upload.ts","text":"Split it","delivery":"teleported"}],
     "findings":[{"id":"f3a9","agent":"codex","path":"src/upload.ts","line":7,"severity":"high","confidence":"proven",
                  "headline":"A failed upload is never reported","scenario":"send() throws three times; the error is swallowed.",
                  "state":"open"},
                 {"id":"f4","agent":"antigravity","path":"src/upload.ts","line":9,"severity":"low","confidence":"worth_checking",
                  "headline":"x","scenario":"y","state":"dismissed","reason":"Not reachable"}],
     "last_looked":1}
    """

    private func read(_ json: String) throws -> MacMessage {
        try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8))
    }

    @Test func readsTheReviewAsTheMacWritesIt() throws {
        guard case .review(let review) = try read(Self.example) else {
            Issue.record("not a review")
            return
        }
        #expect(review.pane == "4294967297-2")
        #expect(review.scope == .branch)
        #expect(review.branch == "abc-123-retry-uploads")
        #expect(review.base == "main")
        #expect(review.pullRequest == 166)
        #expect(review.left == 5 && review.total == 5)
        #expect(review.lastLooked == 1)
        #expect(review.files.map(\.kind) == [.code, .test, .code])
        #expect(review.files[2].status == .moved && review.files[2].from == "src/older.ts" && review.files[2].reviewed)
        #expect(review.codeFiles.map(\.path) == ["src/upload.ts", "src/old.ts"])
        #expect(review.foldedFiles.map(\.path) == ["tests/upload.test.ts"])
        #expect(review.turns.first?.agent == .claude)
        #expect(review.turns.first?.ended == Date(timeIntervalSince1970: 1_798_000_000))
        #expect(review.comments[1].author == .github && review.comments[1].by == "sam-acme" && review.comments[1].removed)
        #expect(review.comments[2].anchor == .file && review.comments[2].line == nil)
        // A state a newer Mac knows reads as on its way, not in To send.
        #expect(review.comments[2].delivery == .sent)
        #expect(review.toSend.map(\.id) == ["c1"])
        #expect(review.findings[0].severity == .high && review.findings[0].confidence == .proven && review.findings[0].agent == .codex)
        #expect(review.findings[1].confidence == .worthChecking && review.findings[1].reason == "Not reachable")
        // A dismissed finding isn't shown in its file.
        #expect(review.findings(on: "src/upload.ts").map(\.id) == ["f3a9"])
    }

    @Test func readsTheNewScopesInADiff() throws {
        let diff = try read(#"{"type":"diff","pane":"1-2","path":"a.ts","scope":"last_turn","hunks":[],"binary":false,"truncated":false}"#)
        guard case .diff(let file) = diff else {
            Issue.record("not a diff")
            return
        }
        #expect(file.scope == .lastTurn)
    }

    @Test func aTickShowsAtOnceAndCountsOnlyCode() throws {
        guard case .review(let review) = try read(Self.example) else {
            Issue.record("not a review")
            return
        }
        let ticked = review.marking("src/upload.ts", reviewed: true)
        #expect(ticked.files[0].reviewed)
        #expect(ticked.left == 0)
        // The test file isn't counted, ticked or not.
        #expect(ticked.marking("tests/upload.test.ts", reviewed: true).left == 0)
        #expect(ticked.marking("src/upload.ts", reviewed: false).left == 5)
        #expect(review.marking("nowhere.ts", reviewed: true) == review)
    }

    @Test func writesWhatTheMacReads() throws {
        let write = { (message: PhoneMessage) in
            String(decoding: try JSONSerialization.data(
                withJSONObject: try JSONSerialization.jsonObject(with: JSONEncoder().encode(message)),
                options: [.sortedKeys, .withoutEscapingSlashes]
            ), as: UTF8.self)
        }
        #expect(try write(.review(pane: "1-2", scope: .lastTurn)) == #"{"pane":"1-2","scope":"last_turn","type":"review"}"#)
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
