import SwiftUI

/// To send, as the Mac's right panel has it: the comments still to go, each to take off, those
/// waiting for a busy agent apart under them ("Waits until Claude finishes"), then those it was
/// given, who they go to, and the one button that sends them all to the pane's agent as one message.
struct ReviewToSendSheet: View {
    @Environment(\.theme) private var theme
    let review: Review?
    let agent: Agent?
    let paneName: String
    let remove: (Review.Comment) -> Void
    let send: () -> Void

    var body: some View {
        let (queued, waiting, sent) = review?.toSendGroups ?? ([], [], [])
        VStack(alignment: .leading, spacing: Spacing.between) {
            SectionLabel(text: String(localized: "To send"), count: queued.count)

            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.between) {
                    if !queued.isEmpty { rows(queued) }
                    // Sent, waiting for the agent to be idle: apart from what's still to send.
                    if !waiting.isEmpty {
                        SectionLabel(text: String(localized: "Waiting"), count: waiting.count)
                            .padding(.top, queued.isEmpty ? 0 : Spacing.between)
                        rows(waiting)
                    }
                    if !sent.isEmpty {
                        SectionLabel(text: String(localized: "Sent"), count: sent.count)
                            .padding(.top, queued.isEmpty && waiting.isEmpty ? 0 : Spacing.between)
                        rows(sent)
                    }
                }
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
    /// Comments in a panel, a hairline between each.
    fileprivate func rows(_ comments: [Review.Comment]) -> some View {
        VStack(spacing: 0) {
            ForEach(Array(comments.enumerated()), id: \.element.id) { index, comment in
                if index > 0 { Hairline() }
                Row(comment: comment, remove: remove)
            }
        }
        .panel()
    }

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
