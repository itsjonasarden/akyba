import SwiftUI

/// To send, as the Mac's right panel has it: the comments waiting to go, each to take off, who
/// they go to, and the one button that sends them all to the pane's agent as one message.
struct ReviewToSendSheet: View {
    @Environment(\.theme) private var theme
    let review: Review?
    let agent: Agent?
    let paneName: String
    let remove: (Review.Comment) -> Void
    let send: () -> Void

    var body: some View {
        let queued = review?.toSend ?? []
        let waiting = review?.comments.filter { $0.delivery == .waiting } ?? []
        VStack(alignment: .leading, spacing: Spacing.between) {
            SectionLabel(text: String(localized: "To send"), count: queued.count)

            ScrollView {
                VStack(spacing: 0) {
                    ForEach(Array((queued + waiting).enumerated()), id: \.element.id) { index, comment in
                        if index > 0 { Hairline() }
                        Row(comment: comment, remove: remove)
                    }
                }
                .panel()
            }
            .scrollBounceBehavior(.basedOnSize)

            if queued.isEmpty && waiting.isEmpty {
                Text("Nothing to send. Tap a line of a file to comment on it.")
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkFaint.color)
            }

            if let agent {
                Text(String(localized: "To \(agent.displayName) in \(paneName), once it's idle"))
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkMuted.color)
                    .padding(.top, Spacing.between)
            }

            Button(queued.count == 1 ? String(localized: "Send 1 to agent") : String(localized: "Send \(queued.count) to agent"), action: send)
                .buttonStyle(.akybaPrimary)
                .disabled(queued.isEmpty || agent == nil)
        }
        .padding(Spacing.edge)
    }
}

extension ReviewToSendSheet {
    /// One comment: who and where, its words, and × while it can still be taken off.
    fileprivate struct Row: View {
        @Environment(\.theme) private var theme
        let comment: Review.Comment
        let remove: (Review.Comment) -> Void

        var body: some View {
            HStack(alignment: .top, spacing: Spacing.between) {
                VStack(alignment: .leading, spacing: Spacing.chip) {
                    HStack(spacing: Spacing.between) {
                        CommentAuthor(comment: comment)
                        Text(comment.delivery == .queued ? comment.place : comment.deliveryWords)
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                            .lineLimit(1)
                    }
                    Text(comment.text)
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkBody.color)
                        .lineLimit(4)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                if comment.delivery == .queued {
                    IconButton(icon: "x", label: String(localized: "Take it out of To send")) { remove(comment) }
                        .padding(.vertical, -Spacing.row)
                        .padding(.trailing, -Spacing.row)
                }
            }
            .padding(Spacing.row)
        }
    }
}
