import SwiftUI

/// What the Mac shows beside a pane: its ticket, pull request, preview and checks. Each opens
/// what it names.
struct DetailChips: View {
    @Environment(\.theme) private var theme
    @Environment(\.openURL) private var openURL
    let details: Details

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: Space.step2) {
                if let ticket = details.ticket {
                    Chip(icon: "ticket", text: "\(ticket.key) · \(ticket.status)", tint: nil) {
                        openURL(ticket.url)
                    }
                }

                if let pullRequest = details.pullRequest {
                    Chip(icon: pullRequestIcon(pullRequest), text: pullRequestText(pullRequest), tint: checksTint(pullRequest.checks)) {
                        openURL(pullRequest.url)
                    }

                    if let preview = pullRequest.preview {
                        Chip(icon: "globe", text: preview.url == nil ? String(localized: "Deploying") : String(localized: "Preview"), tint: nil) {
                            if let url = preview.url { openURL(url) }
                        }
                        .disabled(preview.url == nil)
                    }
                }

                ForEach(details.checks, id: \.name) { check in
                    Label(check.name, systemImage: checkIcon(check.state))
                        .textStyle(.meta)
                        .foregroundStyle(checksTint(check.state) ?? theme.palette.inkMuted.color)
                }
            }
            .padding(.horizontal, Space.step4)
        }
    }

    private func pullRequestText(_ pullRequest: PullRequest) -> String {
        var words = "#\(pullRequest.number)"
        switch pullRequest.checks {
        case .failed: words += " · " + String(localized: "checks failed")
        case .running: words += " · " + String(localized: "checks running")
        case .passed: words += " · " + String(localized: "checks passed")
        case nil: break
        }
        return words
    }

    private func pullRequestIcon(_ pullRequest: PullRequest) -> String {
        switch pullRequest.state {
        case "merged": "arrow.triangle.merge"
        case "closed": "xmark.circle"
        default: "arrow.triangle.pull"
        }
    }

    private func checksTint(_ state: CheckState?) -> Color? {
        switch state {
        case .failed: theme.palette.red.color
        case .running: theme.palette.blue.color
        case .passed: theme.palette.termGreen.color
        case nil: nil
        }
    }

    private func checkIcon(_ state: CheckState) -> String {
        switch state {
        case .failed: "xmark.circle"
        case .running: "circle.dotted"
        case .passed: "checkmark.circle"
        }
    }
}

/// One chip: an icon and a few words, tapped to open.
private struct Chip: View {
    @Environment(\.theme) private var theme
    let icon: String
    let text: String
    let tint: Color?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Label(text, systemImage: icon)
                .textStyle(.meta)
                .foregroundStyle(tint ?? theme.palette.inkMuted.color)
                .padding(.horizontal, Space.step3)
                .frame(height: 28)
                .background(theme.palette.control.color, in: RoundedRectangle(cornerRadius: theme.corner(Radius.sm)))
        }
        .buttonStyle(.plain)
    }
}

#Preview {
    DetailChips(details: Details(
        ticket: nil,
        pullRequest: nil,
        checks: [CheckRun(name: "lint", state: .passed), CheckRun(name: "test", state: .failed)],
        reviewComments: 2
    ))
}
