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
    /// What a job's look found, in its words: where it came from ("Slack · DM with Sam"), whether
    /// something waits for you, a link to each conversation, the message in Markdown, and the small
    /// things in a quiet line.
    case telling(place: String, source: String, needsYou: Bool, links: [AssistantCard.Link], text: String, also: String)
    /// A reply, a call or a server that waits for your yes, with its answers.
    case ask(Question, answers: [Answer])
    /// One you answered, and what became of it.
    case answered(Question, outcome: String)
    /// A rule or a fact it learned, and whether that was undone.
    case learned(text: String, memory: Bool, undone: Bool)
    /// A reminder that was set, and what became of it; nil while it waits and can be undone.
    case reminder(text: String, outcome: String?)
    /// A job set, changed or stopped, or a level of its personality, and what became of that; nil while
    /// it can be undone.
    case job(text: String, outcome: String?)
    /// What it noticed and asks to remember, line by line, and the answer for all of them.
    case noticed(title: String, lines: [NoticedLine], all: String)

    /// A card's button: what it does, and what it says.
    struct Answer: Equatable, Sendable, Hashable {
        let act: AssistantAct
        let words: String

        init(_ act: AssistantAct, _ words: String? = nil) {
            self.act = act
            self.words = words ?? act.words
        }
    }

    /// A line of what it noticed.
    struct NoticedLine: Equatable, Sendable {
        let id: String
        let text: String
        /// What its yes says: a job is done, anything else remembered.
        let yes: String
        /// What became of it; nil while it can be answered.
        let outcome: String?
    }

    /// What a held reply or call asks, and what it would send.
    struct Question: Equatable, Sendable {
        let words: String
        let body: Body

        enum Body: Equatable, Sendable {
            case reply(String)
            case call(HeldCall)
            /// Akyba's own words, that say what a yes means.
            case words(String)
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
            self = Self.asked(Question(words: words, body: .reply(text)), answers: [.init(.send), .init(.edit), .init(.drop)], state: state)
        case .approval(_, let server, let tool, let arguments, _):
            let call = HeldCall(server: server, tool: tool, arguments: arguments)
            self = Self.asked(Question(words: call.question, body: .call(call)), answers: [.init(.allow), .init(.deny)], state: state)
        case .learned(_, let text, let memory):
            self = .learned(text: text, memory: memory, undone: state == "undone")
        case .reminder(_, let text):
            self = .reminder(text: text, outcome: state.map(Self.outcome))
        case .telling(let source, let from, let links, let needsYou, let also):
            // The service as people call it: Slack, not the look's "Slack messages".
            let service = Self.serviceName(source)
            let place = [service, from].filter { !$0.isEmpty }.joined(separator: " · ")
            // Only small things: their line is the message.
            let text = message.text.trimmingCharacters(in: .whitespacesAndNewlines) == also.trimmingCharacters(in: .whitespacesAndNewlines) ? "" : message.text
            self = .telling(place: place, source: service, needsYou: needsYou, links: links, text: text, also: also)
        case .job(_, let text), .personality(let text), .commands(let text):
            self = .job(text: text, outcome: state.map { $0 == "dropped" ? String(localized: "Changed since") : Self.outcome($0) })
        case .noticed(let noticed):
            let open = state == nil
            self = .noticed(
                title: Self.title(noticed),
                lines: noticed.map { line in
                    let outcome: String? = switch line.answer {
                    case "kept": line.isJob ? String(localized: "Set") : String(localized: "Remembered")
                    case "refused": String(localized: "No")
                    default: open ? nil : String(localized: "Expired")
                    }
                    return NoticedLine(id: line.id, text: line.text, yes: line.isJob ? String(localized: "Do it") : String(localized: "Remember"), outcome: outcome)
                },
                all: noticed.contains(where: \.isJob) ? String(localized: "Yes to all") : String(localized: "Remember all")
            )
        case .connect(_, let name):
            let question = Question(words: String(localized: "Switch on \(HeldCall.visible(name))?"), body: .words(String(localized: "Reading is allowed, changes ask you first.")))
            if let state {
                self = .answered(question, outcome: state == "allowed" ? String(localized: "Switched on") : String(localized: "Not now"))
            } else {
                self = .ask(question, answers: [.init(.allow, String(localized: "Switch on")), .init(.deny, String(localized: "Not now"))])
            }
        }
    }

    private static func asked(_ question: Question, answers: [Answer], state: String?) -> Self {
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

    /// Words a look's label or a server's name may carry beside the service's own name.
    private static let notTheName: Set<String> = ["messages", "message", "mail", "inbox", "notifications", "mentions", "dms", "direct", "channels", "threads", "updates", "search"]

    /// The service a telling came from, as people call it: "Slack", not "Slack messages".
    static func serviceName(_ label: String) -> String {
        let name = label.trimmingCharacters(in: .whitespaces)
        let kept = name.split(separator: " ").filter { !notTheName.contains($0.lowercased()) }
        return kept.isEmpty ? name : kept.joined(separator: " ")
    }

    /// What a noticed card asks, by how many lines it has and whether they're all jobs.
    static func title(_ noticed: [AssistantCard.Noticed]) -> String {
        let jobs = noticed.allSatisfy(\.isJob)
        return switch (noticed.count, jobs) {
        case (1, true): String(localized: "I noticed one thing. Should I do it?")
        case (1, false): String(localized: "I noticed one thing. Should I remember it?")
        case (2, true): String(localized: "I noticed two things. Should I do them?")
        case (2, false): String(localized: "I noticed two things. Should I remember them?")
        case (3, true): String(localized: "I noticed three things. Should I do them?")
        case (3, false): String(localized: "I noticed three things. Should I remember them?")
        case (4, true): String(localized: "I noticed four things. Should I do them?")
        case (4, false): String(localized: "I noticed four things. Should I remember them?")
        case (5, true): String(localized: "I noticed five things. Should I do them?")
        case (5, false): String(localized: "I noticed five things. Should I remember them?")
        case (_, true): String(localized: "I noticed a few things. Should I do them?")
        default: String(localized: "I noticed a few things. Should I remember them?")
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
