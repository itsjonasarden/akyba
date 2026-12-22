import Foundation
import Observation

/// A Mac's assistants, from this phone: what the Mac said of them, and what was asked of it and
/// hasn't been answered yet. The assistants run on the Mac; everything here goes through it.
@MainActor @Observable
final class AssistantsClient {
    /// A card in one of the threads, by its message.
    private struct Card: Hashable {
        let assistant: String
        let message: Int
    }

    private(set) var state = AssistantsState()
    /// Cards answered here that the Mac hasn't said are done.
    private var pressed: Set<Card> = []
    /// Assistants paused or resumed here, and which, until the list says so too.
    private var turning: [String: Bool] = [:]
    /// How it talks, chosen here, until the Mac's book says so too.
    private var talking: [String: (personality: Talk<PersonalityLevel>?, length: Talk<LengthLevel>?)] = [:]
    /// Those whose settings are still to be read, changed and saved.
    @ObservationIgnored private var toSave: Set<String> = []
    /// Assistants asked to stop, until their turn ends.
    private var stopping: Set<String> = []
    /// Threads on screen, to follow again after a reconnect.
    @ObservationIgnored private var following: Set<String> = []
    /// Whether the Mac has listed them on this connection, so one that's missing is gone.
    private(set) var listed = false
    @ObservationIgnored var send: (AssistantRequest) -> Void = { _ in }

    /// The list; nil until the Mac answers, and a Mac from before assistants never does.
    var rows: [AssistantRow]? { state.rows }

    func row(_ id: String) -> AssistantRow? { state.rows?.first { $0.id == id } }

    // MARK: The connection

    /// The Mac welcomed this phone: the list is asked for, and what's on screen followed again.
    func connected() {
        listed = false
        forgetAsked()
        send(.list)
        for id in following { send(.thread(assistant: id, before: nil, follow: true)) }
    }

    /// The app is in front again: following a thread anew reads what came to it meanwhile.
    func returned() {
        for id in following { send(.thread(assistant: id, before: nil, follow: true)) }
    }

    /// Nothing asked will be answered anymore: the connection dropped, or the Mac said it couldn't do
    /// something, without saying which. The answers are back, to press again.
    func forgetAsked() {
        pressed = []
        turning = [:]
        talking = [:]
        toSave = []
        stopping = []
    }

    func take(_ update: AssistantUpdate) {
        state.take(update)
        switch update {
        case .list(let rows):
            listed = true
            // A push from one of them sounds like it, also when the app is closed.
            let on = PersonaSounds.isOn
            Task.detached(priority: .utility) { PersonaSounds.remember(rows, on: on) }
            for row in rows where turning[row.id] == row.on { turning[row.id] = nil }
            for row in rows where !row.working { stopping.remove(row.id) }
        case .thread(let assistant, let messages, _):
            answered(messages, in: assistant)
        case .message(let assistant, let message):
            // A card that changed was answered, also one whose lines are answered one by one.
            pressed.remove(Card(assistant: assistant, message: message.id))
        case .book(let kept):
            for assistant in kept {
                if let talks = talking[assistant.id],
                   talks.personality.map({ $0 == assistant.personality }) ?? true, talks.length.map({ $0 == assistant.length }) ?? true {
                    talking[assistant.id] = nil
                }
                guard toSave.remove(assistant.id) != nil else { continue }
                let settings = turning[assistant.id].map { assistant.turned(on: $0) } ?? assistant.settings
                send(.save(settings, personality: talking[assistant.id]?.personality, length: talking[assistant.id]?.length))
            }
            // One that isn't in the book was deleted meanwhile.
            for id in toSave { (turning[id], talking[id]) = (nil, nil) }
            toSave = []
        case .learned, .setup:
            break
        }
    }

    private func answered(_ messages: [AssistantMessage], in assistant: String) {
        for message in messages where message.state != nil { pressed.remove(Card(assistant: assistant, message: message.id)) }
    }

    // MARK: Threads

    func follow(_ id: String) {
        following.insert(id)
        send(.thread(assistant: id, before: nil, follow: true))
    }

    func unfollow(_ id: String) {
        following.remove(id)
        send(.thread(assistant: id, before: nil, follow: false))
    }

    /// The page before what's here.
    func askEarlier(_ id: String) {
        guard let first = state.threads[id]?.first?.id else { return }
        send(.thread(assistant: id, before: first, follow: false))
    }

    func say(_ text: String, to id: String) {
        send(.say(assistant: id, text: text))
    }

    /// Whether a card was answered here and the Mac is still at it.
    func isPressed(_ card: Int, in id: String) -> Bool {
        pressed.contains(Card(assistant: id, message: card))
    }

    /// Answers a card, once: a second press while the first is on its way does nothing.
    func act(_ act: AssistantAct, on card: Int, in id: String, text: String? = nil) {
        guard pressed.insert(Card(assistant: id, message: card)).inserted else { return }
        send(.act(assistant: id, card: card, act: act, text: text))
    }

    // MARK: Settings

    /// Whether it's on, counting what was just pressed here.
    func isOn(_ row: AssistantRow) -> Bool { turning[row.id] ?? row.on }

    /// Pauses it, or has it go on. Its settings are read anew first, so nothing changed on the Mac
    /// since is undone.
    func turn(_ id: String, on: Bool) {
        turning[id] = on
        toSave.insert(id)
        send(.book)
    }

    func askBook() { send(.book) }

    /// How it talks, counting what was just chosen here.
    func personality(of id: String) -> Talk<PersonalityLevel>? { talking[id]?.personality ?? settings(of: id)?.personality }
    func length(of id: String) -> Talk<LengthLevel>? { talking[id]?.length ?? settings(of: id)?.length }

    /// Chooses how it talks. As with pausing, its settings are read anew first.
    func talk(_ id: String, personality: Talk<PersonalityLevel>? = nil, length: Talk<LengthLevel>? = nil) {
        let before = talking[id]
        talking[id] = (personality ?? before?.personality, length ?? before?.length)
        toSave.insert(id)
        send(.book)
    }

    func askSetup(_ id: String) { send(.setup(assistant: id)) }

    func setup(of id: String) -> AssistantSetup? { state.setups[id] }

    func change(_ id: String, _ change: AssistantJobChange) { send(.change(assistant: id, change)) }

    /// Whether it was asked to stop and still works.
    func isStopping(_ id: String) -> Bool { stopping.contains(id) }

    /// Stops what it does now; the thread says so.
    func stop(_ id: String) {
        stopping.insert(id)
        send(.stop(assistant: id))
    }

    func settings(of id: String) -> KeptAssistant? { state.book?.first { $0.id == id } }

    func askLearned(_ id: String) { send(.learned(assistant: id)) }

    func change(_ rule: String, of id: String, _ change: RuleChange) {
        send(.rule(assistant: id, rule: rule, change: change))
    }
}
