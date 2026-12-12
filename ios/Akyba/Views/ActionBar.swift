import SwiftUI

/// What the pane's agent waits for, with what answers it: Allow or Don't allow for a permission,
/// Fix CI for failed checks, Send to agent for review comments.
struct ActionBar: View {
    @Environment(\.theme) private var theme
    let pane: Pane
    let answer: (Bool) -> Void
    let fixCI: () -> Void
    let sendReviewComments: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Space.step3) {
            if let waiting = pane.waiting, waiting.kind == .permission {
                WaitingRow(text: waiting.text, tint: theme.palette.statusNeedsYou.color)

                HStack(spacing: Space.step3) {
                    BarButton(title: String(localized: "Don't allow"), primary: false) { answer(false) }

                    BarButton(title: String(localized: "Allow"), primary: true) { answer(true) }
                }
            } else if let waiting = pane.waiting, waiting.kind == .question {
                WaitingRow(text: waiting.text, tint: theme.palette.statusNeedsYou.color)
            }

            if pane.details.pullRequest?.checks == .failed {
                HStack {
                    WaitingRow(text: String(localized: "Checks failed on the pull request."), tint: theme.palette.red.color)

                    BarButton(title: String(localized: "Fix CI"), primary: false, action: fixCI)
                }
            }

            if pane.details.reviewComments > 0 {
                HStack {
                    WaitingRow(text: String(localized: "\(pane.details.reviewComments) review comments open."), tint: theme.palette.inkMuted.color)

                    BarButton(title: String(localized: "Send to agent"), primary: false, action: sendReviewComments)
                }
            }
        }
        .padding(Space.step4)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(theme.palette.surfaceRaised.color)
    }

    /// Whether there's anything to show.
    static func shows(for pane: Pane) -> Bool {
        pane.waiting.map { $0.kind == .permission || $0.kind == .question } == true
            || pane.details.pullRequest?.checks == .failed
            || pane.details.reviewComments > 0
    }
}

private struct WaitingRow: View {
    @Environment(\.theme) private var theme
    let text: String
    let tint: Color

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Space.step2) {
            Rectangle()
                .fill(tint)
                .frame(width: 3, height: 14)

            Text(text)
                .textStyle(.body)
                .foregroundStyle(theme.palette.ink.color)
                .lineLimit(3)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A button in the bar: words saying what happens; the primary one in the accent.
struct BarButton: View {
    @Environment(\.theme) private var theme
    let title: String
    let primary: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .textStyle(.name)
                .frame(maxWidth: primary ? .infinity : nil)
                .padding(.horizontal, Space.step5)
                .frame(height: 40)
                .foregroundStyle(primary ? theme.palette.inkOnAccent.color : theme.palette.ink.color)
                .background(
                    primary ? theme.palette.blueVivid.color : theme.palette.control.color,
                    in: RoundedRectangle(cornerRadius: theme.corner(Radius.sm))
                )
        }
        .buttonStyle(.plain)
    }
}
