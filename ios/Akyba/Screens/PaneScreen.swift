import UniformTypeIdentifiers
import PhotosUI
import QuickLook
import SwiftUI

/// One pane, live: its terminal at this phone's size, the work beside it (ticket, pull request,
/// preview, comments), what its agent waits for, and a message box. Swipe left or right for the
/// next or previous pane; the name lists them all.
struct PaneScreen: View {
    @Environment(\.theme) private var theme
    @Environment(\.openURL) private var openURL
    @Environment(Menus.self) private var menus
    @State private var model: Model
    @FocusState private var writing: Bool
    /// A file from the Mac, open in Quick Look.
    @State private var preview: URL?
    /// A page from one of the pane's servers, open in the app.
    @State private var page: PageLink?
    let session: MacSession

    init(session: MacSession, paneID: String) {
        self.session = session
        _model = State(initialValue: Model(paneID: paneID))
    }

    var body: some View {
        let pane = session.pane(model.paneID)
        content(pane)
            // Its changes carry any git conflicts, so the strip shows when there are some.
            .task(id: model.paneID) { session.askChanges(model.paneID) }
    }

    @ViewBuilder private func content(_ pane: Pane?) -> some View {
        VStack(spacing: 0) {
            Header(title: pane?.name ?? "", subtitle: pane.map(subtitle), titleMenu: { switcher }) {
                // Only when there's something in it: a ⋯ that opens onto nothing is a button too many.
                if !paneMenu(pane).isEmpty {
                    MenuButton(testName: "pane", accessibilityLabel: String(localized: "This pane")) { paneMenu(pane) } label: {
                        AkybaIcon(name: "ellipsis", size: IconSize.control)
                            .foregroundStyle(theme.palette.ink.color)
                            .frame(width: Size.target, height: Size.target)
                    }
                }
            }
            if let pane {
                DetailsRow(pane: pane, session: session)
                    .padding(.horizontal, Spacing.edge - 6)
                    // The header already leaves room under the name; its chips' own padding is enough.
                    .padding(.top, -Spacing.chip)
                    .padding(.bottom, Spacing.between)
                if let limit = pane.details.limit, let first = limit.to.first {
                    LimitStrip(limit: limit, first: first) { session.continueOn(pane.id, account: $0) }
                        .padding(.horizontal, Spacing.edge)
                        .padding(.bottom, Spacing.between)
                }
                if let conflicts = session.changes[pane.id]?.conflicts, !conflicts.files.isEmpty {
                    ConflictsStrip(conflicts: conflicts, agent: pane.agent) { session.resolveConflicts(pane.id) }
                        .padding(.horizontal, Spacing.edge)
                        .padding(.bottom, Spacing.between)
                }
            }
            Group {
                if pane?.agent != nil && !chatUnavailable {
                    ChatView(pane: model.paneID, session: session,
                             openFile: { path in session.openFile(path, in: model.paneID) },
                             openPage: { page = PageLink(url: $0) },
                             openImage: { data, name in
                                 // A picture opens as a sheet a swipe puts away; one that isn't (a PDF) in Quick Look.
                                 guard let file = OpenedFiles.write(data, name: name) else { return }
                                 if UIImage(data: data) != nil { picture = OpenedPicture(data: data, name: name, file: file) } else { preview = file }
                             },
                             openAgent: { agentsShown = $0 })
                        .panel(ring: ring(pane?.state))
                } else {
                    TerminalSurface(pane: model.paneID, session: session, palette: theme.palette)
                        .padding(Spacing.iconGap)
                        .panel(ring: ring(pane?.state))
                }
            }
            .id(model.paneID)
            // Typing a command lists the matching ones over the bottom of the conversation, right
            // above the box, as the agent's own prompt does; a tap fills it in, to send or add to.
            .overlay(alignment: .bottom) {
                if pane?.agent != nil, let typed = CommandSuggestions.typed(model.draft) {
                    CommandSuggestions(commands: session.commands[model.paneID]?.commands ?? [], typed: typed) { command in
                        model.draft = command.name + " "
                    }
                }
            }
            .padding(.horizontal, Spacing.edge)
            .padding(.bottom, Spacing.between)
            .layoutPriority(-1)
            // Under the terminal, where a thumb reaches, the answers just above the message box.
            // They come first for VoiceOver: they're what the pane wants.
            if let pane, let card = AnswerCard.kind(for: pane) {
                AnswerCard(pane: pane, kind: card, session: session, labelled: pane.agent != nil && !chatUnavailable) { writing = true }
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)
                    .accessibilitySortPriority(2)
            }
            if let receiving = session.receiving {
                ProgressView(value: receiving.progress)
                    .tint(theme.palette.blue.color)
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)
                    .accessibilityLabel(Text("Opening \(receiving.name)"))
            }
            if let sending = session.sending {
                HStack(spacing: Spacing.between) {
                    ProgressView(value: sending.progress).tint(theme.palette.blue.color)
                    Button(String(localized: "Cancel")) { session.cancelUpload() }.buttonStyle(.akyba)
                }
                .padding(.horizontal, Spacing.edge)
                .padding(.bottom, Spacing.between)
                .accessibilityLabel(Text("Sending \(sending.name)"))
            }
            if let banner = model.banner ?? session.notice.map({ Model.Banner(icon: "circle-x", words: $0, tint: .red) }) {
                BannerLine(banner: banner)
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)
            }
            if let pane, pane.agent != nil, !chatUnavailable {
                AgentStatusLine(pane: pane, conversation: session.conversations[pane.id]) { agentsShown = nil; listsAgents = true }
                    .padding(.horizontal, Spacing.edge + 2)
                    .padding(.bottom, Spacing.chip)
            }
            if let attached = session.attached[model.paneID], !attached.isEmpty {
                AttachedRow(attachments: attached)
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)
            }
            Composer(
                text: $model.draft,
                placeholder: pane?.agent == nil ? String(localized: "Run a command…") : String(localized: "Message \(pane?.name ?? "")…"),
                working: pane?.state == .working,
                attachments: !(session.attached[model.paneID] ?? []).isEmpty,
                writing: $writing,
                send: send,
                stop: { if model.mayStop { session.stop(model.paneID) } },
                attach: pane?.agent == nil ? nil : { picking = true }
            )
            .padding(.horizontal, Spacing.edge)
            .padding(.bottom, Spacing.between)
        }
        .akybaScreen()
        .contentShape(Rectangle())
        .gesture(swipe)
        .sensoryFeedback(.selection, trigger: model.paneID)
        // Dragging the conversation down puts the keyboard away, as Messages does.
        .scrollDismissesKeyboard(.interactively)
        .task {
            // For screenshots driven by a script: `-akybaShowMenu pane|switch` opens that menu.
            try? await Task.sleep(for: .seconds(2))
            menus.openOnAppear = UserDefaults.standard.string(forKey: "akybaShowMenu")
            if UserDefaults.standard.bool(forKey: "akybaShowCommands") { model.draft = "/" }
            // `-akybaShowAgent <id>` opens that subagent's conversation.
            if let id = UserDefaults.standard.string(forKey: "akybaShowAgent") {
                agentsShown = session.conversations[model.paneID]?.agents.first { $0.id == id }
            }
        }
        .quickLookPreview($preview)
        .photosPicker(isPresented: $picking, selection: $picked, matching: .any(of: [.images, .videos]))
        .onChange(of: picked) { _, item in
            guard let item else { return }
            picked = nil
            Task { await send(item) }
        }
        .fullScreenCover(item: $page) { PageView(url: $0.url) }
        // Typing "/" first in the box lists the agent's commands, as Claude Code and Codex do.
        .onChange(of: model.draft) { _, draft in
            if draft == "/", pane?.agent != nil { session.askCommands(model.paneID) }
        }
        .task(id: model.paneID) {
            chatUnavailable = false
            try? await Task.sleep(for: .seconds(6))
            if session.conversations[model.paneID] == nil, session.status == .connected { chatUnavailable = true }
        }
        .onChange(of: session.openedURL) { _, url in
            guard let url else { return }
            session.openedURL = nil
            preview = url
        }
        .onChange(of: session.openedFile) { _, file in
            guard let file else { return }
            session.openedFile = nil
            if let url = OpenedFiles.write(file) {
                preview = url
            } else {
                session.notice = switch file.error {
                case "too_big": String(localized: "That file is too big to open here.")
                case "not_found": String(localized: "That file isn't on your Mac anymore.")
                case "not_allowed": String(localized: "Only files in this project or named in the conversation open here.")
                default: String(localized: "That file couldn't be opened.")
                }
            }
        }
        .sheet(item: $picture) { PictureSheet(picture: $0) }
        // A picture dragged in (a screenshot's thumbnail, a photo from another app) goes to the
        // agent as one picked from the library does.
        .onDrop(of: [.image], isTargeted: $dropping) { providers in
            guard pane?.agent != nil else { return false }
            for provider in providers {
                provider.loadDataRepresentation(forTypeIdentifier: UTType.image.identifier) { data, _ in
                    guard let data else { return }
                    let mime = UTType(provider.registeredTypeIdentifiers.first ?? "")?.preferredMIMEType ?? "image/png"
                    let ext = UTType(mimeType: mime)?.preferredFilenameExtension ?? "png"
                    Task { @MainActor in session.upload(data, name: provider.suggestedName.map { $0 + "." + ext } ?? "Screenshot.\(ext)", mime: mime, to: model.paneID) }
                }
            }
            return true
        }
        .overlay {
            if dropping {
                Rectangle().strokeBorder(theme.palette.blue.color, lineWidth: 2).ignoresSafeArea().allowsHitTesting(false)
            }
        }
        .sheet(isPresented: $listsAgents) {
            SubagentsSheet(pane: model.paneID, agents: session.conversations[model.paneID]?.agents ?? [], session: session) { path in
                listsAgents = false
                session.openFile(path, in: model.paneID)
            }
        }
        .sheet(item: $agentsShown) { agent in
            NavigationStack {
                SubagentScreen(pane: model.paneID, agent: agent, session: session) { path in
                    agentsShown = nil
                    session.openFile(path, in: model.paneID)
                }
            }
            .presentationDetents([.large])
            .presentationDragIndicator(.visible)
            .presentationCornerRadius(0)
            .presentationBackground(theme.palette.ground.color)
        }
        .onChange(of: session.notice) { _, notice in
            if notice != nil { Task { try? await Task.sleep(for: .seconds(4)); session.notice = nil } }
        }
    }

    /// The subagents listed, or one opened from the conversation.
    @State private var listsAgents = false
    @State private var picture: OpenedPicture?
    @State private var dropping = false
    @State private var agentsShown: Subagent?
    /// The Mac didn't answer for the conversation (an older Akyba): the terminal instead.
    @State private var chatUnavailable = false
    @State private var picking = false
    @State private var picked: PhotosPickerItem?

    /// The agent's slash commands, from the bottom; one goes into the message box. Known ones show
    /// at once while the Mac reads them again.
    /// A picked photo goes at once; a big video over mobile data asks first.
    private func send(_ item: PhotosPickerItem) async {
        guard let ready = await MediaPick.load(item) else {
            session.notice = String(localized: "That couldn't be read.")
            return
        }
        let pane = model.paneID
        if ready.mime.hasPrefix("video/"), ready.data.count > 50_000_000, await MediaPick.onCellular() {
            let size = ByteCountFormatter.string(fromByteCount: Int64(ready.data.count), countStyle: .file)
            menus.confirm(String(localized: "Send \(size) over mobile data?"), words: String(localized: "It's a big video. On Wi-Fi it goes faster and costs nothing."), action: String(localized: "Send")) {
                session.upload(ready.data, name: ready.name, mime: ready.mime, to: pane)
            }
        } else {
            session.upload(ready.data, name: ready.name, mime: ready.mime, to: pane)
        }
    }

    private func subtitle(_ pane: Pane) -> String {
        let repo = session.repos.first { $0.id == pane.repo }?.name ?? ""
        return [repo, pane.agent == nil ? String(localized: "Terminal") : ""].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    private func ring(_ state: AgentState?) -> Color? {
        switch state {
        case .needsYou, .yourTurn, .working, .error: state?.color(theme.palette)
        default: nil
        }
    }

    private func send() {
        let text = model.draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty || !(session.attached[model.paneID] ?? []).isEmpty else { return }
        session.message(text, to: model.paneID)
        model.draft = ""
        model.sent()
    }

    /// A swipe left goes to the next pane, right to the previous one, in the Mac's order: the same
    /// as picking it from the name's menu. The screen's left edge stays iOS's back swipe.
    private var swipe: some Gesture {
        DragGesture(minimumDistance: 30)
            .onEnded { drag in
                guard abs(drag.translation.width) > 80, abs(drag.translation.width) > abs(drag.translation.height) * 2, drag.startLocation.x > 30 else { return }
                let order = session.panes.map(\.id)
                guard let index = order.firstIndex(of: model.paneID) else { return }
                let next = drag.translation.width < 0 ? index + 1 : index - 1
                if order.indices.contains(next) { model.paneID = order[next] }
            }
    }

    /// The other panes, grouped by repo, the ones that need you first; the open one ticked.
    private var switcher: [Menus.Entry] {
        var entries: [Menus.Entry] = []
        for repo in session.repos {
            let panes = session.panes.filter { $0.repo == repo.id }.sorted { ($0.state == .needsYou ? 0 : 1) < ($1.state == .needsYou ? 0 : 1) }
            guard !panes.isEmpty else { continue }
            entries.append(.header(repo.name))
            for (index, pane) in panes.enumerated() {
                if index > 0 { entries.append(.rule()) }
                entries.append(.pane(pane, current: pane.id == model.paneID, action: { model.paneID = pane.id }))
            }
        }
        return entries
    }

    /// The pane's ⋯: the work in words, then what can be done.
    private func paneMenu(_ pane: Pane?) -> [Menus.Entry] {
        guard let pane else { return [] }
        let details = pane.details
        var entries: [Menus.Entry] = []
        var work: [Menus.Entry] = []
        if let account = pane.account, let agent = pane.agent {
            work.append(.info(title: account.name, words: String(localized: "The \(agent.displayName) account it runs on")))
        }
        if let ticket = details.ticket {
            work.append(.item(.init(square: Color(hex: ticket.statusColor) ?? theme.palette.inkMuted.color, title: ticket.status, detail: ticket.key) { openURL(ticket.url) }))
        }
        if let pullRequest = details.pullRequest {
            let checks: String? = switch pullRequest.checks {
            case .failed: PullRequestMark.failedWords(pullRequest)
            case .running: String(localized: "Checks running")
            case .passed: String(localized: "Checks passed")
            case nil: nil
            }
            let look = PullRequestMark.look(pullRequest, palette: theme.palette)
            work.append(.item(.init(icon: look.icon, iconTint: look.tint, title: "#\(pullRequest.number)", detail: checks, detailTint: pullRequest.checks == .failed ? theme.palette.red.color : nil) { openURL(pullRequest.url) }))
            if let preview = pullRequest.preview, let url = preview.url {
                work.append(.item(.init(icon: "external-link", title: String(localized: "Preview")) { openURL(url) }))
            }
        }
        if details.reviewComments > 0 {
            work.append(.item(.init(icon: "message-square", title: String(localized: "\(details.reviewComments) review comments")) { session.sendReviewComments(pane.id) }))
        }
        for check in details.checks where check.state == .failed {
            work.append(.item(.init(icon: "square-x", title: check.name, detail: String(localized: "failed"), detailTint: theme.palette.red.color) { session.sendCheckFailure(pane.id, check: check.name) }))
        }
        if !work.isEmpty {
            entries.append(.header(String(localized: "This work")))
            entries += work
            entries.append(.separator())
        }
        // Closing stops what runs in it, on the Mac: it asks first, with what it costs.
        entries.append(.item(.init(icon: "x", title: String(localized: "Close the pane"), role: .destructive) {
            menus.confirm(String(localized: "Close \(pane.name)?"), words: String(localized: "What runs in it stops on the Mac. Its files stay as they are."), action: String(localized: "Close")) {
                session.closePane(pane.id)
            }
        }))
        return entries
    }
}

/// The work beside the pane: the ticket on the left; the pull request, preview and comments on the
/// right. Icons, the shortest words; tapping one that acts opens a menu first. Gone when empty.
private struct DetailsRow: View {
    @Environment(\.theme) private var theme
    @Environment(\.openURL) private var openURL
    @Environment(Menus.self) private var menus
    let pane: Pane
    let session: MacSession

    var body: some View {
        let details = pane.details
        if details.ticket != nil || details.pullRequest != nil || details.reviewComments > 0 {
            HStack(spacing: Spacing.chip) {
                if let ticket = details.ticket {
                    Button { openURL(ticket.url) } label: {
                        HStack(spacing: Spacing.between) {
                            Rectangle().fill(Color(hex: ticket.statusColor) ?? theme.palette.inkMuted.color).frame(width: Size.stateMark, height: Size.stateMark)
                            Text(ticket.status).foregroundStyle(theme.palette.inkMuted.color)
                        }
                        .chip()
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text("\(ticket.key), \(ticket.status)"))
                }
                Spacer(minLength: 0)
                if let pullRequest = details.pullRequest {
                    // One tap opens it, whatever its checks say: sending failed checks to the agent is in ⋯.
                    Button { openURL(pullRequest.url) } label: { PullRequestMark(pullRequest: pullRequest).chip() }
                        .buttonStyle(.plain)
                        .accessibilityLabel(Text(pullRequest.checks == .failed ? "Pull request \(pullRequest.number), checks failed" : "Pull request \(pullRequest.number)"))
                    // While its checks fail, one tap sends them to the agent, as the Mac's wrench does.
                    if pullRequest.checks == .failed {
                        Button { session.fixCI(pane.id) } label: {
                            AkybaIcon(name: "wrench", size: IconSize.inline)
                                .foregroundStyle(theme.palette.inkMuted.color)
                                .chip()
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(Text("Send the failed checks to the agent"))
                    }
                    if let preview = pullRequest.preview {
                        Button { if let url = preview.url { openURL(url) } } label: {
                            AkybaIcon(name: "external-link", size: IconSize.inline)
                                .foregroundStyle(preview.url == nil ? theme.palette.inkFaint.color : theme.palette.inkMuted.color)
                                .chip()
                        }
                        .buttonStyle(.plain)
                        .disabled(preview.url == nil)
                        .accessibilityLabel(Text(preview.url == nil ? "Preview, deploying" : "Preview"))
                    }
                }
                if details.reviewComments > 0 {
                    MenuButton(accessibilityLabel: String(localized: "\(details.reviewComments) review comments")) {
                        [
                            .info(title: String(localized: "\(details.reviewComments) review comments"), words: details.pullRequest.map { "#\($0.number)" }),
                            .separator(),
                            .item(.init(icon: "send", title: String(localized: "Send them to the agent")) { session.sendReviewComments(pane.id) }),
                        ] + (details.pullRequest.map { pullRequest in [Menus.Entry.item(.init(icon: "external-link", title: String(localized: "Open on GitHub")) { openURL(pullRequest.url) })] } ?? [])
                    } label: {
                        HStack(spacing: 6) {
                            AkybaIcon(name: "message-square", size: IconSize.inline)
                            Text("\(details.reviewComments)")
                        }
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .chip()
                    }
                }
            }
            .textStyle(.body)
        }
    }
}

extension View {
    /// A chip's look: 30 points tall, a 44 point touch area.
    func chip() -> some View {
        padding(.horizontal, 6)
            .frame(minHeight: Size.chip)
            .contentShape(Rectangle().inset(by: -7))
    }
}

/// What the pane's agent asks, with its answers in its own words: as many as it offers. "No" opens
/// the message box, to say why.
private struct AnswerCard: View {
    enum Kind: Hashable {
        case permission
        case question
        case error
    }

    @Environment(\.theme) private var theme
    let pane: Pane
    let kind: Kind
    let session: MacSession
    /// In the conversation the terminal isn't above to say what the numbers mean, so the card says
    /// the question and each answer in words.
    var labelled = false
    let write: () -> Void

    static func kind(for pane: Pane) -> Kind? {
        if pane.state == .error { return .error }
        switch pane.waiting?.kind {
        case .permission: return .permission
        case .question: return .question
        default: return nil
        }
    }

    var body: some View {
        let tint = kind == .error ? theme.palette.red.color : theme.palette.orange.color
        VStack(alignment: .leading, spacing: Spacing.iconGap) {
            switch kind {
            case .permission:
                choices(fallback: true)
            case .question:
                if pane.waiting?.choices.isEmpty ?? true {
                    Text(pane.waiting?.text ?? "")
                        .textStyle(.body, strong: true)
                        .foregroundStyle(theme.palette.ink.color)
                    Text("Answer in the message box below.")
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkMuted.color)
                } else {
                    choices(fallback: false)
                }
            case .error:
                Text(pane.waiting?.text.isEmpty == false ? pane.waiting?.text ?? "" : String(localized: "The turn failed."))
                    .textStyle(.body, strong: true)
                    .foregroundStyle(theme.palette.ink.color)
                Button(String(localized: "Try again")) { session.message(String(localized: "Try again."), to: pane.id) }
                    .buttonStyle(.akybaPrimary)
            }
        }
        // One inset all round, so the title and the answers share an edge.
        .padding(Spacing.edge)
        .frame(maxWidth: .infinity, alignment: .leading)
        .panel(ring: tint)
    }

    /// The agent's answers as its own numbers, side by side: the question and what each number
    /// means are on the terminal right above, in the agent's words. VoiceOver reads the words. When
    /// no numbered list can be read off the screen, Yes and No. An answer that says no opens the
    /// message box, to say why.
    @ViewBuilder private func choices(fallback: Bool) -> some View {
        let choices = pane.waiting?.choices ?? []
        if labelled, !choices.isEmpty {
            labelledChoices(choices)
        } else {
            numberedChoices(choices, fallback: fallback)
        }
    }

    /// The question, then one answer a row in the agent's words.
    @ViewBuilder private func labelledChoices(_ choices: [Waiting.Choice]) -> some View {
        if let text = pane.waiting?.text, !text.isEmpty {
            Text(text)
                .textStyle(.body, strong: true)
                .foregroundStyle(theme.palette.ink.color)
                .frame(maxWidth: .infinity, alignment: .leading)
                // In line with the answers' edges below it.
                // The line's own room above its capitals would make the top look deeper than the sides.
                .padding(.top, -5)
        }
        VStack(spacing: Spacing.between) {
            ForEach(Array(choices.enumerated()), id: \.element) { index, choice in
                Button {
                    session.choose(pane.id, key: choice.key)
                    if choice.label.lowercased().hasPrefix("no") { write() }
                } label: {
                    Text(choice.label)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        // A long answer wraps; it keeps the room a one-line answer has around it.
                        .padding(.vertical, Spacing.between)
                }
                .buttonStyle(.akyba)
                .accessibilityIdentifier("answer-\(index + 1)")
            }
        }
    }

    @ViewBuilder private func numberedChoices(_ choices: [Waiting.Choice], fallback: Bool) -> some View {
        HStack(spacing: Spacing.between) {
            if choices.isEmpty, fallback {
                answer(String(localized: "Yes"), spoken: String(localized: "Yes")) { session.answer(pane.id, allow: true) }
                answer(String(localized: "No"), spoken: String(localized: "No")) {
                    session.answer(pane.id, allow: false)
                    write()
                }
            } else {
                ForEach(Array(choices.enumerated()), id: \.element) { index, choice in
                    answer("\(index + 1)", spoken: choice.label) {
                        session.choose(pane.id, key: choice.key)
                        if choice.label.lowercased().hasPrefix("no") { write() }
                    }
                }
            }
        }
    }

    private func answer(_ title: String, spoken: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(verbatim: title).frame(maxWidth: .infinity)
        }
        .buttonStyle(.akyba)
        .accessibilityLabel(Text(spoken))
        .accessibilityIdentifier("answer-" + title)
    }
}

/// A line above the message box for what just happened: sent, couldn't send, reconnecting.
private struct BannerLine: View {
    @Environment(\.theme) private var theme
    let banner: PaneScreen.Model.Banner

    var body: some View {
        HStack(spacing: Spacing.iconGap) {
            AkybaIcon(name: banner.icon, size: IconSize.inline)
                .foregroundStyle(banner.tint == .red ? theme.palette.red.color : theme.palette.inkMuted.color)
            // A sentence a line, so a notice of two reads as two short lines, not one that wraps.
            Text(banner.words.replacingOccurrences(of: ". ", with: ".\n"))
                .textStyle(.secondary)
                .foregroundStyle(banner.tint == .red ? theme.palette.ink.color : theme.palette.inkMuted.color)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .fixedSize(horizontal: false, vertical: true)
        // The same insets as the message box under it, so the icon lines up with its text.
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, Spacing.between + 2)
        .background(Color.tone(Tone.faint))
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.updatesFrequently)
    }
}

/// The message box: one field, with send inside it (faint until there's something to send), or
/// stop while the agent works.
private struct Composer: View {
    @Environment(\.theme) private var theme
    @Binding var text: String
    let placeholder: String
    let working: Bool
    /// Pictures wait to go: sending works without words.
    var attachments = false
    var writing: FocusState<Bool>.Binding
    let send: () -> Void
    let stop: () -> Void
    /// A photo or video for the agent.
    var attach: (() -> Void)?

    var body: some View {
        let hasText = !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || attachments
        HStack(alignment: .bottom, spacing: 0) {
            if let attach {
                Button(action: attach) {
                    AkybaIcon(name: "image", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("Photo or video"))
            }
            TextField(text: $text, prompt: Text(placeholder).foregroundStyle(theme.palette.inkFaint.color), axis: .vertical) { Text(placeholder) }
                .textStyle(.body)
                .foregroundStyle(theme.palette.ink.color)
                .lineLimit(1...5)
                .focused(writing)
                .accessibilityIdentifier("composer")
                .submitLabel(.send)
                .onSubmit(send)
                // Next to the picture button the button's own touch area is the gap.
                .padding(.leading, attach == nil ? Spacing.edge : 0)
                .padding(.vertical, 11)
            if working && !hasText {
                Button(action: stop) {
                    AkybaIcon(name: "stop", size: IconSize.inline)
                        .foregroundStyle(theme.palette.ink.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("Stop"))
            } else {
                Button(action: send) {
                    AkybaIcon(name: "return", size: IconSize.control)
                        .foregroundStyle(hasText ? theme.palette.blue.color : theme.palette.inkFaint.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .buttonStyle(.plain)
                .disabled(!hasText)
                .accessibilityLabel(Text("Send"))
                .accessibilityIdentifier("send")
            }
        }
        .frame(minHeight: Size.button)
        .panel(cut: theme.controlCut)
    }
}

extension Color {
    /// A colour from `#rrggbb`, as a ticket tracker gives its statuses.
    init?(hex: String?) {
        guard let hex, hex.hasPrefix("#"), hex.count == 7, let value = UInt32(hex.dropFirst(), radix: 16) else { return nil }
        self.init(red: Double((value >> 16) & 0xff) / 255, green: Double((value >> 8) & 0xff) / 255, blue: Double(value & 0xff) / 255)
    }
}

struct PageLink: Identifiable {
    let url: URL
    var id: URL { url }
}

/// The pictures and videos sent to the pane since the last message: they wait in the agent's
/// message box on the Mac and go with what you write next.
private struct AttachedRow: View {
    @Environment(\.theme) private var theme
    let attachments: [MacSession.Attachment]

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Spacing.between) {
                ForEach(attachments) { attachment in
                    Group {
                        if let data = attachment.thumbnail, let image = UIImage(data: data) {
                            Image(uiImage: image).resizable().scaledToFill()
                        } else {
                            AkybaIcon(name: attachment.video ? "camera" : "image", size: IconSize.control)
                                .foregroundStyle(theme.palette.inkMuted.color)
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                                .background(Color.tone(Tone.pressed))
                        }
                    }
                    .frame(width: 52, height: 52)
                    .clipped()
                    .overlay(Rectangle().strokeBorder(theme.palette.line.color, lineWidth: 1))
                    .accessibilityLabel(Text(attachment.name))
                }
                Text("^[\(attachments.count) attachment](inflect: true), sent with your message")
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkFaint.color)
            }
        }
    }
}

/// The pane's account ran out: which and why, and carrying on with another account of the same
/// agent (the first one offered, the others under a ⌄). Never on its own.
private struct LimitStrip: View {
    @Environment(\.theme) private var theme
    let limit: PaneLimit
    let first: PaneLimit.Account
    let carryOn: (String) -> Void

    var body: some View {
        HStack(spacing: Spacing.between) {
            Text("\(limit.from) hit its \(limit.limit).")
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(String(localized: "Continue on \(first.name)")) { carryOn(first.id) }
                .buttonStyle(.akybaCompact)
            if limit.to.count > 1 {
                MenuButton(accessibilityLabel: String(localized: "Continue on another account")) {
                    [.header(String(localized: "Continue on"))] + limit.to.map { account in
                        .item(.init(title: account.name) { carryOn(account.id) })
                    }
                } label: {
                    AkybaIcon(name: "chevron-down", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .frame(width: Size.compactButton, height: Size.compactButton)
                }
            }
        }
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, Spacing.between)
        .panel()
    }
}

/// Git stopped on conflicts in this pane's checkout: how many files, what stopped, and handing them
/// to the agent. Orange: it needs you.
private struct ConflictsStrip: View {
    @Environment(\.theme) private var theme
    let conflicts: Conflicts
    let agent: Agent?
    let resolve: () -> Void

    var body: some View {
        HStack(alignment: .center, spacing: Spacing.iconGap) {
            AkybaIcon(name: "git-merge", size: IconSize.inline)
                .foregroundStyle(theme.palette.orange.color)
            VStack(alignment: .leading, spacing: 2) {
                Text(conflicts.files.count == 1 ? String(localized: "Conflicts in 1 file") : String(localized: "Conflicts in \(conflicts.files.count) files"))
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.orange.color)
                if let said = conflicts.said {
                    Text(said).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color).lineLimit(2)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Button(String(localized: "Resolve")) { resolve() }
                .buttonStyle(.akybaCompact)
                .accessibilityLabel(Text("Resolve with \(agent?.displayName ?? String(localized: "the agent"))"))
        }
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, Spacing.between)
        .panel(ring: theme.palette.orange.color)
    }
}
