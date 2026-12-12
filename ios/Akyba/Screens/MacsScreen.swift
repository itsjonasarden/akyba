import SwiftUI

/// The Macs this phone knows: the first screen. Each card says what its agents need.
struct MacsScreen: View {
    @Environment(MacList.self) private var macs
    @Environment(\.theme) private var theme
    @State private var model = Model()

    var body: some View {
        NavigationStack(path: $model.path) {
            VStack(spacing: 0) {
                HStack(spacing: Spacing.chip) {
                    HStack(spacing: Spacing.iconGap) {
                        AkybaMark(size: 22)
                        Text(verbatim: "Akyba")
                            .textStyle(.title)
                            .textCase(.uppercase)
                            .tracking(2.4)
                    }
                    .foregroundStyle(theme.palette.ink.color)
                    .padding(.leading, Spacing.edge)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(.isHeader)

                    IconButton(icon: "settings-2", label: String(localized: "Settings")) { model.path.append(Route.settings) }
                    if !macs.macs.isEmpty {
                        IconButton(icon: "plus", label: String(localized: "Add a Mac")) { model.path.append(Route.addMac) }
                    }
                }
                .padding(.horizontal, 6)
                .frame(minHeight: Size.header)
                .padding(.bottom, Spacing.between)

                if macs.macs.isEmpty {
                    Message(mark: true, title: String(localized: "Your agents, on your phone"), words: String(localized: "Turn on Settings → Phone in Akyba on your Mac, then add it here. Your Mac asks you to allow this phone once.")) {
                        Button(String(localized: "Add a Mac")) { model.path.append(Route.addMac) }
                            .buttonStyle(.akybaPrimary)
                    }
                } else {
                    ScrollView {
                        VStack(spacing: Spacing.between) {
                            SectionLabel(text: String(localized: "Your Macs"))
                            ForEach(macs.macs) { mac in
                                NavigationLink(value: Route.mac(mac)) {
                                    MacCard(session: macs.session(for: mac))
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .padding(.horizontal, Spacing.edge)
                        .padding(.top, Spacing.between)
                    }
                }
            }
            .akybaScreen()
            .navigationDestination(for: Route.self) { route in
                switch route {
                case .mac(let mac): MacScreen(session: macs.session(for: mac))
                case .addMac: AddMacScreen { mac in model.path.append(Route.mac(mac)) }
                case .settings: SettingsScreen()
                }
            }
        }
        .tint(theme.palette.blue.color)
        .onAppear { model.openForTesting(macs) }
    }
}

/// Where the first screen goes.
enum Route: Hashable {
    case mac(SavedMac)
    case addMac
    case settings
}

/// One Mac: its name, and how many agents need you, have their turn and work.
private struct MacCard: View {
    @Environment(\.theme) private var theme
    let session: MacSession

    var body: some View {
        let reachable = session.status == .connected || session.status == .connecting
        // The chevron centred on the whole card, as iOS lists put it, not on the name's line.
        HStack(spacing: Spacing.iconGap) {
            VStack(alignment: .leading, spacing: 6) {
                Text(session.macName ?? session.mac.name)
                    .textStyle(.name)
                    .foregroundStyle(reachable ? theme.palette.ink.color : theme.palette.inkMuted.color)
                if case .offline = session.status {
                    Text("Can't reach it")
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkMuted.color)
                } else {
                    Counts(panes: session.panes)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            AkybaIcon(name: reachable ? "chevron-right" : "rotate-ccw", size: IconSize.control)
                .foregroundStyle(theme.palette.inkFaint.color)
        }
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, Spacing.iconGap + 2)
        .frame(maxWidth: .infinity, alignment: .leading)
        .panel()
        .onAppear { session.start() }
        .accessibilityElement(children: .combine)
    }
}

/// How many agents need you, have their turn, and work: each with its mark, in its colour.
struct Counts: View {
    @Environment(\.theme) private var theme
    let panes: [Pane]

    var body: some View {
        let counts: [(AgentState, Int, String)] = [
            (.needsYou, panes.count { $0.state == .needsYou }, String(localized: "needs you")),
            (.yourTurn, panes.count { $0.state == .yourTurn }, String(localized: "your turn")),
            (.working, panes.count { $0.state == .working }, String(localized: "working")),
        ]
        HStack(spacing: Spacing.edge) {
            ForEach(counts.filter { $0.1 > 0 }, id: \.0) { state, count, words in
                // The square stands on the words' baseline, as tall as their capitals, so it reads as
                // centred on the letters rather than on Rajdhani's taller line box.
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    StateMark(state: state)
                        .alignmentGuide(.firstTextBaseline) { $0[.bottom] }
                    Text("\(count) \(words)")
                }
                .foregroundStyle(state.color(theme.palette))
            }
            if counts.allSatisfy({ $0.1 == 0 }) {
                Text("Nothing running").foregroundStyle(theme.palette.inkMuted.color)
            }
        }
        .textStyle(.secondary)
    }
}

/// Adds a Mac by its address. Once Akyba runs its own Tailscale, Macs are found by themselves.
struct AddMacScreen: View {
    @Environment(MacList.self) private var macs
    @Environment(\.theme) private var theme
    @State private var name = ""
    @State private var address = ""
    let added: (SavedMac) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.between) {
            Header(title: String(localized: "Add a Mac"))
            VStack(alignment: .leading, spacing: Spacing.between) {
                SectionLabel(text: String(localized: "Name"))
                AkybaField(text: $name, prompt: String(localized: "Studio"))
                SectionLabel(text: String(localized: "Address")).padding(.top, Spacing.iconGap)
                AkybaField(text: $address, prompt: "127.0.0.1:7377")
                    .keyboardType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                Button(String(localized: "Add")) {
                    added(macs.add(name: name.isEmpty ? String(localized: "My Mac") : name, address: address))
                }
                .buttonStyle(.akybaPrimary)
                .disabled(address.trimmingCharacters(in: .whitespaces).isEmpty)
                .padding(.top, Spacing.group)
            }
            .padding(.horizontal, Spacing.edge)
        }
        .akybaScreen()
    }
}

/// A one-line field with Akyba's edge and cut.
struct AkybaField: View {
    @Environment(\.theme) private var theme
    @Binding var text: String
    let prompt: String

    var body: some View {
        TextField(text: $text, prompt: Text(prompt).foregroundStyle(theme.palette.inkFaint.color)) { Text(prompt) }
            .textStyle(.body)
            .foregroundStyle(theme.palette.ink.color)
            .padding(.horizontal, Spacing.edge)
            .frame(minHeight: Size.button)
            .panel(cut: theme.controlCut)
    }
}
