import SwiftUI

/// The Macs this phone knows: the first screen. Each card says what its agents need.
struct MacsScreen: View {
    @Environment(MacList.self) private var macs
    @Environment(\.theme) private var theme
    @State private var model = Model()
    @AppStorage("tourDone") private var tourDone = false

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
                    .padding(.leading, Spacing.edge - Spacing.header)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityElement(children: .combine)
                    .accessibilityAddTraits(.isHeader)

                    IconButton(icon: "settings-2", label: String(localized: "Settings")) { model.path.append(Route.settings) }
                    if !macs.macs.isEmpty {
                        IconButton(icon: "plus", label: String(localized: "Add a Mac")) { model.path.append(Route.addMac) }
                    }
                }
                .padding(.horizontal, Spacing.header)
                .frame(minHeight: Size.header)
                .padding(.bottom, Spacing.between)

                if macs.macs.isEmpty {
                    Message(mark: true, title: String(localized: "Your agents, on \(ThisDevice.yours)"), words: String(localized: "Turn on Settings → Phone in Akyba on your Mac, then add it here. Your Mac asks you to allow \(ThisDevice.name) once.")) {
                        Button(String(localized: "Add a Mac")) { model.path.append(Route.addMac) }
                            .buttonStyle(.akybaPrimary)
                        // For trying it without a Mac at hand: a made-up one inside the app.
                        Button(String(localized: "Try a demo Mac")) {
                            let demo = macs.addDemo()
                            model.path.append(Route.mac(demo))
                        }
                        .buttonStyle(.akyba)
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
                        .padding(.bottom, Spacing.group)
                    }
                }
            }
            .akybaScreen(readable: true)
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
        // Settings → Take the tour: open the first Mac, where the tour runs over its panes.
        .onChange(of: tourDone) { _, done in
            guard !done, let first = macs.macs.first else { return }
            Task {
                try? await Task.sleep(for: .milliseconds(400))
                model.path = NavigationPath()
                model.path.append(Route.mac(first))
            }
        }
        // A Mac's QR code read by the iPhone's own camera opens here.
        .onOpenURL { url in
            guard let link = AddLink(url) else { return }
            let mac = macs.add(link)
            model.path = NavigationPath()
            model.path.append(Route.mac(mac))
        }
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
                    // Only a glance: every reading is in the Mac's ⋯, so a tap here opens the Mac.
                    if session.status == .connected, let stats = session.stats {
                        StatsLine(stats: stats)
                    }
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if reachable {
                RowChevron()
            } else {
                AkybaIcon(name: "rotate-ccw", size: IconSize.control)
                    .foregroundStyle(theme.palette.inkFaint.color)
            }
        }
        .padding(.horizontal, Spacing.edge)
        .padding(.vertical, Spacing.iconGap + 2)
        .frame(maxWidth: .infinity, alignment: .leading)
        .panel()
        .onAppear {
            session.start()
            session.watchStats(true)
        }
        .onDisappear { session.watchStats(false) }
        .accessibilityElement(children: .combine)
    }
}

/// How busy and how warm a Mac is, on one quiet line: "CPU 23% · RAM 12 of 32 GB · 210 GB free",
/// and its heat in
/// words only when it runs hot (orange) or slows itself down (red).
struct StatsLine: View {
    @Environment(\.theme) private var theme
    let stats: MachineStats

    var body: some View {
        // A line each, without the dots, where large text doesn't fit on one.
        ViewThatFits(in: .horizontal) {
            readings(stacked: false)
            readings(stacked: true)
        }
        .textStyle(.secondary)
        .foregroundStyle(theme.palette.inkFaint.color)
        .lineLimit(1)
        .framesScreen()
    }

    private func readings(stacked: Bool) -> some View {
        let line = stacked ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(spacing: Spacing.chip))
        return line {
            if let cpu = stats.cpu { Text("CPU \(Int(cpu.rounded()))%") }
            if let used = stats.memory?.used, let total = stats.memory?.total {
                if stats.cpu != nil, !stacked { Text(verbatim: "·") }
                Text("RAM \(Self.gigabytes(used)) of \(Self.gigabytes(total)) GB")
            }
            // What's left on the disk, which is what runs out when agents build a lot.
            if let free = stats.disk?.free ?? stats.disk.flatMap({ disk in disk.total.flatMap { total in disk.used.map { total - $0 } } }) {
                if !stacked { Text(verbatim: "·") }
                Text("\(Self.gigabytes(max(free, 0))) GB free")
            }
            switch stats.thermal {
            case .serious:
                if !stacked { Text(verbatim: "·") }
                Text("Hot").foregroundStyle(theme.palette.orange.color)
            case .critical:
                if !stacked { Text(verbatim: "·") }
                Text("Too hot").foregroundStyle(theme.palette.red.color)
            default:
                EmptyView()
            }
        }
    }

    /// "12" or "12.4": one decimal under 100 GB.
    static func gigabytes(_ bytes: Double) -> String {
        let value = bytes / 1_000_000_000
        return value < 100 ? String(format: "%.1f", value).replacingOccurrences(of: ".0", with: "") : String(Int(value.rounded()))
    }
}

/// How many agents need you, have their turn, and work: each with its mark, in its colour.
struct Counts: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    let panes: [Pane]

    var body: some View {
        let needing = panes.count { $0.state == .needsYou }
        let counts: [(AgentState, Int, String)] = [
            (.needsYou, needing, needing == 1 ? String(localized: "needs you") : String(localized: "need you")),
            (.yourTurn, panes.count { $0.state == .yourTurn }, String(localized: "your turn")),
            (.working, panes.count { $0.state == .working }, String(localized: "working")),
        ]
        let line = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(spacing: Spacing.edge))
        line {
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

/// Adds a Mac: by its QR code (Settings → Phone on the Mac), from the Macs on this Wi-Fi, or by
/// typing its address. A scanned code allows this phone at once; the others ask on the Mac.
struct AddMacScreen: View {
    @Environment(MacList.self) private var macs
    @Environment(\.theme) private var theme
    @State private var nearby = NearbyMacs()
    @State private var typing = false
    @State private var scanning = false
    @State private var tailnet = Tailnet.shared
    @State private var name = ""
    @State private var address = ""
    let added: (SavedMac) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Header(title: String(localized: "Add a Mac"))
            ScrollView {
                VStack(alignment: .leading, spacing: Spacing.between) {
                    TailnetCard()
                    if tailnet.state == .running {
                        SectionLabel(text: String(localized: "Your Macs")).padding(.top, Spacing.group)
                        yourMacs
                        if scanning {
                            scanner.padding(.top, Spacing.group)
                        }
                    }
                    if typing {
                        SectionLabel(text: String(localized: "Address")).padding(.top, Spacing.group)
                        Field(text: $address, prompt: "studio.example.ts.net")
                            .keyboardType(.URL)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        Field(text: $name, prompt: String(localized: "Name"))
                        Button(String(localized: "Add")) {
                            let host = address.trimmingCharacters(in: .whitespaces)
                            added(macs.add(name: name.isEmpty ? (host.split(separator: ".").first.map(String.init) ?? host) : name, address: host))
                        }
                        .buttonStyle(.akybaPrimary)
                        .disabled(address.trimmingCharacters(in: .whitespaces).isEmpty)
                        // As under a new group's name.
                        .padding(.top, Spacing.between)
                    } else {
                        HStack(spacing: Spacing.between) {
                            if tailnet.state == .running, !scanning, CodeScanner.hasCamera {
                                Button(String(localized: "Scan code")) { scanning = true }
                                    .buttonStyle(.akyba)
                            }
                            Button(String(localized: "Enter an address")) { typing = true }
                                .buttonStyle(.akyba)
                        }
                        .padding(.top, Spacing.group)
                    }
                }
                .padding(.horizontal, Spacing.edge)
                .padding(.bottom, Spacing.group)
            }
        }
        .akybaScreen(readable: true)
        .onAppear { nearby.start() }
        .onDisappear { nearby.stop() }
        // The tailnet's list changes as Macs wake, sleep and turn phones on.
        .task {
            while !Task.isCancelled {
                await tailnet.findMacs()
                try? await Task.sleep(for: .seconds(4))
            }
        }
    }

    /// The camera, square, with what to point it at.
    @ViewBuilder private var scanner: some View {
        VStack(alignment: .leading, spacing: Spacing.iconGap) {
            if CodeScanner.hasCamera {
                CodeScanner { text in
                    guard let link = AddLink(text) else { return }
                    UINotificationFeedbackGenerator().notificationOccurred(.success)
                    added(macs.add(link))
                }
                .aspectRatio(1, contentMode: .fit)
                .clipShape(Rectangle())
                .accessibilityLabel(String(localized: "Camera, reading your Mac's code"))
            } else {
                Color.clear
                    .aspectRatio(1, contentMode: .fit)
                    .overlay {
                        AkybaIcon(name: "scan", size: 48).foregroundStyle(theme.palette.inkFaint.color)
                    }
                    .accessibilityHidden(true)
            }
            Text("Scan the code in Settings → Phone on your Mac.")
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
                .padding(.horizontal, Spacing.edge)
                .padding(.bottom, Spacing.iconGap)
        }
        .panel()
    }

    /// The Macs on the tailnet not added yet, with the name the Mac gives itself on this Wi-Fi
    /// when it's here.
    private var unsaved: [TailnetMac] {
        let saved = Set(macs.macs.map { $0.address.split(separator: ":").first.map(String.init)?.lowercased() ?? $0.address })
        return tailnet.macs.filter { !saved.contains($0.host.lowercased()) }
    }

    private func name(of mac: TailnetMac) -> String {
        nearby.macs.first { $0.host.lowercased() == mac.host.lowercased() }?.name ?? mac.name
    }

    @ViewBuilder private var yourMacs: some View {
        if unsaved.isEmpty {
            Text(tailnet.macs.isEmpty
                ? String(localized: "No Mac on your tailnet has phone access on yet. On your Mac: Settings → Phone.")
                : String(localized: "Every Mac on your tailnet is added."))
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkFaint.color)
        } else {
            VStack(spacing: 0) {
                ForEach(Array(unsaved.enumerated()), id: \.element.id) { index, mac in
                    if index > 0 { Hairline() }
                    Button {
                        added(macs.add(name: name(of: mac), address: mac.host))
                    } label: {
                        HStack(spacing: Spacing.iconGap) {
                            VStack(alignment: .leading, spacing: 6) {
                                Text(name(of: mac)).textStyle(.name).foregroundStyle(theme.palette.ink.color)
                                Text(mac.host).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            if !mac.online {
                                Text("Offline").textStyle(.secondary).foregroundStyle(theme.palette.inkFaint.color)
                            }
                            RowChevron()
                        }
                        .padding(.horizontal, Spacing.edge)
                        .padding(.top, Spacing.iconGap + 1)
                        .padding(.bottom, Spacing.iconGap + 3)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .panel()
        }
    }
}
