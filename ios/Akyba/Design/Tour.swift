import SwiftUI

/// A guided tour over the real screen, as the Mac's: the rest dims, one part stays lit with an ink
/// outline (blue means an agent works), and a card beside it says what it is. Each part marks itself with `tourStop(_:)`; the
/// tour shows the stops that are on screen, in its own order, and skips the rest.
struct TourStep: Identifiable {
    let id: String
    let title: String
    let words: String
}

/// Where each part of the screen is, by its stop's id; the first one marked wins.
struct TourAnchors: PreferenceKey {
    static let defaultValue: [String: Anchor<CGRect>] = [:]
    static func reduce(value: inout [String: Anchor<CGRect>], nextValue: () -> [String: Anchor<CGRect>]) {
        value.merge(nextValue()) { first, _ in first }
    }
}

extension View {
    /// Marks this as the part a tour step is about.
    func tourStop(_ id: String) -> some View {
        anchorPreference(key: TourAnchors.self, value: .bounds) { [id: $0] }
    }

    /// Runs `steps` over this screen while `showing` is true; finishing or skipping sets it false.
    /// A stop with no room for its card beside it asks `scroll` to move the list up by that much.
    func tour(_ steps: [TourStep], showing: Binding<Bool>, scroll: @escaping (CGFloat) -> Void) -> some View {
        overlayPreferenceValue(TourAnchors.self) { anchors in
            if showing.wrappedValue {
                GeometryReader { safe in
                    GeometryReader { proxy in
                        let present = steps.compactMap { step in anchors[step.id].map { (step, proxy[$0]) } }
                        if !present.isEmpty {
                            TourOverlay(stops: present, size: proxy.size, safe: safe.safeAreaInsets, scroll: scroll) { showing.wrappedValue = false }
                        }
                    }
                    .ignoresSafeArea()
                }
            }
        }
    }
}

private struct TourOverlay: View {
    @Environment(\.theme) private var theme
    @Environment(\.horizontalSizeClass) private var sizeClass
    @Environment(\.verticalSizeClass) private var heightClass
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let stops: [(TourStep, CGRect)]
    let size: CGSize
    let safe: EdgeInsets
    let scroll: (CGFloat) -> Void
    let done: () -> Void
    @State private var index = Scripted.tourStop

    /// About as tall as a card gets, with the gap to what it's about.
    private static var room: CGFloat { 200 }

    var body: some View {
        let at = min(index, stops.count - 1)
        let (step, area) = stops[at]
        // Exactly on the part's own edge: rows and buttons here have square corners.
        let lit = area
        let below = lit.maxY + Self.room < size.height
        // Centred on the lit part, within the screen's edges and clear of the Dynamic Island.
        let first = safe.leading + Spacing.edge, last = size.width - safe.trailing - Spacing.edge
        let width = sizeClass == .regular || heightClass == .compact ? Size.tourCard : last - first
        let left = min(max(lit.midX - width / 2, first), last - width)
        ZStack(alignment: .topLeading) {
            // Everything but the lit part dims.
            Path { path in
                path.addRect(CGRect(origin: .zero, size: size))
                path.addRect(lit)
            }
            .fill(Color.black.opacity(0.6), style: FillStyle(eoFill: true))
            .contentShape(Rectangle())
            .onTapGesture {}
            Rectangle()
                .strokeBorder(theme.palette.ink.color, lineWidth: 1.5)
                .frame(width: lit.width, height: lit.height)
                .offset(x: lit.minX, y: lit.minY)
                .allowsHitTesting(false)
            card(step, number: at + 1, pointsAt: lit.midX - left, width: width, below: below)
                .framesScreen()
                .frame(width: width)
                .offset(x: left)
                // Under the lit part, or standing on it, however tall its words make the card.
                .alignmentGuide(.top) { card in below ? -(lit.maxY + 12) : -max(lit.minY - 12 - card.height, 8) }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .onChange(of: at, initial: true) { _, _ in makeRoom(for: lit) }
        .onChange(of: size) { _, _ in makeRoom(for: lit) }
        // From stop to stop the light and the card move softly, as a sheet does.
        .animation(SoftMotion.animation(reduced: reduceMotion), value: at)
    }

    /// Moves a part that's off the screen, or has no room for its card above or below it (a sideways
    /// phone), up under the header.
    private func makeRoom(for lit: CGRect) {
        let top = safe.top + Size.header + Spacing.between
        let shows = lit.minY >= top - Spacing.between && lit.maxY <= size.height - safe.bottom
        let fits = lit.maxY + Self.room < size.height || lit.minY - Self.room > safe.top
        if !shows || !fits, lit.minY != top { scroll(lit.minY - top) }
    }

    private func card(_ step: TourStep, number: Int, pointsAt x: CGFloat, width: CGFloat, below: Bool) -> some View {
        VStack(alignment: .leading, spacing: Spacing.between) {
            // As on the Mac: the title, where the tour is at the end of its line, and the ways on at
            // the foot.
            HStack(alignment: .firstTextBaseline) {
                Text(step.title)
                    .textStyle(.name)
                    .foregroundStyle(theme.palette.ink.color)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text("\(number) of \(stops.count)")
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkFaint.color)
            }
            Text(step.words)
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.inkMuted.color)
                .fixedSize(horizontal: false, vertical: true)
            StepFooter {
                if number > 1 {
                    Button(String(localized: "Back")) { index -= 1 }.buttonStyle(.akybaCompact)
                }
            } skip: {
                if number < stops.count {
                    Button(String(localized: "Skip tour"), action: done).buttonStyle(.akybaQuiet)
                }
            } forward: {
                Button(number == stops.count ? String(localized: "Done") : String(localized: "Next")) {
                    if number == stops.count { done() } else { index += 1 }
                }
                .buttonStyle(ChromeButtonStyle(kind: .compact, accent: true))
            }
            .padding(.top, Spacing.overButtons - Spacing.between)
        }
        .padding(Spacing.edge)
        .background(Rectangle().fill(theme.palette.surfaceRaised.color))
        .overlay(Rectangle().strokeBorder(theme.palette.ink.color, lineWidth: 1))
        .overlay(alignment: below ? .topLeading : .bottomLeading) {
            // The arrow, pointing at the lit part from the card's edge.
            Triangle(up: below)
                .fill(theme.palette.surfaceRaised.color)
                .overlay(Triangle(up: below).stroke(theme.palette.ink.color, lineWidth: 1))
                .frame(width: 14, height: 7)
                .offset(x: min(max(x - 7, 0), width - 14), y: below ? -7 : 7)
        }
    }
}

private struct Triangle: Shape {
    let up: Bool
    func path(in rect: CGRect) -> Path {
        var path = Path()
        if up {
            path.move(to: CGPoint(x: rect.minX, y: rect.maxY))
            path.addLine(to: CGPoint(x: rect.midX, y: rect.minY))
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY))
        } else {
            path.move(to: CGPoint(x: rect.minX, y: rect.minY))
            path.addLine(to: CGPoint(x: rect.midX, y: rect.maxY))
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY))
        }
        return path
    }
}
