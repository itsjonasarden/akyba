import Foundation
import Testing
@testable import Akyba

/// The messages as docs/phone-protocol.md shows them, so the app and the Mac agree.
struct ProtocolTests {
    @Test func readsThePaneListWithDetails() throws {
        let json = """
        {"type":"panes","repos":[{"id":"/code/acme-web","name":"acme-web"}],
         "panes":[{"id":"4294967297-2","repo":"/code/acme-web","name":"ABC-123","state":"needs_you",
           "agent":"claude","waiting":{"kind":"permission","text":"Bash: pnpm db:migrate"},
           "details":{"pull_request":{"number":42,"title":"Apple Pay","url":"https://github.com/acme/acme-web/pull/42",
             "state":"open","checks":"failed","failed":["test"],"preview":{"name":"pr-42","url":"https://pr-42.acme.dev"}},
             "checks":[{"name":"lint","state":"passed"}],"review_comments":2}},
          {"id":"4294967297-3","repo":"/code/acme-web","name":"zsh","state":"shell","agent":null,"waiting":null,"details":{}}]}
        """
        let message = try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8))
        guard case .panes(let repos, let panes, _, _, _) = message else {
            Issue.record("not a pane list: \(message)")
            return
        }
        #expect(repos == [Repo(id: "/code/acme-web", name: "acme-web")])
        #expect(panes.count == 2)
        #expect(panes[0].state == .needsYou)
        #expect(panes[0].agent == .claude)
        #expect(panes[0].waiting == Waiting(kind: .permission, text: "Bash: pnpm db:migrate"))
        #expect(panes[0].details.pullRequest?.checks == .failed)
        #expect(panes[0].details.pullRequest?.preview?.url == URL(string: "https://pr-42.acme.dev"))
        #expect(panes[0].details.reviewComments == 2)
        #expect(panes[1].agent == nil)
        #expect(panes[1].details == Details())
    }

    @Test func readsPairingAndPaneMessages() throws {
        let read = { (json: String) in try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8)) }
        #expect(try read(#"{"type":"welcome","mac":"Studio"}"#) == .welcome(mac: "Studio"))
        #expect(try read(#"{"type":"welcome","mac":"Studio","pong":true}"#) == .welcome(mac: "Studio", answersPings: true))
        #expect(try read(#"{"type":"welcome","mac":"Studio","pong":true,"chats":true}"#) == .welcome(mac: "Studio", answersPings: true, followsChats: true))
        #expect(try read(#"{"type":"welcome","mac":"Studio","delivery":true}"#) == .welcome(mac: "Studio", confirmsDelivery: true))
        #expect(try read(#"{"type":"delivery","id":"m1","pane":"1-2","state":"queued"}"#) == .delivery(id: "m1", pane: "1-2", state: .queued))
        #expect(try read(#"{"type":"delivery","id":"m1","pane":"1-2","state":"elsewhere"}"#) == .delivery(id: "m1", pane: "1-2", state: .elsewhere))
        #expect(try read(#"{"type":"delivery","id":"m1","pane":"1-2","state":"teleported"}"#) == .unknown)
        #expect(try read(#"{"type":"paired","token":"ab12"}"#) == .paired(token: "ab12"))
        #expect(try read(#"{"type":"unpaired"}"#) == .unpaired)
        #expect(try read(#"{"type":"attached","pane":"1-2","cols":44,"rows":30,"yours":true}"#)
            == .attached(pane: "1-2", cols: 44, rows: 30, yours: true))
        #expect(try read(#"{"type":"something_newer","x":1}"#) == .unknown)
    }

    @Test func writesWhatTheMacReads() throws {
        let write = { (message: PhoneMessage) in
            String(decoding: try JSONSerialization.data(
                withJSONObject: try JSONSerialization.jsonObject(with: JSONEncoder().encode(message)),
                options: [.sortedKeys]
            ), as: UTF8.self)
        }
        #expect(try write(.hello(token: "ab12")) == #"{"token":"ab12","type":"hello"}"#)
        #expect(try write(.attach(pane: "1-2", cols: 44, rows: 30)) == #"{"cols":44,"pane":"1-2","rows":30,"type":"attach"}"#)
        #expect(try write(.fixCI(pane: "1-2")) == #"{"pane":"1-2","type":"fix_ci"}"#)
        #expect(try write(.newPane(repo: "/code/acme-web", agent: .codex)) == #"{"agent":"codex","repo":"\/code\/acme-web","type":"new_pane"}"#)
        #expect(try write(.chats(follow: true, panes: [ChatsPane(pane: "1-2", since: "a4-0", session: "s1"), ChatsPane(pane: "1-3", since: nil)]))
            == #"{"follow":true,"panes":[{"pane":"1-2","session":"s1","since":"a4-0"},{"pane":"1-3"}],"type":"chats"}"#)
        #expect(try write(.chats(follow: false, panes: [])) == #"{"follow":false,"type":"chats"}"#)
    }

    @Test func writesMessagesWithTheirFilesInOrder() throws {
        let write = { (message: PhoneMessage) in
            String(decoding: try JSONSerialization.data(
                withJSONObject: try JSONSerialization.jsonObject(with: JSONEncoder().encode(message)),
                options: [.sortedKeys]
            ), as: UTF8.self)
        }
        #expect(try write(.paste(pane: "1-2", text: "fix it", submit: true)) == #"{"pane":"1-2","submit":true,"text":"fix it","type":"paste"}"#)
        #expect(try write(.paste(pane: "1-2", text: "read these", submit: true, uploads: ["u2", "u1"])) == #"{"pane":"1-2","submit":true,"text":"read these","type":"paste","uploads":["u2","u1"]}"#)
        #expect(try write(.paste(pane: "1-2", text: "fix it", submit: true, id: "m1")) == #"{"id":"m1","pane":"1-2","submit":true,"text":"fix it","type":"paste"}"#)
        #expect(try write(.uploadRemove(upload: "u1")) == #"{"type":"upload_remove","upload":"u1"}"#)
    }

    @Test func filesAreMarkedByKind() {
        #expect(Attachments.icon(for: Attachments.type(mime: "application/pdf", name: "design notes.pdf")) == "file-text")
        #expect(Attachments.icon(for: Attachments.type(mime: "", name: "devices.xlsx")) == "table-2")
        #expect(Attachments.icon(for: Attachments.type(mime: "text/csv", name: "counts.csv")) == "table-2")
        #expect(Attachments.icon(for: Attachments.type(mime: "application/zip", name: "logs.zip")) == "file-archive")
        #expect(Attachments.icon(for: Attachments.type(mime: "image/png", name: "shot.png")) == "image")
        #expect(Attachments.icon(for: Attachments.type(mime: "application/octet-stream", name: "blob")) == "file")
        #expect(Attachments.refusal(size: 101 * 1024 * 1024, mime: "application/pdf") == "That's too big to send: files up to 100 MB.")
        #expect(Attachments.refusal(size: 200 * 1024 * 1024, mime: "video/mp4") == nil)
    }

    @Test func readsGroupsAndPullRequests() throws {
        func read(_ json: String) throws -> MacMessage { try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8)) }
        let list = """
        {"type":"panes","repos":[{"id":"/code/acme-web","name":"acme-web","pull_requests":true,
           "groups":[{"id":"g1","name":"Sign-in"},{"id":"g2","name":"Background jobs"}]}],
         "panes":[{"id":"1-2","repo":"/code/acme-web","name":"ABC-236","state":"working","agent":"claude","waiting":null,"details":{},"group":"g1"},
          {"id":"1-3","repo":"/code/acme-web","name":"zsh","state":"shell","agent":null,"waiting":null,"details":{}}]}
        """
        guard case .panes(let repos, let panes, _, _, _) = try read(list) else {
            Issue.record("not a pane list")
            return
        }
        #expect(repos[0].groups == [PaneGroup(id: "g1", name: "Sign-in"), PaneGroup(id: "g2", name: "Background jobs")])
        #expect(repos[0].pullRequests)
        #expect(panes[0].group == "g1")
        #expect(panes[1].group == nil)
        // An older Mac says nothing of either.
        #expect(try JSONDecoder().decode(Repo.self, from: Data(#"{"id":"/r","name":"r"}"#.utf8)) == Repo(id: "/r", name: "r"))

        let pulls = """
        {"type":"pull_requests","repo":"/code/acme-web","items":[
          {"number":171,"title":"Upgrade to React 19","author":"sam-acme","branch":"react-19","draft":false,"checks":"passing","updated":1765630000,"pane":"1-2","body":"Moves to the new root API."},
          {"number":163,"title":"Dark mode for the settings page","author":"kim-acme","branch":"settings-dark","draft":true,"checks":"something_new","updated":"2026-12-11T10:00:00Z"}]}
        """
        guard case .pullRequests(let found) = try read(pulls) else {
            Issue.record("not pull requests")
            return
        }
        #expect(found.items.map(\.number) == [171, 163])
        #expect(found.items[0].checks == .passing)
        #expect(found.items[0].pane == "1-2")
        #expect(found.items[1].draft)
        #expect(found.items[1].checks == .none)
        #expect(found.items[1].updated != nil)
        #expect(found.items[0].body == "Moves to the new root API.")
        // An older Mac sends no description.
        #expect(found.items[1].body.isEmpty)
    }

    @Test func writesGroupAndPullRequestMessages() throws {
        let write = { (message: PhoneMessage) in
            String(decoding: try JSONSerialization.data(
                withJSONObject: try JSONSerialization.jsonObject(with: JSONEncoder().encode(message)),
                options: [.sortedKeys]
            ), as: UTF8.self)
        }
        #expect(try write(.newPane(repo: "/r", agent: nil, group: "g1")) == #"{"agent":null,"group":"g1","repo":"\/r","type":"new_pane"}"#)
        #expect(try write(.newGroup(repo: "/r", name: "Sign-in", pane: "1-2")) == #"{"name":"Sign-in","pane":"1-2","repo":"\/r","type":"new_group"}"#)
        #expect(try write(.renameGroup(group: "g1", name: "Accounts")) == #"{"group":"g1","name":"Accounts","type":"rename_group"}"#)
        #expect(try write(.deleteGroup(group: "g1")) == #"{"group":"g1","type":"delete_group"}"#)
        #expect(try write(.movePane(pane: "1-2", group: nil)) == #"{"group":null,"pane":"1-2","type":"move_pane"}"#)
        #expect(try write(.pullRequests(repo: "/r")) == #"{"repo":"\/r","type":"pull_requests"}"#)
        #expect(try write(.startPullRequest(repo: "/r", number: 171, agent: .codex, group: "g2")) == #"{"agent":"codex","group":"g2","number":171,"repo":"\/r","type":"start_pull_request"}"#)
    }

    @Test func readsAndRunsAutomations() throws {
        let json = """
        {"type":"automations","items":[
          {"id":"a1","name":"Morning dependency check","repo":"/code/acme-web","schedule":"Weekdays at 09:00","agent":"claude","on":true,"fresh_worktree":true,"next":1765699200,
           "last":{"due":1765440000,"state":"missed"}},
          {"id":"a2","name":"Changelog draft","repo":"/code/acme-data","schedule":"Every day at 18:00","agent":"newcomer","on":false,"fresh_worktree":false,
           "last":{"due":1765472400,"state":"ran","ran":1765472410,"pane":"1-4"}}]}
        """
        guard case .automations(let items) = try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8)) else {
            Issue.record("not automations")
            return
        }
        #expect(items.map(\.id) == ["a1", "a2"])
        #expect(items[0].freshWorktree)
        #expect(items[0].next != nil)
        #expect(items[0].last?.state == .missed)
        #expect(items[1].agent == nil)
        #expect(!items[1].on)
        #expect(items[1].next == nil)
        #expect(items[1].last?.pane == "1-4")

        let write = { (message: PhoneMessage) in
            String(decoding: try JSONSerialization.data(
                withJSONObject: try JSONSerialization.jsonObject(with: JSONEncoder().encode(message)),
                options: [.sortedKeys]
            ), as: UTF8.self)
        }
        #expect(try write(.automations) == #"{"type":"automations"}"#)
        #expect(try write(.runAutomation(id: "a1")) == #"{"id":"a1","type":"run_automation"}"#)
        #expect(try write(.pauseAutomation(id: "a1", on: false)) == #"{"id":"a1","on":false,"type":"pause_automation"}"#)
    }

    /// The examples are the ones assistants_go_both_ways in protocol.rs writes.
    @Test func readsAndDrivesAssistants() throws {
        func read(_ json: String) throws -> MacMessage { try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8)) }
        var state = AssistantsState()
        let take = { (json: String) throws in
            guard case .assistant(let update) = try read(json) else { Issue.record("not about assistants"); return }
            state.take(update)
        }
        try take(#"{"type":"assistants","items":[{"id":"asst-1","name":"Spool","persona":"spool","agent":"codex","on":true,"working":false,"unread":2,"waiting":1,"checked":1797238800,"next_digest":1797242400,"mood":"needs_you"},{"id":"asst-2","agent":"claude"}]}"#)
        #expect(state.rows?.map(\.id) == ["asst-1"])
        #expect(state.rows?.first?.agent == .codex && state.rows?.first?.waiting == 1 && state.rows?.first?.mood == .needsYou)
        try take(#"{"type":"assistant_thread","assistant":"asst-1","messages":[{"id":4,"at":1797238800,"from":"assistant","text":"A draft to Sam","card":{"kind":"draft","action":1,"to":"Sam","text":"On it: ABC-123."},"state":"sent","reply_to":3}],"more":true}"#)
        try take(#"{"type":"assistant_thread","assistant":"asst-1","messages":[{"id":1,"at":1,"from":"you","text":"hello"}],"more":false}"#)
        // The newest page again, after the connection came back: what's older is known already.
        try take(#"{"type":"assistant_thread","assistant":"asst-1","messages":[{"id":4,"at":1797238800,"from":"assistant","text":"A draft to Sam","card":{"kind":"draft","action":1,"to":"Sam","text":"On it: ABC-123."},"state":"sent","reply_to":3}],"more":true}"#)
        try take(#"{"type":"assistant_message","assistant":"asst-1","message":{"id":5,"at":2,"from":"assistant","text":"May I?","card":{"kind":"approval","action":2,"server":"mail","tool":"send_reply","arguments":{"to":"sam@example.com"},"read_only":false}}}"#)
        try take(#"{"type":"assistant_message","assistant":"asst-1","message":{"id":6,"at":3,"from":"akyba","text":"Look","card":{"kind":"chart"}}}"#)
        let thread = state.threads["asst-1"] ?? []
        #expect(thread.map(\.id) == [1, 4, 5, 6])
        #expect(thread[1].card == .draft(action: 1, to: "Sam", text: "On it: ABC-123.") && thread[1].state == "sent" && thread[1].replyTo == 3)
        #expect(thread[2].card == .approval(action: 2, server: "mail", tool: "send_reply", arguments: .object(["to": .string("sam@example.com")]), readOnly: false))
        #expect(thread[3].card == nil && thread[3].text == "Look", "a card from a newer Mac keeps its words")
        #expect(state.older["asst-1"] == false)
        try take(#"{"type":"assistant_learned","assistant":"asst-1","rules":[{"id":"r1","text":"No newsletters.","kind":"mute","scope":"Mail","at":1797238800,"why":"stop telling me about the newsletter","from_message":2,"on":true}],"memory":[{"id":"m1","date":"2026-12-14","text":"sam@example.com runs releases","on":false}]}"#)
        #expect(state.learned["asst-1"]?.rules.first?.why == "stop telling me about the newsletter")
        #expect(state.learned["asst-1"]?.memory.first?.on == false)

        let write = { (request: AssistantRequest) in
            String(decoding: try JSONSerialization.data(
                withJSONObject: try JSONSerialization.jsonObject(with: JSONEncoder().encode(PhoneMessage.assistant(request))),
                options: [.sortedKeys]
            ), as: UTF8.self)
        }
        #expect(try write(.list) == #"{"type":"assistants"}"#)
        #expect(try write(.thread(assistant: "asst-1", before: 12, follow: true)) == #"{"assistant":"asst-1","before":12,"follow":true,"type":"assistant_thread"}"#)
        #expect(try write(.say(assistant: "asst-1", text: "Anything new?", replyTo: 3)) == #"{"assistant":"asst-1","reply_to":3,"text":"Anything new?","type":"assistant_say"}"#)
        #expect(try write(.act(assistant: "asst-1", card: 4, act: .edit, text: "On it.")) == #"{"act":"edit","assistant":"asst-1","card":4,"text":"On it.","type":"assistant_act"}"#)
        #expect(try write(.rule(assistant: "asst-1", rule: "r1", change: .edit("No newsletters."))) == #"{"assistant":"asst-1","op":"edit","rule":"r1","text":"No newsletters.","type":"assistant_rule"}"#)
        #expect(try write(.rule(assistant: "asst-1", rule: "r1", change: .off)) == #"{"assistant":"asst-1","op":"off","rule":"r1","type":"assistant_rule"}"#)
    }

    @Test func readsTheMachineAndItsStats() throws {
        func read(_ json: String) throws -> MacMessage { try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8)) }
        #expect(try read(#"{"type":"welcome","mac":"Studio","machine":{"id":"a1","model":"Mac mini","os":"macOS 26.1"}}"#)
            == .welcome(mac: "Studio", machine: Machine(id: "a1", model: "Mac mini", os: "macOS 26.1")))
        guard case .stats(let stats) = try read(#"{"type":"stats","cpu":23,"cores":10,"memory":{"used":12400000000,"total":32000000000},"network":{"in":182000,"out":40000},"thermal":"serious","extra":1}"#) else {
            Issue.record("not stats")
            return
        }
        #expect(stats.cpu == 23)
        #expect(stats.network?.incoming == 182000)
        #expect(stats.disk == nil)
        #expect(stats.thermal == .serious)
        #expect(StatsLine.gigabytes(12_400_000_000) == "12.4")
        #expect(StatsLine.gigabytes(32_000_000_000) == "32")
        // An older Mac sends no words: they're worded here as the Mac words them.
        #expect(stats.rows.map(\.label) == ["CPU", "Memory", "Network", "Heat"])
        #expect(stats.rows[0] == .init(label: "CPU", detail: "10 cores", value: "23%", meter: 23))
        #expect(stats.rows[1] == .init(label: "Memory", value: "12.4 GB of 32 GB", meter: 38.8))
        #expect(stats.rows[2].value == "↓ 182 KB/s   ↑ 40 KB/s")
        #expect(stats.rows[3] == .init(label: "Heat", value: "Hot, slowing down", level: .warn))
        #expect(MachineStats.bytes(1e12) == "1 TB" && MachineStats.bytes(210e9) == "210 GB" && MachineStats.bytes(1.5e6) == "1.5 MB")
        #expect(MachineStats(uptime: 864_000).about(model: "Mac mini") == "Mac mini · up 10 days")
        // A newer Mac's words show as sent, a reading or level this app doesn't know included.
        guard case .stats(let newer) = try read(#"{"type":"stats","cpu":23,"readings":[{"label":"GPU","value":"31%","meter":31,"level":"glowing"},{"label":"Broken"},{"label":"Battery","detail":"Charging","value":"84%"}]}"#) else {
            Issue.record("not stats")
            return
        }
        #expect(newer.rows == [.init(label: "GPU", value: "31%", meter: 31), .init(label: "Battery", detail: "Charging", value: "84%")])
        let data = try JSONEncoder().encode(PhoneMessage.stats(watch: true))
        #expect(String(decoding: try JSONSerialization.data(withJSONObject: try JSONSerialization.jsonObject(with: data), options: [.sortedKeys]), as: UTF8.self) == #"{"type":"stats","watch":true}"#)
    }

    @Test func readsLimitsConflictsAndTouches() throws {
        func read(_ json: String) throws -> MacMessage { try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8)) }
        let details = try JSONDecoder().decode(Details.self, from: Data(#"{"limit":{"from":"Work","limit":"5-hour limit","resets":"Friday at 02:00","to":[{"id":"main","name":"Main"},{"id":"codex/main","name":"Codex","new":true}]}}"#.utf8))
        #expect(details.limit?.from == "Work")
        #expect(details.limit?.resets == "Friday at 02:00")
        let near = try JSONDecoder().decode(Details.self, from: Data(#"{"near_limit":{"from":"Main","limit":"weekly limit","used":90,"to":[{"id":"0f9e","name":"Work"}]}}"#.utf8))
        #expect(near.limit == nil)
        #expect(near.nearLimit?.used == 90)
        #expect(details.limit?.to.map(\.name) == ["Main", "Codex"])
        #expect(details.limit?.to.map(\.startsNew) == [false, true])
        guard case .changes(let changes) = try read(#"{"type":"changes","pane":"1-2","files":[],"conflicts":{"operation":"merge","said":"A merge of main into abc stopped on them.","files":["a.ts","b.ts"]}}"#) else {
            Issue.record("not changes")
            return
        }
        #expect(changes.conflicts?.files == ["a.ts", "b.ts"])
        guard case .simTouch(let touch) = try read(#"{"type":"sim_touch","udid":"U1","kind":"swipe","x":10,"y":20,"x2":10,"y2":200,"by":"agent"}"#) else {
            Issue.record("not a touch")
            return
        }
        #expect(touch.kind == .swipe)
        #expect(touch.y2 == 200)
        let write = { (message: PhoneMessage) in
            String(decoding: try JSONSerialization.data(withJSONObject: try JSONSerialization.jsonObject(with: JSONEncoder().encode(message)), options: [.sortedKeys]), as: UTF8.self)
        }
        #expect(try write(.continueOn(pane: "1-2", account: "main")) == #"{"account":"main","pane":"1-2","type":"continue_on"}"#)
        #expect(try write(.limitNotNow(pane: "1-2")) == #"{"pane":"1-2","type":"limit_not_now"}"#)
        #expect(try write(.resolveConflicts(pane: "1-2")) == #"{"pane":"1-2","type":"resolve_conflicts"}"#)
        #expect(try write(.closePane(pane: "1-2")) == #"{"pane":"1-2","type":"close_pane"}"#)
    }

    @Test func readsAccountsAndAsksForOne() throws {
        let json = #"{"type":"panes","repos":[],"panes":[{"id":"1-2","repo":"/r","name":"a","state":"working","agent":"claude","details":{},"account":{"id":"a1","name":"Work"}}],"accounts":{"claude":[{"id":"main","name":"Personal"},{"id":"a1","name":"Work","default":true}]}}"#
        guard case .panes(_, let panes, _, _, let accounts) = try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8)) else {
            Issue.record("not panes")
            return
        }
        #expect(panes.first?.account?.name == "Work")
        #expect(accounts[.claude]?.first { $0.isDefault }?.id == "a1")
        let data = try JSONEncoder().encode(PhoneMessage.newPane(repo: "/r", agent: .claude, account: "a1"))
        let object = try JSONSerialization.jsonObject(with: data) as? [String: Any]
        #expect(object?["account"] as? String == "a1")
    }

    @Test func demoMacAnswersInTheProtocol() async throws {
        let demo = DemoMac()
        await demo.open()
        await demo.send(.pair(name: "test"))
        var panes: [Pane] = []
        for await event in demo.events {
            if case .message(.panes(_, let list, _, _, _)) = event {
                panes = list
                break
            }
        }
        #expect(panes.count == 4)
        #expect(panes.first?.waiting?.choices.count == 3)
    }

    @Test func writesPushRegistration() throws {
        let data = try JSONEncoder().encode(PhoneMessage.registerPush(device: "h1", activity: nil, activityStart: "h2", key: "k"))
        let object = try #require(try JSONSerialization.jsonObject(with: data) as? [String: String])
        #expect(object == ["type": "register_push", "device": "h1", "activity_start": "h2", "key": "k"])
    }

    /// The Mac reads these as `register_push`'s `needs_you` and `your_turn` (protocol.rs's
    /// reads_what_phones_send) and pushes only the kinds switched on.
    @Test func writesNotificationSwitches() throws {
        let data = try JSONEncoder().encode(PhoneMessage.notificationSwitches(needsYou: true, yourTurn: false, assistants: true))
        let object = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        #expect(object["type"] as? String == "register_push")
        #expect(object["needs_you"] as? Bool == true)
        #expect(object["your_turn"] as? Bool == false)
        #expect(object["assistants"] as? Bool == true)
        #expect(object.count == 4)
    }

    @Test func notificationSwitchesAreOnUntilTurnedOff() throws {
        let defaults = try #require(UserDefaults(suiteName: "notification-switches-test"))
        defaults.removePersistentDomain(forName: "notification-switches-test")
        #expect(NotificationSwitches.read(defaults) == NotificationSwitches(needsYou: true, yourTurn: true, assistants: true))
        defaults.set(false, forKey: NotificationSwitches.yourTurnKey)
        #expect(NotificationSwitches.read(defaults) == NotificationSwitches(needsYou: true, yourTurn: false, assistants: true))
        defaults.set(false, forKey: NotificationSwitches.needsYouKey)
        #expect(!NotificationSwitches.read(defaults).assistants, "untouched, it follows needing you")
        defaults.set(true, forKey: NotificationSwitches.assistantsKey)
        #expect(NotificationSwitches.read(defaults) == NotificationSwitches(needsYou: false, yourTurn: false, assistants: true))
        defaults.removePersistentDomain(forName: "notification-switches-test")
    }

    /// Sealed by the same AES-GCM format the Mac uses (crates/akyba-core/src/phone/push.rs opens
    /// this very string in its tests).
    @Test func opensWhatTheMacSealed() throws {
        let key = try #require(Data(base64Encoded: "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="))
        let sealed = "BwcHBwcHBwcHBwcHdEjWPQFq9c7krD6yon3W8Mgy6VGy1e98m98tpX2xRzkLZoUX9SyRsDjc4L+BOugUiGjdLLDFcivkh5TAQZrhnyHc0girikuyJOEXMInzffqgWmhN38k5VZtfRSMvaAnvWraLAj4h+zO78qcY"
        let alert = try #require(SealedAlert.open(sealed, key: key))
        #expect(alert == SealedAlert(pane: "1-2", kind: "needs_you", title: "ABC-123 needs you", body: "Bash: pnpm db:migrate"))
        #expect(SealedAlert.open(sealed, key: Data(count: 32)) == nil)
    }

    @Test func readsTheAgentsOwnAnswers() throws {
        let json = #"{"kind":"permission","text":"Bash: pnpm db:migrate","choices":[{"key":"1","label":"Yes"},{"key":"esc","label":"No"}]}"#
        let waiting = try JSONDecoder().decode(Waiting.self, from: Data(json.utf8))
        #expect(waiting.choices.map(\.label) == ["Yes", "No"])
        let data = try JSONEncoder().encode(PhoneMessage.choose(pane: "1-2", key: "esc"))
        let object = try #require(try JSONSerialization.jsonObject(with: data) as? [String: String])
        #expect(object == ["type": "choose", "pane": "1-2", "key": "esc"])
    }

    @Test func readsChangesDiffsAndConversations() throws {
        func read(_ json: String) throws -> MacMessage { try JSONDecoder().decode(MacMessage.self, from: Data(json.utf8)) }
        guard case .changes(let changes) = try read(#"{"type":"changes","pane":"1-2","scope":"uncommitted","branch":"abc-123-fix-login","files":[{"path":"src/new.ts","state":"renamed","from":"src/old.ts","added":1,"removed":1},{"path":"logo.png","state":"modified","added":0,"removed":0,"binary":true}],"truncated":false}"#) else {
            Issue.record("not changes"); return
        }
        #expect(changes.files[0].from == "src/old.ts")
        #expect(changes.files[1].binary)
        guard case .diff(let diff) = try read(#"{"type":"diff","pane":"1-2","path":"a.ts","scope":"branch","hunks":[{"header":"@@ -1 +1 @@","lines":[{"kind":"removed","old":1,"new":null,"text":"a"},{"kind":"added","old":null,"new":1,"text":"b"}]}],"binary":false,"truncated":false}"#) else {
            Issue.record("not a diff"); return
        }
        #expect(diff.scope == .branch)
        #expect(diff.hunks[0].lines.map(\.kind) == [.removed, .added])
        guard case .conversation(let conversation) = try read(#"{"type":"conversation","pane":"1-2","agent":"claude","turns":[{"id":"t-1","who":"you","text":"Fix the test","at":1797724700},{"id":"t-2","who":"tool","text":"Bash: pnpm test","at":null}],"earlier":null,"truncated_turns":[]}"#) else {
            Issue.record("not a conversation"); return
        }
        #expect(conversation.turns.map(\.who) == [.you, .tool])
        #expect(conversation.earlier == nil)
        let asked = try JSONEncoder().encode(PhoneMessage.conversation(pane: "1-2", before: "t-1"))
        let object = try #require(try JSONSerialization.jsonObject(with: asked) as? [String: String])
        #expect(object == ["type": "conversation", "pane": "1-2", "before": "t-1"])
    }

    @Test func readsAMacsCodeAndAsksWithIt() throws {
        let link = try #require(AddLink("akyba://add?host=sams-macbook.acme.ts.net&port=7377&name=Sam%E2%80%99s%20MacBook&code=K7Q2M9XW4P"))
        #expect(link.address == "sams-macbook.acme.ts.net:7377")
        #expect(link.name == "Sam’s MacBook")
        #expect(link.code == "K7Q2M9XW4P")
        #expect(AddLink("akyba://add?host=evil.example/path") == nil)
        #expect(AddLink("akyba://pane/1-2") == nil)
        #expect(AddLink("akyba://add?host=100.64.0.7")?.address == "100.64.0.7:7377")
        let asked = try JSONEncoder().encode(PhoneMessage.pair(name: "Sam's iPhone", code: "K7Q2M9XW4P"))
        let object = try #require(try JSONSerialization.jsonObject(with: asked) as? [String: String])
        #expect(object == ["type": "pair", "name": "Sam's iPhone", "code": "K7Q2M9XW4P"])
        let plain = try JSONEncoder().encode(PhoneMessage.pair(name: "Sam's iPhone"))
        #expect(try JSONSerialization.jsonObject(with: plain) as? [String: String] == ["type": "pair", "name": "Sam's iPhone"])
    }

    @Test func readsTheModesScrollingNeeds() {
        var modes = TerminalModes()
        modes.read(Data("hello\u{1B}[?1049h\u{1B}[?1000;10".utf8))
        #expect(modes.alternate && !modes.mouse)
        modes.read(Data("06h".utf8))
        #expect(modes.mouse && modes.sgr)
        #expect(modes.wheel(up: true, col: 21, row: 14) == Array("\u{1B}[<64;22;15M".utf8))
        modes.read(Data("\u{1B}[?1049l".utf8))
        #expect(!modes.alternate && modes.mouse)
        modes.read(Data("\u{1B}c".utf8))
        #expect(modes == TerminalModes())
    }

    @Test func knowsAFileInTheAgentsWords() {
        #expect(MarkdownText.looksLikePath("src/upload.ts"))
        #expect(MarkdownText.looksLikePath("README.md"))
        #expect(!MarkdownText.looksLikePath("keep()"))
        #expect(!MarkdownText.looksLikePath("pnpm test"))
        #expect(!MarkdownText.looksLikePath("https://example.com/a.ts"))
        let link = try? #require(MarkdownText.fileURL("src/app.ts"))
        #expect(link.flatMap(MarkdownText.filePath) == "src/app.ts")
        #expect(MarkdownText.filePath(URL(string: "/Users/sam/acme-web/Player.swift")!) == "/Users/sam/acme-web/Player.swift")
        #expect(MarkdownText.filePath(URL(string: "https://example.com")!) == nil)
    }

    @Test func readsTheModelContextAndSubagents() throws {
        let pane = try JSONDecoder().decode(Pane.self, from: Data(#"{"id":"1-2","repo":"/r","name":"acme-web","state":"working","agent":"claude","details":{},"model":"Opus 5.5","context":34.6}"#.utf8))
        #expect(pane.model == "Opus 5.5")
        #expect(pane.context == 34.6)
        let chat = try JSONDecoder().decode(MacMessage.self, from: Data(#"{"type":"chat","pane":"1-2","turns":[{"id":"t1","who":"tool","text":"Task: Check filters","tool":"Task","title":"Task: Check filters","status":"running","agent":"a1"}],"agents":[{"id":"a1","type":"Explore","description":"Check filters","status":"running","steps":3,"last":"Read src/a.ts"}]}"#.utf8))
        guard case .chat(let page) = chat else { Issue.record("not a chat"); return }
        #expect(page.turns[0].subagent == "a1")
        #expect(page.agents == [Subagent(id: "a1", type: "Explore", description: "Check filters", status: .running, steps: 3, last: "Read src/a.ts")])
        let update = try JSONDecoder().decode(MacMessage.self, from: Data(#"{"type":"chat_update","pane":"1-2","context":25,"agents":[{"id":"a1","type":"Explore","description":"Check filters","status":"ok","steps":9}]}"#.utf8))
        guard case .chatUpdate(_, let turns, let agents, _, _) = update else { Issue.record("not an update"); return }
        #expect(turns.isEmpty)
        #expect(agents?.first?.status == .ok)
        guard case .chatUpdate(_, _, _, let model, let context) = update else { return }
        #expect(model == nil)
        #expect(context == 25)
        let own = try JSONDecoder().decode(MacMessage.self, from: Data(#"{"type":"conversation","pane":"1-2","agent_id":"a1","turns":[],"earlier":null}"#.utf8))
        guard case .conversation(let subagent) = own else { Issue.record("not a page"); return }
        #expect(subagent.agentID == "a1")
        let asked = try JSONSerialization.jsonObject(with: JSONEncoder().encode(PhoneMessage.conversation(pane: "1-2", before: nil, agent: "a1"))) as? [String: Any]
        #expect(asked?["agent"] as? String == "a1")
    }

    @Test func readsTicketsAndAsksToStartOne() throws {
        let message = try JSONDecoder().decode(MacMessage.self, from: Data(##"{"type":"tickets","repo":"/r","tracker":"ClickUp","tickets":[{"key":"ABC-123","title":"Retry failed uploads","status":"In progress","status_color":"#3b82f6","url":"https://example.com/ABC-123","pane":"1-2"},{"key":"ABC-131","title":"Archived rows","status":"To do"}]}"##.utf8))
        guard case .tickets(let list) = message else { Issue.record("not tickets"); return }
        #expect(list.tracker == "ClickUp")
        #expect(list.tickets.map(\.key) == ["ABC-123", "ABC-131"])
        #expect(list.tickets[0].pane == "1-2")
        #expect(list.tickets[1].pane == nil)
        let asked = try JSONSerialization.jsonObject(with: JSONEncoder().encode(PhoneMessage.startTicket(repo: "/r", key: "ABC-131", agent: .codex))) as? [String: Any]
        #expect(asked?["type"] as? String == "start_ticket")
        #expect(asked?["key"] as? String == "ABC-131")
        #expect(asked?["agent"] as? String == "codex")
    }

    @Test func readsTheMacsAgentsAndItsDefault() throws {
        let message = try JSONDecoder().decode(MacMessage.self, from: Data(#"{"type":"panes","repos":[],"panes":[],"agents":["claude","codex"],"default_agent":"codex"}"#.utf8))
        guard case .panes(_, _, let agents, let fallback, _) = message else { Issue.record("not panes"); return }
        #expect(agents == [.claude, .codex])
        #expect(fallback == .codex)
    }

    @Test func readsAntigravityAndSkipsAgentsItDoesNotKnow() throws {
        let message = try JSONDecoder().decode(MacMessage.self, from: Data(#"{"type":"panes","repos":[],"panes":[],"agents":["claude","antigravity","newcomer"],"default_agent":"antigravity"}"#.utf8))
        guard case .panes(_, _, let agents, let fallback, _) = message else { Issue.record("not panes"); return }
        #expect(agents == [.claude, .antigravity])
        #expect(fallback == .antigravity)
        #expect(Agent.antigravity.displayName == "Antigravity")
    }

    @Test func countsWorkingAgentsInWords() {
        #expect(AgentsActivity.ContentState(needsYou: 0, working: 11, yourTurn: 0, focus: nil).sentence == "11 agents working")
        #expect(AgentsActivity.ContentState(needsYou: 0, working: 1, yourTurn: 0, focus: nil).sentence == "1 agent working")
    }

    @Test func onlyAPermissionIsAnsweredFromTheLockScreen() {
        func state(needing: Int, permission: Bool?) -> AgentsActivity.ContentState {
            AgentsActivity.ContentState(needsYou: needing, working: 0, yourTurn: 0, focus: .init(paneID: "1", name: "Retry failed uploads", text: "", needsYou: true, permission: permission))
        }
        #expect(state(needing: 1, permission: true).asking != nil)
        #expect(state(needing: 1, permission: nil).asking != nil)
        #expect(state(needing: 1, permission: false).asking == nil)
        #expect(state(needing: 1, permission: true).short == "Retry failed uploads")
        #expect(state(needing: 3, permission: true).short == "Retry failed uploads + 2")
    }

    @Test func namesAPictureSoQuickLookShowsIt() {
        let png = Data([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
        #expect(OpenedFiles.fileName("Image #1", for: png) == "Image #1.png")
        #expect(OpenedFiles.fileName("shot.png", for: png) == "shot.png")
        #expect(OpenedFiles.fileName("Image #2", for: Data([0xFF, 0xD8, 0xFF, 0xE0])) == "Image #2.jpg")
    }

    @Test func namesCodeSoQuickLookShowsItsText() {
        let text = Data("export const total = 3\n".utf8)
        // .ts is also a video stream's ending.
        #expect(OpenedFiles.fileName("filter.ts", for: text) == "filter.ts.txt")
        #expect(OpenedFiles.fileName("Makefile", for: text) == "Makefile.txt")
        #expect(OpenedFiles.fileName("data.json", for: Data("{}".utf8)) == "data.json")
        #expect(OpenedFiles.fileName("clip.ts", for: Data([0x47, 0x00, 0x11, 0x10])) == "clip.ts")
    }

    @Test func opensALocalServerThroughTheTailnet() throws {
        let json = #"{"id":"1-2","repo":"r","name":"acme-web","state":"working","details":{},"servers":[{"port":5173,"url":"http://sams-macbook.acme.ts.net:5173"}]}"#
        let pane = try JSONDecoder().decode(Pane.self, from: Data(json.utf8))
        #expect(pane.reachable(URL(string: "http://localhost:5173/uploads?tab=2")!)?.absoluteString == "http://sams-macbook.acme.ts.net:5173/uploads?tab=2")
        #expect(pane.reachable(URL(string: "http://127.0.0.1:3000/")!) == nil)
        #expect(pane.reachable(URL(string: "https://example.com:5173/")!) == nil)
    }

    @Test func framesAndReadsAPanesBytes() {
        let frame = Frame.make(pane: "12-3", bytes: Array("\u{1b}[1mhi".utf8))
        let read = Frame.read(frame)
        #expect(read?.pane == "12-3")
        #expect(read.map { Array($0.bytes) } == Array("\u{1b}[1mhi".utf8))
        #expect(Frame.read(Data()) == nil)
        #expect(Frame.read(Data([5, 0x61])) == nil)
    }
}
