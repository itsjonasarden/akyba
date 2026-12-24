import SwiftUI

/// A pane's branch as a review, as the Mac's Review page has it: what it goes into, the lines of
/// code left to read, its files to tick (tests and generated files folded away), the agent's turns
/// and the commits none of them made (each commit's diff a tap away), each file's diff to comment on
/// line by line with the second agent's findings in it, and To send, which goes to the pane's agent
/// as one message.
struct ReviewScreen: View {
    @Environment(\.theme) private var theme
    @Environment(\.scenePhase) private var scenePhase
    @State private var model: Model
    let session: MacSession

    init(session: MacSession, paneID: String) {
        self.session = session
        _model = State(initialValue: Model(paneID: paneID))
    }

    var body: some View {
        @Bindable var model = model
        NavigationStack(path: $model.route) {
            ReviewFiles(session: session)
                .navigationDestination(for: Model.Route.self) { route in
                    switch route {
                    case .file(let path, let commit): ReviewFileScreen(session: session, path: path, commit: commit)
                    case .commit(let hash): ReviewCommitScreen(session: session, hash: hash)
                    }
                }
        }
        .environment(model)
        .akybaSheet(isPresented: $model.showsToSend) {
            ReviewToSendSheet(review: session.reviews[model.paneID], agent: session.pane(model.paneID)?.agent, paneName: session.pane(model.paneID)?.name ?? "") {
                model.remove($0, session: session)
            } send: {
                model.sendAll(session)
            }
        }
        .menuHost()
        .task {
            model.read(session)
            #if DEBUG
            try? await Task.sleep(for: .seconds(1))
            let first = session.reviews[model.paneID]?.codeFiles.first?.path
            switch Scripted.opensReview {
            case "diff": if let first { model.open(first) }
            case "comment":
                if let first {
                    model.open(first)
                    model.startComment(at: .init(path: first, line: 5))
                }
            case "commit": if let hash = session.reviews[model.paneID]?.commits.first?.hash { model.route = [.commit(hash)] }
            case "send": model.showsToSend = true
            default: break
            }
            #endif
        }
        // The agent may have changed the branch while the phone was away.
        .onChange(of: scenePhase) { _, phase in if phase == .active { model.read(session) } }
    }
}

/// The review's first page: the header, the scope and lines left, the files.
private struct ReviewFiles: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let session: MacSession

    var body: some View {
        let review = session.reviews[model.paneID]
        VStack(spacing: 0) {
            Header(closes: true, title: title(review), subtitle: review.map { "\($0.branch) → \($0.base)" })

            if let review {
                ReviewSummary(review: review, session: session)
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.between)

                if review.files.isEmpty && review.turns.isEmpty && review.commits.isEmpty {
                    Message(icon: "diff", title: String(localized: "Nothing to review"), words: emptyWords(review.scope)) { EmptyView() }
                } else {
                    ScrollView {
                        VStack(spacing: Spacing.between) {
                            if !review.files.isEmpty { FileList(review: review, session: session) }
                            ReviewHistory(review: review)
                        }
                        .padding(.horizontal, Spacing.edge)
                        .padding(.bottom, Spacing.edge)
                    }
                }

                ToSendBar(review: review)
            } else {
                Message(icon: "diff", title: String(localized: "Reading the review…"), words: String(localized: "The branch's changes are on their way from \(session.macName ?? session.mac.name).")) { EmptyView() }
            }
        }
        .akybaScreen()
    }

    private func title(_ review: Review?) -> String {
        guard let number = review?.pullRequest else { return String(localized: "Review") }
        return String(localized: "Review #\(number)")
    }

    private func emptyWords(_ scope: ChangeScope) -> String {
        switch scope {
        case .lastTurn: String(localized: "No turn of the agent's is kept on this branch yet.")
        case .sinceLastLooked: String(localized: "Nothing changed since you last looked, or you haven't marked it looked at yet.")
        case .uncommitted: String(localized: "Everything on this branch is committed.")
        case .branch: String(localized: "This branch has no changes yet.")
        }
    }
}

/// The scope to read at, and how many lines of code are left to read.
private struct ReviewSummary: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let review: Review
    let session: MacSession

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.between) {
            HStack(spacing: Spacing.between) {
                MenuButton(edge: .leading, testName: "scope", accessibilityLabel: String(localized: "Scope")) {
                    ChangeScope.allCases.map { scope in
                        .item(.init(title: scope.reviewWords, checked: scope == model.scope) { model.choose(scope, session: session) })
                    }
                } label: {
                    HStack(spacing: Spacing.iconGap) {
                        Text(model.scope.reviewWords)
                            .buttonTextStyle(.secondary)
                            .foregroundStyle(theme.palette.ink.color)
                            .lineLimit(1)
                        AkybaIcon(name: "chevron-down", size: IconSize.inline)
                            .foregroundStyle(theme.palette.inkMuted.color)
                    }
                    .padding(.horizontal, Spacing.row)
                    .frame(minHeight: Size.compactButton)
                    .background(Rectangle().fill(Fill.field))
                    .overlay(Rectangle().strokeBorder(Color.tone(Line.control), lineWidth: 1))
                    .contentShape(Rectangle())
                }

                Spacer(minLength: 0)

                LinesLeft(left: review.left, total: review.total)
            }

            LinesBar(left: review.left, total: review.total)
        }
        .framesScreen()
    }
}

/// "14 lines left of 23", as the foot of the Mac's sidebar.
private struct LinesLeft: View {
    @Environment(\.theme) private var theme
    let left: Int
    let total: Int

    var body: some View {
        HStack(spacing: Spacing.chip) {
            Text(left == 1 ? String(localized: "1 line") : String(localized: "\(left) lines"))
                .foregroundStyle(theme.palette.ink.color)
            Text(String(localized: "left of \(total)"))
                .foregroundStyle(theme.palette.inkMuted.color)
        }
        .textStyle(.secondary)
        .accessibilityElement(children: .combine)
    }
}

/// How much is read, as the Mac's row of dashes: one dash a twentieth of the lines.
private struct LinesBar: View {
    @Environment(\.theme) private var theme
    let left: Int
    let total: Int

    var body: some View {
        let read = total == 0 ? Constants.dashes : Int((Double(total - left) / Double(total) * Double(Constants.dashes)).rounded(.down))
        HStack(spacing: Spacing.chip) {
            ForEach(0..<Constants.dashes, id: \.self) { index in
                Rectangle()
                    .fill(index < read ? theme.palette.inkMuted.color : Color.tone(Tone.edge))
                    .frame(height: Constants.height)
            }
        }
        .accessibilityHidden(true)
    }

    private enum Constants {
        /// As many dashes as the Mac's sidebar draws.
        static let dashes = 20
        /// A hairline you can still see filled.
        static let height: CGFloat = 3
    }
}

/// The files in one card: code first, then the tests, generated files and lock files folded under
/// one row.
private struct FileList: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let review: Review
    let session: MacSession

    var body: some View {
        VStack(spacing: 0) {
            ForEach(Array(review.codeFiles.enumerated()), id: \.element.id) { index, file in
                if index > 0 { Hairline() }
                FileRow(file: file, findings: review.findings(on: file.path), comments: review.comments(on: file.path).count, session: session)
            }
            if !review.foldedFiles.isEmpty {
                if !review.codeFiles.isEmpty { Hairline() }
                FoldedRow(count: review.foldedFiles.count, lines: review.foldedFiles.reduce(0) { $0 + $1.added + $1.removed })
                if model.showsFolded {
                    ForEach(review.foldedFiles) { file in
                        Hairline()
                        FileRow(file: file, findings: review.findings(on: file.path), comments: review.comments(on: file.path).count, session: session)
                    }
                }
            }
        }
        .panel()
    }
}

/// A file: its tick, its name and folder, what it adds and removes, the findings in it, and a way
/// into its diff.
private struct FileRow: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let file: Review.File
    let findings: [Review.Finding]
    let comments: Int
    let session: MacSession

    var body: some View {
        HStack(spacing: 0) {
            Button { model.toggle(file, session: session) } label: {
                ReviewTick(reviewed: file.reviewed)
                    .frame(width: Size.target, height: Size.target)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .padding(.leading, Spacing.row - (Size.target - IconSize.control) / 2)
            .accessibilityLabel(Text(file.reviewed ? "Reviewed" : "Not reviewed"))
            .accessibilityHint(Text("Ticks \(file.name) as reviewed"))

            Button { model.open(file.path) } label: {
                HStack(spacing: Spacing.between) {
                    VStack(alignment: .leading, spacing: 0) {
                        Text(file.name)
                            .textStyle(.body)
                            .foregroundStyle(file.reviewed ? theme.palette.inkMuted.color : theme.palette.rowName())
                            .lineLimit(1)
                        if let folder = file.folder {
                            Text(folder)
                                .textStyle(.secondary)
                                .foregroundStyle(theme.palette.inkFaint.color)
                                .lineLimit(1)
                                .truncationMode(.head)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)

                    if let worst = findings.map(\.severity).min(by: { $0.rank < $1.rank }) {
                        FindingMark(severity: worst, count: findings.count)
                    }
                    if comments > 0 {
                        HStack(spacing: Spacing.chip) {
                            AkybaIcon(name: "message-square", size: IconSize.inline)
                            Text(verbatim: String(comments))
                        }
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .accessibilityLabel(Text("\(comments) comments"))
                    }
                    LineCounts(added: file.added, removed: file.removed)
                    RowChevron()
                }
                .padding(.leading, Spacing.between - (Size.target - IconSize.control) / 2)
                .padding(.trailing, Spacing.row)
                .frame(minHeight: Size.row + 8)
                .contentShape(Rectangle())
            }
            .buttonStyle(RowStyle())
        }
    }
}

/// The tests, generated files and lock files, folded: how many, and that they aren't counted.
private struct FoldedRow: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let count: Int
    let lines: Int

    var body: some View {
        Button { model.showsFolded.toggle() } label: {
            HStack(spacing: Spacing.iconGap) {
                AkybaIcon(name: model.showsFolded ? "chevron-down" : "chevron-right", size: IconSize.inline)
                    .foregroundStyle(theme.palette.inkMuted.color)
                Text("Tests and generated")
                    .textStyle(.body)
                    .foregroundStyle(theme.palette.rowName())
                Text(count == 1 ? String(localized: "1 file, not counted") : String(localized: "\(count) files, not counted"))
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkFaint.color)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(verbatim: String(lines))
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkFaint.color)
            }
            .padding(.horizontal, Spacing.row)
            .frame(minHeight: Size.row)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowStyle())
        .accessibilityValue(Text(model.showsFolded ? "Shown" : "Folded"))
    }
}

/// "+9 −2" in the diff's green and red, as the Mac's sidebar.
struct LineCounts: View {
    @Environment(\.theme) private var theme
    let added: Int
    let removed: Int

    var body: some View {
        HStack(spacing: Spacing.chip) {
            if added > 0 { Text(verbatim: "+\(added)").foregroundStyle(theme.palette.termGreen.color) }
            if removed > 0 { Text(verbatim: "−\(removed)").foregroundStyle(theme.palette.red.color) }
        }
        .font(.custom(theme.monoFontName, size: 12, relativeTo: .caption))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text("\(added) added, \(removed) removed"))
    }
}

/// A finding's severity as the Mac marks it: a square, red for high, grey otherwise, with how many.
struct FindingMark: View {
    @Environment(\.theme) private var theme
    let severity: Review.Finding.Severity
    var count: Int?

    var body: some View {
        HStack(spacing: Spacing.chip) {
            Rectangle()
                .fill(severity == .high ? theme.palette.red.color : theme.palette.inkMuted.color)
                .frame(width: Size.fileMark, height: Size.fileMark)
            if let count {
                Text(verbatim: String(count))
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkMuted.color)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(count.map { "\($0) findings" } ?? severity.words))
    }
}

/// To send at the foot of the screen, while it holds anything: what's in it, and a way to send it.
struct ToSendBar: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let review: Review

    var body: some View {
        let queued = review.toSend.count
        let waiting = review.comments.filter { $0.delivery == .waiting }.count
        if queued > 0 || waiting > 0 {
            Button { model.showsToSend = true } label: {
                HStack(spacing: Spacing.iconGap) {
                    AkybaIcon(name: "send", size: IconSize.inline)
                    Text(queued > 0 ? String(localized: "To send \(queued)") : String(localized: "Waiting for the agent"))
                }
            }
            .buttonStyle(ChromeButtonStyle(kind: queued > 0 ? .primary : .normal))
            .padding(.horizontal, Spacing.edge)
            .padding(.vertical, Spacing.between)
            .framesScreen()
        }
    }
}

extension Review.Finding.Severity {
    /// Highest first.
    var rank: Int {
        switch self {
        case .high: 0
        case .medium: 1
        case .low: 2
        }
    }

    var words: String {
        switch self {
        case .high: String(localized: "High")
        case .medium: String(localized: "Medium")
        case .low: String(localized: "Low")
        }
    }
}

/// A file's tick, as the Mac's sidebar draws it: an empty square, or a ticked one in ink.
struct ReviewTick: View {
    @Environment(\.theme) private var theme
    let reviewed: Bool

    var body: some View {
        if reviewed {
            AkybaIcon(name: "square-check", size: IconSize.control)
                .foregroundStyle(theme.palette.ink.color)
        } else {
            // The icon's square is 18 of its 24 units, drawn with its 2-unit line.
            Rectangle()
                .strokeBorder(theme.palette.inkMuted.color, lineWidth: 1.5)
                .frame(width: IconSize.control * 0.75, height: IconSize.control * 0.75)
                .frame(width: IconSize.control, height: IconSize.control)
        }
    }
}
