import Foundation
import Testing
@testable import Akyba

/// A run of steps summed up in words, as the Mac says it.
@MainActor struct StepSummaryTests {
    private func turns(_ json: String) throws -> [Conversation.Turn] {
        try JSONDecoder().decode([Conversation.Turn].self, from: Data(json.utf8))
    }

    /// Turns as the Mac sends them (`Turn`'s `Serialize` in akyba-core), with each step's kind.
    @Test func aRunSaysWhatItDidWhatFailedAndWhatStillRuns() throws {
        let sent = try turns(#"""
        [{"id":"a1-0","who":"tool","text":"Read: /code/acme-web/src/login.ts","tool":"Read","kind":"read","title":"Read: /code/acme-web/src/login.ts","path":"/code/acme-web/src/login.ts","status":"ok"},
         {"id":"a1-1","who":"tool","text":"Read: /code/acme-web/src/login.ts","tool":"Read","kind":"read","title":"Read: /code/acme-web/src/login.ts","path":"/code/acme-web/src/login.ts","status":"ok"},
         {"id":"a1-2","who":"tool","text":"Read: /code/acme-web/src/trim.ts","tool":"Read","kind":"read","title":"Read: /code/acme-web/src/trim.ts","path":"/code/acme-web/src/trim.ts","status":"ok"},
         {"id":"a2-0","who":"tool","text":"Bash: pnpm test login","tool":"Bash","kind":"command","title":"Bash: pnpm test login","command":"pnpm test login","status":"error","output":"1 failed"},
         {"id":"a3-0","who":"tool","text":"ClickUp: get_task","tool":"mcp__claude_ai_ClickUp__clickup_get_task","kind":"mcp","server":"ClickUp","title":"ClickUp: get_task","status":"ok"},
         {"id":"a3-1","who":"tool","text":"ClickUp: update_task","tool":"mcp__claude_ai_ClickUp__clickup_update_task","kind":"mcp","server":"ClickUp","title":"ClickUp: update_task","status":"ok"},
         {"id":"a4-0","who":"tool","text":"Edit: src/login.ts","tool":"Edit","kind":"edit","title":"Edit: src/login.ts","path":"src/login.ts","added":2,"removed":1,"status":"running"}]
        """#)
        #expect(StepSummary.summary(sent) == .init(words: "Read 2 files, ran 1 command, used ClickUp 2 times, editing a file…", failed: 1))
    }

    /// An older Mac sends no kind: the phone reads it from the tool's name, as the Mac would.
    @Test func anOlderMacsStepsAreReadFromTheirTools() throws {
        let older = try turns(#"""
        [{"id":"c-1","who":"tool","text":"Bash: pnpm test","tool":"Bash","title":"Bash: pnpm test","status":"ok"},
         {"id":"c-2","who":"tool","text":"Edit: src/login.ts","tool":"Edit","title":"Edit: src/login.ts","path":"src/login.ts","status":"ok"},
         {"id":"c-3","who":"tool","text":"mcp__plugin_akyba_simulator__tap","tool":"mcp__plugin_akyba_simulator__tap","title":"mcp__plugin_akyba_simulator__tap","status":"ok"},
         {"id":"c-4","who":"tool","text":"Grep: trim","tool":"Grep","title":"Grep: trim","status":"running"}]
        """#)
        #expect(StepSummary.summary(older) == .init(words: "Ran 1 command, edited 1 file, used simulator once, searching…", failed: 0))
    }
}
