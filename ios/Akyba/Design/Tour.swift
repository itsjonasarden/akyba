import SwiftUI

/// A guided tour over the real screen, as the Mac's: the rest dims, one part stays lit with an ink
/// outline (blue means an agent works), and Yin, the first of the assistants, says what it is from a
/// card beside it. Each part marks itself with `tourStop(_:)`; the tour shows the stops that are on
/// screen, in its own order, and skips the rest. A step about no part (`about: false`) always shows,
/// its card in the middle.
struct TourStep: Identifiable {
    /// How Yin looks while she says it.
    enum Pose {
        /// Happy, as when she's caught up: hello and the last step.
        case glad
        /// Calm, still, while she explains.
        case explaining
        /// Holding a letter: about notifications and sounds.
        case news
    }

    let id: String
    let title: String
    let words: String
    var pose = Pose.explaining
    var about = true
}

/// Where each part of the screen is, by its stop's id; the first one marked wins.
struct TourAnchors: PreferenceKey {
    static let defaultValue: [String: Anchor<CGRect>] = [:]
    static func reduce(value: inout [String: Anchor<CGRect>], nextValue: () -> [String: Anchor<CGRect>]) {
        value.merge(nextValue()) { first, _ in first }
    }
}

extension View {
    /// Marks this as the part a tour step is about; one part can be what several are about.
    func tourStop(_ ids: String...) -> some View {
        anchorPreference(key: TourAnchors.self, value: .bounds) { anchor in Dictionary(uniqueKeysWithValues: ids.map { ($0, anchor) }) }
    }

    /// Runs `steps` over this screen while `showing` is true; finishing or skipping sets it false.
    /// A stop with no room for its card beside it asks `scroll` to move the list up by that much.
    func tour(_ steps: [TourStep], showing: Binding<Bool>, scroll: @escaping (CGFloat) -> Void) -> some View {
        overlayPreferenceValue(TourAnchors.self) { anchors in
            if showing.wrappedValue {
                GeometryReader { safe in
                    GeometryReader { proxy in
                        let present: [(TourStep, CGRect?)] = steps.compactMap { step in
                            step.about ? anchors[step.id].map { (step, proxy[$0]) } : (step, nil)
                        }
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
    let stops: [(TourStep, CGRect?)]
    let size: CGSize
    let safe: EdgeInsets
    let scroll: (CGFloat) -> Void
    let done: () -> Void
    @State private var index = Scripted.tourStop

    /// About as tall as a card gets, with Yin and the gap to what it's about.
    private static var room: CGFloat { 200 + Size.guide }
    /// Between Yin and her card, and between her and what she's about.
    private static let gap: CGFloat = 8

    var body: some View {
        let at = min(index, stops.count - 1)
        let (step, area) = stops[at]
        // Centred on the lit part (or the screen), within the screen's edges and clear of the Dynamic Island.
        let first = safe.leading + Spacing.edge, last = size.width - safe.trailing - Spacing.edge
        let width = sizeClass == .regular || heightClass == .compact ? Size.tourCard : last - first
        let left = min(max((area?.midX ?? size.width / 2) - width / 2, first), last - width)
        ZStack(alignment: .topLeading) {
            // Everything but the lit part dims.
            Path { path in
                path.addRect(CGRect(origin: .zero, size: size))
                if let area { path.addRect(area) }
            }
            .fill(theme.palette.scrim.color, style: FillStyle(eoFill: true))
            .contentShape(Rectangle())
            .onTapGesture {}
            if let lit = area {
                // Exactly on the part's own edge: rows and buttons here have square corners.
                Rectangle()
                    .strokeBorder(theme.palette.ink.color, lineWidth: 1.5)
                    .frame(width: lit.width, height: lit.height)
                    .offset(x: lit.minX, y: lit.minY)
                    .allowsHitTesting(false)
                let below = lit.maxY + Self.room < size.height
                // Yin stands between her card and what she's about, under it as near as the card allows.
                let yin = min(max(lit.midX - Size.guide / 2, left), left + width - Size.guide) - left
                VStack(alignment: .leading, spacing: Self.gap) {
                    if below { guide(step).padding(.leading, yin) }
                    card(step, number: at + 1, notch: (yin + Size.guide / 2, below ? .top : .bottom))
                    if !below { guide(step).padding(.leading, yin) }
                }
                .framesScreen()
                .frame(width: width, alignment: .leading)
                .offset(x: left)
                // Under the lit part, or standing on it, however tall its words make the card.
                .alignmentGuide(.top) { stack in below ? -(lit.maxY + Self.gap) : -max(lit.minY - Self.gap - stack.height, 8) }
            } else {
                // About nothing on the screen: in the middle of what's under the header, Yin under the
                // card's right edge.
                let top = safe.top + Size.header
                VStack(alignment: .trailing, spacing: Self.gap) {
                    card(step, number: at + 1, notch: (width - Size.guide / 2, .bottom))
                    guide(step)
                }
                .framesScreen()
                .frame(width: width)
                .frame(width: size.width, height: size.height - top - safe.bottom)
                .offset(y: top)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .onChange(of: at, initial: true) { _, _ in area.map(makeRoom(for:)) }
        .onChange(of: size) { _, _ in area.map(makeRoom(for:)) }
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

    private func guide(_ step: TourStep) -> some View {
        PersonaPicture(persona: "yin", mood: step.pose == .news ? .briefReady : .done, side: Size.guide, still: step.pose == .explaining)
            .frame(width: Size.guide, height: Size.guide)
    }

    /// Yin's card: an assistant's reply card, its notch on the edge toward her.
    private func card(_ step: TourStep, number: Int, notch: (x: CGFloat, edge: VerticalEdge)) -> some View {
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
        .panel()
        .overlay(alignment: notch.edge == .top ? .topLeading : .bottomLeading) {
            // Over the card's edge by a point, so the edge opens where the notch meets it.
            Notch(up: notch.edge == .top, closed: true)
                .fill(theme.palette.surface.color)
                .overlay(Notch(up: notch.edge == .top, closed: false).stroke(Color.tone(Line.card), lineWidth: 1))
                .frame(width: 10, height: 6)
                .offset(x: notch.x - 5, y: notch.edge == .top ? -4.5 : 4.5)
                .accessibilityHidden(true)
        }
    }
}

/// The card's square-cut pointer, 8 wide at the card's edge: two sides at 45°. Its fill (`closed`)
/// reaches a point and a half into the card, over its edge; its outline is the two sides alone.
private struct Notch: Shape {
    let up: Bool
    let closed: Bool
    func path(in rect: CGRect) -> Path {
        var path = Path()
        let inset: CGFloat = 1.5
        let base = up ? rect.maxY - inset : rect.minY + inset
        let tip = up ? base - 4 : base + 4
        path.move(to: CGPoint(x: rect.midX - 4, y: base))
        path.addLine(to: CGPoint(x: rect.midX, y: tip))
        path.addLine(to: CGPoint(x: rect.midX + 4, y: base))
        if closed {
            path.addLine(to: CGPoint(x: rect.midX + 4, y: up ? rect.maxY : rect.minY))
            path.addLine(to: CGPoint(x: rect.midX - 4, y: up ? rect.maxY : rect.minY))
            path.closeSubpath()
        }
        return path
    }
}
