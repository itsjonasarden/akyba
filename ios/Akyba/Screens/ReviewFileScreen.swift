import SwiftUI

/// One file of a review: its diff, a tap on a line to comment on it, the comments and the second
/// agent's findings under the lines they're about, and a tick for the whole file.
struct ReviewFileScreen: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let session: MacSession
    let path: String
    /// The commit whose change to the file is shown, rather than the review's scope.
    var commit: String?

    var body: some View {
        let review = session.reviews[model.paneID]
        let file = review?.files.first { $0.path == path }
        let diff = session.diff(model.paneID, path: path, scope: model.scope, commit: commit)
        let folder = (path as NSString).deletingLastPathComponent
        VStack(spacing: 0) {
            Header(title: (path as NSString).lastPathComponent, subtitle: subtitle(folder: folder)) {
                if let file {
                    Button { model.toggle(file, session: session) } label: {
                        ReviewTick(reviewed: file.reviewed)
                            .frame(width: Size.target, height: Size.target)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(file.reviewed ? "Reviewed" : "Mark reviewed"))
                }
            }

            ScrollView {
                VStack(spacing: 0) {
                    FileNotes(review: review, path: path, shown: diff.map(Self.shownLines) ?? [], session: session)

                    if let diff {
                        DiffBody(diff: diff, review: review, session: session)
                    } else {
                        Text("Reading the diff…")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(Spacing.row)
                    }
                }
                .panel()
                .padding(.horizontal, Spacing.edge)
                .padding(.bottom, Spacing.edge)
            }
            .scrollDismissesKeyboard(.interactively)

            if let review { ToSendBar(review: review) }
        }
        // In the review's column on an iPad, so its header and To send stay where the files' were.
        .akybaScreen(readable: true)
        .task(id: model.scope) { session.askDiff(model.paneID, path: path, scope: model.scope, commit: commit) }
    }

    /// Its folder, and in a commit the commit's short hash.
    private func subtitle(folder: String) -> String? {
        let parts = [folder.isEmpty ? nil : folder, commit.map { String($0.prefix(7)) }].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    /// The new side's line numbers the diff shows, so a finding elsewhere in the file shows above it.
    private static func shownLines(_ diff: FileDiff) -> Set<Int> {
        Set(diff.hunks.flatMap(\.lines).compactMap(\.new))
    }
}

/// What's about the file but not one of the lines shown: comments on the whole file, findings on
/// lines the diff doesn't show, and a way to comment on the whole file.
private struct FileNotes: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let review: Review?
    let path: String
    let shown: Set<Int>
    let session: MacSession

    var body: some View {
        let whole = ReviewScreen.Model.Place(path: path, line: nil)
        let comments = review?.comments(on: path).filter { $0.anchor != .lines } ?? []
        let findings = review?.findings(on: path).filter { !shown.contains($0.line) } ?? []
        VStack(spacing: Spacing.between) {
            ForEach(comments) { CommentCard(comment: $0, session: session) }

            ForEach(findings) { FindingCard(finding: $0, session: session, elsewhere: true) }

            if model.commenting == whole {
                ReviewComposer(place: whole, session: session)
            } else {
                Button { model.startComment(at: whole) } label: {
                    HStack(spacing: Spacing.iconGap) {
                        AkybaIcon(name: "message-square", size: IconSize.inline)
                        Text("Comment on the whole file")
                    }
                }
                .buttonStyle(.akybaQuiet)
                // The quiet button's own inset would put its icon past the cards' left edge.
                .padding(.leading, -Spacing.row)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(Spacing.row)
        Hairline()
    }
}

/// The diff, hunk by hunk, each line tappable, with what's said about a line under it.
private struct DiffBody: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let diff: FileDiff
    let review: Review?
    let session: MacSession

    var body: some View {
        if diff.binary {
            Text("A binary file: there are no lines to read here.")
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(Spacing.row)
        } else {
            VStack(spacing: 0) {
                ForEach(Array(diff.hunks.enumerated()), id: \.offset) { _, hunk in
                    HunkHeader(header: hunk.header)
                    ForEach(Array(hunk.lines.enumerated()), id: \.offset) { _, line in
                        let place = Self.place(of: line, in: diff.path)
                        DiffRow(line: line, chosen: model.commenting == place) { model.startComment(at: place) }
                        Notes(line: line, place: place, review: review, session: session)
                    }
                }
                if diff.truncated {
                    Text("The rest of this file's changes are too long to show here.")
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkFaint.color)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(Spacing.row)
                }
            }
            .padding(.bottom, Spacing.chip)
        }
    }

    /// Where a comment on `line` points: its new number, or its old one for a removed line.
    static func place(of line: FileDiff.Line, in path: String) -> ReviewScreen.Model.Place {
        line.kind == .removed
            ? .init(path: path, line: line.old, removed: true)
            : .init(path: path, line: line.new)
    }
}

/// The function a hunk is in, as git names it, or its line numbers.
private struct HunkHeader: View {
    @Environment(\.theme) private var theme
    let header: String

    var body: some View {
        let parts = header.components(separatedBy: "@@")
        let context = parts.count > 2 ? parts[2].trimmingCharacters(in: .whitespaces) : ""
        Group {
            if !context.isEmpty {
                Text(verbatim: context).font(.custom(theme.monoFontName, size: 12, relativeTo: .caption))
            } else if Self.startsAtTop(header) {
                // A hunk from the first line has no function around it, as the Mac says.
                Text("Top of the file").textStyle(.secondary)
            } else {
                Text(verbatim: header).font(.custom(theme.monoFontName, size: 12, relativeTo: .caption))
            }
        }
            .foregroundStyle(theme.palette.inkMuted.color)
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Spacing.between)
            .padding(.vertical, Spacing.chip + 2)
            .background(Color.tone(Tone.faint))
    }

    /// Whether the hunk's new side starts at the file's first line (or the file is new).
    private static func startsAtTop(_ header: String) -> Bool {
        guard let plus = header.split(separator: " ").first(where: { $0.hasPrefix("+") }) else { return false }
        let start = plus.dropFirst().split(separator: ",").first.flatMap { Int($0) }
        return start == 1 || start == 0
    }
}

/// One line of the diff: its numbers on each side, + or −, the code wrapped to the width. The
/// added and removed lines' tints run the card's whole width, as on the Mac.
private struct DiffRow: View {
    @Environment(\.theme) private var theme
    @Environment(\.colorScheme) private var scheme
    let line: FileDiff.Line
    let chosen: Bool
    let comment: () -> Void

    var body: some View {
        let tint = scheme == .dark ? 0.12 : 0.18
        let (mark, markColor, fill): (String, Color, Color) = switch line.kind {
        case .added: ("+", theme.palette.termGreen.color, theme.palette.termGreen.color.opacity(tint))
        case .removed: ("−", theme.palette.red.color, theme.palette.termRed.color.opacity(tint))
        case .context: (" ", theme.palette.inkFaint.color, .clear)
        }
        Button(action: comment) {
            HStack(alignment: .firstTextBaseline, spacing: 0) {
                Text(verbatim: line.old.map(String.init) ?? "")
                    .foregroundStyle(theme.palette.inkFaint.color)
                    .frame(width: DiffGutter.number, alignment: .trailing)
                Text(verbatim: line.new.map(String.init) ?? "")
                    .foregroundStyle(theme.palette.inkFaint.color)
                    .frame(width: DiffGutter.number, alignment: .trailing)
                Text(verbatim: mark)
                    .foregroundStyle(markColor)
                    .frame(width: DiffGutter.mark)
                Text(verbatim: line.text.isEmpty ? " " : line.text)
                    .foregroundStyle(line.kind == .context ? theme.palette.inkMuted.color : theme.palette.ink.color)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .font(.custom(theme.monoFontName, size: 12, relativeTo: .caption))
            .padding(.trailing, Spacing.between)
            .padding(.vertical, 2)
            .background(fill)
            .overlay(alignment: .leading) {
                if chosen { Rectangle().fill(theme.palette.ink.color).frame(width: 2) }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(RowStyle())
        .accessibilityLabel(Text(Self.spoken(line)))
        .accessibilityHint(Text("Comments on this line"))
    }

    private static func spoken(_ line: FileDiff.Line) -> String {
        switch line.kind {
        case .added: String(localized: "Added line \(line.new ?? 0): \(line.text)")
        case .removed: String(localized: "Removed line \(line.old ?? 0): \(line.text)")
        case .context: String(localized: "Line \(line.new ?? 0): \(line.text)")
        }
    }
}

/// How wide the diff's columns before the code are: room for four digits each side, then the mark.
private enum DiffGutter {
    static let number: CGFloat = 32
    static let mark: CGFloat = 20
    /// Where the code starts, which is where what's said about a line starts too.
    static var code: CGFloat { number * 2 + mark }
}

/// What's said about one line, under it: its comments, the findings on it, and the box to write in
/// while it's the one being commented on. Indented to the code, with the card's own padding at the
/// right.
private struct Notes: View {
    @Environment(ReviewScreen.Model.self) private var model
    let line: FileDiff.Line
    let place: ReviewScreen.Model.Place
    let review: Review?
    let session: MacSession

    var body: some View {
        let comments = review?.comments(on: place.path).filter { $0.anchor == .lines && $0.removed == place.removed && ($0.end ?? $0.line) == place.line } ?? []
        let findings = line.kind == .removed ? [] : review?.findings(on: place.path).filter { $0.line == line.new } ?? []
        let writing = model.commenting == place
        if !comments.isEmpty || !findings.isEmpty || writing {
            VStack(spacing: Spacing.between) {
                ForEach(comments) { CommentCard(comment: $0, session: session) }
                ForEach(findings) { FindingCard(finding: $0, session: session) }
                if writing { ReviewComposer(place: place, session: session) }
            }
            .padding(.leading, DiffGutter.code)
            .padding(.trailing, Spacing.row)
            .padding(.vertical, Spacing.between)
        }
    }
}

/// A comment, as the Mac draws it in the diff: who wrote it, its words, then where it stands on a
/// line of its own, so a narrow card never cuts it; one in To send can be taken off.
private struct CommentCard: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let comment: Review.Comment
    let session: MacSession

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.chip) {
            CommentAuthor(comment: comment)
            Text(comment.text)
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkBody.color)
                .frame(maxWidth: .infinity, alignment: .leading)
            HStack(spacing: Spacing.edge) {
                Text(comment.deliveryWords)
                    .foregroundStyle(theme.palette.inkFaint.color)
                if comment.delivery == .queued {
                    Button(String(localized: "Take it off")) { model.remove(comment, session: session) }
                        .buttonStyle(ReviewWordStyle())
                }
            }
            .textStyle(.secondary)
            .padding(.top, Spacing.chip)
        }
        .padding(Spacing.row)
        .background(Color.tone(Tone.faint))
    }
}

/// An action in a card, in quiet words as the Mac's: muted, no box, a finger's height to tap
/// while it takes only its words' room in the card.
private struct ReviewWordStyle: ButtonStyle {
    @Environment(\.theme) private var theme

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .buttonTextStyle(.secondary)
            .foregroundStyle(configuration.isPressed ? theme.palette.ink.color : theme.palette.inkMuted.color)
            .fixedSize()
            // Grown to a touch target and pulled back, so the words line up with the card's.
            .padding(.vertical, Self.reach)
            .padding(.horizontal, Spacing.between)
            .contentShape(Rectangle())
            .padding(.vertical, -Self.reach)
            .padding(.horizontal, -Spacing.between)
            .sensoryFeedback(.selection, trigger: configuration.isPressed) { _, pressed in pressed }
    }

    /// Above and below the words: a line of secondary text and this on each side are more than a
    /// touch target, and less than the room to the next line a finger could mean.
    private static let reach = Spacing.edge
}

/// Who wrote a comment: you, a reviewer on GitHub, or a second agent's review, with its icon.
struct CommentAuthor: View {
    @Environment(\.theme) private var theme
    let comment: Review.Comment

    var body: some View {
        let agent = comment.by.flatMap(Agent.init(rawValue:))
        let (icon, words): (String, String) = switch comment.author {
        case .you: ("users", String(localized: "You"))
        case .github: ("git-pull-request", String(localized: "\(comment.by ?? "") on GitHub"))
        case .finding: (agent?.icon ?? "bot", String(localized: "\(agent?.displayName ?? String(localized: "Agent")) review"))
        }
        HStack(spacing: Spacing.between) {
            AkybaIcon(name: icon, size: IconSize.inline)
                .foregroundStyle(theme.palette.inkMuted.color)
            Text(words)
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.ink.color)
                .lineLimit(1)
        }
    }
}

extension Review.Comment {
    /// Where it stands, in a few faint words.
    var deliveryWords: String {
        switch delivery {
        case .queued: String(localized: "In To send")
        case .waiting: to.map { String(localized: "Waits until \($0.shortName) finishes") } ?? String(localized: "Waiting for the agent")
        case .sent: to.map { String(localized: "Sent to \($0.shortName)") } ?? String(localized: "Sent")
        case .addressed: String(localized: "Addressed")
        }
    }
}

/// A finding, as the Mac draws it in the diff: the reviewer, its severity and how sure it is, what
/// goes wrong and how; then Send to agent or Dismiss in quiet words, with a reason if you like.
private struct FindingCard: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let finding: Review.Finding
    let session: MacSession
    /// On a line the diff doesn't show: it says which.
    var elsewhere = false

    var body: some View {
        @Bindable var model = model
        VStack(alignment: .leading, spacing: Spacing.between) {
            // On one line when it fits, as the Mac's; on a narrow card the severity goes under the
            // reviewer rather than being cut.
            ViewThatFits(in: .horizontal) {
                HStack(spacing: Spacing.between) {
                    reviewer
                    weight
                }
                VStack(alignment: .leading, spacing: Spacing.chip) {
                    reviewer
                    weight
                }
            }
            .textStyle(.secondary)

            VStack(alignment: .leading, spacing: Spacing.chip) {
                Text(finding.headline)
                    .textStyle(.body)
                    .foregroundStyle(theme.palette.ink.color)
                Text(finding.scenario)
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkMuted.color)
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            Group {
                if finding.state == .queued {
                    Text("In To send")
                        .foregroundStyle(theme.palette.inkFaint.color)
                } else if model.dismissing == finding.id {
                    VStack(alignment: .leading, spacing: Spacing.between) {
                        Field(text: $model.reason, prompt: String(localized: "Why, if you like"))
                            .submitLabel(.done)
                            .onSubmit { model.dismiss(finding, session: session) }
                        HStack(spacing: Spacing.edge) {
                            Button(String(localized: "Cancel")) { model.dismissing = nil }
                                .buttonStyle(ReviewWordStyle())
                            Button(String(localized: "Dismiss")) { model.dismiss(finding, session: session) }
                                .buttonStyle(ReviewWordStyle())
                        }
                    }
                } else {
                    HStack(spacing: Spacing.edge) {
                        Button(String(localized: "Send to agent")) { model.send(finding, session: session) }
                            .buttonStyle(ReviewWordStyle())
                        Button(String(localized: "Dismiss")) { model.startDismissing(finding) }
                            .buttonStyle(ReviewWordStyle())
                    }
                }
            }
            .textStyle(.secondary)
            .padding(.top, Spacing.chip)
        }
        .padding(Spacing.row)
        .background(Color.tone(Tone.faint))
        .overlay(alignment: .leading) {
            Rectangle()
                .fill(finding.severity == .high ? theme.palette.red.color : theme.palette.inkFaint.color)
                .frame(width: 2)
        }
    }

    /// Who found it.
    private var reviewer: some View {
        HStack(spacing: Spacing.between) {
            AkybaIcon(name: finding.agent?.icon ?? "bot", size: IconSize.inline)
                .foregroundStyle(theme.palette.inkMuted.color)
            Text(String(localized: "\(finding.agent?.displayName ?? String(localized: "Agent")) review"))
                .foregroundStyle(theme.palette.inkMuted.color)
        }
        .fixedSize()
    }

    /// How bad and how sure, and the line when the diff doesn't show it.
    private var weight: some View {
        HStack(spacing: Spacing.between) {
            FindingMark(severity: finding.severity)
            Text(finding.severity.words)
                .foregroundStyle(theme.palette.ink.color)
            Text(finding.confidence == .proven ? String(localized: "Proven") : String(localized: "Worth checking"))
                .foregroundStyle(theme.palette.inkFaint.color)
            if elsewhere {
                Text(String(localized: "Line \(finding.line)"))
                    .foregroundStyle(theme.palette.inkFaint.color)
            }
        }
        .fixedSize()
    }
}

/// The box a comment is written in, with where it goes and the way to put it in To send.
private struct ReviewComposer: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    @FocusState private var writing: Bool
    let place: ReviewScreen.Model.Place
    let session: MacSession

    var body: some View {
        @Bindable var model = model
        VStack(alignment: .leading, spacing: Spacing.between) {
            TextField(text: $model.draft, prompt: Text(prompt).foregroundStyle(theme.palette.inkMuted.color), axis: .vertical) { Text(prompt) }
                .lineLimit(1...6)
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.ink.color)
                .focused($writing)
                .padding(.horizontal, Spacing.row)
                .padding(.vertical, Spacing.between + 2)
                .frame(minHeight: Size.button)
                .background(Fill.field, in: Rectangle())

            HStack(spacing: Spacing.between) {
                Button(String(localized: "Add to To send")) { model.addComment(session) }
                    .buttonStyle(ChromeButtonStyle(kind: .compact, accent: true))
                    .disabled(model.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                Button(String(localized: "Cancel")) { model.cancelComment() }
                    .buttonStyle(.akybaQuiet)
            }
        }
        .onAppear { writing = true }
    }

    private var prompt: String {
        guard let line = place.line else { return String(localized: "Comment on the whole file") }
        return place.removed ? String(localized: "Comment on removed line \(line)") : String(localized: "Comment on line \(line)")
    }
}
