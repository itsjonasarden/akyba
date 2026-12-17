import Testing
@testable import Akyba

/// When a pane shows its agent's terminal instead of the conversation.
struct ChatFallbackTests {
    @Test func theTerminalShowsOnlyWhileTheConversationHasntCome() {
        #expect(!ChatFallback.showsTerminal(agent: true, arrived: false, waitedOut: false), "a long session takes a while")
        #expect(ChatFallback.showsTerminal(agent: true, arrived: false, waitedOut: true))
        #expect(!ChatFallback.showsTerminal(agent: true, arrived: true, waitedOut: true), "it came late: the conversation")
        #expect(!ChatFallback.showsTerminal(agent: false, arrived: false, waitedOut: true), "a shell has no conversation")
    }
}
