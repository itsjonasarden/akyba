import Foundation

/// How an assistant's conversation shows a message, as the Mac's `assistants::shape` has it: what you
/// wrote, its answers, Akyba's own notes, and its cards with the answers each still has.
nonisolated enum AssistantShape: Equatable, Sendable {
    case you(String)
    /// Its answer, in Markdown.
    case answer(String)
    /// Akyba's own word: a run that failed, a reply that went.
    case note(String)
    /// The digest, in Markdown, and how many items your rules kept out.
    case digest(text: String, muted: Int)
    /// Something that couldn't wait.
    case urgent(title: String, why: String, source: String)
    /// A reply or a call that waits for you, with its answers.
    case ask(Question, answers: [AssistantAct])
    /// One you answered, and what became of it.
    case answered(Question, outcome: String)
    /// A rule or a fact it learned, and whether that was undone.
    case learned(text: String, memory: Bool, undone: Bool)
    /// A reminder that was set, and what became of it; nil while it waits and can be undone.
    case reminder(text: String, outcome: String?)

    /// What a held reply or call asks, and what it would send.
    struct Question: Equatable, Sendable {
        let words: String
        let body: Body

        enum Body: Equatable, Sendable {
            case reply(String)
            case call(HeldCall)
        }

        /// A held reply's words, to change before it goes.
        var reply: String? { if case .reply(let text) = body { text } else { nil } }
    }

    init(_ message: AssistantMessage) {
        // Put off for later still waits: it has its answers until one is given.
        let state = message.state == "later" ? nil : message.state
        switch message.card {
        case nil:
            self = switch message.from {
            case .you: .you(message.text)
            case .assistant: .answer(message.text)
            case .akyba: .note(message.text)
            }
        case .brief(let sections, let muted):
            let said = !message.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            self = .digest(text: said ? message.text : Self.listed(sections), muted: muted)
        case .urgent(let source, let title, let why):
            self = .urgent(title: title, why: why, source: source)
        case .draft(_, let to, let text):
            let words = to.isEmpty ? String(localized: "Send this reply?") : String(localized: "Send this reply to \(HeldCall.visible(to))?")
            self = Self.asked(Question(words: words, body: .reply(text)), answers: [.send, .edit, .drop], state: state)
        case .approval(_, let server, let tool, let arguments, _):
            let call = HeldCall(server: server, tool: tool, arguments: arguments)
            self = Self.asked(Question(words: call.question, body: .call(call)), answers: [.allow, .deny], state: state)
        case .learned(_, let text, let memory):
            self = .learned(text: text, memory: memory, undone: state == "undone")
        case .reminder(_, let text):
            self = .reminder(text: text, outcome: state.map(Self.outcome))
        }
    }

    private static func asked(_ question: Question, answers: [AssistantAct], state: String?) -> Self {
        guard let state else { return .ask(question, answers: answers) }
        return .answered(question, outcome: outcome(state))
    }

    /// What became of a card, in a word.
    private static func outcome(_ state: String) -> String {
        switch state {
        case "sent": String(localized: "Sent")
        case "dropped": String(localized: "Dropped")
        case "allowed": String(localized: "Allowed")
        case "denied": String(localized: "Denied")
        case "expired": String(localized: "Expired")
        case "failed": String(localized: "Failed")
        case "undone": String(localized: "Undone")
        // One a newer Mac has: it was answered, whatever it's called there.
        default: String(localized: "Answered")
        }
    }

    /// A digest that came without words of its own: each source, and its items under it.
    private static func listed(_ sections: [AssistantCard.BriefSection]) -> String {
        sections.map { section in (["**\(section.source)**"] + section.items.map { "- " + $0 }).joined(separator: "\n") }.joined(separator: "\n\n")
    }

    /// An assistant's Markdown as Akyba draws it, never heavier than a name: a line that's all strong
    /// is a heading, and strong words within a line are plain, except in code.
    static func plain(_ markdown: String) -> String {
        var fenced = false
        return markdown.components(separatedBy: "\n").map { line in
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                fenced.toggle()
                return line
            }
            if fenced { return line }
            return strongLine(trimmed).map { "# " + $0 } ?? unstrong(line)
        }.joined(separator: "\n")
    }

    /// The words of a line that's strong from end to end (`**Mail**`, `__Mail__:`).
    private static func strongLine(_ line: String) -> String? {
        for mark in ["**", "__"] {
            guard line.hasPrefix(mark) else { continue }
            let rest = line.dropFirst(2)
            guard let ending = [mark, mark + ":"].first(where: rest.hasSuffix) else { continue }
            let inner = rest.dropLast(ending.count)
            if !inner.isEmpty, !inner.contains(mark) { return inner.trimmingCharacters(in: .whitespaces) }
        }
        return nil
    }

    private static func unstrong(_ line: String) -> String {
        line.components(separatedBy: "`").enumerated().map { index, part in
            index % 2 == 1 ? part : part.replacingOccurrences(of: "**", with: "").replacingOccurrences(of: "__", with: "")
        }.joined(separator: "`")
    }

    /// When something comes: the time today, with the day otherwise.
    static func next(_ at: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        let formatter = DateFormatter()
        formatter.calendar = calendar
        formatter.timeZone = calendar.timeZone
        formatter.dateFormat = calendar.isDate(at, inSameDayAs: now) ? "HH:mm" : "EEE HH:mm"
        return formatter.string(from: at)
    }

    /// When something came: the time today, the day and time this week, the date before that.
    static func when(_ at: Date, now: Date = .now, calendar: Calendar = .current) -> String {
        let days = calendar.dateComponents([.day], from: calendar.startOfDay(for: at), to: calendar.startOfDay(for: now)).day ?? 0
        let formatter = DateFormatter()
        formatter.calendar = calendar
        formatter.timeZone = calendar.timeZone
        formatter.dateFormat = switch days {
        case ...1: "HH:mm"
        case 2...6: "EEE HH:mm"
        default: "d MMM"
        }
        let said = formatter.string(from: at)
        return days == 1 ? String(localized: "Yesterday \(said)") : said
    }
}
