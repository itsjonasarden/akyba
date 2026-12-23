import Foundation

// The Mac's assistants, as the phone reads and drives them: the list, a thread, its cards' buttons
// and what an assistant learned. The contract is "Assistants" in docs/phone-protocol.md.

/// What the phone asks of the Mac's assistants.
nonisolated enum AssistantRequest: Equatable, Sendable, Encodable {
    /// The list, sent again whenever an assistant changes, until the connection ends.
    case list
    /// A page of a thread: the newest with nil, else the one before message `before`. Following
    /// the newest, what's new comes as `message` until `follow` is false.
    case thread(assistant: String, before: Int?, follow: Bool)
    case say(assistant: String, text: String, replyTo: Int? = nil)
    /// A card's button; `text` is an edited draft's words.
    case act(assistant: String, card: Int, act: AssistantAct, text: String? = nil)
    case learned(assistant: String)
    case rule(assistant: String, rule: String, change: RuleChange)
    /// Every assistant's settings and instructions.
    case book
    /// One's settings, as the Mac's own JSON came, with what changed; its instructions stay, and how it
    /// talks too unless it's here.
    case save(JSONValue, personality: Talk<PersonalityLevel>? = nil, length: Talk<LengthLevel>? = nil)
    /// What it does on its own, the versions of that, and what it could be asked.
    case setup(assistant: String)
    case change(assistant: String, AssistantJobChange)
    /// Stops what it does now.
    case stop(assistant: String)

    private enum Keys: String, CodingKey {
        case type, assistant, before, follow, text, card, act, rule, op, personality, length, job, version, on
        case replyTo = "reply_to"
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: Keys.self)
        switch self {
        case .list:
            try container.encode("assistants", forKey: .type)
        case .thread(let assistant, let before, let follow):
            try container.encode("assistant_thread", forKey: .type)
            try container.encode(assistant, forKey: .assistant)
            try container.encodeIfPresent(before, forKey: .before)
            try container.encode(follow, forKey: .follow)
        case .say(let assistant, let text, let replyTo):
            try container.encode("assistant_say", forKey: .type)
            try container.encode(assistant, forKey: .assistant)
            try container.encode(text, forKey: .text)
            try container.encodeIfPresent(replyTo, forKey: .replyTo)
        case .act(let assistant, let card, let act, let text):
            try container.encode("assistant_act", forKey: .type)
            try container.encode(assistant, forKey: .assistant)
            try container.encode(card, forKey: .card)
            try container.encode(act, forKey: .act)
            try container.encodeIfPresent(text, forKey: .text)
        case .learned(let assistant):
            try container.encode("assistant_learned", forKey: .type)
            try container.encode(assistant, forKey: .assistant)
        case .rule(let assistant, let rule, let change):
            try container.encode("assistant_rule", forKey: .type)
            try container.encode(assistant, forKey: .assistant)
            try container.encode(rule, forKey: .rule)
            switch change {
            case .on: try container.encode("on", forKey: .op)
            case .off: try container.encode("off", forKey: .op)
            case .delete: try container.encode("delete", forKey: .op)
            case .edit(let text):
                try container.encode("edit", forKey: .op)
                try container.encode(text, forKey: .text)
            }
        case .book:
            try container.encode("assistant_book", forKey: .type)
        case .save(let settings, let personality, let length):
            try container.encode("save_assistant", forKey: .type)
            try container.encode(settings, forKey: .assistant)
            try container.encodeIfPresent(personality, forKey: .personality)
            try container.encodeIfPresent(length, forKey: .length)
        case .setup(let assistant):
            try container.encode("assistant_setup", forKey: .type)
            try container.encode(assistant, forKey: .assistant)
        case .change(let assistant, let change):
            try container.encode("assistant_change", forKey: .type)
            try container.encode(assistant, forKey: .assistant)
            switch change {
            case .tryNow(let job), .pause(let job), .resume(let job), .remove(let job):
                let op = switch change {
                case .tryNow: "try"
                case .pause: "pause"
                case .resume: "resume"
                default: "remove"
                }
                try container.encode(op, forKey: .op)
                try container.encode(job, forKey: .job)
            case .restore(let version):
                try container.encode("restore", forKey: .op)
                try container.encode(version, forKey: .version)
            case .asksWeekly(let on):
                try container.encode("ask_weekly", forKey: .op)
                try container.encode(on, forKey: .on)
            }
        case .stop(let assistant):
            try container.encode("assistant_stop", forKey: .type)
            try container.encode(assistant, forKey: .assistant)
        }
    }
}

/// A card's button.
nonisolated enum AssistantAct: String, Encodable, Sendable {
    case send, edit, drop, allow, deny, undo, later
    /// Keeps what it noticed: the line named in the text, or every one that waits.
    case remember
    /// Doesn't, and it's never asked again.
    case refuse
}

/// What the person does to a rule or a fact.
nonisolated enum RuleChange: Equatable, Sendable {
    case on, off, delete
    case edit(String)
}

/// What the Mac says about its assistants.
nonisolated enum AssistantUpdate: Equatable, Sendable, Decodable {
    case list([AssistantRow])
    case thread(assistant: String, messages: [AssistantMessage], more: Bool)
    /// New, or a card's state changed: it replaces the message with its id.
    case message(assistant: String, AssistantMessage)
    case learned(assistant: String, rules: [AssistantRule], memory: [AssistantFact])
    case book([KeptAssistant])
    case setup(assistant: String, AssistantSetup)

    private enum Keys: String, CodingKey { case type, items, assistant, messages, more, message, rules, memory }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Keys.self)
        switch try container.decode(String.self, forKey: .type) {
        case "assistants":
            self = .list((try container.decodeIfPresent([Lenient<AssistantRow>].self, forKey: .items) ?? []).compactMap(\.value))
        case "assistant_thread":
            self = .thread(
                assistant: try container.decode(String.self, forKey: .assistant),
                messages: (try container.decodeIfPresent([Lenient<AssistantMessage>].self, forKey: .messages) ?? []).compactMap(\.value),
                more: (try? container.decodeIfPresent(Bool.self, forKey: .more)) ?? false
            )
        case "assistant_message":
            self = .message(assistant: try container.decode(String.self, forKey: .assistant), try container.decode(AssistantMessage.self, forKey: .message))
        case "assistant_book":
            // The servers that come along are the Mac's own to set up; the phone keeps none of them.
            self = .book((try container.decodeIfPresent([Lenient<KeptAssistant>].self, forKey: .items) ?? []).compactMap(\.value))
        case "assistant_setup":
            self = .setup(assistant: try container.decode(String.self, forKey: .assistant), try AssistantSetup(from: decoder))
        default:
            self = .learned(
                assistant: try container.decode(String.self, forKey: .assistant),
                rules: (try container.decodeIfPresent([Lenient<AssistantRule>].self, forKey: .rules) ?? []).compactMap(\.value),
                memory: (try container.decodeIfPresent([Lenient<AssistantFact>].self, forKey: .memory) ?? []).compactMap(\.value)
            )
        }
    }
}

/// One assistant, as the list shows it.
nonisolated struct AssistantRow: Decodable, Equatable, Sendable, Identifiable {
    let id: String
    let name: String
    /// Which of the personas it looks like.
    var persona = ""
    /// The agent whose CLI it runs on; nil for one this app doesn't know.
    var agent: Agent?
    var on = true
    var working = false
    /// What it does in its turn, in words: "Looking in Tracker…".
    var doing: String?
    var unread = 0
    /// Calls and drafts waiting for the person.
    var waiting = 0
    var checked: Date?
    /// A source's last error, in words.
    var problem: String?
    var nextDigest: Date?
    var mood = AssistantMood.done

    private enum CodingKeys: String, CodingKey {
        case id, name, persona, agent, on, working, doing, unread, waiting, checked, problem, mood
        case nextDigest = "next_digest"
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        name = try container.decode(String.self, forKey: .name)
        persona = (try? container.decodeIfPresent(String.self, forKey: .persona)) ?? ""
        agent = (try? container.decodeIfPresent(String.self, forKey: .agent)).flatMap { $0.flatMap(Agent.init(rawValue:)) }
        on = (try? container.decodeIfPresent(Bool.self, forKey: .on)) ?? true
        working = (try? container.decodeIfPresent(Bool.self, forKey: .working)) ?? false
        doing = try? container.decodeIfPresent(String.self, forKey: .doing)
        unread = (try? container.decodeIfPresent(Int.self, forKey: .unread)) ?? 0
        waiting = (try? container.decodeIfPresent(Int.self, forKey: .waiting)) ?? 0
        checked = (try? container.decodeIfPresent(Double.self, forKey: .checked)).flatMap { $0.map(Date.init(timeIntervalSince1970:)) }
        problem = try? container.decodeIfPresent(String.self, forKey: .problem)
        nextDigest = (try? container.decodeIfPresent(Double.self, forKey: .nextDigest)).flatMap { $0.map(Date.init(timeIntervalSince1970:)) }
        mood = (try? container.decodeIfPresent(AssistantMood.self, forKey: .mood)) ?? .done
    }

    /// What its line marks at its end, as the Mac's `line_state`: a source failing, waiting on you,
    /// working, or something unread; nothing while it's caught up.
    var state: AgentState? {
        if problem != nil { return .error }
        if waiting > 0 || mood == .needsYou { return .needsYou }
        if working { return .working }
        return unread > 0 ? .yourTurn : nil
    }

    /// What matters most among them, and whose it is, as the Mac's title bar carries it.
    static func most(_ rows: [AssistantRow]) -> (state: AgentState, who: [AssistantRow])? {
        for state in [AgentState.error, .needsYou, .yourTurn, .working] {
            let who = rows.filter { $0.state == state }
            if !who.isEmpty { return (state, who) }
        }
        return nil
    }
}

/// How an assistant looks now: each is one of its persona's moving pictures.
nonisolated enum AssistantMood: String, Decodable, Sendable, CaseIterable {
    case working
    case needsYou = "needs_you"
    case briefReady = "brief_ready"
    /// Caught up: also what an older Mac, which doesn't say, is taken for.
    case done
    case offDuty = "off_duty"
    case sleeping

    init(from decoder: Decoder) throws {
        self = AssistantMood(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .done
    }
}

/// One message of a thread.
nonisolated struct AssistantMessage: Decodable, Equatable, Sendable, Identifiable {
    enum Sender: String, Decodable, Sendable { case you, assistant, akyba }

    let id: Int
    let at: Date
    let from: Sender
    let text: String
    /// What can be done about it; nil when it has none, or one this app doesn't know.
    var card: AssistantCard?
    /// Where its card's buttons left it ("sent", "allowed"); nil while they wait.
    var state: String?
    var replyTo: Int?

    private enum CodingKeys: String, CodingKey {
        case id, at, from, text, card, state
        case replyTo = "reply_to"
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(Int.self, forKey: .id)
        at = Date(timeIntervalSince1970: try container.decode(Double.self, forKey: .at))
        from = (try? container.decode(Sender.self, forKey: .from)) ?? .akyba
        card = try? container.decodeIfPresent(AssistantCard.self, forKey: .card)
        let said = try container.decode(String.self, forKey: .text)
        // A card a newer Mac has can't be drawn, but what it says is never lost with it.
        let words = said.isEmpty && card == nil ? (try? container.decodeIfPresent(JSONValue.self, forKey: .card))?["text"]?.string : nil
        text = words ?? said
        state = try? container.decodeIfPresent(String.self, forKey: .state)
        replyTo = try? container.decodeIfPresent(Int.self, forKey: .replyTo)
    }
}

/// Something in a message the person can act on.
nonisolated enum AssistantCard: Decodable, Equatable, Sendable {
    /// The digest, by source, and how many items rules kept out.
    case brief(sections: [BriefSection], muted: Int)
    case urgent(source: String, title: String, why: String)
    /// A reply it wrote; Send makes the call, after any edit.
    case draft(action: Int, to: String, text: String)
    /// A call held for the person's yes, with the arguments it would be made with.
    case approval(action: Int, server: String, tool: String, arguments: JSONValue, readOnly: Bool)
    /// A rule or fact it learned; Undo turns it off.
    case learned(rule: String, text: String, memory: Bool)
    /// A reminder was set, in Akyba's words; Undo cancels it.
    case reminder(reminder: String, text: String)
    /// What a job's look found, told in the assistant's words (the message's text): the service it came
    /// from and the conversation, a link to each, whether something waits for the person, and the small
    /// things in a line.
    case telling(source: String, from: String, links: [Link], needsYou: Bool, also: String)
    /// A job that was set, changed or stopped, in Akyba's words; Undo puts it back as it was.
    case job(change: Int, text: String)
    /// Its personality was set to another level, as the person asked; Undo sets it back.
    case personality(text: String)
    /// A command it may now run without asking, or never, as the person asked; Undo takes it out again.
    case commands(text: String)
    /// What it noticed and asks once a week to remember; each line is answered, or every one at once.
    case noticed([Noticed])
    /// A job needs a server that's off: Allow switches it on.
    case connect(server: String, name: String)

    struct BriefSection: Decodable, Equatable, Sendable {
        let source: String
        let items: [String]
    }

    /// A conversation's link, by the name it's told by.
    struct Link: Decodable, Equatable, Sendable {
        var name = ""
        let url: URL

        private enum CodingKeys: String, CodingKey { case name, url }

        init(name: String = "", url: URL) {
            self.name = name
            self.url = url
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            name = (try? container.decodeIfPresent(String.self, forKey: .name)) ?? ""
            // Only a web address opens: what it says came from someone else's message.
            guard let url = URL(string: try container.decode(String.self, forKey: .url)), url.scheme?.lowercased() == "https" else {
                throw DecodingError.dataCorruptedError(forKey: .url, in: container, debugDescription: "Not a web address")
            }
            self.url = url
        }
    }

    /// A line of what it noticed.
    struct Noticed: Decodable, Equatable, Sendable {
        let id: String
        let text: String
        /// It's kept as a job, so its yes does it.
        var isJob = false
        /// "kept" or "refused"; nil while it waits.
        var answer: String?

        private enum CodingKeys: String, CodingKey { case id, text, keeps, answer }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            id = try container.decode(String.self, forKey: .id)
            text = try container.decode(String.self, forKey: .text)
            isJob = (try? container.decodeIfPresent(String.self, forKey: .keeps)) == "job"
            answer = try? container.decodeIfPresent(String.self, forKey: .answer)
        }
    }

    private enum Keys: String, CodingKey {
        case kind, sections, muted, source, title, why, action, to, text, server, tool, arguments, rule, memory, reminder
        case from, links, also, change, noticed, name
        case readOnly = "read_only"
        case needsYou = "needs_you"
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Keys.self)
        switch try container.decode(String.self, forKey: .kind) {
        case "brief":
            self = .brief(sections: try container.decode([BriefSection].self, forKey: .sections), muted: (try? container.decode(Int.self, forKey: .muted)) ?? 0)
        case "urgent":
            self = .urgent(source: try container.decode(String.self, forKey: .source), title: try container.decode(String.self, forKey: .title), why: (try? container.decode(String.self, forKey: .why)) ?? "")
        case "draft":
            self = .draft(action: try container.decode(Int.self, forKey: .action), to: try container.decode(String.self, forKey: .to), text: try container.decode(String.self, forKey: .text))
        case "approval":
            let arguments = try container.decodeIfPresent(JSONValue.self, forKey: .arguments) ?? .null
            self = .approval(action: try container.decode(Int.self, forKey: .action), server: try container.decode(String.self, forKey: .server),
                             tool: try container.decode(String.self, forKey: .tool), arguments: arguments,
                             readOnly: (try? container.decode(Bool.self, forKey: .readOnly)) ?? false)
        case "learned":
            self = .learned(rule: try container.decode(String.self, forKey: .rule), text: try container.decode(String.self, forKey: .text),
                            memory: (try? container.decode(Bool.self, forKey: .memory)) ?? false)
        case "reminder":
            self = .reminder(reminder: try container.decode(String.self, forKey: .reminder), text: try container.decode(String.self, forKey: .text))
        case "telling":
            self = .telling(source: (try? container.decodeIfPresent(String.self, forKey: .source)) ?? "", from: (try? container.decodeIfPresent(String.self, forKey: .from)) ?? "",
                            links: (try container.decodeIfPresent([Lenient<Link>].self, forKey: .links) ?? []).compactMap(\.value),
                            needsYou: (try? container.decodeIfPresent(Bool.self, forKey: .needsYou)) ?? false, also: (try? container.decodeIfPresent(String.self, forKey: .also)) ?? "")
        case "job":
            self = .job(change: try container.decode(Int.self, forKey: .change), text: try container.decode(String.self, forKey: .text))
        case "personality":
            self = .personality(text: try container.decode(String.self, forKey: .text))
        case "commands":
            self = .commands(text: try container.decode(String.self, forKey: .text))
        case "noticed":
            self = .noticed((try container.decode([Lenient<Noticed>].self, forKey: .noticed)).compactMap(\.value))
        case "connect":
            self = .connect(server: try container.decode(String.self, forKey: .server), name: (try? container.decodeIfPresent(String.self, forKey: .name)) ?? "")
        default:
            throw DecodingError.dataCorruptedError(forKey: .kind, in: container, debugDescription: "A card this app doesn't know")
        }
    }
}

/// A rule an assistant keeps, learned from the person's words.
nonisolated struct AssistantRule: Decodable, Equatable, Sendable, Identifiable {
    let id: String
    let text: String
    /// "mute", "always_urgent", "digest_only" or "style".
    let kind: String
    var scope: String?
    /// The person's words it came from.
    var why = ""
    var on = true

    private enum CodingKeys: String, CodingKey { case id, text, kind, scope, why, on }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        text = try container.decode(String.self, forKey: .text)
        kind = try container.decode(String.self, forKey: .kind)
        scope = try? container.decodeIfPresent(String.self, forKey: .scope)
        why = (try? container.decodeIfPresent(String.self, forKey: .why)) ?? ""
        on = (try? container.decodeIfPresent(Bool.self, forKey: .on)) ?? true
    }
}

/// A fact an assistant was told to remember.
nonisolated struct AssistantFact: Decodable, Equatable, Sendable, Identifiable {
    let id: String
    let date: String
    let text: String
    var on = true

    private enum CodingKeys: String, CodingKey { case id, date, text, on }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        date = (try? container.decode(String.self, forKey: .date)) ?? ""
        text = try container.decode(String.self, forKey: .text)
        on = (try? container.decodeIfPresent(Bool.self, forKey: .on)) ?? true
    }
}

/// A Mac's assistants as the phone knows them, taking in what the Mac says.
nonisolated struct AssistantsState: Equatable, Sendable {
    /// Nil until the Mac answers; a Mac from before assistants never does.
    var rows: [AssistantRow]?
    /// Each thread asked for, oldest message first.
    var threads: [String: [AssistantMessage]] = [:]
    /// Whether a thread has older messages than those here.
    var older: [String: Bool] = [:]
    var learned: [String: (rules: [AssistantRule], memory: [AssistantFact])] = [:]
    /// Each one's settings, once asked for.
    var book: [KeptAssistant]?
    /// What each does on its own, once asked for; a Mac from before jobs never says.
    var setups: [String: AssistantSetup] = [:]

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.rows == rhs.rows && lhs.threads == rhs.threads && lhs.older == rhs.older && lhs.book == rhs.book && lhs.setups == rhs.setups
            && lhs.learned.mapValues { $0.rules } == rhs.learned.mapValues { $0.rules }
            && lhs.learned.mapValues { $0.memory } == rhs.learned.mapValues { $0.memory }
    }

    mutating func take(_ update: AssistantUpdate) {
        switch update {
        case .list(let rows):
            self.rows = rows
        case .thread(let assistant, let messages, let more):
            // Ids count up by one: a newest page that starts past what's here left messages out
            // between them (a long time away), so it takes their place, and Earlier reads them.
            if let first = messages.first?.id, let last = threads[assistant]?.last?.id, first > last + 1 { threads[assistant] = nil }
            // Only the page that reaches furthest back knows what's older.
            if let first = messages.first?.id, first <= (threads[assistant]?.first?.id ?? .max) { older[assistant] = more }
            if messages.isEmpty, threads[assistant] == nil { older[assistant] = more }
            put(messages, in: assistant)
        case .message(let assistant, let message):
            put([message], in: assistant)
        case .learned(let assistant, let rules, let memory):
            learned[assistant] = (rules, memory)
        case .book(let kept):
            book = kept
        case .setup(let assistant, let setup):
            setups[assistant] = setup
        }
    }

    private mutating func put(_ messages: [AssistantMessage], in assistant: String) {
        var thread = threads[assistant] ?? []
        for message in messages {
            if let index = thread.firstIndex(where: { $0.id == message.id }) { thread[index] = message } else { thread.append(message) }
        }
        threads[assistant] = thread.sorted { $0.id < $1.id }
    }
}
