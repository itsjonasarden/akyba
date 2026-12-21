import CoreGraphics
import Foundation
import Testing
@testable import Akyba

/// The Mac's assistants on the phone: how what they say is shown, and answering them.
@MainActor struct AssistantsTests {
    // MARK: Reading

    private static func update(_ json: String) throws -> AssistantUpdate {
        try JSONDecoder().decode(AssistantUpdate.self, from: Data(json.utf8))
    }

    private static func message(_ id: Int = 1, from: String = "assistant", text: String = "", card: String? = nil, state: String? = nil) throws -> AssistantMessage {
        let extra = (card.map { #","card":\#($0)"# } ?? "") + (state.map { #","state":"\#($0)""# } ?? "")
        let json = #"{"id":\#(id),"at":1797238800,"from":"\#(from)","text":\#(String(decoding: try JSONEncoder().encode(text), as: UTF8.self))\#(extra)}"#
        return try JSONDecoder().decode(AssistantMessage.self, from: Data(json.utf8))
    }

    private static let draft = #"{"kind":"draft","action":1,"to":"Sam","text":"On it: ABC-123."}"#
    private static let call = #"{"kind":"approval","action":2,"server":"tracker","tool":"update_issue","arguments":{"status":"In review","id":9007199254740993,"tags":[],"done":true},"read_only":false}"#

    @Test func aHeldReplyAsksUntilItsAnswered() throws {
        let question = AssistantShape.Question(words: "Send this reply to Sam?", body: .reply("On it: ABC-123."))
        #expect(AssistantShape(try Self.message(card: Self.draft)) == .ask(question, answers: [.send, .edit, .drop]))
        #expect(AssistantShape(try Self.message(card: Self.draft, state: "later")) == .ask(question, answers: [.send, .edit, .drop]), "put off, it still waits")
        #expect(AssistantShape(try Self.message(card: Self.draft, state: "dropped")) == .answered(question, outcome: "Dropped"))
    }

    private static func held(_ arguments: String, tool: String = "update_issue") throws -> HeldCall {
        HeldCall(server: "tracker", tool: tool, arguments: try JSONDecoder().decode(JSONValue.self, from: Data(arguments.utf8)))
    }

    @Test func aHeldCallAsksInWords() throws {
        guard case .ask(let question, let answers) = AssistantShape(try Self.message(card: Self.call)), case .call(let call) = question.body else {
            Issue.record("not a held call")
            return
        }
        #expect(question.words == "Update issue on Tracker?" && answers == [.allow, .deny])
        #expect(call.tool == "update_issue", "the exact name is kept")
        // The number is one a Double can't hold: rounded, you'd agree to another issue than it changes.
        #expect(call.inputs == [
            .init(name: "Done", value: .text("Yes")), .init(name: "ID", value: .text("9007199254740993")),
            .init(name: "Status", value: .text("In review")), .init(name: "Tags", value: .nothing("Empty")),
        ])
        #expect(try Self.held("{}").inputs.isEmpty)
    }

    @Test func everythingACallSendsHasARow() throws {
        let call = try Self.held(#"{"fields":{"labels":["a","b"],"due":null},"people":[{"name":"Sam"},"x"],"note":"","deep":{"a":{"b":{"c":1}}}}"#)
        #expect(call.inputs == [
            .init(name: "Deep", value: .group([.init(name: "A", value: .group([.init(name: "B", value: .code("{\n  \"c\": 1\n}"))]))])),
            .init(name: "Fields", value: .group([.init(name: "Due", value: .nothing("None")), .init(name: "Labels", value: .list([.text("a"), .text("b")]))])),
            .init(name: "Note", value: .nothing("Empty")),
            .init(name: "People", value: .group([.init(name: "Item 1", value: .group([.init(name: "Name", value: .text("Sam"))])), .init(name: "Item 2", value: .text("x"))])),
        ])
        #expect(try Self.held(#"["a"]"#).inputs == [.init(name: nil, value: .list([.text("a")]))])
        #expect(try Self.held(#"{"issue_id":1,"issueId":2}"#).inputs.map(\.name) == ["issueId", "issue_id"], "two that read the same keep their own names")
    }

    @Test func whatCantBeSeenIsWrittenOut() throws {
        let call = try Self.held(#"{"to":"sam\u200b@example.com\u202e"}"#)
        #expect(call.inputs == [.init(name: "To", value: .text(#"sam\u200b@example.com\u202e"#))])
        #expect(call.exact.contains(#"sam\u200b@example.com\u202e"#))
        #expect(HeldCall.visible("👩‍💻 ❤️ שלום\nok") == "👩‍💻 ❤️ שלום\nok")
        #expect(HeldCall.visible("a\u{200D}b", strict: true) == #"a\u200db"#)
    }

    @Test func namesReadAsWords() {
        #expect(["search_messages", "sendMessage", "create-event", "get_url", "claude.ai Slack", "listAPIKeys", "_"].map(HeldCall.spoken)
            == ["Search messages", "Send message", "Create event", "Get URL", "claude.ai Slack", "List API keys", "_"])
    }

    @Test func aDigestWithoutWordsListsItsSources() throws {
        let card = #"{"kind":"brief","sections":[{"source":"Mail","items":["One","Two"]},{"source":"Chat","items":["Three"]}],"muted":2}"#
        #expect(AssistantShape(try Self.message(card: card)) == .digest(text: "**Mail**\n- One\n- Two\n\n**Chat**\n- Three", muted: 2))
        #expect(AssistantShape(try Self.message(text: "All quiet.", card: card)) == .digest(text: "All quiet.", muted: 2))
    }

    @Test func aRuleItLearnedCanBeUndoneOnce() throws {
        let card = #"{"kind":"learned","rule":"r1","text":"No newsletters.","memory":false}"#
        #expect(AssistantShape(try Self.message(card: card)) == .learned(text: "No newsletters.", memory: false, undone: false))
        #expect(AssistantShape(try Self.message(card: card, state: "undone")) == .learned(text: "No newsletters.", memory: false, undone: true))
    }

    @Test func aReminderCanBeUndoneUntilItComes() throws {
        let words = "Reminder set: A poem, today at 11:16"
        let card = #"{"kind":"reminder","reminder":"t1","text":"Reminder set: A poem, today at 11:16"}"#
        #expect(AssistantShape(try Self.message(from: "akyba", text: words, card: card)) == .reminder(text: words, outcome: nil))
        #expect(AssistantShape(try Self.message(from: "akyba", text: words, card: card, state: "undone")) == .reminder(text: words, outcome: "Undone"))
        #expect(AssistantShape(try Self.message(from: "akyba", text: words, card: card, state: "sent")) == .reminder(text: words, outcome: "Sent"))
    }

    @Test func aCardOfANewerMacStillShowsItsWords() throws {
        let card = #"{"kind":"hologram","text":"In the card.","beam":{"wide":true}}"#
        #expect(AssistantShape(try Self.message(from: "akyba", text: "In the message.", card: card, state: "undone")) == .note("In the message."))
        #expect(AssistantShape(try Self.message(text: "In the message.", card: card)) == .answer("In the message."))
        #expect(AssistantShape(try Self.message(from: "akyba", card: card)) == .note("In the card."), "words only the card has")
    }

    @Test func theDemosReminderIsUndone() throws {
        var demo = DemoAssistants()
        let said = demo.answer(.act(assistant: "asst-3", card: 2, act: .undo, text: nil))
        let message = try JSONDecoder().decode(AssistantMessage.self, from: JSONEncoder().encode(try #require(said.first?["message"])))
        #expect(AssistantShape(message) == .reminder(text: "Reminder set: A poem, tomorrow at 09:00", outcome: "Undone"))
    }

    @Test func strongLinesAreHeadingsAndTheRestIsPlain() {
        #expect(AssistantShape.plain("**Mail**\n- **Sam** asks\n__Chat__:\nuse `**kwargs**`") == "# Mail\n- Sam asks\n# Chat\nuse `**kwargs**`")
        #expect(AssistantShape.plain("**One** and **two**") == "One and two", "two strong words aren't a heading")
        #expect(AssistantShape.plain("```\n**kept**\n```") == "```\n**kept**\n```")
    }

    @Test func saysWhenAsTheMacDoes() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        // Monday 21 December 2026, 15:00.
        let now = Date(timeIntervalSince1970: 1_797_865_200)
        func when(_ hoursAgo: Double) -> String { AssistantShape.when(now.addingTimeInterval(-hoursAgo * 3600), now: now, calendar: calendar) }
        #expect(when(1) == "14:00")
        #expect(when(24) == "Yesterday 15:00")
        #expect(when(72) == "Fri 15:00")
        #expect(when(240) == "11 Dec")
    }

    // MARK: Their state

    private static func row(_ id: String, _ fields: String = "") throws -> AssistantRow {
        try JSONDecoder().decode(AssistantRow.self, from: Data(#"{"id":"\#(id)","name":"\#(id)"\#(fields)}"#.utf8))
    }

    @Test func theWayInCarriesWhatMattersMost() throws {
        let news = try Self.row("a", #","unread":2"#), works = try Self.row("b", #","working":true"#)
        let asks = try Self.row("c", #","working":true,"waiting":1"#), fails = try Self.row("d", #","waiting":1,"problem":"Signed out""#)
        #expect([news, works, asks, fails].map(\.state) == [.yourTurn, .working, .needsYou, .error])
        #expect(AssistantRow.most([news, works, asks, fails])?.state == .error)
        #expect(AssistantRow.most([works, asks, asks])?.who.count == 2)
        #expect(AssistantRow.most([works, news])?.state == .yourTurn)
        #expect(AssistantRow.most([try Self.row("e")]) == nil)
    }

    // MARK: Answering

    /// A client whose requests are kept instead of sent.
    private final class Sent { var requests: [AssistantRequest] = [] }

    private func client() -> (AssistantsClient, Sent) {
        let (client, sent) = (AssistantsClient(), Sent())
        client.send = { sent.requests.append($0) }
        return (client, sent)
    }

    @Test func aCardIsAnsweredOnce() throws {
        let (client, sent) = client()
        client.act(.send, on: 1, in: "a")
        client.act(.drop, on: 1, in: "a")
        #expect(sent.requests == [.act(assistant: "a", card: 1, act: .send)], "a second press while it's on its way does nothing")
        #expect(client.isPressed(1, in: "a") && !client.isPressed(1, in: "b"))
        client.take(.message(assistant: "a", try Self.message(card: Self.draft, state: "sent")))
        #expect(!client.isPressed(1, in: "a"))
    }

    @Test func aCardTheMacCouldntAnswerCanBePressedAgain() {
        let (client, sent) = client()
        client.act(.allow, on: 1, in: "a")
        client.forgetAsked()
        client.act(.allow, on: 1, in: "a")
        #expect(sent.requests.count == 2)
    }

    @Test func pausingKeepsEverySetting() throws {
        let (client, sent) = client()
        client.take(.list([try Self.row("a")]))
        client.turn("a", on: false)
        #expect(sent.requests == [.book])
        #expect(try !client.isOn(Self.row("a")))
        let book = try Self.update(#"{"type":"assistant_book","items":[{"assistant":{"id":"a","on":true,"created":9007199254740993,"later":{"new":[1,2.5,null]}},"instructions":"Read my mail."},{"assistant":{"id":"b","on":true}}],"servers":[]}"#)
        client.take(book)
        let saved = JSONValue.object(["id": .string("a"), "on": .bool(false), "created": .integer(9_007_199_254_740_993), "later": .object(["new": .array([.integer(1), .number(2.5), .null])])])
        #expect(sent.requests == [.book, .save(saved)])
        client.take(book)
        #expect(sent.requests.count == 2, "the book that answers the save saves nothing")
        #expect(client.settings(of: "a")?.instructions == "Read my mail.")
        client.take(.list([try Self.row("a", #","on":false"#)]))
        #expect(try client.isOn(Self.row("a")), "the list has it now, so the list is what counts")
    }

    @Test func pausingOneThatWasDeletedSavesNothing() throws {
        let (client, sent) = client()
        client.turn("a", on: false)
        client.take(try Self.update(#"{"type":"assistant_book","items":[]}"#))
        #expect(sent.requests == [.book])
        #expect(try client.isOn(Self.row("a")))
    }

    @Test func threadsOnScreenAreFollowedAgainAfterAReconnect() {
        let (client, sent) = client()
        client.follow("a")
        client.follow("b")
        client.unfollow("b")
        sent.requests = []
        client.connected()
        #expect(sent.requests == [.list, .thread(assistant: "a", before: nil, follow: true)])
    }

    @Test func aGapInAThreadIsNeverHidden() throws {
        var state = AssistantsState()
        state.take(.thread(assistant: "a", messages: [try Self.message(1), try Self.message(2)], more: false))
        state.take(.thread(assistant: "a", messages: [try Self.message(3)], more: true))
        #expect(state.threads["a"]?.map(\.id) == [1, 2, 3] && state.older["a"] == false)
        state.take(.thread(assistant: "a", messages: [try Self.message(9)], more: true))
        #expect(state.threads["a"]?.map(\.id) == [9] && state.older["a"] == true, "Earlier reads what came between")
    }

    // MARK: Settings

    @Test func readsHowItsSetUp() throws {
        let json = #"{"assistant":{"id":"a","engine":{"agent":"antigravity","model":"fast"},"servers":["mail"],"sources":[{"id":"s","label":"Mail","server":"mail","tool":"search","every_minutes":10}],"tools":[{"server":"mail","tool":"send","policy":"ask"},{"server":"mail","tool":"new","policy":"sometimes"}],"notify":{"digest":{"days":["mon","tue","wed","thu","fri"],"every":1,"between":["08:00","18:00"]},"status":{"days":["sat","sun"],"at":"09:00"},"quiet_hours":["22:00","07:00"],"quiet_means_silent":true}},"instructions":"Read my mail."}"#
        let kept = try JSONDecoder().decode(KeptAssistant.self, from: Data(json.utf8))
        #expect(kept.agent == .antigravity && kept.model == "fast" && kept.sortingModel == nil)
        #expect(kept.digest?.words == "Weekdays, every hour from 08:00 to 18:00")
        #expect(kept.status?.words == "Weekends at 09:00")
        #expect(kept.quietHours?.from == "22:00" && kept.quietIsSilent)
        #expect(kept.sources == [.init(id: "s", label: "Mail", server: "mail", tool: "search", minutes: 10)])
        #expect(kept.tools == [.init(server: "mail", tool: "send", leave: .ask)], "a leave this app doesn't know isn't shown as another")
    }

    // MARK: The demo and the art

    @Test func theDemosHeldReplyGoesOutAsEdited() throws {
        var demo = DemoAssistants()
        func read(_ said: [JSONValue]) throws -> [AssistantUpdate] {
            try said.map { try JSONDecoder().decode(AssistantUpdate.self, from: JSONEncoder().encode($0)) }
        }
        var state = AssistantsState()
        for update in try read(demo.answer(.list) + demo.answer(.thread(assistant: "asst-1", before: nil, follow: true))) { state.take(update) }
        #expect(Set(state.rows?.compactMap(\.agent) ?? []) == Set(Agent.allCases), "one on each agent")
        #expect(state.rows?.first?.waiting == 2)
        let held = try #require(state.threads["asst-1"]?.first { if case .draft = $0.card { true } else { false } })
        for update in try read(demo.answer(.act(assistant: "asst-1", card: held.id, act: .edit, text: "On Wednesday."))) { state.take(update) }
        let sent = try #require(state.threads["asst-1"]?.first { $0.id == held.id })
        #expect(AssistantShape(sent) == .answered(.init(words: "Send this reply to sam@example.com?", body: .reply("On Wednesday.")), outcome: "Sent"))
        #expect(state.rows?.first?.waiting == 1)
    }

    @Test func everyPersonaHasItsMoodsAndFitsItsPlace() async throws {
        for persona in ["yin", "spool", "ping", "cache", "tab", "socket", "byte", "relay", "reel", "chip", "amp", "null"] {
            for mood in AssistantMood.allCases {
                let first = try #require(await PersonaArt.frames(persona, mood).first, "\(persona) \(mood)")
                #expect(first.image.width == PersonaArt.grid && first.image.height == PersonaArt.grid)
            }
            let portrait = try #require(PersonaArt.portrait(persona))
            // At least twice the art on a 2x screen, three times on a 3x one.
            for scale in [2, 3] {
                #expect(PersonaArt.multiple(of: max(portrait.width, portrait.height), in: Int(PersonaPortrait.side) * scale) >= scale, "\(persona)")
            }
        }
        #expect(PersonaArt.file("someone-new", .done) == PersonaArt.file("yin", .done))
    }
}
