import Foundation

/// The demo Mac's assistants, one on each agent and one paused: what they said, what they hold for you,
/// what they learned and how they're set up. Answered in the protocol's own words, as a Mac does.
nonisolated struct DemoAssistants: Sendable {
    /// One assistant, and what's in its thread.
    private struct Made: Sendable {
        let id: String
        let name: String
        let persona: String
        let agent: String
        var on = true
        var working = false
        var unread = 0
        var problem: String?
        var thread: [JSONValue]
        var rules: [JSONValue] = []
        var memory: [JSONValue] = []
        var settings: JSONValue
        let instructions: String

        /// Held replies and calls without an answer yet.
        var waiting: Int {
            thread.count { message in
                message["state"] == nil && ["draft", "approval"].contains(message["card"]?["kind"]?.string ?? "")
            }
        }

        var row: JSONValue {
            let mood = !on ? "off_duty" : waiting > 0 || problem != nil ? "needs_you" : working ? "working" : unread > 0 ? "brief_ready" : "done"
            var row: [String: JSONValue] = [
                "id": .string(id), "name": .string(name), "persona": .string(persona), "agent": .string(agent), "on": .bool(on),
                "working": .bool(working), "unread": .integer(Int64(unread)), "waiting": .integer(Int64(waiting)), "mood": .string(mood),
            ]
            if on { row["next_digest"] = .integer(Int64(DemoAssistants.nextHour.timeIntervalSince1970)) }
            if let problem { row["problem"] = .string(problem) }
            return .object(row)
        }
    }

    private var made: [Made]
    private var following: Set<String> = []

    init(now: Date = .now, failing: Bool = false) {
        made = Self.everyone(now: now)
        if failing { made[2].problem = String(localized: "Calendar is signed out. Sign in to it in \(Agent.antigravity.displayName) on your Mac.") }
    }

    private static var nextHour: Date {
        Calendar.current.nextDate(after: .now, matching: DateComponents(minute: 0), matchingPolicy: .nextTime) ?? .now
    }

    // MARK: Answering

    /// What the Mac says to a request, in order.
    mutating func answer(_ request: AssistantRequest) -> [JSONValue] {
        switch request {
        case .list:
            return [list]
        case .thread(let id, let before, let follow):
            guard before == nil else { return [page(id, messages: [])] }
            guard follow else { following.remove(id); return [] }
            guard let index = index(id) else { return [Self.gone] }
            following.insert(id)
            made[index].unread = 0
            return [page(id, messages: made[index].thread), list]
        case .say(let id, let text, _):
            guard let index = index(id) else { return [Self.gone] }
            let message = add(["from": .string("you"), "text": .string(text)], to: index)
            made[index].working = true
            return [message, list]
        case .act(let id, let card, let act, let text):
            guard let index = index(id), let at = made[index].thread.firstIndex(where: { $0["id"]?.integer == card }) else { return [Self.gone] }
            var message = made[index].thread[at]
            if let text, let draft = message["card"] { message = message.with("card", draft.with("text", .string(text))) }
            message = message.with("state", .string(Self.outcome(act)))
            made[index].thread[at] = message
            if act == .undo, let rule = message["card"]?["rule"]?.string { change(rule, of: index, .off) }
            return [said(message, by: id), list]
        case .learned(let id):
            return index(id).map { [learned($0)] } ?? [Self.gone]
        case .rule(let id, let rule, let change):
            guard let index = index(id) else { return [Self.gone] }
            self.change(rule, of: index, change)
            return [learned(index)]
        case .book:
            return [book]
        case .save(let settings):
            guard let index = settings["id"]?.string.flatMap(index) else { return [Self.gone] }
            made[index].settings = settings
            made[index].on = settings["on"]?.bool ?? true
            return [book, list]
        }
    }

    /// Its answer to what you wrote, a moment later.
    mutating func reply(_ id: String) -> [JSONValue] {
        guard let index = index(id) else { return [] }
        made[index].working = false
        let message = add(["from": .string("assistant"), "text": .string(String(localized: "Noted. This is the demo Mac, so I can't look anything up, but a real assistant would answer here."))], to: index)
        if !following.contains(id) { made[index].unread += 1 }
        return (following.contains(id) ? [message] : []) + [list]
    }

    // MARK: The Mac's messages

    private static let gone: JSONValue = .object(["type": .string("failed"), "message": .string(String(localized: "That assistant isn't there any more."))])

    private var list: JSONValue { .object(["type": .string("assistants"), "items": .array(made.map(\.row))]) }

    private var book: JSONValue {
        .object(["type": .string("assistant_book"), "servers": .array([]), "items": .array(made.map { one in
            .object(["assistant": one.settings, "instructions": .string(one.instructions)])
        })])
    }

    private func index(_ id: String) -> Int? { made.firstIndex { $0.id == id } }

    private func page(_ id: String, messages: [JSONValue]) -> JSONValue {
        .object(["type": .string("assistant_thread"), "assistant": .string(id), "messages": .array(messages), "more": .bool(false)])
    }

    private func said(_ message: JSONValue, by id: String) -> JSONValue {
        .object(["type": .string("assistant_message"), "assistant": .string(id), "message": message])
    }

    private func learned(_ index: Int) -> JSONValue {
        .object(["type": .string("assistant_learned"), "assistant": .string(made[index].id), "rules": .array(made[index].rules), "memory": .array(made[index].memory)])
    }

    private mutating func add(_ fields: [String: JSONValue], to index: Int) -> JSONValue {
        let id = (made[index].thread.last?["id"]?.integer ?? 0) + 1
        let message = JSONValue.object(fields.merging(["id": .integer(Int64(id)), "at": .integer(Int64(Date.now.timeIntervalSince1970))]) { $1 })
        made[index].thread.append(message)
        return said(message, by: made[index].id)
    }

    private mutating func change(_ id: String, of index: Int, _ change: RuleChange) {
        func changed(_ items: [JSONValue]) -> [JSONValue] {
            items.compactMap { item in
                guard item["id"]?.string == id else { return item }
                return switch change {
                case .on: item.with("on", .bool(true))
                case .off: item.with("on", .bool(false))
                case .edit(let text): item.with("text", .string(text))
                case .delete: nil
                }
            }
        }
        made[index].rules = changed(made[index].rules)
        made[index].memory = changed(made[index].memory)
    }

    private static func outcome(_ act: AssistantAct) -> String {
        switch act {
        case .send, .edit: "sent"
        case .drop: "dropped"
        case .allow: "allowed"
        case .deny: "denied"
        case .undo: "undone"
        case .later: "later"
        }
    }

    // MARK: Making them up

    private static func everyone(now: Date) -> [Made] {
        let minutes = { (ago: Int) in JSONValue.integer(Int64(now.timeIntervalSince1970) - Int64(ago * 60)) }
        func message(_ id: Int64, _ ago: Int, _ from: String, _ text: String, card: [String: JSONValue]? = nil, state: String? = nil) -> JSONValue {
            var fields: [String: JSONValue] = ["id": .integer(id), "at": minutes(ago), "from": .string(from), "text": .string(text)]
            if let card { fields["card"] = .object(card) }
            if let state { fields["state"] = .string(state) }
            return .object(fields)
        }
        func brief(_ muted: Int64) -> [String: JSONValue] { ["kind": .string("brief"), "sections": .array([]), "muted": .integer(muted)] }
        func rule(_ id: String, _ text: String, kind: String, scope: String?, why: String, on: Bool = true) -> JSONValue {
            var fields: [String: JSONValue] = ["id": .string(id), "text": .string(text), "kind": .string(kind), "at": minutes(300), "why": .string(why), "from_message": .integer(1), "on": .bool(on)]
            if let scope { fields["scope"] = .string(scope) }
            return .object(fields)
        }
        return [
            Made(id: "asst-1", name: "Spool", persona: "spool", agent: "codex", thread: [
                message(1, 190, "you", "The acme-web newsletter is never urgent."),
                message(2, 190, "assistant", "", card: ["kind": .string("learned"), "rule": .string("r1"), "text": .string("The acme-web newsletter waits for the digest."), "memory": .bool(false)]),
                message(3, 95, "assistant", "**Mail**\n- sam@example.com asks for the release notes of ABC-123 before Thursday\n- The invoice from acme-hosting is in, due on the 30th\n\n**Tracker**\n- ABC-128 moved to In review", card: brief(4)),
                message(4, 24, "assistant", "", card: ["kind": .string("urgent"), "source": .string("Chat"), "title": .string("The acme-web release stopped"), "why": .string("Riley asks you in #releases to look at the failed check before 15:00.")]),
                message(5, 23, "you", "Tell Sam the notes come on Wednesday, and move ABC-123 to In review."),
                message(6, 22, "assistant", "", card: ["kind": .string("draft"), "action": .integer(1), "to": .string("sam@example.com"), "text": .string("Hi Sam,\n\nThe release notes for ABC-123 come on Wednesday, a day before you need them.")]),
                message(7, 22, "assistant", "", card: ["kind": .string("approval"), "action": .integer(2), "server": .string("tracker"), "tool": .string("update_issue"), "arguments": .object([
                    "issue": .string("ABC-123"), "status": .string("In review"),
                    "comment": .string("The release notes come on Wednesday, so this can be reviewed before then."),
                    "fields": .object(["due_date": .string("2026-12-23"), "labels": .array([.string("release"), .string("docs")])]),
                ]), "read_only": .bool(false)]),
            ], rules: [
                rule("r1", "The acme-web newsletter waits for the digest.", kind: "digest_only", scope: "Mail", why: "The acme-web newsletter is never urgent"),
                rule("r2", "Keep replies to three sentences.", kind: "style", scope: nil, why: "shorter, three sentences at most"),
            ], memory: [
                .object(["id": .string("m1"), "date": .string("2026-12-14"), "text": .string("Sam (sam@example.com) runs the releases."), "on": .bool(true)]),
            ], settings: settings("asst-1", "Spool", "spool", agent: "codex", servers: ["mail", "chat", "tracker"], sources: [("Mail", "mail", "search_messages", 5), ("Chat", "chat", "list_mentions", 5), ("Tracker", "tracker", "list_updates", 15)], tools: [("mail", "send_reply", "ask"), ("tracker", "update_issue", "ask"), ("mail", "delete_message", "off")]),
                 instructions: "You write my briefs. Each digest is a short list per source: who, what, and what they need from me. Interrupt me only for what can't wait until the next brief."),
            Made(id: "asst-2", name: "Relay", persona: "relay", agent: "claude", working: true, thread: [
                message(1, 2, "you", "Did anyone answer about the upload limit?"),
            ], settings: settings("asst-2", "Relay", "relay", agent: "claude", servers: ["mail"], sources: [("Mail", "mail", "search_messages", 10)], tools: []),
                 instructions: "You read my mail. Draft short replies when one is obvious, for me to send."),
            Made(id: "asst-3", name: "Reel", persona: "reel", agent: "antigravity", unread: 1, thread: [
                message(1, 50, "you", "Tomorrow at nine, message me with a poem."),
                message(2, 50, "akyba", "Reminder set: A poem, tomorrow at 09:00", card: ["kind": .string("reminder"), "reminder": .string("t1"), "text": .string("Reminder set: A poem, tomorrow at 09:00")]),
                message(3, 40, "assistant", "**Today**\n- 11:00 Design review, 30 minutes\n- 14:00 Planning with acme-api; the agenda is in ABC-140", card: brief(0)),
            ], settings: settings("asst-3", "Reel", "reel", agent: "antigravity", servers: ["calendar"], sources: [("Calendar", "calendar", "list_events", 15)], tools: []),
                 instructions: "You keep my calendar. Each morning, tell me the day's meetings and what to read before each."),
            Made(id: "asst-4", name: "Null", persona: "null", agent: "claude", on: false, thread: [], settings: settings("asst-4", "Null", "null", agent: "claude", on: false, servers: [], sources: [], tools: []),
                 instructions: "You stay quiet. Say nothing unless something truly can't wait."),
        ]
    }

    private static func settings(_ id: String, _ name: String, _ persona: String, agent: String, on: Bool = true, servers: [String], sources: [(String, String, String, Int64)], tools: [(String, String, String)]) -> JSONValue {
        let weekdays = JSONValue.array(["mon", "tue", "wed", "thu", "fri"].map(JSONValue.string))
        return .object([
            "id": .string(id), "name": .string(name), "persona": .string(persona), "engine": .object(["agent": .string(agent)]), "on": .bool(on),
            "servers": .array(servers.map(JSONValue.string)),
            "sources": .array(sources.enumerated().map { index, source in
                .object(["id": .string("source-\(index)"), "label": .string(source.0), "server": .string(source.1), "tool": .string(source.2), "every_minutes": .integer(source.3)])
            }),
            "tools": .array(tools.map { .object(["server": .string($0.0), "tool": .string($0.1), "policy": .string($0.2), "set_by": .string("you")]) }),
            "notify": .object([
                "digest": .object(["days": weekdays, "every": .integer(1), "between": .array([.string("08:00"), .string("18:00")])]),
                "status": .object(["days": weekdays, "at": .string("09:00")]),
                "quiet_hours": .array([.string("22:00"), .string("07:00")]),
            ]),
        ])
    }
}
