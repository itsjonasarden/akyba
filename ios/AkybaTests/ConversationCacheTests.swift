import Foundation
import Testing
@testable import Akyba

/// The conversations kept on this phone, and how the Mac's page joins what's shown.
struct ConversationCacheTests {
    private let mac = UUID()

    private func folder() -> URL {
        FileManager.default.temporaryDirectory.appending(path: "conversations-\(UUID().uuidString)", directoryHint: .isDirectory)
    }

    private func page(_ pane: String, turns: Range<Int>, earlier: String? = nil) -> Conversation {
        var page = Conversation(pane: pane, agent: .codex, turns: turns.map { .init(id: "t\($0)", who: $0.isMultiple(of: 2) ? .you : .agent, text: "Turn \($0)", at: Date(timeIntervalSince1970: 1_797_000_000)) },
                                earlier: earlier, truncatedTurns: [])
        page.model = "Sol"
        return page
    }

    @Test func readsBackAPageAsItCame() async throws {
        let cache = ConversationCache(folder: folder())
        var kept = page("1-2", turns: 0..<3)
        kept.agents = [Subagent(id: "a7f", type: "Explore", description: "Find the badge", status: .ok, steps: 2, last: "Grep: Badge")]
        await cache.save(kept, repo: "/code/acme-web", mac: mac)
        let entry = try #require(await cache.entries(of: mac)["1-2"])
        #expect(entry == ConversationCache.Entry(repo: "/code/acme-web", agent: .codex, page: kept))
    }

    @Test func keepsOnlyTheNewestTurns() {
        let newest = ConversationCache.newest(page("1-2", turns: 0..<100))
        #expect(newest.turns.count == 40)
        #expect(newest.turns.first?.id == "t60")
        #expect(newest.earlier == "t60")
    }

    @Test func forgetsAMacAndThePanesItClosed() async {
        let cache = ConversationCache(folder: folder())
        await cache.save(page("1-2", turns: 0..<3), repo: "/code/acme-web", mac: mac)
        await cache.save(page("1-3", turns: 0..<3), repo: "/code/acme-web", mac: mac)
        await cache.keep(only: ["1-3"], of: mac)
        #expect(await Set(cache.entries(of: mac).keys) == ["1-3"])
        await cache.remove(mac)
        #expect(await cache.entries(of: mac).isEmpty)
    }

    @Test func theMacsPageGoesAfterTheEarlierOnesShown() {
        let shown = page("1-2", turns: 0..<50, earlier: "t0")
        let fresh = page("1-2", turns: 10..<52, earlier: "t10")
        let merged = MacSession.merged(shown, with: fresh)
        #expect(merged.turns.map(\.id) == (0..<52).map { "t\($0)" })
        #expect(merged.earlier == "t0")
    }

    @Test func aPageWithNothingInCommonReplacesWhatWasShown() {
        let merged = MacSession.merged(page("1-2", turns: 0..<5), with: page("1-2", turns: 100..<103))
        #expect(merged.turns.map(\.id) == ["t100", "t101", "t102"])
    }

    @Test func readsAheadThePanesThatNeedYouThenTheOnesReadLast() {
        let details = Details()
        let panes: [Pane] = [
            Pane(id: "1", repo: "/r", name: "a", state: .working, agent: .claude, waiting: nil, details: details),
            Pane(id: "2", repo: "/r", name: "b", state: .idle, agent: .antigravity, waiting: nil, details: details),
            Pane(id: "3", repo: "/r", name: "c", state: .needsYou, agent: .codex, waiting: nil, details: details),
            Pane(id: "4", repo: "/r", name: "d", state: .shell, agent: nil, waiting: nil, details: details),
        ]
        #expect(MacSession.readAhead(panes, recent: ["2", "4", "gone"]) == ["3", "2", "1"])
        #expect(MacSession.readAhead(panes, recent: ["2"], most: 2) == ["3", "2"])
    }
}
