import SwiftUI

/// A Mac's card, as the Mac's status bar shows it under the pointer: its name, what it is and how
/// long it's been up, then each reading the Mac sends, with a meter where it has one.
struct MacStatsSheet: View {
    @Environment(\.theme) private var theme
    let session: MacSession
    /// How tall the readings are, so the sheet opens exactly that tall: no row cut off at its
    /// bottom edge, and nothing of the screen behind showing under it.
    @State private var contentHeight: CGFloat = 400

    var body: some View {
        let stats = session.stats ?? MachineStats()
        ScrollView {
            VStack(alignment: .leading, spacing: Spacing.edge) {
                StatsTitle(name: session.macName ?? session.mac.name, about: stats.about(model: session.machine?.model))

                ForEach(stats.rows) { ReadingRow(reading: $0) }
            }
            // Room under the drag indicator, so the title doesn't sit on the sheet's edge.
            .padding(.top, Spacing.group + Spacing.between)
            .padding(.horizontal, Spacing.edge)
            .padding(.bottom, Spacing.group)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { contentHeight = $0 }
        }
        .scrollBounceBehavior(.basedOnSize)
        .background(theme.palette.surfaceRaised.color.ignoresSafeArea())
        .presentationDetents([.height(contentHeight), .large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(0)
        // Raised, as menus and the other sheets are, so it reads above the screen behind it.
        .presentationBackground(theme.palette.surfaceRaised.color)
        .onAppear { session.watchStats(true) }
        .onDisappear { session.watchStats(false) }
    }
}

/// The card's top line: the Mac's name, and what it is beside it.
private struct StatsTitle: View {
    @Environment(\.theme) private var theme
    let name: String
    let about: String

    var body: some View {
        HStack(spacing: Spacing.chip * 2) {
            AkybaIcon(name: "monitor", size: IconSize.inline)
            Text(name).lineLimit(1)
            Spacer(minLength: Spacing.between)
            Text(about).lineLimit(1)
        }
        .textStyle(.secondary)
        .foregroundStyle(theme.palette.inkMuted.color)
        .accessibilityElement(children: .combine)
    }
}

/// One reading: its name, a small aside, the value, and its meter under them.
private struct ReadingRow: View {
    @Environment(\.theme) private var theme
    @Environment(\.colorScheme) private var scheme
    let reading: MachineStats.Reading

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.chip * 2) {
            HStack(alignment: .firstTextBaseline, spacing: Spacing.chip * 2) {
                Text(reading.label)
                    .foregroundStyle(theme.palette.ink.color)

                Text(reading.detail)
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkFaint.color)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)

                // The value is what the row is for: it keeps its width and the aside gives way.
                Value(reading: reading, marksOnly: scheme == .light)
                    .layoutPriority(1)
            }
            .textStyle(.body)

            if let meter = reading.meter {
                StatsMeter(percent: meter)
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// A reading's value. As on the Mac, a reading worth a look is coloured: its words in dark, a mark
/// before ink words in light.
private struct Value: View {
    @Environment(\.theme) private var theme
    let reading: MachineStats.Reading
    let marksOnly: Bool
    /// The value's size as Dynamic Type sets it, for its capitals' height.
    @ScaledMetric(relativeTo: .callout) private var size: CGFloat = TextStyle.body.size

    /// How tall the value's capitals are: an icon beside them is centred on them, not the line.
    private var capHeight: CGFloat {
        (UIFont(name: theme.fontName, size: size) ?? .systemFont(ofSize: size)).capHeight
    }

    var body: some View {
        let tint: Color? = switch reading.level {
        case .warn: theme.palette.orange.color
        case .alarm: theme.palette.red.color
        case .normal: nil
        }
        HStack(alignment: .firstTextBaseline, spacing: Spacing.chip) {
            // A level's colour as a mark in light mode, unless an icon is there to carry it; the
            // battery's row takes none, as on the Mac.
            if marksOnly, let tint, reading.icon == nil, reading.label != "Battery" {
                Rectangle().fill(tint).frame(width: 6, height: 6)
            }
            let ink = marksOnly ? theme.palette.ink.color : tint ?? theme.palette.ink.color
            // Where the value's power comes from (the battery charging, on power) as its icon, in
            // its colour, centred on the value's capitals. An icon this app doesn't have is left out.
            if let icon = reading.icon, UIImage(named: icon) != nil {
                // The bolt a size down, so its ink is the capitals' height; its file thickens its
                // stroke to match the plug's.
                AkybaIcon(name: icon, size: icon == "bolt" ? IconSize.inline * 10 / 12 : IconSize.inline)
                    .foregroundStyle(ink)
                    .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + capHeight / 2 }
            }
            Text(reading.value)
                .fontWeight(.medium)
                .foregroundStyle(ink)
        }
        .lineLimit(1)
    }
}

/// A meter as Akyba draws usage: a row of low slanted segments, lit up to the share, orange from 80%.
struct StatsMeter: View {
    @Environment(\.theme) private var theme
    let percent: Double

    private static let segments = 20
    private static let height: CGFloat = 4
    private static let gap: CGFloat = 2

    var body: some View {
        let lit = Int((min(max(percent, 0), 100) / 100 * Double(Self.segments)).rounded())
        let on = percent >= 80 ? theme.palette.orange.color : theme.palette.ink.color
        let off = theme.palette.line.color
        Canvas { context, size in
            // A lean of about 30 degrees, as the Mac's.
            let lean = Self.height * 0.58
            let step = (size.width - lean) / CGFloat(Self.segments)
            for index in 0..<Self.segments {
                let left = CGFloat(index) * step
                var path = Path()
                path.move(to: CGPoint(x: left + lean, y: 0))
                path.addLine(to: CGPoint(x: left + step - Self.gap + lean, y: 0))
                path.addLine(to: CGPoint(x: left + step - Self.gap, y: Self.height))
                path.addLine(to: CGPoint(x: left, y: Self.height))
                path.closeSubpath()
                context.fill(path, with: .color(index < lit ? on : off))
            }
        }
        .frame(height: Self.height)
        .accessibilityHidden(true)
    }
}

#if DEBUG
#Preview {
    @Previewable @State var shown = true
    Color.clear.sheet(isPresented: $shown) {
        MacStatsSheet(session: .preview(panes: [], repos: [], stats: MachineStats(
            cpu: 23, cores: 10, memory: .init(used: 12.4e9, total: 32e9), network: .init(incoming: 182_000, outgoing: 40_000),
            disk: .init(free: 210e9, total: 1e12), thermal: .serious, uptime: 864_000
        )))
    }
}
#endif
