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
                    // The first screen has its own, large behind the headline.
                    if macs.macs.isEmpty {
                        Spacer()
                    } else {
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
                    }

                    IconButton(icon: "settings-2", label: String(localized: "Settings")) { model.path.append(Route.settings) }
                    if !macs.macs.isEmpty {
                        IconButton(icon: "plus", label: String(localized: "Add a Mac")) { model.path.append(Route.addMac) }
                    }
                }
                .padding(.horizontal, Spacing.header)
                .frame(minHeight: Size.header)
                .padding(.bottom, Spacing.between)

                if macs.macs.isEmpty {
                    Welcome(words: String(localized: "Press Connect in Settings → Devices in Akyba on your Mac, then add it here.")) {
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
            .coordinateSpace(.named("first"))
            .akybaScreen(readable: !macs.macs.isEmpty)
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
        // A Live Activity's tap names a pane: its Mac's page opens, and that opens the pane.
        .onChange(of: macs.wanted) { _, wanted in
            guard let wanted else { return }
            guard let mac = macs.mac(named: wanted.mac) else { macs.wanted = nil; return }
            // The Mac's page, when it's showing, opens the pane itself; else it opens first.
            Task {
                await Task.yield()
                guard macs.wanted == wanted else { return }
                model.path = NavigationPath()
                model.path.append(Route.mac(mac))
            }
        }
        // A Mac's QR code read by the iPhone's own camera opens here.
        .onOpenURL { url in
            if let wanted = PaneRequest(url) { macs.wanted = wanted; return }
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
        .padding(.vertical, Spacing.row + 2)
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

/// How many agents need you, have their turn, and work, as the Mac's title bar counts them: each
/// state's mark with its number 4 after it, the number in the state's colour in dark and in ink in
/// light, where the square says it; the words are for VoiceOver.
struct Counts: View {
    @Environment(\.theme) private var theme
    @Environment(\.colorScheme) private var scheme
    @Environment(\.dynamicTypeSize) private var typeSize
    let panes: [Pane]

    var body: some View {
        let needing = panes.count { $0.state == .needsYou }
        let counts: [(AgentState, Int, String)] = [
            (.needsYou, needing, needing == 1 ? String(localized: "needs you") : String(localized: "need you")),
            (.yourTurn, panes.count { $0.state == .yourTurn }, String(localized: "your turn")),
            (.working, panes.count { $0.state == .working }, String(localized: "working")),
        ]
        let line = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 0)) : AnyLayout(HStackLayout(spacing: Spacing.between))
        line {
            ForEach(counts.filter { $0.1 > 0 }, id: \.0) { state, count, words in
                HStack(spacing: Spacing.chip) {
                    Mark(state: state)
                    Text(verbatim: String(count))
                }
                .foregroundStyle(scheme == .dark ? state.color(theme.palette) : theme.palette.ink.color)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Text("\(count) \(words)"))
            }
            if counts.allSatisfy({ $0.1 == 0 }) {
                Text("Nothing running").foregroundStyle(theme.palette.inkMuted.color)
            }
        }
        .textStyle(.secondary)
    }
}

/// Adds a Mac: by its QR code (Settings → Devices on the Mac), from the Macs on this Wi-Fi, or by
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
    @FocusState private var writing: Bool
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
                            .focused($writing)
                            .onAppear { writing = true }
                        Field(text: $name, prompt: String(localized: "Name"))
                        Button(String(localized: "Add"), action: addTyped)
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
                // The keyboard covers Add: its own key adds too, from either field.
                .submitLabel(.go)
                .onSubmit(addTyped)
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

    private func addTyped() {
        let host = address.trimmingCharacters(in: .whitespaces)
        guard !host.isEmpty else { return }
        added(macs.add(name: name.isEmpty ? (host.split(separator: ".").first.map(String.init) ?? host) : name, address: host))
    }

    /// The camera, square, with what to point it at.
    @ViewBuilder private var scanner: some View {
        VStack(alignment: .leading, spacing: Spacing.row) {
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
            Text("On your Mac: Settings → Devices, Add an iPhone or iPad.")
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
                .padding(.horizontal, Spacing.edge)
                .padding(.bottom, Spacing.row)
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
                ? String(localized: "No Mac is connected yet. On your Mac, press Connect in Settings → Devices.")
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
                        .padding(.top, Spacing.row + 1)
                        .padding(.bottom, Spacing.row + 3)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .panel()
        }
    }
}

/// The first screen, before there's a Mac, in the manner of the Mac's own welcome: the headline in
/// two weights, centred over the mark, which is large, in two shades, and cut by the right edge.
private struct Welcome<Actions: View>: View {
    @Environment(\.theme) private var theme
    @Environment(\.horizontalSizeClass) private var sizeClass
    let words: String
    @ViewBuilder let actions: Actions

    private static var light: String { "Oxanium-Light" }

    var body: some View {
        let wide = sizeClass == .regular
        GeometryReader { room in
            // As wide as a narrow screen lets it be. It's a picture of words: it doesn't grow with
            // the text size, the words under it do.
            let size = min(wide ? 120 : 64, room.size.width * 0.16)
            ScrollView {
                BelowMiddle(height: room.size.height, header: room.frame(in: .named("first")).minY, head: air(size), foot: Spacing.edge) {
                    VStack(spacing: 0) {
                        VStack(spacing: -size * 0.16) {
                            line(String(localized: "Your agents,"), Self.light, size)
                            line(String(localized: "anywhere."), theme.strongFontName, size)
                        }
                        .foregroundStyle(theme.palette.ink.color)
                        .accessibilityElement(children: .combine)
                        .accessibilityAddTraits(.isHeader)
                        Balanced(most: wide ? 520 : 440) {
                            Text(words)
                                .font(.custom(theme.fontName, size: wide ? 20 : 17, relativeTo: .body))
                                .foregroundStyle(theme.palette.rowName())
                                .multilineTextAlignment(.center)
                        }
                        .padding(.top, Spacing.row)
                        // As wide as the longer one's words, or as the screen when those don't fit.
                        ViewThatFits(in: .horizontal) {
                            VStack(spacing: Spacing.between) { actions }
                                .frame(minWidth: 220)
                                .fixedSize(horizontal: true, vertical: false)
                            VStack(spacing: Spacing.between) { actions }
                        }
                        .padding(.top, Spacing.group)
                    }
                    .padding(.horizontal, Spacing.edge)
                    .padding(.bottom, Spacing.edge)
                }
                .frame(maxWidth: .infinity)
            }
            .scrollBounceBehavior(.basedOnSize)
            // Up to the screen's own edge, on a sideways phone too.
            .background(alignment: .topLeading) { mark(in: CGSize(width: room.size.width + room.safeAreaInsets.trailing, height: room.size.height)) }
        }
    }

    /// One line of the headline, centred by its ink: its comma and full stop have more air on one side.
    private func line(_ words: String, _ name: String, _ size: CGFloat) -> some View {
        Text(words)
            .font(.custom(name, fixedSize: size))
            .fixedSize()
            .offset(x: toCentre(words, name, size))
    }

    /// What the first line keeps empty above its capitals.
    private func air(_ size: CGFloat) -> CGFloat {
        UIFont(name: Self.light, size: size).map { $0.ascender - $0.capHeight } ?? 0
    }

    private func toCentre(_ words: String, _ name: String, _ size: CGFloat) -> CGFloat {
        guard let font = UIFont(name: name, size: size) else { return 0 }
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: words, attributes: [.font: font]))
        return CTLineGetTypographicBounds(line, nil, nil, nil) / 2 - CTLineGetBoundsWithOptions(line, .useGlyphPathBounds).midX
    }

    /// As tall as the room allows, with its right quarter past the screen's right edge.
    private func mark(in room: CGSize) -> some View {
        let side = min(room.height * 0.95, room.width * 1.29)
        return ZStack {
            Slab(points: [(0, 496), (190, 0), (310, 0), (120, 496)]).fill(Color.tone(0.1))
            Slab(points: [(265, 196), (385, 196), (500, 496), (380, 496)]).fill(Color.tone(0.05))
        }
        .frame(width: side, height: side * 496 / 500)
        .offset(x: room.width - side * 0.745, y: (room.height - side * 496 / 500) / 2)
        .frame(width: room.width, height: room.height, alignment: .topLeading)
        .clipped()
        .accessibilityHidden(true)
    }
}

/// Puts a block a little under the middle of the screen, where it looks centred: 57% of what's free
/// above it, the header counted in, and 43% below. A block taller than the room starts at its top.
private struct BelowMiddle: Layout {
    let height: CGFloat
    let header: CGFloat
    /// The empty part of the block above its first letters, and under its last button, where there's
    /// room kept for when it scrolls: neither counts as the block.
    let head: CGFloat
    let foot: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let block = subviews.first?.sizeThatFits(.init(width: proposal.width, height: nil)) ?? .zero
        return CGSize(width: proposal.width ?? block.width, height: max(height, block.height))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard let block = subviews.first else { return }
        let size = block.sizeThatFits(.init(width: bounds.width, height: nil))
        let free = height + header - (size.height - head - foot)
        let top = min(max(0, free * 0.57 - header - head), max(0, bounds.height - size.height))
        block.place(at: CGPoint(x: bounds.midX, y: bounds.minY + top), anchor: .top, proposal: .init(width: bounds.width, height: nil))
    }
}

/// Words over as few lines as they need, the lines about as long as each other: no word alone on the last.
private struct Balanced: Layout {
    let most: CGFloat

    private func narrowest(_ words: LayoutSubview, within width: CGFloat) -> CGSize {
        let full = words.sizeThatFits(.init(width: width, height: nil))
        var low = full.width / 2
        var high = full.width
        while high - low > 1 {
            let middle = (low + high) / 2
            if words.sizeThatFits(.init(width: middle, height: nil)).height > full.height { low = middle } else { high = middle }
        }
        return CGSize(width: high.rounded(.up), height: full.height)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        subviews.first.map { narrowest($0, within: min(proposal.width ?? most, most)) } ?? .zero
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: .init(bounds.size))
    }
}

/// One of the mark's two bars, on its 500 by 496 grid.
private struct Slab: Shape {
    let points: [(CGFloat, CGFloat)]

    nonisolated func path(in rect: CGRect) -> Path {
        Path { path in
            path.addLines(points.map { CGPoint(x: $0.0 * rect.width / 500, y: $0.1 * rect.height / 496) })
            path.closeSubpath()
        }
    }
}
