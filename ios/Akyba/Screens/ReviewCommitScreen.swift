import SwiftUI

/// The review's turns and commits under its files, as the Mac's Turns list: each turn of the
/// author agent kept on the branch, then the commits none of them made, the work done by hand or
/// before Akyba saw the branch. A branch whose work wasn't done in Akyba's panes has commits only.
/// A commit opens its files.
struct ReviewHistory: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let review: Review

    var body: some View {
        if !review.turns.isEmpty {
            SectionLabel(text: String(localized: "Turns"), count: review.turns.count)
                .padding(.top, Spacing.between)
            VStack(spacing: 0) {
                ForEach(Array(review.turns.enumerated()), id: \.element.id) { index, turn in
                    if index > 0 { Hairline() }
                    TurnRow(turn: turn)
                }
            }
            .panel()
        }
        if !review.commits.isEmpty {
            SectionLabel(text: String(localized: "Commits"), count: review.commits.count)
                .padding(.top, Spacing.between)
            VStack(spacing: 0) {
                ForEach(Array(review.commits.enumerated()), id: \.element.id) { index, commit in
                    if index > 0 { Hairline() }
                    CommitRow(commit: commit) { model.route.append(.commit(commit.hash)) }
                }
            }
            .panel()
        }
    }
}

/// When a turn ended or a commit was made, as the Mac says it: the time today, else the day.
func reviewWhen(_ date: Date) -> String {
    Calendar.current.isDateInToday(date)
        ? date.formatted(date: .omitted, time: .shortened)
        : date.formatted(.dateTime.day().month(.abbreviated))
}

/// A turn: its number, when it ended and how many files it changed, then what it was asked.
private struct TurnRow: View {
    @Environment(\.theme) private var theme
    let turn: Review.Turn

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.chip) {
            HStack(spacing: Spacing.between) {
                Text("Turn \(turn.number)")
                    .foregroundStyle(theme.palette.ink.color)
                Text(verbatim: reviewWhen(turn.ended))
                    .foregroundStyle(theme.palette.inkFaint.color)
                Spacer(minLength: 0)
                Text(turn.files == 1 ? String(localized: "1 file") : String(localized: "\(turn.files) files"))
                    .foregroundStyle(theme.palette.inkFaint.color)
            }
            .textStyle(.secondary)
            Text(turn.asked ?? String(localized: "Asked in the terminal"))
                .textStyle(.body)
                .foregroundStyle(theme.palette.rowName())
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, Spacing.row)
        .padding(.vertical, Spacing.between + 2)
        .accessibilityElement(children: .combine)
    }
}

/// A commit: its short hash, when, its size, then its message's first line; a tap opens its files.
private struct CommitRow: View {
    @Environment(\.theme) private var theme
    let commit: Review.Commit
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: Spacing.between) {
                VStack(alignment: .leading, spacing: Spacing.chip) {
                    HStack(spacing: Spacing.between) {
                        Text(verbatim: commit.shortHash)
                            .font(.custom(theme.monoFontName, size: 12, relativeTo: .caption))
                            .foregroundStyle(theme.palette.ink.color)
                        Text(verbatim: reviewWhen(commit.time))
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                        Spacer(minLength: 0)
                        Text(commit.files == 1 ? String(localized: "1 file") : String(localized: "\(commit.files) files"))
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                        LineCounts(added: commit.added, removed: commit.removed)
                    }
                    Text(commit.subject)
                        .textStyle(.body)
                        .foregroundStyle(theme.palette.rowName())
                        .lineLimit(2)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                RowChevron()
            }
            .padding(.horizontal, Spacing.row)
            .padding(.vertical, Spacing.between + 2)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowStyle())
        .accessibilityHint(Text("Shows the files it changed"))
    }
}

/// One commit of the branch: the files it changed, each a tap from its diff in that commit.
struct ReviewCommitScreen: View {
    @Environment(\.theme) private var theme
    @Environment(ReviewScreen.Model.self) private var model
    let session: MacSession
    let hash: String

    var body: some View {
        let branch = session.reviews[model.paneID]
        let listed = branch?.commits.first { $0.hash == hash }
        let review = session.commitReview(model.paneID, commit: hash)
        let short = String(hash.prefix(7))
        VStack(spacing: 0) {
            Header(title: listed?.subject ?? short, subtitle: listed.map { "\(short) · \(reviewWhen($0.time))" } ?? short)

            if let review {
                if review.files.isEmpty {
                    Message(icon: "git-commit-horizontal", title: String(localized: "Nothing to show"), words: String(localized: "This commit changed no files, or it isn't on the branch any more.")) { EmptyView() }
                } else {
                    ScrollView {
                        VStack(spacing: 0) {
                            ForEach(Array(review.files.enumerated()), id: \.element.id) { index, file in
                                if index > 0 { Hairline() }
                                CommitFileRow(file: file) { model.open(file.path, commit: hash) }
                            }
                        }
                        .panel()
                        .padding(.horizontal, Spacing.edge)
                        .padding(.bottom, Spacing.edge)
                    }
                }
            } else {
                Message(icon: "git-commit-horizontal", title: String(localized: "Reading the commit…"), words: String(localized: "Its files are on their way from \(session.macName ?? session.mac.name).")) { EmptyView() }
            }

            if let branch { ToSendBar(review: branch) }
        }
        // A list of files, as the review's first page: a readable column on an iPad's width.
        .akybaScreen(readable: true)
        .task { session.askCommit(model.paneID, commit: hash, scope: model.scope) }
    }
}

/// A file of a commit: its name and folder, what the commit added and removed, and a way into its diff.
private struct CommitFileRow: View {
    @Environment(\.theme) private var theme
    let file: Review.File
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: Spacing.between) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(file.name)
                        .textStyle(.body)
                        .foregroundStyle(file.counted ? theme.palette.rowName() : theme.palette.inkMuted.color)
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
                LineCounts(added: file.added, removed: file.removed)
                RowChevron()
            }
            .padding(.horizontal, Spacing.row)
            .frame(minHeight: Size.row + 8)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowStyle())
    }
}
