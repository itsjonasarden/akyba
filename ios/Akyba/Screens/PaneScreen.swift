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
            if let pane, !tight {
                DetailsRow(pane: pane, session: session)
                    .framesScreen()
                    .padding(.horizontal, Spacing.edge - 6)
                    // The header already leaves room under the name; its chips' own padding is enough.
                    .padding(.top, -Spacing.chip)
                    .padding(.bottom, Spacing.between)
                if !short { strips(pane) }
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
                        // A tap in the conversation puts the keyboard away, as Messages does; the
                        // links and buttons in it still get their own taps.
                        .simultaneousGesture(TapGesture().onEnded { if writing { writing = false } })
                } else {
                    VStack(spacing: 0) {
                        // Says why it's the terminal, so it doesn't look broken.
                        if chatUnavailable {
                            BannerLine(banner: .init(icon: "square-terminal", words: String(localized: "The conversation hasn't come from \(session.macName ?? session.mac.name) yet, so this is the agent's terminal."), tint: .quiet))
                        }
                        TerminalSurface(pane: model.paneID, session: session, palette: theme.palette) { typed in
                            explained { session.type(typed, into: model.paneID) }
                        }
                        .padding(Spacing.iconGap)
                    }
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
            if let pane, !short {
                answers(pane, most: height * (typeSize.isAccessibilitySize ? 0.36 : 0.5))
            } else if let pane, !tight {
                // A sideways phone has no room for all of these at once: they share what the message
                // box leaves, the answers first, and scroll.
                VStack(spacing: 0) {
                    answers(pane, most: .infinity)
                    strips(pane)
                }
                .modifier(ScrollsPast(height: .infinity, gives: true))
                .accessibilitySortPriority(2)
            }
            if let receiving = session.receiving {
                ProgressView(value: receiving.progress)
                    .tint(theme.palette.blue.color)
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)
                    .accessibilityLabel(Text("Opening \(receiving.name)"))
            }
            if let banner = model.banner ?? session.notice.map({ Model.Banner(icon: "circle-alert", words: $0, tint: .red) }) {
                BannerLine(banner: banner)
                    .framesScreen()
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)
            }
            if let pane, pane.agent != nil, !chatUnavailable, !tight {
                AgentStatusLine(pane: pane, conversation: session.conversations[pane.id]) { agentsShown = nil; listsAgents = true }
                    .framesScreen()
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.chip)
            }
            attachmentRow
            Composer(
                text: $model.draft,
                placeholder: pane?.agent == nil ? String(localized: "Run a command…") : String(localized: "Message \(pane?.name ?? "")…"),
                working: pane?.state == .working,
                attachments: session.attachments.ready(in: model.paneID),
                uploading: session.attachments.sending(in: model.paneID),
                writing: $writing,
                send: send,
                stop: { if model.mayStop { session.stop(model.paneID) } },
                attach: attachOffer(pane)
            )
            .padding(.horizontal, Spacing.edge)
            .padding(.bottom, Spacing.between)
        }
        .akybaScreen()
        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
        .contentShape(Rectangle())
        .gesture(swipe)
        .sensoryFeedback(.selection, trigger: model.paneID)
        // Dragging the conversation down puts the keyboard away, as Messages does.
        .scrollDismissesKeyboard(.interactively)
        .task {
            #if DEBUG
            // For screenshots driven by a script.
            try? await Task.sleep(for: .seconds(2))
            menus.openOnAppear = Scripted.menu
            if menus.openOnAppear == "agents" { listsAgents = true }
            if let draft = Scripted.draft { model.draft = draft }
            if Scripted.notice { askAboutSending() }
            if let url = Scripted.page { page = PageLink(url: url) }
            if Scripted.picture, let data = ScriptedMac.simulatorFrame(), let file = OpenedFiles.write(data, name: "Uploads.jpg") {
                picture = OpenedPicture(data: data, name: "Uploads.jpg", file: file)
            }
            if Scripted.showsCommands { model.draft = "/" }
            if Scripted.showsAttachments { session.attachments.showcase(in: model.paneID) }
            if let id = Scripted.subagent {
                agentsShown = session.conversations[model.paneID]?.agents.first { $0.id == id }
            }
            #endif
        }
        .quickLookPreview($preview)
        .modifier(attachPickers)
        .fullScreenCover(item: $page) { PageView(url: $0.url) }
        // Typing "/" first in the box lists the agent's commands, as Claude Code and Codex do.
        .onChange(of: model.draft) { _, draft in
            if draft == "/", pane?.agent != nil { session.askCommands(model.paneID) }
        }
        .task(id: model.paneID) {
            chatWaitedOut = false
            try? await Task.sleep(for: ChatFallback.wait)
            if session.status == .connected { chatWaitedOut = true }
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
                default: String(localized: "Akyba couldn't open \((file.path as NSString).lastPathComponent).")
                }
            }
        }
        .fullScreenCover(item: $picture) { PictureSheet(picture: $0) }
        // Anything dragged in (a screenshot's thumbnail, a photo or a file from another app) goes
        // with the next message, as one picked does.
        .onDrop(of: [.data], isTargeted: $dropping) { dropped($0, agent: pane?.agent != nil) }
        .overlay {
            if dropping {
                Rectangle().strokeBorder(Color.tone(Tone.focus), lineWidth: 2).ignoresSafeArea().allowsHitTesting(false)
            }
        }
        .akybaSheet(isPresented: $listsAgents, tall: listedAgent != nil) {
            SubagentsSheet(pane: model.paneID, agents: session.conversations[model.paneID]?.agents ?? [], session: session, openFile: { path in
                listsAgents = false
                session.openFile(path, in: model.paneID)
            }, opened: $listedAgent)
        }
        .onChange(of: listsAgents) { _, shown in if shown { listedAgent = nil } }
        .akybaSheet(item: $agentsShown, tall: true) { agent in
            SubagentScreen(pane: model.paneID, agent: agent, session: session, openFile: { path in
                agentsShown = nil
                session.openFile(path, in: model.paneID)
            })
        }
        .onChange(of: session.notice) { _, notice in
            if notice != nil { Task { try? await Task.sleep(for: .seconds(4)); session.notice = nil } }
        }
    }

    /// What the agent asks, with its answers.
    @ViewBuilder private func answers(_ pane: Pane, most: CGFloat) -> some View {
        if let card = AnswerCard.kind(for: pane) {
            AnswerCard(pane: pane, kind: card, session: session, labelled: pane.agent != nil && !chatUnavailable, most: most, tryAgain: {
                explained { session.message(String(localized: "Try again."), to: pane.id) }
            }) { writing = true }
                .padding(.horizontal, Spacing.edge)
                // 4 above the message box, the gap between cards, as on the Mac.
                .padding(.bottom, Spacing.chip)
                .accessibilitySortPriority(2)
        }
    }

    /// The account's limit and the checkout's conflicts, when there are any.
    @ViewBuilder private func strips(_ pane: Pane) -> some View {
        if let limit = pane.details.limit ?? pane.details.nearLimit {
            LimitStrip(limit: limit, notNow: { session.limitNotNow(pane.id) }) { session.continueOn(pane.id, account: $0) }
                .framesScreen()
                .padding(.horizontal, Spacing.edge)
                .padding(.bottom, Spacing.between)
        }
        if let conflicts = session.changes[pane.id]?.conflicts, !conflicts.files.isEmpty {
            ConflictsStrip(conflicts: conflicts, agent: pane.agent) { session.resolveConflicts(pane.id) }
                .framesScreen()
                .padding(.horizontal, Spacing.edge)
                .padding(.bottom, Spacing.between)
        }
    }

    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.verticalSizeClass) private var heightClass

    /// A phone on its side.
    private var short: Bool { heightClass == .compact }
    /// On its side with the keyboard up: the name, the conversation and the message box, no more.
    private var tight: Bool { short && height < 260 }

    /// The screen's height, less the keyboard's when it's up.
    @State private var height: CGFloat = 800

    /// The subagents listed, or one opened from the conversation.
    @State private var listsAgents = false
    /// The one opened from that list.
    @State private var listedAgent: Subagent?
    @State private var picture: OpenedPicture?
    @State private var dropping = false
    @State private var notice = SendingNotice()
    @State private var agentsShown: Subagent?
    /// The conversation hadn't come by `ChatFallback.wait` after the pane opened.
    @State private var chatWaitedOut = false
    /// The Mac didn't send the conversation in time (an older Akyba never does): the terminal
    /// meanwhile, until it comes.
    private var chatUnavailable: Bool {
        ChatFallback.showsTerminal(agent: session.pane(model.paneID)?.agent != nil, arrived: session.conversations[model.paneID] != nil, waitedOut: chatWaitedOut)
    }
    @State private var picking = false
    @State private var importing = false
    @State private var shooting = false

    /// The agent's slash commands, from the bottom; one goes into the message box. Known ones show
    /// at once while the Mac reads them again.
    /// Sends something to the Mac, after saying once where it goes (`SendingNotice`). What was typed
    /// stays in the box when the answer is Cancel.
    private func explained(_ send: @escaping () -> Void) {
        notice.before(sendingTo: session.mac, ask: askAboutSending, send: send)
    }

    private func askAboutSending() {
        writing = false
        menus.confirm(
            String(localized: "Where your messages go"),
            words: String(localized: "Messages and files go to your own Mac. Your agent there may send them to its provider (Anthropic, OpenAI or Google), under your own account with them."),
            action: String(localized: "Continue"), destructive: false,
            cancelled: notice.cancel, run: notice.accept
        )
    }

    /// Anything dragged in (a screenshot's thumbnail, a photo or a file from another app) goes with
    /// the next message, as one picked does.
    private func dropped(_ providers: [NSItemProvider], agent: Bool) -> Bool {
        guard agent else { return false }
        let pane = model.paneID
        let attachments = session.attachments
        for provider in providers {
            // A screenshot's thumbnail offers UIKit's archived image first: a picture is read as
            // its PNG, JPEG or HEIC instead, so it arrives as one the agent can attach.
            if let type = MediaPick.readableType(provider.registeredTypeIdentifiers) {
                _ = provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, _ in
                    // The file is only there during this call: copied now.
                    guard let url, let ready = MediaPick.copy(url, scoped: false, as: type) else { return }
                    Task { @MainActor in
                        let thumbnail = ready.mime.hasPrefix("image/") ? Attachments.thumbnail(of: ready.url) : nil
                        explained { attachments.add(ready.url, name: ready.name, mime: ready.mime, thumbnail: thumbnail, to: pane) }
                    }
                }
            } else if provider.canLoadObject(ofClass: UIImage.self) {
                _ = provider.loadObject(ofClass: UIImage.self) { image, _ in
                    guard let png = (image as? UIImage)?.pngData() else { return }
                    Task { @MainActor in
                        guard let ready = MediaPick.photo(png, type: .png) else { return }
                        explained { attachments.add(ready.url, name: ready.name, mime: ready.mime, thumbnail: ready.thumbnail, to: pane) }
                    }
                }
            }
        }
        return true
    }

    private var attachPickers: AttachPickers {
        AttachPickers(
            photos: $picking,
            files: $importing,
            camera: $shooting,
            photosPicked: { items in Task { await attach(items) } },
            filesPicked: { urls in Task { await attach(urls, scoped: true) } },
            photoTaken: { ready in
                session.attachments.add(ready.url, name: ready.name, mime: ready.mime, thumbnail: ready.thumbnail, to: model.paneID)
            }
        )
    }

    @ViewBuilder private var attachmentRow: some View {
        let attached = session.attachments.items(in: model.paneID)
        if !attached.isEmpty {
            AttachmentRow(items: attached) { session.attachments.remove($0, from: model.paneID) }
                .framesScreen()
                .padding(.bottom, Spacing.between)
        }
    }

    /// The paperclip's choices, for a pane with an agent; a shell's message box has none.
    private func attachOffer(_ pane: Pane?) -> (() -> [Menus.Entry])? {
        guard pane?.agent != nil else { return nil }
        return { attachMenu() }
    }

    /// What the paperclip offers: the photo library, the camera when there is one, and Files.
    private func attachMenu() -> [Menus.Entry] {
        var entries: [Menus.Entry] = [.item(.init(icon: "image", title: String(localized: "Photos")) { explained { picking = true } })]
        if CameraPick.available {
            entries.append(.item(.init(icon: "camera", title: String(localized: "Camera")) { explained { shooting = true } }))
        }
        entries.append(.item(.init(icon: "files", title: String(localized: "Files")) { explained { importing = true } }))
        return entries
    }

    /// Picked photos and videos, in the order picked.
    private func attach(_ items: [PhotosPickerItem]) async {
        for item in items {
            guard let ready = await MediaPick.load(item) else {
                session.notice = String(localized: "Akyba couldn't read that photo.")
                continue
            }
            await add(ready)
        }
    }

    /// Files from Files or dropped from another app: one too big shows as such without being copied.
    private func attach(_ urls: [URL], scoped: Bool) async {
        let pane = model.paneID
        for url in urls {
            let measured = await Task.detached { MediaPick.measure(url, scoped: scoped) }.value
            if Attachments.refusal(size: measured.size, mime: measured.mime) != nil {
                session.attachments.refuse(name: url.lastPathComponent, size: measured.size, mime: measured.mime, in: pane)
                continue
            }
            guard var ready = await Task.detached(operation: { MediaPick.copy(url, scoped: scoped) }).value else {
                session.notice = String(localized: "Akyba couldn't read \(url.lastPathComponent).")
                continue
            }
            if ready.mime.hasPrefix("image/") { ready.thumbnail = Attachments.thumbnail(of: ready.url) }
            await add(ready)
        }
    }

    /// Into the row; something big over mobile data asks first.
    private func add(_ ready: MediaPick.Ready) async {
        let pane = model.paneID
        let size = (try? ready.url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        if size > 50_000_000, await MediaPick.onCellular() {
            let words = ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file)
            menus.confirm(String(localized: "Send \(words) over mobile data?"), words: String(localized: "It's a big file. On Wi-Fi it goes faster and costs nothing."), action: String(localized: "Send"), destructive: false) {
                session.attachments.add(ready.url, name: ready.name, mime: ready.mime, thumbnail: ready.thumbnail, to: pane)
            }
        } else {
            session.attachments.add(ready.url, name: ready.name, mime: ready.mime, thumbnail: ready.thumbnail, to: pane)
        }
    }

    private func subtitle(_ pane: Pane) -> String {
        let repo = session.repos.first { $0.id == pane.repo }?.name ?? ""
        return [repo, pane.agent == nil ? String(localized: "Terminal") : ""].filter { !$0.isEmpty }.joined(separator: " · ")
    }

    /// The pane in focus has a ring: orange or green (or red) when it wants you, as on the Mac, else
    /// the neutral ink one at the focus strength. Blue means only working, and the mark says that.
    private func ring(_ state: AgentState?) -> Color? {
        switch state {
        case .needsYou, .yourTurn, .error: state?.color(theme.palette)
        default: Color.tone(Tone.focus)
        }
    }

    private func send() {
        let text = model.draft.trimmingCharacters(in: .whitespacesAndNewlines)
        let attachments = session.attachments
        let pane = model.paneID
        guard !attachments.sending(in: pane), !text.isEmpty || attachments.ready(in: pane) else { return }
        explained {
            session.message(text, to: pane)
            model.draft = ""
            model.sent()
        }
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
        if let account = pane.account, pane.agent != nil {
            work.append(.info(title: String(localized: "\(account.name) account"), words: nil))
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
        // A Mac that runs checks lists them in the pane; one by name, or all of them.
        if !details.checks.isEmpty {
            entries.append(.item(.init(icon: "list-checks", title: String(localized: "Run a check")) {
                menus.showSheet([.header(String(localized: "Run a check"))]
                    + details.checks.map { check in .item(.init(icon: "square-arrow-right", title: check.name) { session.runCheck(pane.id, check: check.name) }) }
                    + [.item(.init(icon: "list-checks", title: String(localized: "Run all checks")) { session.runCheck(pane.id, check: nil) })])
            }))
        }
        // Closing stops what runs in it, on the Mac: it asks first, with what it costs.
        entries.append(.item(.init(icon: "x", title: String(localized: "Close the pane"), role: .destructive) {
            menus.confirm(String(localized: "Close \(pane.name)?"), words: String(localized: "What runs in it stops on \(session.macName ?? session.mac.name). Its files stay."), action: String(localized: "Close")) {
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
        if details.ticket != nil || details.pullRequest != nil || details.reviewComments > 0 || !details.checks.isEmpty {
            HStack(spacing: Spacing.chip) {
                if let ticket = details.ticket {
                    Button { openURL(ticket.url) } label: {
                        HStack(spacing: Spacing.between) {
                            Rectangle().fill(Color(hex: ticket.statusColor) ?? theme.palette.inkMuted.color).frame(width: Size.stateMark, height: Size.stateMark)
                            Text(ticket.status).foregroundStyle(theme.palette.inkMuted.color).lineLimit(1)
                        }
                        .chip()
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text("\(ticket.key), \(ticket.status)"))
                }
                Spacer(minLength: 0)
                // The checks run on the Mac, together in one chip as on the Mac; a tap lists them.
                if let together = CheckState.together(details.checks) {
                    MenuButton(accessibilityLabel: CheckChip.label(together)) { checkEntries(details.checks) } label: {
                        CheckChip(state: together).chip()
                    }
                }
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
    /// The tallest it may be, with large text or long answers: past it, it scrolls.
    var most: CGFloat = .infinity
    let tryAgain: () -> Void
    let write: () -> Void

    /// Whether a line of text is on top, rather than the numbered answers.
    private var startsWithWords: Bool {
        kind == .error || pane.waiting?.choices.isEmpty ?? true && kind == .question || labelled && pane.waiting?.choices.isEmpty == false
    }

    static func kind(for pane: Pane) -> Kind? {
        if pane.state == .error { return .error }
        switch pane.waiting?.kind {
        case .permission: return .permission
        case .question: return .question
        default: return nil
        }
    }

    /// Whether the answers are the agent's words as rows, which bring their own room all round.
    private var rows: Bool {
        kind != .error && labelled && !(pane.waiting?.choices.isEmpty ?? true)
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
                Button(String(localized: "Try again"), action: tryAgain)
                    .buttonStyle(.akybaPrimary)
                    .padding(.top, Spacing.overButtons - Spacing.iconGap)            }
        }
        // One inset all round, so the title and the answers share an edge; a line's own room above its
        // capitals would make the top look deeper than the sides, so words on top give it back.
        // Rows reach the card's edges, the question a bar over them, and 4 under the last answer.
        .padding(rows ? 0 : Spacing.edge)
        .padding(.bottom, rows ? Spacing.chip : 0)
        .padding(.top, startsWithWords && !rows ? -5 : 0)
        .frame(maxWidth: .infinity, alignment: .leading)
        .modifier(ScrollsPast(height: most))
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

    /// The question as a bar with a line under it, then one answer a row in the agent's words: plain
    /// rows that stack flush and fill the card, as the Mac's question card draws them, the pressed fill
    /// under a finger.
    @ViewBuilder private func labelledChoices(_ choices: [Waiting.Choice]) -> some View {
        VStack(spacing: 0) {
            if let text = pane.waiting?.text, !text.isEmpty {
                Text(text)
                    .textStyle(.body)
                    .foregroundStyle(theme.palette.ink.color)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, Spacing.edge)
                    .padding(.vertical, Spacing.iconGap)
                    .frame(minHeight: Size.bar)
                Hairline()
            }
            ForEach(Array(choices.enumerated()), id: \.element) { index, choice in
                Button {
                    session.choose(pane.id, key: choice.key)
                    if choice.label.lowercased().hasPrefix("no") { write() }
                } label: {
                    // Numbered as the agent numbers them, as on the Mac.
                    Text(verbatim: "\(index + 1). \(choice.label)")
                        .multilineTextAlignment(.leading)
                        // Never cut, however little room the pane has left: it's what gets chosen.
                        .fixedSize(horizontal: false, vertical: true)
                }
                .buttonStyle(ChoiceRowStyle())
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

/// As tall as what it holds up to `height`, and scrolling past it.
private struct ScrollsPast: ViewModifier {
    let height: CGFloat
    /// Whether it gets shorter still when there's less room than that.
    var gives = false
    @State private var natural: CGFloat?

    func body(content: Content) -> some View {
        ScrollView {
            content.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { natural = $0 }
        }
        .scrollBounceBehavior(.basedOnSize)
        .frame(minHeight: gives ? 0 : natural.map { min($0, height) }, maxHeight: natural.map { min($0, height) })
    }
}

/// A line above the message box for what just happened: sent, couldn't send, reconnecting.
struct BannerLine: View {
    @Environment(\.theme) private var theme
    let banner: PaneScreen.Model.Banner

    var body: some View {
        Group {
            if banner.tint == .red {
                Problem(words: banner.words)
            } else {
                HStack(spacing: Spacing.iconGap) {
                    AkybaIcon(name: banner.icon, size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                    // A sentence a line, so a notice of two reads as two short lines, not one that wraps.
                    Text(banner.words.replacingOccurrences(of: ". ", with: ".\n"))
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .fixedSize(horizontal: false, vertical: true)
            }
        }
        // The same insets as the message box under it, so the icon lines up with its text.
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, Spacing.between + 2)
        // A notice on a faint band; an error is its mark and words alone, as on the Mac.
        .background(banner.tint == .red ? Color.clear : Color.tone(Tone.faint))
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.updatesFrequently)
    }
}

/// The message box, as the playground's: a card's edge round the surface, the paperclip and stop in
/// the second grey, the words at the controls' size, and send inside it (faint until there's
/// something to send, then blue), or stop while the agent works.
private struct Composer: View {
    @Environment(\.theme) private var theme
    @Binding var text: String
    let placeholder: String
    let working: Bool
    /// Attachments are ready: sending works without words.
    var attachments = false
    /// Attachments are still on their way: the message waits for them.
    var uploading = false
    var writing: FocusState<Bool>.Binding
    let send: () -> Void
    let stop: () -> Void
    /// What the paperclip offers: photos, the camera, files.
    var attach: (() -> [Menus.Entry])?

    var body: some View {
        let hasText = !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || attachments
        HStack(alignment: .bottom, spacing: 0) {
            if let attach {
                MenuButton(edge: .leading, above: true, testName: "attach", accessibilityLabel: String(localized: "Attach")) { attach() } label: {
                    AkybaIcon(name: "paperclip", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .frame(width: Size.target, height: Size.target)
                }
            }
            TextField(text: $text, prompt: Text(placeholder).foregroundStyle(theme.palette.inkFaint.color), axis: .vertical) { Text(placeholder) }
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.ink.color)
                .lineLimit(1...6)
                .focused(writing)
                .accessibilityIdentifier("composer")
                .submitLabel(.send)
                .onSubmit(send)
                // A field that grows takes the keyboard's Send as a new line: it sends, as it says. Lines
                // that came with a paste stay.
                .onChange(of: text) { before, after in
                    guard PaneScreen.Model.isReturn(typedInto: before, making: after) else { return }
                    text = before
                    send()
                }
                // Next to the picture button the button's own touch area is the gap.
                .padding(.leading, attach == nil ? Spacing.edge : 0)
                .padding(.vertical, 12)
            if working && !hasText {
                Button(action: stop) {
                    AkybaIcon(name: "stop", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("Stop"))
            } else {
                Button(action: send) {
                    AkybaIcon(name: "return", size: IconSize.control)
                        .foregroundStyle(hasText && !uploading ? theme.palette.blue.color : theme.palette.inkFaint.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .buttonStyle(.plain)
                .disabled(!hasText || uploading)
                .accessibilityLabel(Text("Send"))
                .accessibilityIdentifier("send")
            }
        }
        .frame(minHeight: Size.button)
        .panel()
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

/// Where the paperclip's choices open: the photo library (several, in the order picked), Files (any
/// kind, several) and the camera.
private struct AttachPickers: ViewModifier {
    @Binding var photos: Bool
    @Binding var files: Bool
    @Binding var camera: Bool
    let photosPicked: ([PhotosPickerItem]) -> Void
    let filesPicked: ([URL]) -> Void
    let photoTaken: (MediaPick.Ready) -> Void
    @State private var picked: [PhotosPickerItem] = []

    func body(content: Content) -> some View {
        content
            .photosPicker(isPresented: $photos, selection: $picked, maxSelectionCount: 10, selectionBehavior: .ordered, matching: .any(of: [.images, .videos]))
            .onChange(of: picked) { _, items in
                guard !items.isEmpty else { return }
                picked = []
                photosPicked(items)
            }
            .fileImporter(isPresented: $files, allowedContentTypes: [.data], allowsMultipleSelection: true) { result in
                if case .success(let urls) = result { filesPicked(urls) }
            }
            .fullScreenCover(isPresented: $camera) {
                CameraPick { data in
                    camera = false
                    if let data, let ready = MediaPick.photo(data, type: .jpeg) { photoTaken(ready) }
                }
                .ignoresSafeArea()
            }
    }
}

/// What goes with the next message, as chips in the order they go: each kind's icon (a photo's
/// own picture), the name and the size, and an x to take it off. One on its way draws a blue line
/// along its bottom; one refused turns red, with the Mac's words under the row.
private struct AttachmentRow: View {
    @Environment(\.theme) private var theme
    let items: [Attachments.Item]
    let remove: (String) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.between) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: Spacing.chip) {
                    ForEach(items) { AttachmentChip(item: $0) { remove($0) } }
                }
                .padding(.horizontal, Spacing.edge)
            }
            if let words = items.lazy.compactMap(\.failure).first {
                BannerLine(banner: .init(icon: "circle-alert", words: words, tint: .red))
                    .padding(.horizontal, Spacing.edge)
            }
        }
    }
}

private struct AttachmentChip: View {
    @Environment(\.theme) private var theme
    let item: Attachments.Item
    let remove: (String) -> Void

    var body: some View {
        let failed = item.failure != nil
        HStack(spacing: 6) {
            if let thumbnail = item.thumbnail, !failed {
                Image(uiImage: thumbnail).resizable().scaledToFill()
                    .frame(width: IconSize.control, height: IconSize.control)
                    .clipped()
            } else {
                AkybaIcon(name: failed ? "circle-alert" : item.icon, size: IconSize.inline)
                    .foregroundStyle(failed ? theme.palette.red.color : theme.palette.inkMuted.color)
            }
            Text(item.name)
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: 150, alignment: .leading)
                .foregroundStyle(theme.palette.ink.color)
            Text(ByteCountFormatter.string(fromByteCount: Int64(item.size), countStyle: .file))
                .foregroundStyle(theme.palette.inkFaint.color)
            Button { remove(item.id) } label: {
                AkybaIcon(name: "x", size: IconSize.inline)
                    .foregroundStyle(theme.palette.inkMuted.color)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text("Remove \(item.name)"))
        }
        .textStyle(.secondary)
        .chip()
        .padding(.horizontal, 2)
        .panel()
        .overlay(alignment: .bottomLeading) {
            if let progress = item.progress {
                GeometryReader { box in
                    Rectangle().fill(theme.palette.blue.color).frame(width: box.size.width * progress, height: 2)
                        .frame(maxHeight: .infinity, alignment: .bottom)
                }
                .allowsHitTesting(false)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// The pane's account ran out, or nearly: which limit and when it starts again, and who can carry on (the
/// first one offered, the others under a ⌄), saying so when that's a new conversation. With nobody
/// to carry on, only what happened. Never on its own.
private struct LimitStrip: View {
    @Environment(\.theme) private var theme
    let limit: PaneLimit
    let notNow: () -> Void
    let carryOn: (String) -> Void
    /// The strip's left edge, where the others' menu starts, so its words line up with the strip's.
    @State private var left: CGFloat = 0

    /// What's near: the notice's title.
    private var title: String {
        if let used = limit.used {
            String(localized: "\(limit.from) has used \(used)% of its \(limit.limit).")
        } else {
            String(localized: "\(limit.from) hit its \(limit.limit).")
        }
    }

    /// The limit's colour, on the notice's mark: orange near it, red at it.
    private var hue: Mark.Hue {
        guard let used = limit.used else { return .red }
        return used >= 95 ? .red : .orange
    }

    var body: some View {
        // The playground's notice card: a mark that says what kind before the title, what to know
        // under the title in line with its words, and the buttons 12 under that at the right.
        VStack(alignment: .leading, spacing: Spacing.iconGap) {
            VStack(alignment: .leading, spacing: Spacing.chip) {
                HStack(spacing: Spacing.between) {
                    Mark(hue: hue)
                    Text(title)
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.ink.color)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                VStack(alignment: .leading, spacing: 2) {
                    if let resets = limit.resets {
                        Text("It resets \(resets).")
                    }
                    if let first = limit.to.first, first.startsNew {
                        Text("\(first.name) starts a new conversation and reads this folder's changes.")
                    }
                }
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.leading, Size.stateMark + Spacing.between)
            }
            if let first = limit.to.first {
                HStack(spacing: Spacing.between) {
                    Spacer(minLength: 0)
                    if limit.used != nil {
                        Button(String(localized: "Not now"), action: notNow)
                            .buttonStyle(.akybaCompact)
                    }
                    Button(String(localized: "Continue in \(first.name)")) { carryOn(first.id) }
                        .buttonStyle(ChromeButtonStyle(kind: .compact, accent: !first.startsNew))
                    if limit.to.count > 1 {
                        MenuButton(start: left, testName: "limit", accessibilityLabel: String(localized: "Others that can continue")) { others } label: {
                            AkybaIcon(name: "chevron-down", size: IconSize.inline)
                                .foregroundStyle(theme.palette.inkMuted.color)
                                .frame(width: Size.compactButton, height: Size.compactButton)
                        }
                    }
                }
            }
        }
        .padding(Spacing.edge)
        .background(theme.palette.surface.color, in: Rectangle())
        .overlay(Rectangle().strokeBorder(Color.tone(Line.card), lineWidth: 1))
        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minX } action: { left = $0 }
    }

    /// Everyone who can carry on: in the same conversation, then in a new one.
    private var others: [Menus.Entry] {
        let same = limit.to.filter { !$0.startsNew }, new = limit.to.filter(\.startsNew)
        let item = { (account: PaneLimit.Account) in Menus.Entry.item(.init(title: account.name) { carryOn(account.id) }) }
        var entries: [Menus.Entry] = []
        if !same.isEmpty { entries += [.header(String(localized: "Continue in"))] + same.map(item) }
        if !new.isEmpty { entries += [.header(String(localized: "New conversation, from this folder's changes"))] + new.map(item) }
        return entries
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

extension DetailsRow {
    /// Each check and how it went; a failed one goes to the agent from here.
    fileprivate func checkEntries(_ checks: [CheckRun]) -> [Menus.Entry] {
        [.header(String(localized: "Checks"))] + checks.map { check in
            let look = CheckChip.look(check.state, palette: theme.palette)
            if check.state == .failed {
                return .item(.init(icon: look.icon, iconTint: look.tint, title: check.name, detail: String(localized: "Send to the agent")) { session.sendCheckFailure(pane.id, check: check.name) })
            }
            return .info(title: check.name, words: check.state == .running ? String(localized: "Running") : String(localized: "Passed"))
        }
    }
}

/// A pane's checks together: a red cross when one failed, the working mark while one runs, else a
/// green tick.
private struct CheckChip: View {
    @Environment(\.theme) private var theme
    let state: CheckState

    static func look(_ state: CheckState, palette: Palette) -> (icon: String, tint: Color) {
        switch state {
        case .failed: ("square-x", palette.red.color)
        case .running: ("square-dot", palette.blue.color)
        case .passed: ("square-check", palette.green.color)
        }
    }

    static func label(_ state: CheckState) -> String {
        switch state {
        case .failed: String(localized: "Checks, one failed")
        case .running: String(localized: "Checks, running")
        case .passed: String(localized: "Checks passed")
        }
    }

    var body: some View {
        HStack(spacing: Spacing.between) {
            if state == .running {
                Mark(state: .working)
            } else {
                let look = Self.look(state, palette: theme.palette)
                AkybaIcon(name: look.icon, size: IconSize.inline).foregroundStyle(look.tint)
            }
            Text("Checks").foregroundStyle(theme.palette.inkMuted.color).lineLimit(1)
        }
    }
}

/// A row of the choice card, as tall as an answer, its words as far in as the question's.
private struct ChoiceRowLayout: ViewModifier {
    func body(content: Content) -> some View {
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Spacing.edge)
            .padding(.vertical, Spacing.between)
            .frame(minHeight: Size.row)
    }
}

/// An answer on the choice card: a plain row, its words ink, a grey fill while pressed.
private struct ChoiceRowStyle: ButtonStyle {
    @Environment(\.theme) private var theme

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .textStyle(.body)
            .foregroundStyle(theme.palette.ink.color)
            .modifier(ChoiceRowLayout())
            .background(configuration.isPressed ? Fill.pressed : .clear)
            .contentShape(Rectangle())
    }
}
