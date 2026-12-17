import Testing
@testable import Akyba

/// When a pane shows its agent's terminal instead of the conversation, and its checks' one chip.
struct ChatFallbackTests {
    @Test func aFailedCheckWinsOverOneRunningOverPassed() {
        let run = { (states: [CheckState]) in CheckState.together(states.enumerated().map { CheckRun(name: "c\($0.offset)", state: $0.element) }) }
        #expect(run([]) == nil)
        #expect(run([.passed, .passed]) == .passed)
        #expect(run([.passed, .running]) == .running)
        #expect(run([.running, .failed, .passed]) == .failed)
    }

    @Test func theTerminalShowsOnlyWhileTheConversationHasntCome() {
        #expect(!ChatFallback.showsTerminal(agent: true, arrived: false, waitedOut: false), "a long session takes a while")
        #expect(ChatFallback.showsTerminal(agent: true, arrived: false, waitedOut: true))
        #expect(!ChatFallback.showsTerminal(agent: true, arrived: true, waitedOut: true), "it came late: the conversation")
        #expect(!ChatFallback.showsTerminal(agent: false, arrived: false, waitedOut: true), "a shell has no conversation")
    }
}
