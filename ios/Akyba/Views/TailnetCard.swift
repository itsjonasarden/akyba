import SwiftUI

/// Where Add a Mac starts: Akyba reaches Macs through its own Tailscale, signed in once with the
/// account Akyba on the Mac uses. Says what's needed, and when it's done, that it is.
struct TailnetCard: View {
    @Environment(\.theme) private var theme
    @Environment(\.openURL) private var openURL
    private var tailnet = Tailnet.shared

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.iconGap) {
            HStack(spacing: Spacing.iconGap) {
                Text("Tailscale").textStyle(.name).foregroundStyle(theme.palette.ink.color)
                Spacer()
                status
            }
            .framesScreen()
            if let words {
                Text(words).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
            }
            switch tailnet.state {
            case .needsLogin(let url):
                Button(String(localized: "Sign in to Tailscale")) { openURL(url) }
                    .buttonStyle(.akybaPrimary)
                    .padding(.top, Spacing.overButtons - Spacing.iconGap)
            case .failed:
                Button(String(localized: "Try again")) { tailnet.start() }
                    .buttonStyle(.akyba)
                    .padding(.top, Spacing.overButtons - Spacing.iconGap)
            default:
                EmptyView()
            }
        }
        .padding(Spacing.edge)
        .frame(maxWidth: .infinity, alignment: .leading)
        .panel()
        .onAppear { tailnet.start() }
    }

    @ViewBuilder private var status: some View {
        switch tailnet.state {
        case .running:
            HStack(spacing: 6) {
                AkybaIcon(name: "check", size: IconSize.inline)
                Text("Connected")
            }
            .textStyle(.secondary)
            .foregroundStyle(theme.palette.statusYourTurn.color)
        case .off, .starting:
            Text("Starting…").textStyle(.secondary).foregroundStyle(theme.palette.inkFaint.color)
        default:
            EmptyView()
        }
    }

    /// The line under the card's name; none once Connected says it all.
    private var words: String? {
        switch tailnet.state {
        case .running:
            nil
        case .needsApproval:
            String(localized: "An admin has to approve \(ThisDevice.name) first.")
        case .failed(let reason):
            String(localized: "Tailscale couldn't start: \(reason)")
        default:
            String(localized: "Use the account your Mac uses in Akyba.")
        }
    }
}
