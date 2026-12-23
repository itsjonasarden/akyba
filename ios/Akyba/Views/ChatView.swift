import QuickLook
import SwiftUI
import UniformTypeIdentifiers

/// A pane's conversation, drawn here from the agent's own record rather than mirrored from its
/// terminal: your messages, the agent's answers in markdown, and its steps as quiet one-line rows.
/// It follows the conversation while it's open; tapping a file opens it.
struct ChatView: View {
    @Environment(\.theme) private var theme
    let pane: String
    let session: MacSession
    let openFile: (String) -> Void
    /// A local server's page, opened inside the app.
    let openPage: (URL) -> Void
    /// A picture, full screen.
    let openImage: (Data, String) -> Void
    /// A subagent's own conversation.
    let openAgent: (Subagent) -> Void
    /// Whether all the turns here are laid out, or only the newest (`Constants.firstTurns`).
    @State private var whole = false

    private enum Constants {
        /// What fills a phone's screen and a little more: the first frame lays out only these, the
        /// rest come in above them a frame later, out of sight.
        static let firstTurns = 12
    }

    var body: some View {
        let conversation = session.conversations[pane]
        ScrollView {
            // Not lazy: asked to stay at its end before it had laid that out, a lazy one showed nothing. The
            // Mac sends 40 turns at a time, so there's little to lay out.
            VStack(alignment: .leading, spacing: Spacing.edge) {
                if conversation?.earlier != nil {
                    Button(String(localized: "Earlier")) { session.askConversation(pane, earlier: true) }
                        .buttonStyle(.akyba)
                        .frame(maxWidth: .infinity)
                }
                ChatTurns(
                    turns: whole ? conversation?.turns ?? [] : Array((conversation?.turns ?? []).suffix(Constants.firstTurns)),
                    agents: Dictionary((conversation?.agents ?? []).map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first }),
                    pane: pane, session: session, openFile: openFile, openImage: openImage, openAgent: openAgent
                )
                if conversation?.turns.isEmpty ?? true {
                    Text(conversation == nil ? String(localized: "Reading the conversation…") : String(localized: "No messages yet"))
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkFaint.color)
                }
            }
            // As wide as the pane however little it says, so the card around it is too.
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(Spacing.edge)
        }
        .staysAtItsEnd()
        // A file named in the agent's words opens like a step's file; web links open as links.
        .environment(\.openURL, OpenURLAction { url in
            if let path = MarkdownText.filePath(url) {
                openFile(path)
                return .handled
            }
            if let page = session.pane(pane)?.reachable(url) {
                openPage(page)
                return .handled
            }
            return .systemAction
        })
        .onAppear {
            if conversation?.turns.isEmpty == false { Timing.turnsShown(fresh: false) }
            session.follow(pane)
        }
        .onDisappear { session.unfollow(pane) }
        .task {
            // After the first frame, which the newest turns alone fill.
            try? await Task.sleep(for: .milliseconds(30))
            whole = true
        }
    }

    struct Group: Identifiable {
        enum Kind { case you, agent, tools }
        let kind: Kind
        let turns: [Conversation.Turn]
        var id: String { turns[0].id }
    }

    /// All the steps between two of the agent's answers become one group, summed up on one line; each
    /// message stands alone, and an answer with no words parts nothing. As the Mac groups them.
    static func groups(_ turns: [Conversation.Turn]) -> [Group] {
        var groups: [Group] = []
        for turn in turns {
            switch turn.who {
            case .tool:
                if let last = groups.last, last.kind == .tools {
                    groups[groups.count - 1] = Group(kind: .tools, turns: last.turns + [turn])
                } else {
                    groups.append(Group(kind: .tools, turns: [turn]))
                }
            case .you: groups.append(Group(kind: .you, turns: [turn]))
            case .agent:
                if !turn.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    groups.append(Group(kind: .agent, turns: [turn]))
                }
            }
        }
        return groups
    }
}

extension View {
    /// A conversation's scroll view: it opens at its end, and stays there while it's read to the end.
    /// `changing` is a message whose words are being changed in it: it shows from its top on.
    func staysAtItsEnd(changing: Int? = nil) -> some View { modifier(StaysAtItsEnd(changing: changing)) }
}

private struct StaysAtItsEnd: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var position = ScrollPosition(idType: Int.self, edge: .bottom)
    let changing: Int?

    /// How much of the conversation shows, and how much is below it.
    private struct Reading: Equatable {
        let room: CGFloat
        let left: CGFloat
    }

    func body(content: Content) -> some View {
        content
            .defaultScrollAnchor(.bottom)
            .scrollPosition($position)
            // What opens around it (the keyboard, a question, attachments, conflicts) takes room from its
            // foot: read to the end before, it's still at the end after.
            .onScrollGeometryChange(for: Reading.self) { scroll in
                Reading(room: scroll.containerSize.height, left: scroll.contentSize.height + scroll.contentInsets.bottom - scroll.visibleRect.maxY)
            } action: { before, after in
                guard before.room != after.room else { return }
                if let changing { position.scrollTo(id: changing, anchor: .top) } else if before.left < 24 { position.scrollTo(edge: .bottom) }
            }
            .task(id: changing) {
                // Once the keyboard has taken its room.
                guard let changing, (try? await Task.sleep(for: .milliseconds(500))) != nil else { return }
                withAnimation(SoftMotion.animation(reduced: reduceMotion)) { position.scrollTo(id: changing, anchor: .top) }
            }
    }
}

/// A conversation's turns: what you said, the agent's answers, its steps in runs, and the
/// subagents it started.
struct ChatTurns: View {
    let turns: [Conversation.Turn]
    let agents: [String: Subagent]
    let pane: String
    let session: MacSession
    let openFile: (String) -> Void
    let openImage: (Data, String) -> Void
    let openAgent: (Subagent) -> Void

    var body: some View {
        let pictures = Pictures(pane: pane, session: session, open: openImage)
        ForEach(ChatView.groups(turns)) { group in
            switch group.kind {
            case .you: YouTurn(turn: group.turns[0], pictures: pictures)
            case .agent: MarkdownText(text: group.turns[0].text)
            case .tools:
                let key = "\(pane)/\(group.id)"
                ToolSteps(
                    turns: group.turns, agents: agents, openFile: openFile, openAgent: openAgent, pictures: pictures,
                    chosen: session.chosenSteps[key], choose: { session.chosenSteps[key] = $0 }
                )
            }
        }
    }
}

/// What you wrote, on the pressed tone, to the right.
private struct YouTurn: View {
    let turn: Conversation.Turn
    let pictures: Pictures

    var body: some View {
        YouSaid(words: turn.text) {
            if !turn.images.isEmpty { pictures.row(turn.images) }
        }
    }
}

/// Your words in a conversation, an agent's or an assistant's, with what went along under them.
struct YouSaid<Along: View>: View {
    @Environment(\.theme) private var theme
    let words: String
    @ViewBuilder var along: Along

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.chip) {
            Text(words)
                .textStyle(.body)
                .foregroundStyle(theme.palette.ink.color)
                .textSelection(.enabled)
            along
        }
        .padding(.horizontal, Spacing.row)
        .padding(.top, 9)
        .padding(.bottom, 11)
        .background(Fill.pressed, in: Rectangle())
        .frame(maxWidth: .infinity, alignment: .trailing)
        .padding(.leading, Spacing.group * 2)
    }
}

/// The agent's steps between two of its answers: one quiet line that sums them up, which a tap opens
/// to every step, an icon and a line each, in the order it took them, and closes again. While it
/// works the line says what it's doing; it stays as it was opened or closed.
private struct ToolSteps: View {
    @AppStorage(StepSummary.shownKey) private var shown = StepSummary.Shown.collapsed.rawValue
    let turns: [Conversation.Turn]
    let agents: [String: Subagent]
    let openFile: (String) -> Void
    let openAgent: (Subagent) -> Void
    let pictures: Pictures
    /// Opened or closed by hand, kept while the session lives; nil shows it as the setting says.
    let chosen: Bool?
    let choose: (Bool) -> Void

    var body: some View {
        let scripted = turns.contains { $0.id == Scripted.expandedStep }
        let open = scripted || (chosen ?? (shown == StepSummary.Shown.expanded.rawValue))
        VStack(alignment: .leading, spacing: 6) {
            Button { choose(!open) } label: {
                StepsLine(summary: StepSummary.summary(turns), open: open)
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("steps")
            if open {
                ForEach(turns.filter { $0.who == .tool }) { turn in
                    if let id = turn.subagent, let agent = agents[id] {
                        // A subagent stands out from the steps: what it's for, and what it's doing.
                        Button { openAgent(agent) } label: {
                            SubagentSummary(agent: agent)
                                .padding(Spacing.row)
                                .panel()
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("subagent")
                        .padding(.vertical, 4)
                    } else {
                        ToolRow(turn: turn, openFile: openFile)
                    }
                    if !turn.images.isEmpty { pictures.row(turn.images).padding(.leading, 28) }
                }
            }
        }
    }
}

/// A run of steps on one line: a chevron that says whether it's open, what they did, and how many failed.
private struct StepsLine: View {
    @Environment(\.theme) private var theme
    /// The words as Dynamic Type sets them, for where their capitals' middle is.
    @ScaledMetric(relativeTo: .subheadline) private var wordSize: CGFloat = 13
    let summary: StepSummary.Summary
    let open: Bool

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.between) {
            AkybaIcon(name: open ? "chevron-down" : "chevron-right", size: IconSize.inline)
                .foregroundStyle(theme.palette.inkFaint.color)
                // Its middle on the middle of the capitals beside it (Oxanium's are 0.69 high).
                .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + wordSize * 0.69 / 2 }
            // A space's width between the words and what failed, as if one line.
            HStack(alignment: .firstTextBaseline, spacing: Spacing.chip) {
                Text(summary.words)
                    .foregroundStyle(theme.palette.inkMuted.color)
                    .lineLimit(1)
                if summary.failed > 0 {
                    Text("· \(summary.failed) failed")
                        .foregroundStyle(theme.palette.red.color)
                        .fixedSize()
                }
            }
        }
        .textStyle(.secondary)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }
}

private struct ToolRow: View {
    @Environment(\.theme) private var theme
    /// The step's words as Dynamic Type sets them, for where their capitals' middle is.
    @ScaledMetric(relativeTo: .footnote) private var wordSize: CGFloat = 13
    @State private var expanded: Bool
    let turn: Conversation.Turn
    let openFile: (String) -> Void

    init(turn: Conversation.Turn, openFile: @escaping (String) -> Void) {
        self.turn = turn
        self.openFile = openFile
        _expanded = State(initialValue: Scripted.expandedStep == turn.id)
    }

    var body: some View {
        let tint: Color = switch turn.status {
        case .running: theme.palette.blue.color
        case .error: theme.palette.red.color
        default: theme.palette.inkFaint.color
        }
        let middle = wordSize * 0.73 / 2
        VStack(alignment: .leading, spacing: 6) {
            Button(action: tapped) {
                HStack(alignment: .firstTextBaseline, spacing: Spacing.between) {
                    AkybaIcon(name: Self.icon(StepSummary.kind(of: turn)), size: IconSize.inline)
                        .foregroundStyle(tint)
                        // Its middle on the middle of the capitals beside it (JetBrains Mono's are 0.73 high).
                        .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + middle }
                    Text(turn.title ?? turn.text)
                        .font(.custom("JetBrainsMonoRoman-Regular", size: 13, relativeTo: .footnote))
                        .foregroundStyle(turn.status == .error ? theme.palette.red.color : theme.palette.inkMuted.color)
                        .lineLimit(expanded ? nil : 1)
                        // A long path loses its middle, so the file's name still shows.
                        .truncationMode(turn.path == nil ? .tail : .middle)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if let added = turn.added, let removed = turn.removed {
                        HStack(spacing: 4) {
                            Text(verbatim: "+\(added)").foregroundStyle(theme.palette.termGreen.color)
                            Text(verbatim: "−\(removed)").foregroundStyle(theme.palette.termRed.color)
                        }
                        .font(.custom("JetBrainsMonoRoman-Regular", size: 13, relativeTo: .footnote))
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if expanded, !turn.diff.isEmpty {
                DiffLines(lines: turn.diff)
                if let path = turn.path {
                    Button(String(localized: "Open file")) { openFile(path) }
                        .buttonStyle(.akyba)
                }
            }
            if expanded, let output = turn.output, !output.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    Text(output)
                        .font(.custom("JetBrainsMonoRoman-Regular", size: 12, relativeTo: .caption))
                        .foregroundStyle(theme.palette.inkBody.color)
                        .textSelection(.enabled)
                        .padding(Spacing.row)
                }
                .background(Fill.pressed)
            }
        }
        .accessibilityElement(children: .combine)
    }

    /// A file opens; a command or an error shows its output.
    private func tapped() {
        if let path = turn.path, turn.output == nil, turn.diff.isEmpty { openFile(path) } else { expanded.toggle() }
    }

    static func icon(_ kind: StepSummary.Kind) -> String {
        switch kind {
        case .read: "file-text"
        case .edit: "pencil"
        case .write: "file-plus"
        case .command: "square-terminal"
        case .search: "search"
        case .webSearch, .fetch: "globe"
        case .agent: "bot"
        case .plan: "list-checks"
        case .mcp: "plug"
        case .other: "wrench"
        }
    }
}

/// Markdown as the agent writes it: headings, lists, quotes, code blocks, and inline code, bold,
/// italics and links within lines.
struct MarkdownText: View {
    @Environment(\.theme) private var theme
    @Environment(\.legibilityWeight) private var legibility
    let text: String
    /// Whether a path in code is a file to open: in a pane, whose Mac has it.
    var opensFiles = true

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.edge) {
            ForEach(Array(Self.runs(Self.blocks(text)).enumerated()), id: \.offset) { _, run in
                // A list's items sit a little closer to each other than paragraphs do.
                let widest = Self.widestMarker(run)
                VStack(alignment: .leading, spacing: Constants.betweenItems) {
                    ForEach(Array(run.enumerated()), id: \.offset) { _, block in view(block, widest: widest) }
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .textSelection(.enabled)
    }

    private enum Constants {
        /// Between a list's items: half as much again as a wrapped line leaves to the next (9), so an
        /// item's own lines are closer together than two items are.
        static let betweenItems: CGFloat = 14
    }

    enum Block: Equatable {
        case heading(String)
        case paragraph(String)
        case bullet(String, marker: String, depth: Int)
        case quote(String)
        case code(String)
        case rule
    }

    /// The room a list's markers get, so its words share an edge whatever its numbers: the longest
    /// one, in the widest digit.
    static func widestMarker(_ run: [Block]) -> String {
        let markers = run.compactMap { if case .bullet(_, let marker, _) = $0 { marker } else { nil } }
        let longest = markers.max { $0.count < $1.count } ?? ""
        return String(longest.map { $0.isNumber ? "0" : $0 })
    }

    @ViewBuilder private func view(_ block: Block, widest: String) -> some View {
        switch block {
        case .heading(let words):
            inline(words, in: .name).textStyle(.name).foregroundStyle(theme.palette.ink.color).padding(.top, Spacing.chip)
        case .paragraph(let words):
            inline(words).textStyle(.body).foregroundStyle(theme.palette.inkBody.color)
        case .bullet(let words, let marker, let depth):
            HStack(alignment: .firstTextBaseline, spacing: Spacing.between) {
                Text(widest).hidden()
                    .overlay(alignment: .leading) { Text(marker).foregroundStyle(theme.palette.inkFaint.color).fixedSize() }
                inline(words).foregroundStyle(theme.palette.inkBody.color)
            }
            .textStyle(.body)
            .padding(.leading, CGFloat(depth) * Spacing.edge)
        case .quote(let words):
            inline(words).textStyle(.body).foregroundStyle(theme.palette.inkMuted.color)
                .padding(.leading, Spacing.row)
                .overlay(alignment: .leading) { Rectangle().fill(Color.tone(Tone.strong)).frame(width: 2) }
        case .code(let code):
            ScrollView(.horizontal, showsIndicators: false) {
                Text(code)
                    .font(.custom("JetBrainsMonoRoman-Regular", size: 13, relativeTo: .footnote))
                    .foregroundStyle(theme.palette.inkBody.color)
                    .padding(Spacing.row)
            }
            .background(Fill.pressed)
        case .rule:
            Hairline()
        }
    }

    private func inline(_ words: String, in style: TextStyle = .body) -> Text {
        let options = AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        guard var attributed = try? AttributedString(markdown: words, options: options) else { return Text(words) }
        for run in attributed.runs where run.inlinePresentationIntent?.contains(.code) == true {
            attributed[run.range].font = .custom("JetBrainsMonoRoman-Regular", size: 14, relativeTo: .callout)
            attributed[run.range].foregroundColor = theme.palette.ink.color
            // A path in code (`src/app.ts`) is a file to open.
            let words = String(attributed[run.range].characters)
            if opensFiles, run.link == nil, Self.looksLikePath(words) {
                attributed[run.range].link = Self.fileURL(words)
                attributed[run.range].underlineStyle = .single
            }
        }
        // With Bold Text the words around are as heavy as iOS makes bold ones: these go a step further.
        if legibility == .bold {
            for run in attributed.runs where run.inlinePresentationIntent?.contains(.stronglyEmphasized) == true && run.inlinePresentationIntent?.contains(.code) != true {
                attributed[run.range].inlinePresentationIntent = nil
                attributed[run.range].font = .custom(theme.strongFontName, size: style.size, relativeTo: style.relativeTo)
            }
        }
        for run in attributed.runs where run.link != nil {
            attributed[run.range].foregroundColor = theme.palette.blue.color
        }
        return Text(attributed)
    }

    /// "src/app.ts", "./README.md", "/Users/…/notes.md": a slash or a file's ending, no spaces.
    static func looksLikePath(_ words: String) -> Bool {
        guard !words.contains(" "), !words.contains("://"), words.count < 300 else { return false }
        let name = (words as NSString).lastPathComponent
        let ending = (name as NSString).pathExtension
        return (words.contains("/") && !ending.isEmpty) || (!ending.isEmpty && ending.count <= 5 && ending.allSatisfy(\.isLetter) && name.count > ending.count + 1)
    }

    static func fileURL(_ path: String) -> URL? {
        var parts = URLComponents()
        parts.scheme = "akyba-file"
        parts.path = path.hasPrefix("/") ? path : "/" + path
        parts.queryItems = [URLQueryItem(name: "relative", value: path.hasPrefix("/") ? "0" : "1")]
        return parts.url
    }

    /// The file a link points at: one marked as a file above, or a markdown link to a path, as
    /// Codex writes them ([sources](/Users/…/Player.swift)).
    static func filePath(_ url: URL) -> String? {
        if url.scheme == "akyba-file" {
            let relative = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "relative" }?.value == "1"
            return relative ? String(url.path.dropFirst()) : url.path
        }
        if url.scheme == nil || url.scheme == "file" {
            let path = url.scheme == "file" ? url.path : url.absoluteString.removingPercentEncoding ?? url.absoluteString
            return path.isEmpty ? nil : path
        }
        return nil
    }

    /// Blocks in runs: a list's items together, everything else alone.
    static func runs(_ blocks: [Block]) -> [[Block]] {
        var runs: [[Block]] = []
        for block in blocks {
            if case .bullet = block, let last = runs.last?.last, case .bullet = last {
                runs[runs.count - 1].append(block)
            } else {
                runs.append([block])
            }
        }
        return runs
    }

    /// The text in blocks, line by line: fences hold code as it is; blank lines end paragraphs.
    static func blocks(_ text: String) -> [Block] {
        var blocks: [Block] = []
        var paragraph: [String] = []
        var code: [String]?
        func flush() {
            if !paragraph.isEmpty { blocks.append(.paragraph(paragraph.joined(separator: "\n"))) }
            paragraph = []
        }
        for raw in text.components(separatedBy: "\n") {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.hasPrefix("```") {
                if let open = code {
                    blocks.append(.code(open.joined(separator: "\n")))
                    code = nil
                } else {
                    flush()
                    code = []
                }
                continue
            }
            if code != nil { code?.append(raw); continue }
            if line.isEmpty { flush(); continue }
            let depth = (raw.prefix { $0 == " " }.count) / 2
            if line.hasPrefix("#") {
                flush()
                blocks.append(.heading(String(line.drop { $0 == "#" }).trimmingCharacters(in: .whitespaces)))
            } else if line == "---" || line == "***" {
                flush()
                blocks.append(.rule)
            } else if line.hasPrefix("- ") || line.hasPrefix("* ") || line.hasPrefix("+ ") {
                flush()
                blocks.append(.bullet(String(line.dropFirst(2)), marker: "•", depth: depth))
            } else if let dot = line.firstIndex(of: "."), line[..<dot].allSatisfy(\.isNumber), !line[..<dot].isEmpty,
                      line[line.index(after: dot)...].hasPrefix(" ") {
                flush()
                blocks.append(.bullet(String(line[line.index(dot, offsetBy: 2)...]), marker: String(line[...dot]), depth: depth))
            } else if line.hasPrefix(">") {
                flush()
                blocks.append(.quote(String(line.dropFirst()).trimmingCharacters(in: .whitespaces)))
            } else {
                paragraph.append(line)
            }
        }
        if let open = code { blocks.append(.code(open.joined(separator: "\n"))) }
        flush()
        return blocks
    }
}

/// A file from the Mac, written where Quick Look can show it: preview, share or save to Files.
enum OpenedFiles {
    static func write(_ file: PaneFile) -> URL? {
        guard let data = file.data else { return nil }
        return write(data, name: (file.path as NSString).lastPathComponent)
    }

    static func write(_ data: Data, name: String) -> URL? {
        let folder = FileManager.default.temporaryDirectory.appending(path: "opened", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let url = folder.appending(path: fileName(name, for: data))
        do {
            try data.write(to: url, options: .atomic)
            return url
        } catch {
            return nil
        }
    }

    /// The name with an extension Quick Look can go by: a picture pasted into Claude Code is named
    /// "Image #1", without one, and Quick Look shows such a file as unknown data. Code it doesn't know
    /// (`.rs`, `.vue`), or takes for something else (`.ts` is also a video), is shown as the text it is.
    static func fileName(_ name: String, for data: Data) -> String {
        let name = name.isEmpty ? "File" : name.replacingOccurrences(of: "/", with: "-")
        if kind(of: data) == nil, isText(data), UTType(filenameExtension: (name as NSString).pathExtension)?.conforms(to: .text) != true {
            return name + ".txt"
        }
        guard (name as NSString).pathExtension.isEmpty, let kind = kind(of: data) else { return name }
        return name + "." + kind
    }

    /// Whether these bytes read as text: valid UTF-8 without a zero byte.
    private static func isText(_ data: Data) -> Bool {
        !data.isEmpty && !data.contains(0) && String(data: data, encoding: .utf8) != nil
    }

    /// What the first bytes say the file is.
    private static func kind(of data: Data) -> String? {
        let head = [UInt8](data.prefix(12))
        func starts(_ bytes: [UInt8], at offset: Int = 0) -> Bool {
            head.count >= offset + bytes.count && Array(head[offset..<offset + bytes.count]) == bytes
        }
        if starts([0x89, 0x50, 0x4E, 0x47]) { return "png" }
        if starts([0xFF, 0xD8, 0xFF]) { return "jpg" }
        if starts([0x47, 0x49, 0x46, 0x38]) { return "gif" }
        if starts([0x52, 0x49, 0x46, 0x46]), starts([0x57, 0x45, 0x42, 0x50], at: 8) { return "webp" }
        if starts([0x25, 0x50, 0x44, 0x46]) { return "pdf" }
        if starts([0x66, 0x74, 0x79, 0x70], at: 4) {
            let brand = String(decoding: head.count >= 12 ? head[8..<12] : [], as: UTF8.self)
            if ["heic", "heix", "mif1"].contains(brand) { return "heic" }
            return brand == "qt  " ? "mov" : "mp4"
        }
        return nil
    }
}

/// An edit's lines: removed on red, added on green, the rest plain, as the Mac's diff draws them:
/// tinted in the terminal's green and red, 12% in dark and 18% in light, where the deep greens and
/// reds read fainter on a pale card (the tokens' `diff-line`).
private struct DiffLines: View {
    @Environment(\.theme) private var theme
    @Environment(\.colorScheme) private var scheme
    let lines: [Conversation.Turn.DiffLine]
    @State private var width: CGFloat = 0

    private var tint: Double { scheme == .dark ? 0.12 : 0.18 }

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 0) {
                // At least as wide as the box, so a short edit's colours reach its right edge too.
                Color.clear.frame(width: width, height: 0)
                ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                    let (mark, tint, fill): (String, Color, Color) = switch line.kind {
                    case .added: ("+", theme.palette.termGreen.color, theme.palette.termGreen.color.opacity(tint))
                    case .removed: ("−", theme.palette.red.color, theme.palette.termRed.color.opacity(tint))
                    case .context: (" ", theme.palette.inkMuted.color, .clear)
                    }
                    HStack(spacing: Spacing.between) {
                        Text(verbatim: mark).foregroundStyle(tint)
                        Text(verbatim: line.text).foregroundStyle(line.kind == .context ? theme.palette.inkMuted.color : theme.palette.ink.color)
                    }
                    .font(.custom("JetBrainsMonoRoman-Regular", size: 12, relativeTo: .caption))
                    .padding(.horizontal, Spacing.between)
                    .padding(.vertical, 1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(fill)
                }
            }
            .padding(.vertical, Spacing.chip)
        }
        // On the card itself, as the Mac's diff, so its tints are the tokens' strengths and not
        // darkened by a fill under them.
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
    }
}

/// A turn's pictures as small tiles; each is asked for when it shows, and opens full screen.
struct Pictures {
    let pane: String
    let session: MacSession
    let open: (Data, String) -> Void

    func row(_ images: [Conversation.Turn.ImageRef]) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Spacing.between) {
                ForEach(images) { image in Tile(image: image, pane: pane, session: session, open: open) }
            }
        }
    }

    private struct Tile: View {
        @Environment(\.theme) private var theme
        let image: Conversation.Turn.ImageRef
        let pane: String
        let session: MacSession
        let open: (Data, String) -> Void

        var body: some View {
            let data = session.images[image.id]
            Button {
                if let data { open(data, image.name) }
            } label: {
                ZStack {
                    Color.tone(Tone.track)
                    if let data, let picture = UIImage(data: data) {
                        Image(uiImage: picture).resizable().scaledToFill()
                    } else {
                        AkybaIcon(name: "image", size: IconSize.control).foregroundStyle(theme.palette.inkFaint.color)
                    }
                }
                .frame(width: 96, height: 96)
                .clipShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text(image.name))
            .onAppear { session.askImage(image.id, in: pane) }
        }
    }
}
