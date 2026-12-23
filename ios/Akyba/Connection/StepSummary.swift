import Foundation

/// A run of an agent's steps summed up in words, as the Mac sums them up (`agents::steps` in
/// akyba-core): what it read, ran, edited and used, how many failed, and what's still running.
enum StepSummary {
    /// What a step did, as the Mac names it in a turn's `kind`.
    enum Kind: String, Equatable {
        case read, edit, write, command, search, fetch, agent, plan, mcp, other
        case webSearch = "web_search"

        /// Whether steps of this kind are counted by the files they touched rather than one by one.
        var countsFiles: Bool { self == .read || self == .edit || self == .write }
    }

    /// How a run of steps shows until it's opened or closed by hand: one line, or every step.
    enum Shown: String, CaseIterable, Equatable {
        case collapsed, expanded

        var name: String {
            switch self {
            case .collapsed: String(localized: "Collapsed")
            case .expanded: String(localized: "Expanded")
            }
        }
    }

    /// Where the phone keeps the choice.
    static let shownKey = "toolSteps"

    struct Summary: Equatable {
        let words: String
        let failed: Int
    }

    /// A step's kind: as the Mac said, or, from an older Mac that says none, read from the tool's name.
    static func kind(of turn: Conversation.Turn) -> Kind {
        if let kind = turn.kind { return Kind(rawValue: kind) ?? .other }
        let tool = turn.tool ?? ""
        if mcp(tool) != nil { return .mcp }
        switch tool.lowercased() {
        case "read", "view", "notebookread", "read_file", "view_file", "view_file_outline", "view_image": return .read
        case "edit", "multiedit", "apply_patch", "notebookedit", "replace_file_content", "multi_replace_file_content": return .edit
        case "write", "create", "write_file", "write_to_file": return .write
        case "bash", "exec", "shell", "exec_command", "local_shell", "run_command", "write_stdin", "bashoutput", "command_status": return .command
        case "grep", "glob", "search", "ls", "grep_search", "find_by_name", "list_dir", "codebase_search": return .search
        case "websearch", "web_search", "search_web": return .webSearch
        case "webfetch", "read_url_content": return .fetch
        case "task", "agent": return .agent
        case "todowrite", "update_plan": return .plan
        default: return .other
        }
    }

    /// The server of an MCP tool named `mcp__<server>__<tool>`, as people know it.
    static func mcp(_ tool: String) -> String? {
        guard tool.hasPrefix("mcp__") else { return nil }
        let rest = tool.dropFirst(5)
        guard let end = rest.range(of: "__") else { return nil }
        var server = String(rest[..<end.lowerBound])
        if server.hasPrefix("claude_ai_") {
            server = String(server.dropFirst("claude_ai_".count))
        } else if server.hasPrefix("plugin_"), let own = server.dropFirst("plugin_".count).firstIndex(of: "_") {
            server = String(server[server.index(after: own)...])
        }
        return server.replacingOccurrences(of: "_", with: " ")
    }

    /// The steps among `turns` summed up, oldest kind first, then what's still running.
    static func summary(_ turns: [Conversation.Turn]) -> Summary {
        let steps = turns.filter { $0.who == .tool }
        let done = tally(steps.filter { $0.status != .running })
        let running = tally(steps.filter { $0.status == .running })
        var parts = done.map { did($0.kind, count: $0.count, server: $0.server) }
        parts += running.map { doing($0.kind, count: $0.steps, server: $0.server) }
        var words = parts.joined(separator: ", ")
        if !running.isEmpty { words += "…" }
        words = words.prefix(1).uppercased() + words.dropFirst()
        return Summary(words: words, failed: steps.filter { $0.status == .error }.count)
    }

    private struct Counted {
        let kind: Kind
        let server: String
        var files: [String] = []
        var steps = 0

        var count: Int { kind.countsFiles ? files.count : steps }
    }

    private static func tally(_ steps: [Conversation.Turn]) -> [Counted] {
        var counted: [Counted] = []
        for step in steps {
            let kind = kind(of: step)
            let server = step.server ?? mcp(step.tool ?? "") ?? ""
            let at = counted.firstIndex { $0.kind == kind && $0.server == server } ?? {
                counted.append(Counted(kind: kind, server: server))
                return counted.count - 1
            }()
            counted[at].steps += 1
            let file = step.path ?? step.title ?? step.text
            if !counted[at].files.contains(file) { counted[at].files.append(file) }
        }
        return counted
    }

    private static func say(_ words: String.LocalizationValue) -> String {
        String(AttributedString(localized: words).characters)
    }

    private static func did(_ kind: Kind, count: Int, server: String) -> String {
        switch kind {
        case .read: say("read ^[\(count) file](inflect: true)")
        case .edit: say("edited ^[\(count) file](inflect: true)")
        case .write: say("wrote ^[\(count) file](inflect: true)")
        case .command: say("ran ^[\(count) command](inflect: true)")
        case .search: count == 1 ? say("searched once") : say("searched \(count) times")
        case .webSearch: count == 1 ? say("searched the web once") : say("searched the web \(count) times")
        case .fetch: say("fetched ^[\(count) page](inflect: true)")
        case .agent: say("started ^[\(count) agent](inflect: true)")
        case .plan: count == 1 ? say("updated the plan") : say("updated the plan \(count) times")
        case .mcp: count == 1 ? say("used \(server) once") : say("used \(server) \(count) times")
        case .other: say("used ^[\(count) tool](inflect: true)")
        }
    }

    private static func doing(_ kind: Kind, count: Int, server: String) -> String {
        switch kind {
        case .read: count == 1 ? say("reading a file") : say("reading \(count) files")
        case .edit: count == 1 ? say("editing a file") : say("editing \(count) files")
        case .write: count == 1 ? say("writing a file") : say("writing \(count) files")
        case .command: count == 1 ? say("running a command") : say("running \(count) commands")
        case .search: say("searching")
        case .webSearch: say("searching the web")
        case .fetch: count == 1 ? say("fetching a page") : say("fetching \(count) pages")
        case .agent: count == 1 ? say("running an agent") : say("running \(count) agents")
        case .plan: say("updating the plan")
        case .mcp: say("using \(server)")
        case .other: count == 1 ? say("using a tool") : say("using \(count) tools")
        }
    }
}
