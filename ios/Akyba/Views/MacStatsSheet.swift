import SwiftUI

/// A Mac's card, as the Mac's status bar shows it under the pointer: its name, what it is and how
/// long it's been up, then each reading the Mac sends, with a meter where it has one.
struct MacStatsSheet: View {
    @Environment(\.theme) private var theme
    let session: MacSession

    var body: some View {
        let stats = session.stats ?? MachineStats()
        VStack(alignment: .leading, spacing: Spacing.edge) {
            StatsTitle(name: session.macName ?? session.mac.name, about: stats.about(model: session.machine?.model))
            ForEach(stats.rows) { ReadingRow(reading: $0) }
        }
        .padding(.top, Spacing.between)
        .padding(.horizontal, Spacing.edge)
        .padding(.bottom, Spacing.group)
        .framesScreen()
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
                    .lineLimit(1)
                    .fixedSize()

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
                AkybaIcon(name: icon, size: IconSize.inline)
                    .foregroundStyle(ink)
                    .alignmentGuide(.firstTextBaseline) { $0[VerticalAlignment.center] + capHeight / 2 }
            }
            Figures(value: reading.value, size: size)
                .fontWeight(.medium)
                .foregroundStyle(ink)
        }
        .lineLimit(1)
    }
}

/// A value whose width holds while its digits change, as on the Mac: each digit in a slot as wide as
/// the widest (whatever widths the face gives its digits), and each of a pair of rates ("Read 5.4
/// MB/s   Write 2.2 MB/s") in a slot for the longest rate.
private struct Figures: View {
    @Environment(\.theme) private var theme
    let value: String
    let size: CGFloat

    private var font: UIFont { UIFont(name: theme.fontName, size: size) ?? .systemFont(ofSize: size) }

    private func width(_ words: String) -> CGFloat {
        (words as NSString).size(withAttributes: [.font: font]).width
    }

    var body: some View {
        let digit = (0...9).map { width(String($0)) }.max() ?? 0
        let parts = value.components(separatedBy: "   ")
        HStack(alignment: .firstTextBaseline, spacing: Spacing.between) {
            ForEach(Array(parts.enumerated()), id: \.offset) { _, part in
                if parts.count > 1, let space = part.firstIndex(of: " ") {
                    HStack(alignment: .firstTextBaseline, spacing: Spacing.chip) {
                        Text(verbatim: String(part[..<space]))
                        slotted(String(part[part.index(after: space)...]), digit: digit)
                            .frame(minWidth: digit * 3 + width(". MB/s"), alignment: .trailing)
                    }
                } else {
                    slotted(part, digit: digit)
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: value))
    }

    /// Words with each digit centred in a slot.
    private func slotted(_ words: String, digit: CGFloat) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 0) {
            ForEach(Array(Self.pieces(words).enumerated()), id: \.offset) { _, piece in
                Text(verbatim: piece).frame(width: piece.first?.isNumber == true ? digit : nil)
            }
        }
        .fixedSize()
    }

    /// Each digit alone, and the words between them whole.
    private static func pieces(_ words: String) -> [String] {
        var pieces: [String] = []
        for character in words {
            if !character.isNumber, let last = pieces.last, last.first?.isNumber == false {
                pieces[pieces.count - 1].append(character)
            } else {
                pieces.append(String(character))
            }
        }
        return pieces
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
            // The last segment ends on the row's edge, under its value, with no gap after it.
            let step = (size.width - lean + Self.gap) / CGFloat(Self.segments)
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
    Color.clear.akybaSheet(isPresented: $shown) {
        MacStatsSheet(session: .preview(panes: [], repos: [], stats: MachineStats(
            cpu: 23, cores: 10, memory: .init(used: 12.4e9, total: 32e9), network: .init(incoming: 182_000, outgoing: 40_000),
            disk: .init(free: 210e9, total: 1e12), thermal: .serious, uptime: 864_000
        )))
    }
}
#endif
