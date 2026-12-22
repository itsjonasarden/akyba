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
        #expect(AssistantShape(try Self.message(card: Self.draft)) == .ask(question, answers: [.init(.send), .init(.edit), .init(.drop)]))
        #expect(AssistantShape(try Self.message(card: Self.draft, state: "later")) == .ask(question, answers: [.init(.send), .init(.edit), .init(.drop)]), "put off, it still waits")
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
        #expect(question.words == "Update issue on Tracker?" && answers == [.init(.allow), .init(.deny)])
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
        let said = demo.answer(.act(assistant: "asst-3", card: 6, act: .undo, text: nil))
        let message = try JSONDecoder().decode(AssistantMessage.self, from: JSONEncoder().encode(try #require(said.first?["message"])))
        #expect(AssistantShape(message) == .reminder(text: "Reminder set: A poem, tomorrow at 09:00", outcome: "Undone"))
    }

    @Test func aTellingSaysWhereItCameFromAndWhatWaits() throws {
        let card = #"{"kind":"telling","source":"Chat messages","from":"DM with Sam","links":[{"name":"DM with Sam","url":"https://chat.example.com/D1"},{"url":"javascript:alert(1)"}],"needs_you":true,"also":"a thanks from Riley."}"#
        guard case .telling(let place, let source, let needsYou, let links, let text, let also) = AssistantShape(try Self.message(text: "Sam asks for the notes.", card: card)) else {
            Issue.record("not a telling")
            return
        }
        #expect((place, source, needsYou, text, also) == ("Chat · DM with Sam", "Chat", true, "Sam asks for the notes.", "a thanks from Riley."))
        #expect(links.map(\.url.absoluteString) == ["https://chat.example.com/D1"], "only a web address opens")
        let small = #"{"kind":"telling","source":"Messages","from":"","also":"short replies from Ana."}"#
        guard case .telling(let place, _, let waits, _, let words, _) = AssistantShape(try Self.message(text: "short replies from Ana.", card: small)) else {
            Issue.record("not a telling")
            return
        }
        #expect((place, waits, words) == ("Messages", false, ""), "a name that's only such words stays; only small things have no message of their own")
    }

    @Test func aJobOrALevelSetFromTheChatCanBeUndone() throws {
        let job = #"{"kind":"job","change":3,"text":"Job set: weekdays at 09:00, my list"}"#
        #expect(AssistantShape(try Self.message(from: "akyba", card: job)) == .job(text: "Job set: weekdays at 09:00, my list", outcome: nil))
        #expect(AssistantShape(try Self.message(from: "akyba", card: job, state: "dropped")) == .job(text: "Job set: weekdays at 09:00, my list", outcome: "Changed since"))
        let level = #"{"kind":"personality","before":"balanced","after":"subtle","text":"Personality: Subtle"}"#
        #expect(AssistantShape(try Self.message(from: "akyba", card: level, state: "undone")) == .job(text: "Personality: Subtle", outcome: "Undone"))
    }

    @Test func whatItNoticedIsAnsweredLineByLine() throws {
        let card = #"{"kind":"noticed","noticed":[{"id":"n1","text":"Mondays, the week","keeps":"job","why":"x"},{"id":"n2","text":"Sam runs releases","keeps":"fact","why":"y","answer":"kept"}]}"#
        let lines = [
            AssistantShape.NoticedLine(id: "n1", text: "Mondays, the week", yes: "Do it", outcome: nil),
            AssistantShape.NoticedLine(id: "n2", text: "Sam runs releases", yes: "Remember", outcome: "Remembered"),
        ]
        #expect(AssistantShape(try Self.message(card: card)) == .noticed(title: "I noticed two things. Should I remember them?", lines: lines, all: "Yes to all"))
        guard case .noticed(_, let gone, _) = AssistantShape(try Self.message(card: card, state: "expired")) else {
            Issue.record("not noticed")
            return
        }
        #expect(gone.map(\.outcome) == ["Expired", "Remembered"])
        let one = #"{"kind":"noticed","noticed":[{"id":"n1","text":"Mondays","keeps":"job","why":"x"}]}"#
        guard case .noticed(let title, _, _) = AssistantShape(try Self.message(card: one)) else { return }
        #expect(title == "I noticed one thing. Should I do it?")
    }

    @Test func aServerAJobNeedsIsSwitchedOnOnlyByAYes() throws {
        let card = #"{"kind":"connect","server":"docs","name":"Docs"}"#
        let question = AssistantShape.Question(words: "Switch on Docs?", body: .words("Reading is allowed, changes ask you first."))
        #expect(AssistantShape(try Self.message(from: "akyba", card: card)) == .ask(question, answers: [.init(.allow, "Switch on"), .init(.deny, "Not now")]))
        #expect(AssistantShape(try Self.message(from: "akyba", card: card, state: "allowed")) == .answered(question, outcome: "Switched on"))
        #expect(AssistantShape(try Self.message(from: "akyba", card: card, state: "denied")) == .answered(question, outcome: "Not now"))
    }

    @Test func readsWhatItDoesOnItsOwn() throws {
        let json = #"{"type":"assistant_setup","assistant":"asst-1","jobs":[{"id":"j1","what":"what's on my list","when":"Weekdays at 09:00","on":true,"waits_for":"Tracker","can_try":true,"runs":[["Today at 09:00","Nothing to say: nothing is late"]]},{"id":"j2","when":"Quiet from 22:00","on":false,"paused":"Paused until Mon 28 Dec","can_try":false,"runs":[]}],"versions":[{"version":2,"when":"Today at 08:00","by":"Changed by you","changed":"New words","text":[["both","My list "],["then","at nine."],["now","at ten."]],"jobs":[]}],"examples":["Remind me at 17:00"],"asks_weekly":false}"#
        guard case .setup(let assistant, let setup) = try Self.update(json) else {
            Issue.record("not a setup")
            return
        }
        #expect(assistant == "asst-1" && setup.examples == ["Remind me at 17:00"] && !setup.asksWeekly)
        #expect(setup.jobs.map(\.title) == ["What's on my list", "Quiet from 22:00"])
        #expect(setup.jobs.map(\.detail) == ["Weekdays at 09:00 · Waits until Tracker is on", "Paused until Mon 28 Dec"])
        #expect(setup.jobs[0].runs.map(\.came) == ["Nothing to say: nothing is late"] && setup.jobs[0].canTry)
        #expect(setup.versions[0].text.map(\.side) == [.both, .then, .now])
    }

    @Test func asksTheMacInItsOwnWords() throws {
        func sent(_ request: AssistantRequest) throws -> String {
            let encoder = JSONEncoder()
            encoder.outputFormatting = .sortedKeys
            return String(decoding: try encoder.encode(request), as: UTF8.self)
        }
        #expect(try sent(.setup(assistant: "a")) == #"{"assistant":"a","type":"assistant_setup"}"#)
        #expect(try sent(.stop(assistant: "a")) == #"{"assistant":"a","type":"assistant_stop"}"#)
        #expect(try sent(.change(assistant: "a", .tryNow(job: "j1"))) == #"{"assistant":"a","job":"j1","op":"try","type":"assistant_change"}"#)
        #expect(try sent(.change(assistant: "a", .pause(job: "j1"))) == #"{"assistant":"a","job":"j1","op":"pause","type":"assistant_change"}"#)
        #expect(try sent(.change(assistant: "a", .resume(job: "j1"))) == #"{"assistant":"a","job":"j1","op":"resume","type":"assistant_change"}"#)
        #expect(try sent(.change(assistant: "a", .remove(job: "j1"))) == #"{"assistant":"a","job":"j1","op":"remove","type":"assistant_change"}"#)
        #expect(try sent(.change(assistant: "a", .restore(version: 2))) == #"{"assistant":"a","op":"restore","type":"assistant_change","version":2}"#)
        #expect(try sent(.change(assistant: "a", .asksWeekly(false))) == #"{"assistant":"a","on":false,"op":"ask_weekly","type":"assistant_change"}"#)
        #expect(try sent(.act(assistant: "a", card: 4, act: .remember, text: "n1")) == #"{"act":"remember","assistant":"a","card":4,"text":"n1","type":"assistant_act"}"#)
        let settings = JSONValue.object(["id": .string("a")])
        #expect(try sent(.save(settings)) == #"{"assistant":{"id":"a"},"type":"save_assistant"}"#, "how it talks stays as it is")
        #expect(try sent(.save(settings, personality: Talk(level: .own, own: "Like a ship's log."), length: Talk(level: .short)))
            == #"{"assistant":{"id":"a"},"length":{"level":"short"},"personality":{"level":"own","own":"Like a ship's log."},"type":"save_assistant"}"#)
    }

    @Test func howItTalksIsReadAndChosenAfterTheBookIsReadAgain() throws {
        let book = try Self.update(#"{"type":"assistant_book","servers":[],"items":[{"assistant":{"id":"a","name":"Reel","on":true},"instructions":"","personality":{"level":"theatrical","own":"Mine"}}]}"#)
        guard case .book(let kept) = book else { return }
        #expect(kept[0].personality == Talk(level: .balanced, own: "Mine"), "a level from a newer Mac is the default, and the words stay")
        #expect(kept[0].length == Talk(), "a Mac that doesn't send a length")
        let client = AssistantsClient()
        var sent: [AssistantRequest] = []
        client.send = { sent.append($0) }
        client.talk("a", length: Talk(level: .shortest))
        #expect(sent == [.book] && client.length(of: "a")?.level == .shortest)
        client.take(book)
        #expect(sent.last == .save(.object(["id": .string("a"), "name": .string("Reel"), "on": .bool(true)]), personality: nil, length: Talk(level: .shortest)))
    }

    @Test func aRowSaysWhatItDoesNowAndStopIsPressedOnce() throws {
        guard case .list(let rows) = try Self.update(#"{"type":"assistants","items":[{"id":"a","name":"Relay","working":true,"doing":"Looking in Mail…","unread":2,"waiting":0}]}"#) else { return }
        #expect(rows[0].doing == "Looking in Mail…" && rows[0].state == .working)
        let client = AssistantsClient()
        client.stop("a")
        #expect(client.isStopping("a"))
        client.take(try Self.update(#"{"type":"assistants","items":[{"id":"a","name":"Relay","working":false,"unread":2,"waiting":0}]}"#))
        #expect(!client.isStopping("a") && client.row("a")?.state == .yourTurn, "its turn ended; what it said waits unread")
    }

    @Test func theDemosNoticedLinesAreAnsweredOneByOne() throws {
        var demo = DemoAssistants()
        let said = demo.answer(.act(assistant: "asst-3", card: 11, act: .remember, text: "n1"))
        let message = try JSONDecoder().decode(AssistantMessage.self, from: JSONEncoder().encode(try #require(said.first?["message"])))
        guard case .noticed(_, let lines, _) = AssistantShape(message) else {
            Issue.record("not noticed")
            return
        }
        #expect(lines.map(\.outcome) == ["Set", nil])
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
