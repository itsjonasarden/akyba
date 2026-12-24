import Foundation

// What the phone and Akyba on the Mac say to each other. The contract is
// docs/phone-protocol.md, defined in crates/akyba-core/src/phone/protocol.rs; this mirrors it.

/// What the phone asks of the Mac.
nonisolated enum PhoneMessage: Equatable, Sendable {
    case hello(token: String)
    /// Asks to be allowed. A `code` from the Mac's QR code is the allowing itself: no asking.
    case pair(name: String, code: String? = nil)
    case list
    case attach(pane: String, cols: Int, rows: Int)
    case detach(pane: String)
    case resize(pane: String, cols: Int, rows: Int)
    case release(pane: String)
    /// With `uploads`, files sent before go first, in that order.
    /// With an `id`, the Mac says what came of it (`delivery`).
    case paste(pane: String, text: String, submit: Bool = false, uploads: [String] = [], id: String? = nil)
    case answer(pane: String, allow: Bool)
    case fixCI(pane: String)
    case sendReviewComments(pane: String)
    case sendCheckFailure(pane: String, check: String)
    /// Runs a check in the pane's checkout on the Mac, by its name, or all of them without one.
    case runCheck(pane: String, check: String?)
    /// A new pane in a repo, in one of its groups when `group` says which (none is Ungrouped).
    case newPane(repo: String, agent: Agent?, group: String? = nil, account: String? = nil)
    /// Makes a group in a repo, and moves `pane` into it when one is given.
    case newGroup(repo: String, name: String, pane: String? = nil)
    case renameGroup(group: String, name: String)
    /// Deletes a group; its panes go back to Ungrouped, as on the Mac.
    case deleteGroup(group: String)
    /// Moves a group to be its repo's `to`th, from 0, Ungrouped not counted.
    case moveGroup(group: String, to: Int)
    /// Moves a pane to a group; nil is Ungrouped.
    case movePane(pane: String, group: String?)
    /// A repo's open pull requests, read with the Mac's gh.
    case pullRequests(repo: String)
    /// Starts an agent on a pull request, as the Mac's own Start does.
    case startPullRequest(repo: String, number: Int, agent: Agent?, group: String? = nil)
    /// A repo's tickets, from the tracker the Mac has connected.
    case tickets(repo: String)
    /// Starts an agent on a ticket, as the Mac's own Start does.
    case startTicket(repo: String, key: String, agent: Agent?)
    case registerPush(device: String?, activity: String?, activityStart: String?, key: String?)
    /// The phone's notification switches, so the Mac pushes only the kinds switched on: also
    /// `register_push`, with only them.
    case notificationSwitches(needsYou: Bool, yourTurn: Bool, assistants: Bool)
    case choose(pane: String, key: String)
    /// A pane's changed files, uncommitted or since its branch left its base.
    case changes(pane: String, scope: ChangeScope)
    /// One file's diff; one commit's, with `commit`.
    case diff(pane: String, path: String, scope: ChangeScope, commit: String? = nil)
    /// A pane's branch as a review at `scope`, or the files of one `commit` of it; the Mac answers
    /// `review`.
    case review(pane: String, scope: ChangeScope, commit: String? = nil)
    /// A comment into To send on a line (on the old side when `removed`), or on the whole file
    /// without one.
    case reviewComment(pane: String, path: String, line: Int?, removed: Bool, text: String, scope: ChangeScope)
    /// Takes a comment out of To send.
    case reviewRemove(pane: String, id: String, scope: ChangeScope)
    /// Ticks a file as reviewed at the version it is now, or unticks it.
    case reviewMark(pane: String, path: String, reviewed: Bool, scope: ChangeScope)
    /// Puts a finding in To send, or dismisses it for good, with the reason given.
    case reviewFinding(pane: String, id: String, action: Review.FindingAction, reason: String?, scope: ChangeScope)
    /// Sends To send to the pane's agent; the Mac pastes it once the agent is idle.
    case reviewSend(pane: String, scope: ChangeScope)
    /// A page of a pane's conversation: the newest with nil, else the page before `before`.
    case conversation(pane: String, before: String?, agent: String? = nil)
    /// Follows a pane's conversation as it grows, or stops.
    case chat(pane: String, follow: Bool)
    /// Follows the conversations of panes that aren't open, each from the turn the phone has it up
    /// to; or, with `follow` false, stops them all. Only to a Mac whose `welcome` said `chats`.
    case chats(follow: Bool, panes: [ChatsPane])
    /// One file the conversation names, to open.
    case file(pane: String, path: String, offset: Int? = nil, length: Int? = nil)
    /// The slash commands a pane's agent knows.
    case commands(pane: String)
    /// A picture from a turn, by its id.
    case image(pane: String, id: String)
    /// Starts sending a file to a pane; its bytes follow once the Mac is ready.
    case upload(pane: String, upload: String, name: String, mime: String, size: Int, insert: String)
    case uploadDone(upload: String, sha256: String)
    case uploadCancel(upload: String)
    /// An upload taken off the message before it went.
    case uploadRemove(upload: String)
    /// The simulators running on the Mac.
    case simulators
    /// The Mac's automations: agents it starts on a schedule.
    case automations
    /// Starts the pane's agent again on another account of the same agent, where the last one stopped.
    case continueOn(pane: String, account: String)
    /// Puts the pane's limit offer away, as the Mac's Not now does.
    case limitNotNow(pane: String)
    /// Hands the pane's checkout's git conflicts to its agent, as the Mac's Resolve button does.
    case resolveConflicts(pane: String)
    /// Closes a pane on the Mac: what runs in it stops.
    case closePane(pane: String)
    /// Starts or stops the Mac's stats (CPU, memory, network, disk, heat).
    case stats(watch: Bool)
    /// Runs an automation now, as its Run now on the Mac does.
    case runAutomation(id: String)
    /// Pauses an automation (on: false) or resumes it.
    case pauseAutomation(id: String, on: Bool)
    /// Starts or stops a simulator's screen, scaled to `width` pixels.
    case sim(udid: String, watch: Bool, width: Int)
    /// A touch, a button or text for a simulator.
    case simInput(SimInput)
    /// About the Mac's assistants; see AssistantRequest.
    case assistant(AssistantRequest)
    case away
    case here
}

/// A pane whose conversation the phone follows without having it open, and the turn it has the
/// conversation up to: the Mac sends only what comes after it, or the newest page without one.
nonisolated struct ChatsPane: Equatable, Sendable, Encodable {
    let pane: String
    let since: String?
    /// The session `since` is in, as the Mac's pages said it: in another, the Mac sends the newest
    /// page.
    var session: String?

    private enum CodingKeys: String, CodingKey { case pane, since, session }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(pane, forKey: .pane)
        try container.encodeIfPresent(since, forKey: .since)
        try container.encodeIfPresent(session, forKey: .session)
    }
}

nonisolated extension PhoneMessage: Encodable {
    private enum Keys: String, CodingKey {
        case type, token, name, pane, cols, rows, text, allow, check, repo, agent
        case submit, group, number, on, account, to
        case device, activity, key, scope, path, before, code, follow, udid, watch, width, id, upload, uploads, mime, size, insert, sha256, offset, length, panes
        case line, removed, reviewed, action, reason, commit
        case activityStart = "activity_start"
        case needsYou = "needs_you"
        case yourTurn = "your_turn"
        case assistants
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: Keys.self)
        switch self {
        case .hello(let token):
            try container.encode("hello", forKey: .type)
            try container.encode(token, forKey: .token)
        case .pair(let name, let code):
            try container.encode("pair", forKey: .type)
            try container.encode(name, forKey: .name)
            try container.encodeIfPresent(code, forKey: .code)
        case .list:
            try container.encode("list", forKey: .type)
        case .attach(let pane, let cols, let rows):
            try container.encode("attach", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(cols, forKey: .cols)
            try container.encode(rows, forKey: .rows)
        case .detach(let pane):
            try container.encode("detach", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .resize(let pane, let cols, let rows):
            try container.encode("resize", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(cols, forKey: .cols)
            try container.encode(rows, forKey: .rows)
        case .release(let pane):
            try container.encode("release", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .paste(let pane, let text, let submit, let uploads, let id):
            try container.encode("paste", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(text, forKey: .text)
            if submit { try container.encode(true, forKey: .submit) }
            if !uploads.isEmpty { try container.encode(uploads, forKey: .uploads) }
            if let id { try container.encode(id, forKey: .id) }
        case .answer(let pane, let allow):
            try container.encode("answer", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(allow, forKey: .allow)
        case .fixCI(let pane):
            try container.encode("fix_ci", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .sendReviewComments(let pane):
            try container.encode("send_review_comments", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .sendCheckFailure(let pane, let check):
            try container.encode("send_check_failure", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(check, forKey: .check)
        case .runCheck(let pane, let check):
            try container.encode("run_check", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encodeIfPresent(check, forKey: .check)
        case .newPane(let repo, let agent, let group, let account):
            try container.encode("new_pane", forKey: .type)
            try container.encode(repo, forKey: .repo)
            try container.encode(agent?.rawValue, forKey: .agent)
            try container.encodeIfPresent(group, forKey: .group)
            try container.encodeIfPresent(account, forKey: .account)
        case .newGroup(let repo, let name, let pane):
            try container.encode("new_group", forKey: .type)
            try container.encode(repo, forKey: .repo)
            try container.encode(name, forKey: .name)
            try container.encodeIfPresent(pane, forKey: .pane)
        case .renameGroup(let group, let name):
            try container.encode("rename_group", forKey: .type)
            try container.encode(group, forKey: .group)
            try container.encode(name, forKey: .name)
        case .deleteGroup(let group):
            try container.encode("delete_group", forKey: .type)
            try container.encode(group, forKey: .group)
        case .moveGroup(let group, let to):
            try container.encode("move_group", forKey: .type)
            try container.encode(group, forKey: .group)
            try container.encode(to, forKey: .to)
        case .movePane(let pane, let group):
            try container.encode("move_pane", forKey: .type)
            try container.encode(pane, forKey: .pane)
            // Null, said out loud, is Ungrouped.
            try container.encode(group, forKey: .group)
        case .pullRequests(let repo):
            try container.encode("pull_requests", forKey: .type)
            try container.encode(repo, forKey: .repo)
        case .startPullRequest(let repo, let number, let agent, let group):
            try container.encode("start_pull_request", forKey: .type)
            try container.encode(repo, forKey: .repo)
            try container.encode(number, forKey: .number)
            try container.encodeIfPresent(agent, forKey: .agent)
            try container.encodeIfPresent(group, forKey: .group)
        case .tickets(let repo):
            try container.encode("tickets", forKey: .type)
            try container.encode(repo, forKey: .repo)
        case .startTicket(let repo, let key, let agent):
            try container.encode("start_ticket", forKey: .type)
            try container.encode(repo, forKey: .repo)
            try container.encode(key, forKey: .key)
            try container.encodeIfPresent(agent, forKey: .agent)
        case .registerPush(let device, let activity, let activityStart, let key):
            try container.encode("register_push", forKey: .type)
            try container.encodeIfPresent(device, forKey: .device)
            try container.encodeIfPresent(activity, forKey: .activity)
            try container.encodeIfPresent(activityStart, forKey: .activityStart)
            try container.encodeIfPresent(key, forKey: .key)
        case .notificationSwitches(let needsYou, let yourTurn, let assistants):
            try container.encode("register_push", forKey: .type)
            try container.encode(needsYou, forKey: .needsYou)
            try container.encode(yourTurn, forKey: .yourTurn)
            try container.encode(assistants, forKey: .assistants)
        case .choose(let pane, let key):
            try container.encode("choose", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(key, forKey: .key)
        case .changes(let pane, let scope):
            try container.encode("changes", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(scope, forKey: .scope)
        case .diff(let pane, let path, let scope, let commit):
            try container.encode("diff", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(path, forKey: .path)
            try container.encode(scope, forKey: .scope)
            try container.encodeIfPresent(commit, forKey: .commit)
        case .review(let pane, let scope, let commit):
            try container.encode("review", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(scope, forKey: .scope)
            try container.encodeIfPresent(commit, forKey: .commit)
        case .reviewComment(let pane, let path, let line, let removed, let text, let scope):
            try container.encode("review_comment", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(path, forKey: .path)
            try container.encodeIfPresent(line, forKey: .line)
            if removed { try container.encode(true, forKey: .removed) }
            try container.encode(text, forKey: .text)
            try container.encode(scope, forKey: .scope)
        case .reviewRemove(let pane, let id, let scope):
            try container.encode("review_remove", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(id, forKey: .id)
            try container.encode(scope, forKey: .scope)
        case .reviewMark(let pane, let path, let reviewed, let scope):
            try container.encode("review_mark", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(path, forKey: .path)
            try container.encode(reviewed, forKey: .reviewed)
            try container.encode(scope, forKey: .scope)
        case .reviewFinding(let pane, let id, let action, let reason, let scope):
            try container.encode("review_finding", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(id, forKey: .id)
            try container.encode(action, forKey: .action)
            try container.encodeIfPresent(reason, forKey: .reason)
            try container.encode(scope, forKey: .scope)
        case .reviewSend(let pane, let scope):
            try container.encode("review_send", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(scope, forKey: .scope)
        case .conversation(let pane, let before, let agent):
            try container.encode("conversation", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(before, forKey: .before)
            try container.encodeIfPresent(agent, forKey: .agent)
        case .chat(let pane, let follow):
            try container.encode("chat", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(follow, forKey: .follow)
        case .chats(let follow, let panes):
            try container.encode("chats", forKey: .type)
            try container.encode(follow, forKey: .follow)
            if !panes.isEmpty { try container.encode(panes, forKey: .panes) }
        case .file(let pane, let path, let offset, let length):
            try container.encode("file", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(path, forKey: .path)
            try container.encodeIfPresent(offset, forKey: .offset)
            try container.encodeIfPresent(length, forKey: .length)
        case .commands(let pane):
            try container.encode("commands", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .image(let pane, let id):
            try container.encode("image", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(id, forKey: .id)
        case .upload(let pane, let upload, let name, let mime, let size, let insert):
            try container.encode("upload", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(upload, forKey: .upload)
            try container.encode(name, forKey: .name)
            try container.encode(mime, forKey: .mime)
            try container.encode(size, forKey: .size)
            try container.encode(insert, forKey: .insert)
        case .uploadDone(let upload, let sha256):
            try container.encode("upload_done", forKey: .type)
            try container.encode(upload, forKey: .upload)
            try container.encode(sha256, forKey: .sha256)
        case .uploadCancel(let upload):
            try container.encode("upload_cancel", forKey: .type)
            try container.encode(upload, forKey: .upload)
        case .uploadRemove(let upload):
            try container.encode("upload_remove", forKey: .type)
            try container.encode(upload, forKey: .upload)
        case .simulators:
            try container.encode("simulators", forKey: .type)
        case .automations:
            try container.encode("automations", forKey: .type)
        case .continueOn(let pane, let account):
            try container.encode("continue_on", forKey: .type)
            try container.encode(pane, forKey: .pane)
            try container.encode(account, forKey: .account)
        case .limitNotNow(let pane):
            try container.encode("limit_not_now", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .resolveConflicts(let pane):
            try container.encode("resolve_conflicts", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .closePane(let pane):
            try container.encode("close_pane", forKey: .type)
            try container.encode(pane, forKey: .pane)
        case .stats(let watch):
            try container.encode("stats", forKey: .type)
            try container.encode(watch, forKey: .watch)
        case .runAutomation(let id):
            try container.encode("run_automation", forKey: .type)
            try container.encode(id, forKey: .id)
        case .pauseAutomation(let id, let on):
            try container.encode("pause_automation", forKey: .type)
            try container.encode(id, forKey: .id)
            try container.encode(on, forKey: .on)
        case .sim(let udid, let watch, let width):
            try container.encode("sim", forKey: .type)
            try container.encode(udid, forKey: .udid)
            try container.encode(watch, forKey: .watch)
            try container.encode(width, forKey: .width)
        case .simInput(let input):
            try input.encode(to: encoder)
        case .assistant(let request):
            try request.encode(to: encoder)
        case .away:
            try container.encode("away", forKey: .type)
        case .here:
            try container.encode("here", forKey: .type)
        }
    }
}

/// What the Mac tells the phone.
nonisolated enum MacMessage: Equatable, Sendable {
    /// The Mac's name, and which machine it is when it says.
    /// `movesGroups`: the Mac takes `move_group`; older ones don't say, and their groups stay put.
    /// `answersPings`: the Mac answers a ping (`pong`), so one left unanswered means the connection
    /// is gone; older ones drop pings. `followsChats`: it takes `chats`. `confirmsDelivery`: it says
    /// what came of a message with an id (`delivery`); with an older one, a message is only sent.
    case welcome(mac: String, machine: Machine? = nil, movesGroups: Bool = false, answersPings: Bool = false, followsChats: Bool = false, confirmsDelivery: Bool = false)
    case paired(token: String)
    case refused
    case unpaired
    case panes(repos: [Repo], panes: [Pane], agents: [Agent]?, defaultAgent: Agent?, accounts: [Agent: [PaneAccount]] = [:])
    case attached(pane: String, cols: Int, rows: Int, yours: Bool)
    case resized(pane: String, cols: Int, rows: Int, yours: Bool)
    case closed(pane: String)
    case opened(pane: String)
    case failed(message: String)
    /// What came of a message sent with an id, as the agent's own conversation shows it.
    case delivery(id: String, pane: String, state: DeliveryState)
    case changes(Changes)
    case diff(FileDiff)
    /// A pane's branch as a review.
    case review(Review)
    case conversation(Conversation)
    case tickets(TicketList)
    /// A repo's open pull requests.
    case pullRequests(PullRequestList)
    /// The newest page of a followed pane's conversation, then `chatUpdate` as it grows.
    case chat(Conversation)
    /// New or changed turns of a followed pane, to put in by id.
    case chatUpdate(pane: String, turns: [Conversation.Turn], agents: [Subagent]?, model: String?, context: Double?)
    case file(PaneFile)
    case commands(SlashCommands)
    /// The running simulators, and whether this Mac's Akyba can touch them.
    case simulators([Simulator], control: Bool)
    /// The Mac's automations, as it lists them.
    case automations([Automation])
    /// How busy and how warm the Mac is.
    case stats(MachineStats)
    /// An agent's tap or swipe on a simulator this phone watches, to show where it touched.
    case simTouch(SimTouch)
    case image(PaneImage)
    case uploadReady(upload: String)
    case uploaded(upload: String, path: String, attached: Int)
    case uploadFailed(upload: String, message: String)
    /// The Mac's assistants: the list, a thread, a message or what one learned.
    case assistant(AssistantUpdate)
    /// A message this app doesn't know: a newer Akyba. Ignored.
    case unknown
}

nonisolated extension MacMessage: Decodable {
    private enum Keys: String, CodingKey {
        case type, mac, token, repos, panes, pane, cols, rows, yours, message, agents, machine, accounts
        case defaultAgent = "default_agent"
        case moveGroup = "move_group"
        case pong, chats, delivery, id, state
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Keys.self)
        switch try container.decode(String.self, forKey: .type) {
        case "welcome":
            self = .welcome(mac: try container.decode(String.self, forKey: .mac), machine: try? container.decodeIfPresent(Machine.self, forKey: .machine),
                            movesGroups: (try? container.decodeIfPresent(Bool.self, forKey: .moveGroup)) ?? false,
                            answersPings: (try? container.decodeIfPresent(Bool.self, forKey: .pong)) ?? false,
                            followsChats: (try? container.decodeIfPresent(Bool.self, forKey: .chats)) ?? false,
                            confirmsDelivery: (try? container.decodeIfPresent(Bool.self, forKey: .delivery)) ?? false)
        case "paired":
            self = .paired(token: try container.decode(String.self, forKey: .token))
        case "refused":
            self = .refused
        case "unpaired":
            self = .unpaired
        case "panes":
            self = .panes(
                repos: try container.decode([Repo].self, forKey: .repos),
                panes: try container.decode([Pane].self, forKey: .panes),
                agents: (try? container.decodeIfPresent([String].self, forKey: .agents))?.compactMap(Agent.init(rawValue:)),
                defaultAgent: (try? container.decodeIfPresent(String.self, forKey: .defaultAgent)).flatMap { $0.flatMap(Agent.init(rawValue:)) },
                accounts: ((try? container.decodeIfPresent([String: [PaneAccount]].self, forKey: .accounts)) ?? nil)
                    .map { Dictionary(uniqueKeysWithValues: $0.compactMap { name, list in Agent(rawValue: name).map { ($0, list) } }) } ?? [:]
            )
        case "attached":
            self = .attached(
                pane: try container.decode(String.self, forKey: .pane),
                cols: try container.decode(Int.self, forKey: .cols),
                rows: try container.decode(Int.self, forKey: .rows),
                yours: try container.decode(Bool.self, forKey: .yours)
            )
        case "resized":
            self = .resized(
                pane: try container.decode(String.self, forKey: .pane),
                cols: try container.decode(Int.self, forKey: .cols),
                rows: try container.decode(Int.self, forKey: .rows),
                yours: try container.decode(Bool.self, forKey: .yours)
            )
        case "closed":
            self = .closed(pane: try container.decode(String.self, forKey: .pane))
        case "opened":
            self = .opened(pane: try container.decode(String.self, forKey: .pane))
        case "failed":
            self = .failed(message: try container.decode(String.self, forKey: .message))
        case "delivery":
            // A state a newer Mac knows and this app doesn't says nothing it can show.
            guard let state = DeliveryState(rawValue: try container.decode(String.self, forKey: .state)) else {
                self = .unknown
                return
            }
            self = .delivery(id: try container.decode(String.self, forKey: .id), pane: try container.decode(String.self, forKey: .pane), state: state)
        case "changes":
            self = .changes(try Changes(from: decoder))
        case "diff":
            self = .diff(try FileDiff(from: decoder))
        case "review":
            self = .review(try Review(from: decoder))
        case "conversation":
            self = .conversation(try Conversation(from: decoder))
        case "tickets":
            self = .tickets(try TicketList(from: decoder))
        case "pull_requests":
            self = .pullRequests(try PullRequestList(from: decoder))
        case "chat":
            self = .chat(try Conversation(from: decoder))
        case "chat_update":
            let update = try ChatUpdate(from: decoder)
            self = .chatUpdate(pane: update.pane, turns: update.turns, agents: update.agents, model: update.model, context: update.context)
        case "file":
            self = .file(try PaneFile(from: decoder))
        case "commands":
            self = .commands(try SlashCommands(from: decoder))
        case "image":
            self = .image(try PaneImage(from: decoder))
        case "upload_ready":
            self = .uploadReady(upload: try UploadAnswer(from: decoder).upload)
        case "uploaded":
            let answer = try UploadAnswer(from: decoder)
            self = .uploaded(upload: answer.upload, path: answer.path ?? "", attached: answer.attached ?? 0)
        case "upload_failed":
            let answer = try UploadAnswer(from: decoder)
            self = .uploadFailed(upload: answer.upload, message: answer.message ?? "")
        case "sim_touch":
            self = .simTouch(try SimTouch(from: decoder))
        case "stats":
            self = .stats(try MachineStats(from: decoder))
        case "automations":
            self = .automations(try AutomationList(from: decoder).items)
        case "assistants", "assistant_thread", "assistant_message", "assistant_learned", "assistant_book", "assistant_setup":
            self = .assistant(try AssistantUpdate(from: decoder))
        case "simulators":
            let list = try SimulatorList(from: decoder)
            self = .simulators(list.simulators, control: list.control ?? false)
        default:
            self = .unknown
        }
    }
}

/// What came of a message, as the Mac read it in the agent's own conversation: it took it; it has
/// it queued, or will take it when its turn allows, while it works; nothing took it; one of its
/// subagents got it, which the pane on the Mac shows; it wasn't typed, as the agent shows a question
/// its keys would answer; or it was typed where nothing can say more (a shell).
nonisolated enum DeliveryState: String, Equatable, Sendable {
    case delivered, queued, waiting, lost, elsewhere, asking, typed
}

/// An agent Akyba knows.
nonisolated enum Agent: String, Codable, Equatable, Sendable, CaseIterable {
    case claude
    case codex
    case antigravity

    var displayName: String {
        switch self {
        case .claude: "Claude Code"
        case .codex: "Codex"
        case .antigravity: "Antigravity"
        }
    }

    /// Its name in a few words, as the Mac's review says it: "Waits until Claude finishes".
    var shortName: String {
        switch self {
        case .claude: "Claude"
        case .codex: "Codex"
        case .antigravity: "Antigravity"
        }
    }

    /// Its own mark, in the icon set.
    var icon: String { rawValue }
}

/// A repo open on the Mac.
nonisolated struct Repo: Equatable, Sendable, Identifiable {
    let id: String
    let name: String
    /// The tracker its tickets come from ("ClickUp"), when one is connected.
    var tracker: String?
    /// Its groups of panes, in the Mac's order. Ungrouped isn't one: it's every pane without a group.
    var groups: [PaneGroup] = []
    /// Whether the Mac can list its pull requests (gh is signed in).
    var pullRequests = false
}

nonisolated extension Repo: Decodable {
    private enum CodingKeys: String, CodingKey {
        case id, name, tracker, groups
        case pullRequests = "pull_requests"
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        name = try container.decode(String.self, forKey: .name)
        tracker = try container.decodeIfPresent(String.self, forKey: .tracker)
        groups = (try? container.decodeIfPresent([PaneGroup].self, forKey: .groups)) ?? []
        pullRequests = (try? container.decodeIfPresent(Bool.self, forKey: .pullRequests)) ?? false
    }
}

/// A group of panes the user made on the Mac or here.
nonisolated struct PaneGroup: Decodable, Equatable, Hashable, Sendable, Identifiable {
    let id: String
    let name: String
}

/// A repo's open pull requests, as the Mac's Pull requests section lists them.
nonisolated struct PullRequestList: Decodable, Equatable, Sendable {
    let repo: String
    let items: [Item]
    /// gh's own words when they couldn't be read.
    var error: String?

    struct Item: Decodable, Equatable, Sendable, Identifiable {
        enum Checks: String, Decodable, Sendable { case passing, failing, pending, none }

        let number: Int
        let title: String
        let author: String
        let branch: String
        var draft = false
        var checks: Checks = .none
        /// When it last changed.
        var updated: Date?
        /// The pane already on it.
        var pane: String?
        /// Its description, which the search looks in; empty from a Mac that doesn't send it.
        var body = ""
        var id: Int { number }

        private enum CodingKeys: String, CodingKey { case number, title, author, branch, draft, checks, updated, pane, body }

        init(number: Int, title: String, author: String, branch: String, draft: Bool = false, checks: Checks = .none, updated: Date? = nil, pane: String? = nil, body: String = "") {
            self.number = number
            self.title = title
            self.author = author
            self.branch = branch
            self.draft = draft
            self.checks = checks
            self.updated = updated
            self.pane = pane
            self.body = body
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            number = try container.decode(Int.self, forKey: .number)
            title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
            author = try container.decodeIfPresent(String.self, forKey: .author) ?? ""
            branch = try container.decodeIfPresent(String.self, forKey: .branch) ?? ""
            draft = (try? container.decodeIfPresent(Bool.self, forKey: .draft)) ?? false
            checks = (try? container.decodeIfPresent(Checks.self, forKey: .checks)) ?? .none
            // Seconds since 1970, or an ISO date as gh writes them.
            if let seconds = try? container.decodeIfPresent(Double.self, forKey: .updated) {
                updated = Date(timeIntervalSince1970: seconds)
            } else if let text = try? container.decodeIfPresent(String.self, forKey: .updated) {
                updated = ISO8601DateFormatter().date(from: text)
            }
            pane = try container.decodeIfPresent(String.self, forKey: .pane)
            body = (try? container.decodeIfPresent(String.self, forKey: .body)) ?? ""
        }
    }

    init(repo: String, items: [Item], error: String? = nil) {
        self.repo = repo
        self.items = items
        self.error = error
    }

    private enum CodingKeys: String, CodingKey { case repo, items, error }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        repo = try container.decode(String.self, forKey: .repo)
        items = try container.decodeIfPresent([Item].self, forKey: .items) ?? []
        error = try container.decodeIfPresent(String.self, forKey: .error)
    }
}

nonisolated extension PullRequestList.Item {
    /// Whether a search finds it, ignoring case: every word must be in its title or description,
    /// or, written as a number (`123` or `#123`), be how its number starts, so the list narrows
    /// as the number is typed. Nothing typed finds them all. The same as the Mac's search
    /// (`akyba_core::git::open_pull_requests::matches`).
    func matches(_ query: String) -> Bool {
        let title = title.lowercased(), body = body.lowercased(), number = String(number)
        return query.lowercased().split(whereSeparator: \.isWhitespace).allSatisfy { word in
            let digits = word.hasPrefix("#") ? word.dropFirst() : word[...]
            let isNumber = !digits.isEmpty && digits.allSatisfy(\.isASCII) && digits.allSatisfy(\.isNumber)
            return (isNumber && number.hasPrefix(digits)) || title.contains(word) || body.contains(word)
        }
    }
}

/// A repo's tickets, as the Mac's Tickets panel lists them.
nonisolated struct TicketList: Decodable, Equatable, Sendable {
    let repo: String
    let tracker: String?
    let tickets: [Item]
    /// The tracker's own words when it couldn't be read.
    let error: String?
    /// The Mac is reading the trackers again; a newer list follows.
    var loading = false

    struct Item: Decodable, Equatable, Sendable, Identifiable {
        let key: String
        let title: String
        let status: String
        let statusColor: String?
        /// Where it stands, for trackers without status colours: "to_do", "doing", "done".
        var stage: String?
        let url: URL?
        /// The pane already working on it.
        let pane: String?
        var id: String { key }

        private enum CodingKeys: String, CodingKey {
            case key, title, status, url, pane, stage
            case statusColor = "status_color"
        }

        init(key: String, title: String, status: String, statusColor: String?, url: URL?, pane: String?) {
            self.key = key
            self.title = title
            self.status = status
            self.statusColor = statusColor
            self.url = url
            self.pane = pane
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            key = try container.decode(String.self, forKey: .key)
            title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
            status = try container.decodeIfPresent(String.self, forKey: .status) ?? ""
            statusColor = try container.decodeIfPresent(String.self, forKey: .statusColor)
            stage = try container.decodeIfPresent(String.self, forKey: .stage)
            url = try? container.decodeIfPresent(URL.self, forKey: .url)
            pane = try container.decodeIfPresent(String.self, forKey: .pane)
        }
    }

    init(repo: String, tracker: String?, tickets: [Item], error: String? = nil) {
        self.repo = repo
        self.tracker = tracker
        self.tickets = tickets
        self.error = error
    }

    private enum CodingKeys: String, CodingKey { case repo, tracker, tickets, error, loading }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        repo = try container.decode(String.self, forKey: .repo)
        tracker = try container.decodeIfPresent(String.self, forKey: .tracker)
        tickets = (try? container.decodeIfPresent([Item].self, forKey: .tickets)) ?? []
        error = try container.decodeIfPresent(String.self, forKey: .error)
        loading = try container.decodeIfPresent(Bool.self, forKey: .loading) ?? false
    }
}

/// One pane on the Mac.
nonisolated struct Pane: Decodable, Equatable, Sendable, Identifiable {
    let id: String
    let repo: String
    let name: String
    let state: AgentState
    let agent: Agent?
    let waiting: Waiting?
    let details: Details
    /// Local servers the pane's programs run, reachable from the phone through the tailnet.
    var servers: [Server] = []
    /// The model its agent runs ("Opus 5.5") and how full its context is, in percent.
    var model: String?
    var context: Double?
    /// The group it's in, by id; nil is Ungrouped.
    var group: String?
    /// The account its agent runs on, when that agent has several on the Mac.
    var account: PaneAccount?

    struct Server: Decodable, Equatable, Hashable, Sendable {
        let port: Int
        let url: URL
    }

    private enum CodingKeys: String, CodingKey { case id, repo, name, state, agent, waiting, details, servers, model, context, group, account }

    init(id: String, repo: String, name: String, state: AgentState, agent: Agent?, waiting: Waiting?, details: Details, servers: [Server] = []) {
        self.id = id
        self.repo = repo
        self.name = name
        self.state = state
        self.agent = agent
        self.waiting = waiting
        self.details = details
        self.servers = servers
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        repo = try container.decode(String.self, forKey: .repo)
        name = try container.decode(String.self, forKey: .name)
        state = try container.decode(AgentState.self, forKey: .state)
        agent = try? container.decodeIfPresent(Agent.self, forKey: .agent)
        waiting = try container.decodeIfPresent(Waiting.self, forKey: .waiting)
        details = try container.decode(Details.self, forKey: .details)
        servers = (try? container.decodeIfPresent([Server].self, forKey: .servers)) ?? []
        model = try? container.decodeIfPresent(String.self, forKey: .model)
        context = try? container.decodeIfPresent(Double.self, forKey: .context)
        group = try? container.decodeIfPresent(String.self, forKey: .group)
        account = try? container.decodeIfPresent(PaneAccount.self, forKey: .account)
    }

    /// Where a link to this Mac's localhost opens from the phone: the pane's server on that port.
    func reachable(_ url: URL) -> URL? {
        guard let host = url.host?.lowercased(), ["localhost", "127.0.0.1", "0.0.0.0", "[::1]", "::1"].contains(host),
              let port = url.port, let server = servers.first(where: { $0.port == port }),
              var parts = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return nil }
        let base = URLComponents(url: server.url, resolvingAgainstBaseURL: false)
        parts.scheme = base?.scheme ?? "http"
        parts.host = base?.host
        parts.port = base?.port
        return parts.url
    }
}

/// What a pane's agent is doing.
nonisolated enum AgentState: String, Decodable, Equatable, Sendable {
    case shell
    case idle
    case working
    case needsYou = "needs_you"
    case yourTurn = "your_turn"
    case error

    init(from decoder: Decoder) throws {
        let value = try decoder.singleValueContainer().decode(String.self)
        self = AgentState(rawValue: value) ?? .idle
    }
}

/// What an agent waits for.
nonisolated struct Waiting: Decodable, Equatable, Sendable {
    let kind: Kind
    let text: String
    /// The answers the agent shows, in its words and order; picked by their key.
    var choices: [Choice] = []

    struct Choice: Decodable, Equatable, Sendable, Hashable {
        let key: String
        let label: String
    }

    private enum CodingKeys: String, CodingKey {
        case kind, text, choices
    }

    init(kind: Kind, text: String, choices: [Choice] = []) {
        self.kind = kind
        self.text = text
        self.choices = choices
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        kind = try container.decode(Kind.self, forKey: .kind)
        text = try container.decode(String.self, forKey: .text)
        choices = try container.decodeIfPresent([Choice].self, forKey: .choices) ?? []
    }

    enum Kind: String, Decodable, Equatable, Sendable {
        case permission
        case question
        case done
        case failed
    }
}

/// What the Mac shows beside a pane.
nonisolated struct Details: Decodable, Equatable, Sendable {
    var ticket: Ticket?
    var pullRequest: PullRequest?
    var checks: [CheckRun] = []
    var reviewComments: Int = 0
    /// Its account ran out: which, why, and the same agent's other accounts it can carry on with.
    var limit: PaneLimit?
    /// The same before it has: its account is past 90% of a limit.
    var nearLimit: PaneLimit?

    private enum Keys: String, CodingKey {
        case ticket
        case pullRequest = "pull_request"
        case checks
        case reviewComments = "review_comments"
        case limit
        case nearLimit = "near_limit"
    }

    init(ticket: Ticket? = nil, pullRequest: PullRequest? = nil, checks: [CheckRun] = [], reviewComments: Int = 0) {
        self.ticket = ticket
        self.pullRequest = pullRequest
        self.checks = checks
        self.reviewComments = reviewComments
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: Keys.self)
        ticket = try container.decodeIfPresent(Ticket.self, forKey: .ticket)
        pullRequest = try container.decodeIfPresent(PullRequest.self, forKey: .pullRequest)
        checks = try container.decodeIfPresent([CheckRun].self, forKey: .checks) ?? []
        reviewComments = try container.decodeIfPresent(Int.self, forKey: .reviewComments) ?? 0
        limit = try? container.decodeIfPresent(PaneLimit.self, forKey: .limit)
        nearLimit = try? container.decodeIfPresent(PaneLimit.self, forKey: .nearLimit)
    }
}

nonisolated struct Ticket: Decodable, Equatable, Sendable {
    let key: String
    let title: String
    let status: String
    let statusColor: String?
    let url: URL

    private enum CodingKeys: String, CodingKey {
        case key, title, status, url
        case statusColor = "status_color"
    }
}

nonisolated struct PullRequest: Decodable, Equatable, Sendable {
    let number: Int
    let title: String
    let url: URL
    let state: String
    let checks: CheckState?
    let failed: [String]
    let preview: Preview?

    private enum CodingKeys: String, CodingKey {
        case number, title, url, state, checks, failed, preview
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        number = try container.decode(Int.self, forKey: .number)
        title = try container.decode(String.self, forKey: .title)
        url = try container.decode(URL.self, forKey: .url)
        state = try container.decode(String.self, forKey: .state)
        checks = try container.decodeIfPresent(CheckState.self, forKey: .checks)
        failed = try container.decodeIfPresent([String].self, forKey: .failed) ?? []
        preview = try container.decodeIfPresent(Preview.self, forKey: .preview)
    }
}

nonisolated struct Preview: Decodable, Equatable, Sendable {
    let name: String
    let url: URL?
}

nonisolated struct CheckRun: Decodable, Equatable, Sendable {
    let name: String
    let state: CheckState
}

nonisolated enum CheckState: String, Decodable, Equatable, Sendable {
    case passed
    case running
    case failed

    /// What a pane's checks say together, as the Mac's chip does: a failed one wins over one still
    /// running, which wins over passed; nil without checks.
    static func together(_ checks: [CheckRun]) -> CheckState? {
        let states = Set(checks.map(\.state))
        if states.contains(.failed) { return .failed }
        if states.contains(.running) { return .running }
        return states.isEmpty ? nil : .passed
    }
}

/// Uncommitted changes, or everything since the branch left its base: the Changes tab's two views;
/// and the review's turn scopes, what the agent's last turn changed and what changed since the
/// review was last looked at.
nonisolated enum ChangeScope: String, Codable, Equatable, Sendable, CaseIterable {
    case branch
    case lastTurn = "last_turn"
    case sinceLastLooked = "since_last_looked"
    case uncommitted
}

/// A pane's changed files.
nonisolated struct Changes: Decodable, Equatable, Sendable {
    let pane: String
    let scope: ChangeScope
    let branch: String?
    let files: [ChangedFile]
    /// More files changed than were sent.
    let truncated: Bool
    /// A merge, rebase, cherry-pick or revert that stopped on conflicts, when one did.
    var conflicts: Conflicts?

    private enum CodingKeys: String, CodingKey {
        case pane, scope, branch, files, truncated, conflicts
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        scope = try container.decodeIfPresent(ChangeScope.self, forKey: .scope) ?? .uncommitted
        branch = try container.decodeIfPresent(String.self, forKey: .branch)
        files = try container.decode([ChangedFile].self, forKey: .files)
        truncated = try container.decodeIfPresent(Bool.self, forKey: .truncated) ?? false
        conflicts = try? container.decodeIfPresent(Conflicts.self, forKey: .conflicts)
    }
}

/// Git stopped on conflicts: what stopped (in the Mac's words) and in which files.
nonisolated struct Conflicts: Decodable, Equatable, Sendable {
    var operation: String?
    var said: String?
    var files: [String] = []

    private enum CodingKeys: String, CodingKey { case operation, said, files }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        operation = try container.decodeIfPresent(String.self, forKey: .operation)
        said = try container.decodeIfPresent(String.self, forKey: .said)
        files = try container.decodeIfPresent([String].self, forKey: .files) ?? []
    }
}

/// A pane's account hit its limit, or is near it: "Work" ran out of its "5-hour limit", and who can
/// carry on: the same agent's other accounts, then other agents. Nobody can when it's empty.
nonisolated struct PaneLimit: Decodable, Equatable, Sendable {
    struct Account: Decodable, Equatable, Sendable, Identifiable {
        let id: String
        let name: String
        /// It starts a new conversation that reads the folder's changes; this one doesn't go on.
        var startsNew = false

        private enum CodingKeys: String, CodingKey { case id, name, startsNew = "new" }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            id = try container.decode(String.self, forKey: .id)
            name = try container.decode(String.self, forKey: .name)
            startsNew = (try? container.decodeIfPresent(Bool.self, forKey: .startsNew)) ?? false
        }
    }

    let from: String
    let limit: String
    /// How much of it is used, in percent, while it's only near.
    var used: Int?
    /// When the limit starts again, as the Mac words it after "It resets".
    var resets: String?
    var to: [Account] = []

    private enum CodingKeys: String, CodingKey { case from, limit, used, resets, to }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        from = try container.decodeIfPresent(String.self, forKey: .from) ?? ""
        limit = try container.decodeIfPresent(String.self, forKey: .limit) ?? ""
        used = try? container.decodeIfPresent(Int.self, forKey: .used)
        resets = try? container.decodeIfPresent(String.self, forKey: .resets)
        to = (try? container.decodeIfPresent([Account].self, forKey: .to)) ?? []
    }
}

/// Where an agent touched a simulator, in its points: a tap at x, y, or a swipe on to x2, y2.
nonisolated struct SimTouch: Decodable, Equatable, Sendable {
    enum Kind: String, Decodable, Sendable { case tap, swipe }
    let udid: String
    let kind: Kind
    let x: Double
    let y: Double
    var x2: Double?
    var y2: Double?
}

nonisolated struct ChangedFile: Decodable, Equatable, Sendable, Identifiable {
    enum State: String, Decodable, Sendable {
        case added, modified, deleted, renamed, untracked
    }

    let path: String
    let state: State
    let added: Int
    let removed: Int
    /// Where a renamed file was.
    let from: String?
    let binary: Bool

    var id: String { path }

    private enum CodingKeys: String, CodingKey {
        case path, state, added, removed, from, binary
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        path = try container.decode(String.self, forKey: .path)
        state = (try? container.decode(State.self, forKey: .state)) ?? .modified
        added = try container.decodeIfPresent(Int.self, forKey: .added) ?? 0
        removed = try container.decodeIfPresent(Int.self, forKey: .removed) ?? 0
        from = try container.decodeIfPresent(String.self, forKey: .from)
        binary = try container.decodeIfPresent(Bool.self, forKey: .binary) ?? false
    }
}

/// One file's diff, in hunks.
nonisolated struct FileDiff: Decodable, Equatable, Sendable {
    let pane: String
    let path: String
    let scope: ChangeScope
    /// The commit it's in, when it's one commit's diff.
    var commit: String?
    let hunks: [Hunk]
    let binary: Bool
    /// Cut at a hunk: the file changed more than was sent.
    let truncated: Bool

    struct Hunk: Decodable, Equatable, Sendable {
        let header: String
        let lines: [Line]
    }

    struct Line: Decodable, Equatable, Sendable {
        enum Kind: String, Decodable, Sendable {
            case context, added, removed
        }

        let kind: Kind
        let old: Int?
        let new: Int?
        let text: String
    }

    private enum CodingKeys: String, CodingKey {
        case pane, path, scope, commit, hunks, binary, truncated
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        path = try container.decode(String.self, forKey: .path)
        scope = try container.decodeIfPresent(ChangeScope.self, forKey: .scope) ?? .uncommitted
        commit = try container.decodeIfPresent(String.self, forKey: .commit)
        hunks = try container.decodeIfPresent([Hunk].self, forKey: .hunks) ?? []
        binary = try container.decodeIfPresent(Bool.self, forKey: .binary) ?? false
        truncated = try container.decodeIfPresent(Bool.self, forKey: .truncated) ?? false
    }
}

/// A page of a pane's conversation, oldest first.
nonisolated struct Conversation: Codable, Equatable, Sendable {
    let pane: String
    let agent: Agent?
    let turns: [Turn]
    /// What to ask with for the page before this one; nil at the start.
    let earlier: String?
    /// Turns whose text was cut.
    let truncatedTurns: [String]
    /// The subagents the pane's agent started, newest first.
    var agents: [Subagent] = []
    /// Set when this is a subagent's conversation rather than the pane's.
    var agentID: String?
    /// The model and how full the context is, newer than the pane list's.
    var model: String?
    var context: Double?
    /// Which of the pane's sessions the turns are from: a turn's id is only the same within one.
    /// Nil from a Mac too old to say.
    var session: String?

    struct Turn: Codable, Equatable, Sendable, Identifiable {
        enum Who: String, Codable, Sendable {
            case you, agent, tool
        }

        enum Status: String, Codable, Sendable {
            case ok, error, running
        }

        let id: String
        let who: Who
        /// Your words, or the agent's in markdown; for a tool, its one line.
        let text: String
        let at: Date?
        /// Pictures with the turn: ones you sent, or ones a tool showed the agent. Asked for by id.
        var images: [ImageRef] = []
        /// A tool call: which tool ("Read", "Edit", "Bash"…), its line, and what it worked on.
        var tool: String?
        /// What the step did, as a run's summary counts it (`read`, `command`, `mcp`…); an older
        /// Mac sends none.
        var kind: String?
        /// The MCP server a tool comes from.
        var server: String?
        var title: String?
        var path: String?
        var command: String?
        /// Lines an edit added and removed.
        var added: Int?
        var removed: Int?
        var status: Status?
        /// The start of a command's output, or an error.
        var output: String?
        /// An edit's lines, as a diff shows them.
        var diff: [DiffLine] = []
        /// For a call that started a subagent: which one.
        var subagent: String?

        struct DiffLine: Codable, Equatable, Hashable, Sendable {
            enum Kind: String, Codable, Sendable { case context, added, removed }
            let kind: Kind
            let text: String
        }

        private enum CodingKeys: String, CodingKey {
            case id, who, text, at, images, tool, kind, server, title, path, command, added, removed, status, output, diff
            case subagent = "agent"
        }

        struct ImageRef: Codable, Equatable, Hashable, Sendable, Identifiable {
            let id: String
            let name: String
            let mime: String?

            private enum CodingKeys: String, CodingKey { case id, name, mime }

            init(from decoder: Decoder) throws {
                let container = try decoder.container(keyedBy: CodingKeys.self)
                name = try container.decodeIfPresent(String.self, forKey: .name) ?? "Image"
                id = try container.decodeIfPresent(String.self, forKey: .id) ?? name
                mime = try container.decodeIfPresent(String.self, forKey: .mime)
            }

            func encode(to encoder: Encoder) throws {
                var container = encoder.container(keyedBy: CodingKeys.self)
                try container.encode(id, forKey: .id)
                try container.encode(name, forKey: .name)
                try container.encodeIfPresent(mime, forKey: .mime)
            }
        }

        init(id: String, who: Who, text: String, at: Date? = nil) {
            self.id = id
            self.who = who
            self.text = text
            self.at = at
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            id = try container.decode(String.self, forKey: .id)
            who = (try? container.decode(Who.self, forKey: .who)) ?? .agent
            text = try container.decodeIfPresent(String.self, forKey: .text) ?? ""
            at = try container.decodeIfPresent(Double.self, forKey: .at).map(Date.init(timeIntervalSince1970:))
            images = (try? container.decodeIfPresent([ImageRef].self, forKey: .images)) ?? []
            tool = try container.decodeIfPresent(String.self, forKey: .tool)
            title = try container.decodeIfPresent(String.self, forKey: .title)
            path = try container.decodeIfPresent(String.self, forKey: .path)
            command = try container.decodeIfPresent(String.self, forKey: .command)
            added = try container.decodeIfPresent(Int.self, forKey: .added)
            removed = try container.decodeIfPresent(Int.self, forKey: .removed)
            status = try? container.decodeIfPresent(Status.self, forKey: .status)
            output = try container.decodeIfPresent(String.self, forKey: .output)
            diff = (try? container.decodeIfPresent([DiffLine].self, forKey: .diff)) ?? []
            subagent = try? container.decodeIfPresent(String.self, forKey: .subagent)
        }

        /// In the Mac's own words, so a turn kept on this phone reads back as it came.
        func encode(to encoder: Encoder) throws {
            var container = encoder.container(keyedBy: CodingKeys.self)
            try container.encode(id, forKey: .id)
            try container.encode(who, forKey: .who)
            try container.encode(text, forKey: .text)
            try container.encodeIfPresent(at?.timeIntervalSince1970, forKey: .at)
            if !images.isEmpty { try container.encode(images, forKey: .images) }
            try container.encodeIfPresent(tool, forKey: .tool)
            try container.encodeIfPresent(title, forKey: .title)
            try container.encodeIfPresent(path, forKey: .path)
            try container.encodeIfPresent(command, forKey: .command)
            try container.encodeIfPresent(added, forKey: .added)
            try container.encodeIfPresent(removed, forKey: .removed)
            try container.encodeIfPresent(status, forKey: .status)
            try container.encodeIfPresent(output, forKey: .output)
            if !diff.isEmpty { try container.encode(diff, forKey: .diff) }
            try container.encodeIfPresent(subagent, forKey: .subagent)
        }
    }

    private enum CodingKeys: String, CodingKey {
        case pane, agent, turns, earlier, agents, model, context, session
        case truncatedTurns = "truncated_turns"
        case agentID = "agent_id"
    }

    init(pane: String, agent: Agent?, turns: [Turn], earlier: String?, truncatedTurns: [String]) {
        self.pane = pane
        self.agent = agent
        self.turns = turns
        self.earlier = earlier
        self.truncatedTurns = truncatedTurns
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        agent = try? container.decodeIfPresent(Agent.self, forKey: .agent)
        turns = try container.decodeIfPresent([Turn].self, forKey: .turns) ?? []
        earlier = try container.decodeIfPresent(String.self, forKey: .earlier)
        truncatedTurns = try container.decodeIfPresent([String].self, forKey: .truncatedTurns) ?? []
        agents = (try? container.decodeIfPresent([Subagent].self, forKey: .agents)) ?? []
        agentID = try container.decodeIfPresent(String.self, forKey: .agentID)
        model = try? container.decodeIfPresent(String.self, forKey: .model)
        context = try? container.decodeIfPresent(Double.self, forKey: .context)
        session = try? container.decodeIfPresent(String.self, forKey: .session)
    }

    /// In the Mac's own words, so a page kept on this phone reads back as it came.
    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(pane, forKey: .pane)
        try container.encodeIfPresent(agent, forKey: .agent)
        try container.encode(turns, forKey: .turns)
        try container.encodeIfPresent(earlier, forKey: .earlier)
        try container.encode(truncatedTurns, forKey: .truncatedTurns)
        try container.encode(agents, forKey: .agents)
        try container.encodeIfPresent(agentID, forKey: .agentID)
        try container.encodeIfPresent(model, forKey: .model)
        try container.encodeIfPresent(context, forKey: .context)
        try container.encodeIfPresent(session, forKey: .session)
    }
}

private nonisolated struct ChatUpdate: Decodable {
    let pane: String
    var turns: [Conversation.Turn] = []
    var agents: [Subagent]?
    var model: String?
    var context: Double?

    private enum CodingKeys: String, CodingKey { case pane, turns, agents, model, context }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        turns = try container.decodeIfPresent([Conversation.Turn].self, forKey: .turns) ?? []
        agents = try? container.decodeIfPresent([Subagent].self, forKey: .agents)
        model = try? container.decodeIfPresent(String.self, forKey: .model)
        context = try? container.decodeIfPresent(Double.self, forKey: .context)
    }
}

/// A subagent the pane's agent started: what kind, what for, and how far it is.
nonisolated struct Subagent: Codable, Equatable, Sendable, Identifiable {
    let id: String
    /// Its kind, as the agent named it: "general-purpose", "Explore"…
    let type: String
    let description: String
    let status: Conversation.Turn.Status
    /// Tool calls so far.
    var steps: Int = 0
    /// What it did last, on one line.
    var last: String?
    var at: Date?

    private enum CodingKeys: String, CodingKey { case id, type, description, status, steps, last, at }

    init(id: String, type: String, description: String, status: Conversation.Turn.Status, steps: Int = 0, last: String? = nil) {
        self.id = id
        self.type = type
        self.description = description
        self.status = status
        self.steps = steps
        self.last = last
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        type = try container.decodeIfPresent(String.self, forKey: .type) ?? ""
        description = try container.decodeIfPresent(String.self, forKey: .description) ?? ""
        status = (try? container.decodeIfPresent(Conversation.Turn.Status.self, forKey: .status)) ?? .running
        steps = try container.decodeIfPresent(Int.self, forKey: .steps) ?? 0
        last = try container.decodeIfPresent(String.self, forKey: .last)
        at = try container.decodeIfPresent(Double.self, forKey: .at).map(Date.init(timeIntervalSince1970:))
    }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(id, forKey: .id)
        try container.encode(type, forKey: .type)
        try container.encode(description, forKey: .description)
        try container.encode(status, forKey: .status)
        try container.encode(steps, forKey: .steps)
        try container.encodeIfPresent(last, forKey: .last)
        try container.encodeIfPresent(at?.timeIntervalSince1970, forKey: .at)
    }
}

/// One file's bytes, or why not.
nonisolated struct PaneFile: Decodable, Equatable, Sendable {
    let pane: String
    let path: String
    let mime: String?
    let data: Data?
    let error: String?
    /// For a part of a big file: where it starts, and the whole file's size.
    var offset: Int?
    var size: Int?

    private enum CodingKeys: String, CodingKey { case pane, path, mime, data, error, offset, size }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        path = try container.decode(String.self, forKey: .path)
        mime = try container.decodeIfPresent(String.self, forKey: .mime)
        data = try container.decodeIfPresent(String.self, forKey: .data).flatMap { Data(base64Encoded: $0) }
        error = try container.decodeIfPresent(String.self, forKey: .error)
        offset = try container.decodeIfPresent(Int.self, forKey: .offset)
        size = try container.decodeIfPresent(Int.self, forKey: .size)
    }
}

/// The slash commands a pane's agent knows: its own, the project's and yours.
nonisolated struct SlashCommands: Decodable, Equatable, Sendable {
    struct Command: Decodable, Equatable, Sendable, Identifiable {
        let name: String
        let description: String
        let source: String?
        var id: String { name }

        private enum CodingKeys: String, CodingKey { case name, description, source }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            let name = try container.decode(String.self, forKey: .name)
            self.name = name.hasPrefix("/") ? name : "/" + name
            description = try container.decodeIfPresent(String.self, forKey: .description) ?? ""
            source = try container.decodeIfPresent(String.self, forKey: .source)
        }
    }

    let pane: String
    let commands: [Command]
}

nonisolated extension Conversation {
    /// New turns added at the end, changed ones replaced where they are.
    func upserting(_ changed: [Turn]) -> Conversation {
        var turns = self.turns
        for turn in changed {
            if let index = turns.firstIndex(where: { $0.id == turn.id }) { turns[index] = turn } else { turns.append(turn) }
        }
        var joined = Conversation(pane: pane, agent: agent, turns: turns, earlier: earlier, truncatedTurns: truncatedTurns)
        joined.agents = agents
        joined.agentID = agentID
        joined.model = model
        joined.context = context
        joined.session = session
        return joined
    }
}

/// A simulator running on the Mac, and its screen's size in points.
nonisolated struct Simulator: Decodable, Equatable, Hashable, Identifiable, Sendable {
    let udid: String
    let name: String
    let runtime: String?
    let width: Double
    let height: Double
    /// The pane whose agent may use it, when one may.
    var pane: String?
    var id: String { udid }

    private enum CodingKeys: String, CodingKey { case udid, name, runtime, width, height, pane }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        udid = try container.decode(String.self, forKey: .udid)
        name = try container.decode(String.self, forKey: .name)
        runtime = try container.decodeIfPresent(String.self, forKey: .runtime)
        width = try container.decodeIfPresent(Double.self, forKey: .width) ?? 402
        height = try container.decodeIfPresent(Double.self, forKey: .height) ?? 874
        pane = try container.decodeIfPresent(String.self, forKey: .pane)
    }
}

private nonisolated struct SimulatorList: Decodable {
    let simulators: [Simulator]
    let control: Bool?
}

/// What the phone does to a simulator, in its points: a tap, a swipe, a hardware button, text.
nonisolated struct SimInput: Encodable, Equatable, Sendable {
    enum Action: String, Encodable, Sendable { case tap, swipe, button, type }

    let udid: String
    let action: Action
    var x: Double?
    var y: Double?
    var x2: Double?
    var y2: Double?
    var duration: Double?
    var button: String?
    var text: String?

    private enum CodingKeys: String, CodingKey { case type, udid, action, x, y, x2, y2, duration, button, text }

    func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode("sim_input", forKey: .type)
        try container.encode(udid, forKey: .udid)
        try container.encode(action, forKey: .action)
        try container.encodeIfPresent(x, forKey: .x)
        try container.encodeIfPresent(y, forKey: .y)
        try container.encodeIfPresent(x2, forKey: .x2)
        try container.encodeIfPresent(y2, forKey: .y2)
        try container.encodeIfPresent(duration, forKey: .duration)
        try container.encodeIfPresent(button, forKey: .button)
        try container.encodeIfPresent(text, forKey: .text)
    }
}

/// A turn's picture, or why not.
nonisolated struct PaneImage: Decodable, Equatable, Sendable {
    let pane: String
    let id: String
    let mime: String?
    let data: Data?
    let error: String?

    private enum CodingKeys: String, CodingKey { case pane, id, mime, data, error }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        pane = try container.decode(String.self, forKey: .pane)
        id = try container.decode(String.self, forKey: .id)
        mime = try container.decodeIfPresent(String.self, forKey: .mime)
        data = try container.decodeIfPresent(String.self, forKey: .data).flatMap { Data(base64Encoded: $0) }
        error = try container.decodeIfPresent(String.self, forKey: .error)
    }
}

private nonisolated struct UploadAnswer: Decodable {
    let upload: String
    let path: String?
    let attached: Int?
    let message: String?
}

/// An agent the Mac starts on a schedule, with the same prompt each time.
nonisolated struct Automation: Decodable, Equatable, Sendable, Identifiable {
    let id: String
    let name: String
    /// The repo it runs in, by the id panes use.
    let repo: String
    /// When it runs, in the Mac's words: "Weekdays at 09:00".
    let schedule: String
    let agent: Agent?
    /// False while paused.
    var on = true
    var freshWorktree = false
    /// When it runs next; nil while paused.
    var next: Date?
    var last: Run?

    struct Run: Decodable, Equatable, Sendable {
        enum State: String, Decodable, Sendable { case ran, missed }
        let due: Date
        let state: State
        var ran: Date?
        /// The pane it ran in, while that's still open.
        var pane: String?

        private enum CodingKeys: String, CodingKey { case due, state, ran, pane }

        init(due: Date, state: State, ran: Date? = nil, pane: String? = nil) {
            self.due = due
            self.state = state
            self.ran = ran
            self.pane = pane
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            due = Date(timeIntervalSince1970: try container.decode(Double.self, forKey: .due))
            state = (try? container.decode(State.self, forKey: .state)) ?? .ran
            ran = try container.decodeIfPresent(Double.self, forKey: .ran).map(Date.init(timeIntervalSince1970:))
            pane = try container.decodeIfPresent(String.self, forKey: .pane)
        }
    }

    private enum CodingKeys: String, CodingKey {
        case id, name, repo, schedule, agent, on, next, last
        case freshWorktree = "fresh_worktree"
    }

    init(id: String, name: String, repo: String, schedule: String, agent: Agent?, on: Bool = true, next: Date? = nil, last: Run? = nil) {
        self.id = id
        self.name = name
        self.repo = repo
        self.schedule = schedule
        self.agent = agent
        self.on = on
        self.next = next
        self.last = last
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        name = try container.decodeIfPresent(String.self, forKey: .name) ?? ""
        repo = try container.decodeIfPresent(String.self, forKey: .repo) ?? ""
        schedule = try container.decodeIfPresent(String.self, forKey: .schedule) ?? ""
        agent = try? container.decodeIfPresent(Agent.self, forKey: .agent)
        on = (try? container.decodeIfPresent(Bool.self, forKey: .on)) ?? true
        freshWorktree = (try? container.decodeIfPresent(Bool.self, forKey: .freshWorktree)) ?? false
        next = try container.decodeIfPresent(Double.self, forKey: .next).map(Date.init(timeIntervalSince1970:))
        last = try? container.decodeIfPresent(Run.self, forKey: .last)
    }
}

private nonisolated struct AutomationList: Decodable {
    var items: [Automation] = []

    private enum CodingKeys: String, CodingKey { case items }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        items = try container.decodeIfPresent([Automation].self, forKey: .items) ?? []
    }
}

/// Which Mac this is: an id of its own (two Macs can share a name), its model and system.
nonisolated struct Machine: Decodable, Equatable, Sendable {
    let id: String
    var model: String?
    var os: String?
}

/// How busy and how warm a Mac is. Any part it couldn't read is nil.
nonisolated struct MachineStats: Decodable, Equatable, Sendable {
    enum Thermal: String, Decodable, Sendable { case nominal, fair, serious, critical }

    struct Amount: Decodable, Equatable, Sendable {
        var used: Double?
        var free: Double?
        var total: Double?
    }

    /// Bytes a second, in and out.
    struct Traffic: Decodable, Equatable, Sendable {
        var incoming: Double?
        var outgoing: Double?

        private enum CodingKeys: String, CodingKey {
            case incoming = "in"
            case outgoing = "out"
        }
    }

    /// In use across all cores, in percent.
    var cpu: Double?
    var cores: Int?
    var memory: Amount?
    var network: Traffic?
    var disk: Amount?
    var thermal: Thermal?
    var uptime: Double?
    /// The card's rows as the Mac worded them; empty from a Mac too old to send them.
    var readings: [Reading] = []

    private enum CodingKeys: String, CodingKey { case cpu, cores, memory, network, disk, thermal, uptime, readings }

    init(cpu: Double? = nil, cores: Int? = nil, memory: Amount? = nil, network: Traffic? = nil, disk: Amount? = nil, thermal: Thermal? = nil, uptime: Double? = nil) {
        self.cpu = cpu
        self.cores = cores
        self.memory = memory
        self.network = network
        self.disk = disk
        self.thermal = thermal
        self.uptime = uptime
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        cpu = try? container.decodeIfPresent(Double.self, forKey: .cpu)
        cores = try? container.decodeIfPresent(Int.self, forKey: .cores)
        memory = try? container.decodeIfPresent(Amount.self, forKey: .memory)
        network = try? container.decodeIfPresent(Traffic.self, forKey: .network)
        disk = try? container.decodeIfPresent(Amount.self, forKey: .disk)
        thermal = try? container.decodeIfPresent(Thermal.self, forKey: .thermal)
        uptime = try? container.decodeIfPresent(Double.self, forKey: .uptime)
        // One reading this app can't read leaves out that row, not the rest.
        let rows = (try? container.decodeIfPresent([Lenient<Reading>].self, forKey: .readings)) ?? []
        readings = rows.compactMap(\.value)
    }
}

/// A value that may fail to decode without failing what holds it.
nonisolated struct Lenient<Value: Decodable & Sendable>: Decodable, Sendable {
    let value: Value?

    init(from decoder: Decoder) throws {
        value = try? Value(from: decoder)
    }
}

extension MachineStats {
    /// One row of a Mac's card, in words to show, as the Mac worded it (`stats::Reading`): so a
    /// reading this app has never heard of still shows.
    nonisolated struct Reading: Decodable, Equatable, Sendable, Identifiable {
        /// How much a reading should be noticed: orange at `warn`, red at `alarm`.
        enum Level: String, Decodable, Sendable { case normal, warn, alarm }

        let label: String
        var detail = ""
        let value: String
        /// How full, 0–100, for a reading drawn with a meter.
        var meter: Double?
        var level = Level.normal
        /// An icon before the value saying its state (the battery charging, on power), by name in
        /// Akyba's set; nil for most readings.
        var icon: String?

        var id: String { label }

        private enum CodingKeys: String, CodingKey { case label, detail, value, meter, level, icon }

        init(label: String, detail: String = "", value: String, meter: Double? = nil, level: Level = .normal, icon: String? = nil) {
            self.label = label
            self.detail = detail
            self.value = value
            self.meter = meter
            self.level = level
            self.icon = icon
        }

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            label = try container.decode(String.self, forKey: .label)
            value = try container.decode(String.self, forKey: .value)
            detail = (try? container.decodeIfPresent(String.self, forKey: .detail)) ?? ""
            meter = try? container.decodeIfPresent(Double.self, forKey: .meter)
            // A level a newer Mac knows and this app doesn't shows as normal.
            level = (try? container.decodeIfPresent(Level.self, forKey: .level)) ?? .normal
            icon = try? container.decodeIfPresent(String.self, forKey: .icon)
        }
    }

    /// The rows to show: as the Mac worded them, or worded here, as the Mac would, for a Mac that
    /// sent only the numbers.
    var rows: [Reading] {
        if !readings.isEmpty { return readings }
        var rows: [Reading] = []
        if let cpu {
            let percent = Int(cpu.rounded())
            rows.append(Reading(label: String(localized: "CPU"), detail: cores.map { String(localized: "\($0) cores") } ?? "", value: "\(percent)%", meter: Double(percent)))
        }
        if let used = memory?.used, let total = memory?.total {
            rows.append(Reading(label: String(localized: "Memory"), value: String(localized: "\(Self.bytes(used)) of \(Self.bytes(total))"), meter: Self.share(used, of: total)))
        }
        if let free = disk?.free, let total = disk?.total {
            rows.append(Reading(label: String(localized: "Disk"), detail: String(localized: "\(Self.bytes(free)) free"), value: Self.bytes(total), meter: Self.share(total - free, of: total)))
        }
        if let incoming = network?.incoming, let outgoing = network?.outgoing {
            rows.append(Reading(label: String(localized: "Network"), value: "↓ \(Self.bytes(incoming))/s   ↑ \(Self.bytes(outgoing))/s"))
        }
        if let thermal {
            rows.append(Reading(label: String(localized: "Heat"), value: thermal.words, level: thermal.level))
        }
        return rows
    }

    /// The line under the Mac's name: what it is and how long it's been up ("Mac mini · up 10 days").
    func about(model: String?) -> String {
        [model, uptime.map { String(localized: "up \(Self.uptime($0))") }].compactMap { $0 }.joined(separator: " · ")
    }

    /// Bytes in the decimal units macOS uses, as the Mac says them: "12.4 GB", "210 GB", "1 TB".
    static func bytes(_ count: Double) -> String {
        let units = ["B", "KB", "MB", "GB", "TB"]
        var value = max(count, 0)
        var unit = 0
        while value >= 1000, unit < units.count - 1 {
            value /= 1000
            unit += 1
        }
        // One decimal below a hundred unless it's whole.
        if value < 100, abs(value - value.rounded()) >= 0.05, unit > 0 {
            return String(format: "%.1f %@", value, units[unit])
        }
        return "\(Int(value.rounded())) \(units[unit])"
    }

    /// How long a Mac has been up, in its largest whole unit: "3 hours", "10 days".
    static func uptime(_ seconds: Double) -> String {
        let seconds = Int(max(seconds, 0))
        let (count, unit) = switch seconds {
        case ..<3_600: (seconds / 60, "minute")
        case ..<86_400: (seconds / 3_600, "hour")
        default: (seconds / 86_400, "day")
        }
        return "\(count) \(unit)\(count == 1 ? "" : "s")"
    }

    private static func share(_ part: Double, of whole: Double) -> Double {
        whole > 0 ? (part / whole * 1000).rounded() / 10 : 0
    }
}

extension MachineStats.Thermal {
    /// In words, for the card.
    var words: String {
        switch self {
        case .nominal: String(localized: "Normal")
        case .fair: String(localized: "Warm")
        case .serious: String(localized: "Hot, slowing down")
        case .critical: String(localized: "Too hot, slowing down a lot")
        }
    }

    var level: MachineStats.Reading.Level {
        switch self {
        case .nominal, .fair: .normal
        case .serious: .warn
        case .critical: .alarm
        }
    }
}

/// One of an agent's accounts on the Mac ("Work"), by the id a start names it with.
nonisolated struct PaneAccount: Decodable, Equatable, Hashable, Sendable, Identifiable {
    let id: String
    let name: String
    /// The one an agent starts on unless told otherwise.
    var isDefault = false

    private enum CodingKeys: String, CodingKey { case id, name, isDefault = "default" }

    init(id: String, name: String, isDefault: Bool = false) {
        self.id = id
        self.name = name
        self.isDefault = isDefault
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        name = try container.decode(String.self, forKey: .name)
        isDefault = try container.decodeIfPresent(Bool.self, forKey: .isDefault) ?? false
    }
}
