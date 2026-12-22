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
        var doing: String?
        var unread = 0
        var problem: String?
        var thread: [JSONValue]
        var rules: [JSONValue] = []
        var memory: [JSONValue] = []
        var settings: JSONValue
        let instructions: String
        var personality: JSONValue = .object(["level": .string("balanced")])
        var length: JSONValue = .object(["level": .string("normal")])
        /// What it does on its own, as `assistant_setup` has it.
        var jobs: [JSONValue] = []
        var versions: [JSONValue] = []
        var asksWeekly = true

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
            if working, let doing { row["doing"] = .string(doing) }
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
            if act == .remember || act == .refuse {
                message = Self.noticed(message, act, line: text)
            } else {
                if let text, let draft = message["card"] { message = message.with("card", draft.with("text", .string(text))) }
                message = message.with("state", .string(Self.outcome(act)))
            }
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
        case .save(let settings, let personality, let length):
            guard let index = settings["id"]?.string.flatMap(index) else { return [Self.gone] }
            made[index].settings = settings
            made[index].on = settings["on"]?.bool ?? true
            if let personality { made[index].personality = Self.json(personality) }
            if let length { made[index].length = Self.json(length) }
            return [book, list]
        case .setup(let id):
            return index(id).map { [setup($0)] } ?? [Self.gone]
        case .change(let id, let change):
            guard let index = index(id) else { return [Self.gone] }
            return self.change(change, of: index)
        case .stop(let id):
            guard let index = index(id), made[index].working else { return [] }
            made[index].working = false
            return [add(["from": .string("akyba"), "text": .string(String(localized: "Stopped."))], to: index), list]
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
            .object(["assistant": one.settings, "instructions": .string(one.instructions), "personality": one.personality, "length": one.length])
        })])
    }

    private func setup(_ index: Int) -> JSONValue {
        let examples = ["Every weekday at 9, tell me what's on my list", "Tell me when Sam writes", "Remind me at 17:00 to write down what I did"]
        return .object([
            "type": .string("assistant_setup"), "assistant": .string(made[index].id), "jobs": .array(made[index].jobs),
            "versions": .array(made[index].versions), "examples": .array(examples.map(JSONValue.string)), "asks_weekly": .bool(made[index].asksWeekly),
        ])
    }

    private static func json(_ value: some Encodable) -> JSONValue {
        (try? JSONDecoder().decode(JSONValue.self, from: JSONEncoder().encode(value))) ?? .null
    }

    /// A job tried, paused, resumed or stopped by hand, a version brought back, or the weekly question.
    private mutating func change(_ change: AssistantJobChange, of index: Int) -> [JSONValue] {
        func job(_ id: String, _ edit: (inout JSONValue) -> Void) {
            guard let at = made[index].jobs.firstIndex(where: { $0["id"]?.string == id }) else { return }
            edit(&made[index].jobs[at])
        }
        var said: [JSONValue] = []
        switch change {
        case .tryNow(let id):
            let what = made[index].jobs.first { $0["id"]?.string == id }?["what"]?.string ?? ""
            said.append(add(["from": .string("assistant"), "text": .string(String(localized: "Tried it now (\(what)): nothing new since this morning."))], to: index))
        case .pause(let id):
            job(id) { $0 = $0.with("on", .bool(false)).with("paused", .string(String(localized: "Paused"))) }
        case .resume(let id):
            job(id) { $0 = $0.with("on", .bool(true)).with("paused", .null) }
        case .remove(let id):
            let what = made[index].jobs.first { $0["id"]?.string == id }?["what"]?.string ?? ""
            made[index].jobs.removeAll { $0["id"]?.string == id }
            let card: [String: JSONValue] = ["kind": .string("job"), "change": .integer(9), "text": .string(String(localized: "Job stopped: \(what)"))]
            said.append(add(["from": .string("akyba"), "text": .string(String(localized: "Job stopped: \(what)")), "card": .object(card)], to: index))
        case .restore:
            break
        case .asksWeekly(let on):
            made[index].asksWeekly = on
        }
        return said + [setup(index)]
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
        // A noticed card's lines are answered, not the card.
        case .remember, .refuse: ""
        }
    }

    /// A noticed card with its line `line` answered, or every one that waits.
    private static func noticed(_ message: JSONValue, _ act: AssistantAct, line: String?) -> JSONValue {
        guard let card = message["card"], let lines = card["noticed"]?.array else { return message }
        let answered = lines.map { one in
            guard one["answer"] == nil, line == nil || one["id"]?.string == line else { return one }
            return one.with("answer", .string(act == .remember ? "kept" : "refused"))
        }
        return message.with("card", card.with("noticed", .array(answered)))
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
            Made(id: "asst-2", name: "Relay", persona: "relay", agent: "claude", working: true, doing: "Looking in Mail…", thread: [
                message(1, 1500, "assistant", "**Mail**\n- acme-hosting renewed the certificate for acme-web\n- Two newsletters, kept for the weekend\n\n**Chat**\n- Riley shared the plan for the release on Friday", card: brief(3)),
                message(2, 400, "you", "What came in overnight?"),
                message(3, 400, "assistant", "Three things: a build report from acme-api, all green; a calendar invite for Thursday's design review; and a question from Riley about the upload limit, which I've kept for you."),
                message(4, 380, "you", "Keep build reports for the digest."),
                message(5, 150, "assistant", "**Mail**\n- The invoice from acme-hosting is in, due on the 30th\n- sam@example.com shared the launch plan\n\n**Chat**\n- #acme-web agreed on Thursday for the design review", card: brief(2)),
                message(6, 60, "you", "Tell me when Sam writes about the release."),
                message(7, 60, "assistant", "I will. Anything from Sam about ABC-123 comes to you at once; the rest waits for the digest."),
                message(9, 30, "assistant", "Sam asks whether the release notes for ABC-123 are ready. He needs them before Friday, so I wrote a reply below.", card: [
                    "kind": .string("telling"), "source": .string("Chat messages"), "from": .string("DM with Sam"),
                    "links": .array([.object(["name": .string("DM with Sam"), "url": .string("https://chat.example.com/archives/D1/p100")])]),
                    "needs_you": .bool(true), "also": .string("a thanks from Riley."),
                ]),
                message(10, 30, "assistant", "", card: ["kind": .string("draft"), "action": .integer(3), "to": .string("Sam"), "text": .string("They're ready on Thursday, a day before you need them.")]),
                message(11, 12, "assistant", "Riley moved the design review to Thursday at 11:00.", card: [
                    "kind": .string("telling"), "source": .string("Chat messages"), "from": .string("#acme-web"),
                    "links": .array([.object(["name": .string("#acme-web"), "url": .string("https://chat.example.com/archives/C2/p200")])]),
                    "needs_you": .bool(false),
                ]),
                message(12, 2, "you", "Did anyone answer about the upload limit?"),
            ], settings: settings("asst-2", "Relay", "relay", agent: "claude", servers: ["mail"], sources: [("Mail", "mail", "search_messages", 10)], tools: []),
                 instructions: "You read my mail. Draft short replies when one is obvious, for me to send."),
            Made(id: "asst-3", name: "Reel", persona: "reel", agent: "antigravity", unread: 1, thread: [
                message(1, 1500, "assistant", "**Tomorrow**\n- 09:00 Planning with acme-web, an hour\n- 11:00 One-to-one with Sam\n- 16:00 Demo of the upload list; the notes are in ABC-131", card: brief(1)),
                message(2, 300, "assistant", "**Today**\n- 10:00 Stand-up with acme-web, 15 minutes\n- 15:30 Review of the launch plan; read the doc Sam shared", card: brief(0)),
                message(3, 240, "you", "Move my 15:30 if it clashes with anything."),
                message(4, 240, "assistant", "Nothing clashes: 15:30 is the only meeting this afternoon, so it stays."),
                message(5, 50, "you", "Tomorrow at nine, message me with a poem."),
                message(6, 50, "akyba", "Reminder set: A poem, tomorrow at 09:00", card: ["kind": .string("reminder"), "reminder": .string("t1"), "text": .string("Reminder set: A poem, tomorrow at 09:00")]),
                message(7, 45, "you", "Every Friday at 16:00, tell me next week's meetings."),
                message(8, 45, "akyba", "Job set: Fridays at 16:00, next week's meetings", card: ["kind": .string("job"), "change": .integer(1), "text": .string("Job set: Fridays at 16:00, next week's meetings")]),
                message(9, 45, "akyba", "", card: ["kind": .string("connect"), "server": .string("docs"), "name": .string("Docs")]),
                message(10, 40, "assistant", "**Today**\n- 11:00 Design review, 30 minutes\n- 14:00 Planning with acme-api; the agenda is in ABC-140", card: brief(0)),
                message(11, 20, "assistant", "I noticed two things. Should I do them?", card: ["kind": .string("noticed"), "noticed": .array([
                    .object(["id": .string("n1"), "text": .string("Every Monday at 08:30, the week's meetings in a line each"), "keeps": .string("job"), "why": .string("asked 3 Mondays running")]),
                    .object(["id": .string("n2"), "text": .string("Design reviews are never urgent"), "keeps": .string("rule"), "rule": .string("digest_only"), "why": .string("design reviews can wait")]),
                ])]),
            ], settings: settings("asst-3", "Reel", "reel", agent: "antigravity", servers: ["calendar"], sources: [("Calendar", "calendar", "list_events", 15)], tools: []),
                 instructions: "You keep my calendar. Each morning, tell me the day's meetings and what to read before each.",
                 personality: .object(["level": .string("expressive")]), length: .object(["level": .string("short")]),
                 jobs: [
                     job("j1", "the day's meetings and what to read before each", "Weekdays at 08:00", runs: [("Today at 08:00", "Told you: 2 meetings"), ("Yesterday at 08:00", "Told you: 4 meetings"), ("Fri at 08:00", "Nothing to say: no meetings")]),
                     job("j2", "next week's meetings", "Fridays at 16:00", waitsFor: "Docs", asked: "You asked for this in the chat, today", canTry: false),
                     job("j3", "", "Quiet from 22:00 to 07:00, only urgent news", canTry: false),
                 ],
                 versions: [
                     version(2, "Today at 10:12", "Changed by you", "Next week's meetings on Fridays", jobs: [("both", "Weekdays at 08:00: the day's meetings and what to read before each"), ("now", "Fridays at 16:00: next week's meetings")]),
                     version(1, "Mon 14 Dec at 09:30", "Made by you", "Made", text: [("both", "You keep my calendar. Each morning, tell me the day's meetings"), ("then", " and nothing else"), ("both", ".")], jobs: [("both", "Weekdays at 08:00: the day's meetings and what to read before each"), ("now", "Fridays at 16:00: next week's meetings")]),
                 ]),
            Made(id: "asst-4", name: "Null", persona: "null", agent: "claude", on: false, thread: [], settings: settings("asst-4", "Null", "null", agent: "claude", on: false, servers: [], sources: [], tools: []),
                 instructions: "You stay quiet. Say nothing unless something truly can't wait."),
        ]
    }

    private static func job(_ id: String, _ what: String, _ when: String, waitsFor: String? = nil, asked: String? = nil, canTry: Bool = true, runs: [(String, String)] = []) -> JSONValue {
        var job: [String: JSONValue] = ["id": .string(id), "what": .string(what), "when": .string(when), "on": .bool(true), "can_try": .bool(canTry),
                                        "runs": .array(runs.map { .array([.string($0.0), .string($0.1)]) })]
        if let waitsFor { job["waits_for"] = .string(waitsFor) }
        if let asked { job["asked"] = .string(asked) }
        return .object(job)
    }

    private static func version(_ number: Int64, _ when: String, _ by: String, _ changed: String, text: [(String, String)] = [], jobs: [(String, String)] = []) -> JSONValue {
        let pairs = { (runs: [(String, String)]) in JSONValue.array(runs.map { .array([.string($0.0), .string($0.1)]) }) }
        return .object(["version": .integer(number), "when": .string(when), "by": .string(by), "changed": .string(changed), "text": pairs(text), "jobs": pairs(jobs)])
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
