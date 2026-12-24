import Foundation

/// How a session reaches its Mac: a real one over the network, or the demo below.
protocol MacLink: Actor {
    nonisolated var events: AsyncStream<Socket.Event> { get }
    func open()
    func send(_ message: PhoneMessage) async
    func send(bytes: Data) async
    func close()
    /// Whether a ping finds the connection gone, as one iOS took away while the app was in the
    /// background does at once. A Mac doesn't have to answer pings, so an answer may never come;
    /// this returns when one does, when the ping fails, or after a few seconds of neither.
    func pingFails() async -> Bool
    /// The Mac said it answers pings, so one it leaves unanswered means the connection is gone.
    func answersPings()
}

extension MacLink {
    /// A link that isn't a network connection is there for as long as it's open.
    func pingFails() async -> Bool { false }
    func answersPings() {}
}

extension Socket: MacLink {}

/// A made-up Mac inside the app, for trying Akyba without one: two repositories, four panes in
/// every state, a permission to answer, a conversation, changes, pull requests, automations and assistants.
/// It answers in the protocol's own words, so every screen works as it does with a real Mac.
actor DemoMac: MacLink {
    nonisolated let events: AsyncStream<Socket.Event>
    private let continuation: AsyncStream<Socket.Event>.Continuation

    private var panes: [[String: Any]]
    /// What was said to each pane here, after the made-up conversation.
    private var said: [String: [Conversation.Turn]] = [:]
    private var next = 5
    /// The panes whose conversation the phone follows, to send again as it grows.
    private var following: Set<String> = []
    /// acme-web's groups, as made, renamed and deleted here.
    private var groups: [(id: String, name: String)] = [("/demo/acme-web/sign-in", String(localized: "Sign-in"))]
    private var assistants = DemoAssistants(failing: Scripted.assistants == .failed)
    /// The automations paused here.
    private var paused: Set<String> = []
    /// The first pane's branch as a review, as changed here.
    private var review = DemoReview()

    init() {
        (events, continuation) = AsyncStream.makeStream(of: Socket.Event.self)
        panes = Self.madeUpPanes()
    }

    func open() {
        #if DEBUG
        let gone = Scripted.mac == .unreachable || (Scripted.mac == .offline && ScriptedMac.wentAway)
        if gone { return close() }
        #endif
        continuation.yield(.opened)
    }

    func close() {
        continuation.yield(.closed(reason: String(localized: "Disconnected.")))
        continuation.finish()
    }

    func send(bytes: Data) async {
        // Typing into a pane comes back as its echo, as a shell would show it.
        // An upload's bytes ("up:<id>") aren't typing.
        guard let (pane, typed) = Frame.read(bytes), !pane.hasPrefix("up:") else { return }
        // Esc is Stop: an agent ends its turn there.
        if agent(of: pane) != nil, typed.elementsEqual([0x1b]) { return set(pane, state: "idle", waiting: nil) }
        let shown = Data(typed.flatMap { $0 == 13 ? [UInt8(13), 10] : [$0] })
        continuation.yield(.bytes(pane: pane, shown))
    }

    func send(_ message: PhoneMessage) async {
        #if DEBUG
        if await scripted(message) { return }
        #endif
        switch message {
        case .hello, .pair:
            emit(["type": "paired", "token": "demo"])
            emit(["type": "welcome", "mac": String(localized: "Demo Mac"), "machine": ["id": "demo", "model": "MacBook Pro", "os": "macOS 26.2"], "move_group": true, "delivery": true])
            sendPanes()
        case .list:
            sendPanes()
        case .attach(let pane, let cols, let rows):
            emit(["type": "attached", "pane": pane, "cols": cols, "rows": rows, "yours": true])
            continuation.yield(.bytes(pane: pane, Data(Self.screen(pane).utf8)))
        case .paste(let pane, let text, _, _, let id):
            if let id { emit(["type": "delivery", "id": id, "pane": pane, "state": Scripted.delivery ?? "delivered"]) }
            // A message that didn't go stays out of the demo's conversation.
            if let fake = Scripted.delivery, fake != "delivered", fake != "queued" { return }
            said[pane, default: []].append(Conversation.Turn(id: "you-\(UUID().uuidString)", who: .you, text: text))
            set(pane, state: "working", waiting: nil)
            if following.contains(pane) { sendConversation(pane) }
            continuation.yield(.bytes(pane: pane, Data("\r\n\(text)\r\n".utf8)))
            finishLater(pane, reply: String(localized: "Done. This is the demo Mac, so nothing changed, but a real agent would answer here."))
        case .answer(let pane, let allow):
            set(pane, state: "working", waiting: nil)
            finishLater(pane, reply: allow ? String(localized: "Ran the upload tests: all 13 pass. An upload is now tried three times before it shows an error.") : String(localized: "Understood, I won't run the tests. What should I do instead?"))
        case .choose(let pane, let key):
            await send(.answer(pane: pane, allow: key != "esc"))
        case .conversation(let pane, _, let agent):
            if let agent {
                continuation.yield(.message(.conversation(DemoWork.of(pane).subagent(agent, in: pane))))
            } else {
                sendConversation(pane)
            }
        case .chat(let pane, let follow):
            if follow {
                following.insert(pane)
                sendConversation(pane)
            } else {
                following.remove(pane)
            }
        case .changes(let pane, let scope):
            emit(["type": "changes", "pane": pane, "scope": scope.rawValue, "branch": "abc-123-retry-uploads", "files": [
                ["path": "src/upload.ts", "state": "modified", "added": 4, "removed": 1],
                ["path": "tests/upload.test.ts", "state": "added", "added": 18, "removed": 0],
            ], "truncated": false])
        case .diff(let pane, let path, let scope, let commit) where review.diff(pane: pane, path: path, scope: scope, commit: commit) != nil:
            emit(review.diff(pane: pane, path: path, scope: scope, commit: commit) ?? [:])
        case .review(let pane, let scope, let commit):
            emit(review.message(pane: pane, scope: scope, commit: commit))
        case .reviewComment(let pane, let path, let line, let removed, let text, let scope):
            review.comment(path: path, line: line, removed: removed, text: text)
            emit(review.message(pane: pane, scope: scope))
        case .reviewRemove(let pane, let id, let scope):
            review.remove(id)
            emit(review.message(pane: pane, scope: scope))
        case .reviewMark(let pane, let path, let reviewed, let scope):
            review.mark(path, reviewed: reviewed)
            emit(review.message(pane: pane, scope: scope))
        case .reviewFinding(let pane, let id, let action, let reason, let scope):
            review.finding(id, action: action, reason: reason)
            emit(review.message(pane: pane, scope: scope))
        case .reviewSend(let pane, let scope):
            guard review.send() else {
                emit(["type": "failed", "message": String(localized: "There's nothing in To send.")])
                break
            }
            emit(review.message(pane: pane, scope: scope))
            set(pane, state: "working", waiting: nil)
            finishLater(pane, reply: String(localized: "Addressed the review comments. This is the demo Mac, so nothing changed."))
        case .diff(let pane, let path, let scope, _):
            emit(["type": "diff", "pane": pane, "path": path, "scope": scope.rawValue, "binary": false, "truncated": false, "hunks": [[
                "header": "@@ -3,3 +3,6 @@ export async function upload(",
                "lines": [
                    ["kind": "context", "old": 3, "new": 3, "text": "export async function upload(file: File) {"],
                    ["kind": "removed", "old": 4, "new": NSNull(), "text": "  return send(file)"],
                    ["kind": "added", "old": NSNull(), "new": 4, "text": "  for (let tries = 0; tries < 3; tries++) {"],
                    ["kind": "added", "old": NSNull(), "new": 5, "text": "    try { return await send(file) } catch {}"],
                    ["kind": "added", "old": NSNull(), "new": 6, "text": "  }"],
                    ["kind": "added", "old": NSNull(), "new": 7, "text": "  throw new Error('The upload failed')"],
                    ["kind": "context", "old": 5, "new": 8, "text": "}"],
                ],
            ]]])
        case .pullRequests(let repo) where Scripted.pullRequestsRead != nil:
            guard Scripted.pullRequestsRead != .loading else { break }
            emit(["type": "pull_requests", "repo": repo, "items": [[String: Any]](), "error": Scripted.pullRequestsRead == .failed ? "gh couldn't reach github.com. Check the Mac's connection." : NSNull()] as [String: Any])
        case .pullRequests(let repo):
            let now = Date().timeIntervalSince1970
            emit(["type": "pull_requests", "repo": repo, "items": [
                ["number": 171, "title": "Upgrade to React 19", "author": "sam-acme", "branch": "abc-128-react-19", "draft": false, "checks": "passing", "updated": now - 1_500, "pane": "demo-3", "body": "Moves every page to the new root API and drops the legacy context."],
                ["number": 168, "title": "Flaky login test", "author": "riley-acme", "branch": "abc-124-flaky-login", "draft": false, "checks": "pending", "updated": now - 7_200, "body": "The login test waited a fixed second for the session. It now waits for the cookie."],
                ["number": 166, "title": "Retry failed uploads", "author": "dev-acme", "branch": "abc-123-retry-uploads", "draft": false, "checks": "failing", "updated": now - 18_000, "pane": "demo-1", "body": "Retries an upload three times before it says it failed."],
                ["number": 163, "title": "Dark mode for the settings page", "author": "kim-acme", "branch": "abc-140-dark-mode", "draft": true, "checks": "none", "updated": now - 172_800, "body": "Follows the system appearance, with a switch to keep it light."],
            ]])
        case .tickets(let repo) where Scripted.ticketsRead != nil:
            guard Scripted.ticketsRead != .loading else { break }
            emit(["type": "tickets", "repo": repo, "tracker": "Linear", "tickets": [[String: Any]](), "error": Scripted.ticketsRead == .failed ? "Linear didn't answer. Sign in again in Settings → Issues on your Mac." : NSNull()] as [String: Any])
        case .tickets(let repo) where Scripted.tickets:
            emit(["type": "tickets", "repo": repo, "tracker": "Linear", "tickets": Self.madeUpTickets])
        case .pauseAutomation(let id, let on):
            if on { paused.remove(id) } else { paused.insert(id) }
            await send(.automations)
        case .newGroup(_, let name, let pane):
            let id = "/demo/acme-web/group-\(next)"
            next += 1
            groups.append((id, name))
            if let pane { move(pane, to: id) }
            sendPanes()
        case .renameGroup(let group, let name):
            if let index = groups.firstIndex(where: { $0.id == group }) { groups[index].name = name }
            sendPanes()
        case .deleteGroup(let group):
            groups.removeAll { $0.id == group }
            sendPanes()
        case .moveGroup(let group, let to):
            guard let from = groups.firstIndex(where: { $0.id == group }) else { break }
            let moving = groups.remove(at: from)
            groups.insert(moving, at: min(max(to, 0), groups.count))
            sendPanes()
        case .movePane(let pane, let group):
            move(pane, to: group)
            sendPanes()
        case .file(let pane, let path, _, _):
            emit(["type": "file", "pane": pane, "path": path, "mime": "text/plain", "data": Data(DemoWork.of(pane).source.utf8).base64EncodedString()])
        case .commands(let pane):
            emit(["type": "commands", "pane": pane, "commands": Self.commands])
        case .simulators:
            emit(["type": "simulators", "simulators": [[String: Any]](), "control": true])
        case .startTicket(let repo, let key, let agent):
            open(name: key, repo: repo, agent: agent?.rawValue ?? "claude")
        case .fixCI(let pane), .sendReviewComments(let pane), .sendCheckFailure(let pane, _), .resolveConflicts(let pane):
            set(pane, state: "working", waiting: nil)
            finishLater(pane, reply: String(localized: "Fixed, and the checks pass again. This is the demo Mac, so nothing changed."))
        case .automations:
            let tomorrow = Calendar.current.startOfDay(for: Date().addingTimeInterval(86_400)).addingTimeInterval(9 * 3_600).timeIntervalSince1970
            let morning: [String: Any] = [
                "id": "demo-morning", "name": String(localized: "Morning dependency check"), "repo": "/demo/acme-web",
                "schedule": String(localized: "Weekdays at 09:00"), "agent": "claude", "on": !paused.contains("demo-morning"),
                "fresh_worktree": true, "next": tomorrow,
                "last": ["due": tomorrow - 86_400, "state": "missed"] as [String: Any],
            ]
            // Its last run is the React upgrade, done and waiting for you to read.
            let nightly: [String: Any] = [
                "id": "demo-nightly", "name": String(localized: "Nightly test sweep"), "repo": "/demo/acme-api",
                "schedule": String(localized: "Every day at 02:00"), "agent": "codex", "on": !paused.contains("demo-nightly"),
                "fresh_worktree": false, "next": tomorrow - 7 * 3_600,
                "last": ["due": tomorrow - 31 * 3_600, "state": "ran", "ran": tomorrow - 31 * 3_600, "pane": "demo-3"] as [String: Any],
            ]
            emit(["type": "automations", "items": [morning, nightly]])
        case .upload(_, let upload, _, _, _, _):
            emit(["type": "upload_ready", "upload": upload])
        case .uploadDone(let upload, _):
            emit(["type": "uploaded", "upload": upload, "path": "/Users/demo/Library/Caches/Akyba/uploads/demo/" + upload, "attached": 0])
        case .assistant(let request):
            // One from before assistants doesn't answer.
            guard Scripted.assistants != .older else { return }
            if Scripted.assistants == .empty { return emit(["type": "assistants", "items": [[String: Any]]()]) }
            // A reply or a call takes a moment to go out, as from a real Mac.
            if case .act = request { try? await Task.sleep(for: .milliseconds(600)) }
            for said in assistants.answer(request) { emit(said) }
            if case .say(let id, _, _) = request { replyLater(id) }
        case .runAutomation:
            open(name: String(localized: "Morning dependency check"), repo: "/demo/acme-web", agent: "claude")
        case .newPane(let repo, let agent, let group, _):
            open(name: agent == nil ? String(localized: "Terminal") : String(localized: "New agent"), repo: repo, agent: agent?.rawValue, group: group)
        case .startPullRequest(let repo, let number, let agent, _):
            open(name: "#\(number)", repo: repo, agent: agent?.rawValue ?? "claude")
        case .closePane(let pane):
            panes.removeAll { $0["id"] as? String == pane }
            emit(["type": "closed", "pane": pane])
            sendPanes()
        case .stats(let watch):
            guard watch else { return }
            // The made-up Mac the Mac's own spikes show (`stats::fake`), worded as it words them.
            emit(["type": "stats", "cpu": 23, "cores": 10, "memory": ["used": 12.4e9, "total": 32e9], "network": ["in": 182_000, "out": 40_000], "disk": ["free": 210e9, "total": 1e12], "thermal": "nominal", "uptime": 864_000, "readings": [
                ["label": "CPU", "detail": "10 cores", "value": "23%", "meter": 23.0],
                ["label": "Memory", "value": "12.4 GB of 32 GB", "meter": 38.8],
                ["label": "Disk", "detail": "210 GB free", "value": "1 TB", "meter": 79.0],
                ["label": "Network", "value": "↓ 182 KB/s   ↑ 40 KB/s"],
                ["label": "Heat", "value": "Normal"],
            ]])
        default:
            break
        }
    }

    #if DEBUG
    /// What a script has the Mac do instead (`Scripted.mac`, `Scripted.simulator`); whether it did.
    private func scripted(_ message: PhoneMessage) async -> Bool {
        switch (message, Scripted.mac) {
        case (.hello, .waiting): emit(["type": "unpaired"])
        case (.pair, .waiting): break
        case (.hello, .refused), (.pair, .refused): emit(["type": "refused"])
        case (.hello, .offline), (.pair, .offline):
            emit(["type": "welcome", "mac": String(localized: "Demo Mac")])
            sendPanes()
            Task {
                try? await Task.sleep(for: .seconds(1))
                ScriptedMac.goAway()
                self.close()
            }
        case (.changes(let pane, let scope), .many):
            emit(["type": "changes", "pane": pane, "scope": scope.rawValue, "files": [[String: Any]](), "conflicts": ["operation": "merge", "said": "A merge of main into abc-123-retry-uploads stopped on them.", "files": ["src/upload.ts", "tests/upload.test.ts"]]])
        case (.simulators, _) where Scripted.simulator:
            emit(["type": "simulators", "simulators": [ScriptedMac.simulator], "control": true])
        case (.sim(let udid, true, _), _) where Scripted.simulator && !Scripted.simulatorBooting:
            if let frame = ScriptedMac.simulatorFrame() { continuation.yield(.bytes(pane: "sim:" + udid, frame)) }
        default: return false
        }
        return true
    }
    #endif

    // MARK: Making things up

    private func sendConversation(_ pane: String) {
        #if DEBUG
        if let seconds = Scripted.slowChat {
            Task {
                try? await Task.sleep(for: .seconds(seconds))
                self.sendConversationNow(pane)
            }
            return
        }
        #endif
        sendConversationNow(pane)
    }

    private func sendConversationNow(_ pane: String) {
        // The first pane asks whether it may run its tests.
        let made = DemoWork.of(pane).conversation(in: pane, asking: pane == "demo-1")
        var chat = Conversation(pane: pane, agent: agent(of: pane) ?? .claude, turns: made.turns + (said[pane] ?? []), earlier: nil, truncatedTurns: [])
        chat.agents = made.agents
        continuation.yield(.message(.conversation(chat)))
    }

    /// An assistant's answer comes when it has written it.
    private func replyLater(_ id: String) {
        Task {
            try? await Task.sleep(for: .seconds(2))
            for said in self.assistants.reply(id) { self.emit(said) }
        }
    }

    private func emit(_ said: JSONValue) {
        guard let data = try? JSONEncoder().encode(said), let message = try? JSONDecoder().decode(MacMessage.self, from: data) else { return }
        continuation.yield(.message(message))
    }

    private func emit(_ object: [String: Any]) {
        guard let data = try? JSONSerialization.data(withJSONObject: object),
              let message = try? JSONDecoder().decode(MacMessage.self, from: data) else { return }
        continuation.yield(.message(message))
    }

    private func sendPanes() {
        let tracker: Any = Scripted.tickets ? "Linear" : NSNull()
        #if DEBUG
        if let mac = Scripted.mac, [.empty, .quiet, .many].contains(mac) {
            let panes = mac == .many ? ScriptedMac.panes() : []
            return emit(["type": "panes", "agents": ["claude", "codex"], "default_agent": "claude", "panes": panes, "repos": mac == .empty ? [] : mac == .quiet ? [["id": "/demo/acme-web", "name": "acme-web"]] : ScriptedMac.repos])
        }
        #endif
        emit(["type": "panes", "agents": ["claude", "codex"], "default_agent": "claude", "panes": panes, "repos": [
            ["id": "/demo/acme-web", "name": "acme-web", "tracker": tracker, "pull_requests": true, "groups": groups.map { ["id": $0.id, "name": $0.name] }],
            ["id": "/demo/acme-api", "name": "acme-api", "pull_requests": true],
        ]])
    }

    private func agent(of pane: String) -> Agent? {
        (panes.first { $0["id"] as? String == pane }?["agent"] as? String).flatMap(Agent.init(rawValue:))
    }

    private func move(_ pane: String, to group: String?) {
        guard let index = panes.firstIndex(where: { $0["id"] as? String == pane }) else { return }
        panes[index]["group"] = group
    }

    private func set(_ pane: String, state: String, waiting: [String: Any]?) {
        guard let index = panes.firstIndex(where: { $0["id"] as? String == pane }) else { return }
        panes[index]["state"] = state
        panes[index]["waiting"] = waiting ?? NSNull()
        sendPanes()
    }

    /// A short while later the agent is done, as a real one would be, and says so.
    private func finishLater(_ pane: String, reply: String) {
        Task {
            try? await Task.sleep(for: .seconds(2))
            self.finish(pane, reply: reply)
        }
    }

    private func finish(_ pane: String, reply: String) {
        said[pane, default: []].append(Conversation.Turn(id: "agent-\(UUID().uuidString)", who: .agent, text: reply))
        if following.contains(pane) { sendConversation(pane) }
        set(pane, state: agent(of: pane) == nil ? "shell" : "your_turn", waiting: agent(of: pane) == nil ? nil : ["kind": "done", "text": reply])
    }

    private func open(name: String, repo: String, agent: String?, group: String? = nil) {
        let id = "demo-\(next)"
        next += 1
        var pane: [String: Any] = ["id": id, "repo": repo, "name": name, "state": agent == nil ? "shell" : "working", "agent": agent ?? NSNull(), "details": [String: Any]()]
        if let group { pane["group"] = group }
        panes.append(pane)
        emit(["type": "opened", "pane": id])
        sendPanes()
        if agent != nil { finishLater(id, reply: String(localized: "Started. This is the demo Mac, so it only pretends to work.")) }
    }

    /// For scripted screenshots (`Scripted.limit`): the first pane's account at 90% of a limit, or at it.
    private static var madeUpLimit: [String: Any] {
        guard let limit = Scripted.limit else { return [:] }
        var said: [String: Any] = ["from": "Main", "limit": "weekly limit", "resets": "Thursday at 09:00", "to": [
            ["id": "work", "name": "Work"],
            ["id": "codex", "name": "Codex", "new": true],
        ]]
        if limit == "near" { said["used"] = 90 }
        return [limit == "near" ? "near_limit" : "limit": said]
    }

    /// For scripted screenshots (`Scripted.tickets`): issues in three statuses, one being worked on.
    private static var madeUpTickets: [[String: Any]] { [
        ["key": "ABC-123", "title": "Retry failed uploads", "status": "In progress", "status_color": "#4194f6", "pane": "demo-1"],
        ["key": "ABC-131", "title": "Remember the chosen theme on every page, also after signing in again", "status": "In progress", "status_color": "#4194f6"],
        ["key": "ABC-128", "title": "Upgrade to React 19", "status": "In review", "status_color": "#e8590c", "pane": "demo-3"],
        ["key": "ABC-140", "title": "Dark mode for the settings page", "status": "To do", "status_color": "#8a8a8a"],
        ["key": "ABC-142", "title": "Faster search on the start page", "status": "To do", "status_color": "#8a8a8a"],
    ] }

    private static var commands: [[String: String]] { [
        ["name": "/compact", "description": String(localized: "Clear the conversation but keep a summary in context"), "source": "builtin"],
        ["name": "/model", "description": String(localized: "Set the model"), "source": "builtin"],
        ["name": "/review", "description": String(localized: "Review a pull request"), "source": "builtin"],
        ["name": "/start", "description": String(localized: "Start work on an issue"), "source": "project"],
    ] }

    private static func madeUpPanes() -> [[String: Any]] {
        let link = "https://example.com"
        return [
            ["id": "demo-1", "repo": "/demo/acme-web", "name": "Retry failed uploads", "state": "needs_you", "agent": "claude",
             "waiting": ["kind": "permission", "text": "Bash: pnpm test uploads", "choices": [
                 ["key": "1", "label": "Yes"],
                 ["key": "2", "label": "Yes, and don't ask again for pnpm test:* commands"],
                 ["key": "esc", "label": "No, and tell Claude what to do differently"],
             ]],
             "details": [
                 "ticket": ["key": "ABC-123", "title": "Retry failed uploads", "status": "In progress", "status_color": "#4194f6", "url": link],
                 "pull_request": ["number": 166, "title": "Retry failed uploads", "url": link, "state": "open", "checks": "failed", "failed": ["test"]],
                 "checks": [["name": "test", "state": "failed"], ["name": "lint", "state": "passed"]],
             ].merging(madeUpLimit) { $1 }],
            ["id": "demo-2", "repo": "/demo/acme-web", "name": "Flaky login test", "state": "working", "agent": "claude", "group": "/demo/acme-web/sign-in", "details": [String: Any]()],
            ["id": "demo-3", "repo": "/demo/acme-api", "name": "Upgrade to React 19", "state": "your_turn", "agent": "codex",
             "waiting": ["kind": "done", "text": "React 19 is in, and all 41 tests pass."], "details": [String: Any]()],
            ["id": "demo-4", "repo": "/demo/acme-web", "name": "Dev server", "state": "shell", "agent": NSNull(), "details": [String: Any]()],
        ]
    }

    /// What each pane's terminal shows when it opens.
    private static func screen(_ pane: String) -> String {
        let green = "\u{1b}[32m", cyan = "\u{1b}[36m", blue = "\u{1b}[34m", red = "\u{1b}[31m", faint = "\u{1b}[2m", reset = "\u{1b}[0m"
        let prompt = "\(green)➜\(reset)  \(cyan)acme-web\(reset) \(blue)git:(\(red)main\(blue))\(reset) "
        let lines: [String] = switch pane {
        case "demo-4": [
            prompt + "pnpm dev",
            "",
            "  \(green)VITE v7.1.2\(reset)  ready in 412 ms",
            "",
            "  ➜  Local:   \(cyan)http://localhost:5173/\(reset)",
            "  ➜  Network: \(faint)use --host to expose\(reset)",
        ]
        default: [
            prompt + "pnpm test uploads",
            "",
            " \(green)✓\(reset) tests/upload.test.ts (8 tests) 41ms",
            " \(green)✓\(reset) tests/progress.test.ts (5 tests) 18ms",
            "",
            " Tests  \(green)13 passed\(reset) (13)",
            prompt,
        ]
        }
        return "\u{1b}c" + lines.joined(separator: "\r\n")
    }
}
