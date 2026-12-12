import SwiftUI

// Akyba's components on the phone, named after the Mac's (crates/akyba/src/chrome.rs). Screens use
// these and never draw a surface, a button or a mark of their own; each asks the theme how to look.

// MARK: Surfaces

/// A rectangle with its top right corner cut `cut` points along each edge: Cyberdeck's one cut,
/// on panels, buttons and fields alike.
struct CutCorner: InsettableShape {
    var cut: CGFloat
    var inset: CGFloat = 0

    func path(in rect: CGRect) -> Path {
        let rect = rect.insetBy(dx: inset, dy: inset)
        // The cut shrinks with the inset, so a stroke drawn inside follows the fill's edge.
        let cut = max(cut - inset * 0.41, 0)
        var path = Path()
        path.move(to: CGPoint(x: rect.minX, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX - cut, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY + cut))
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY))
        path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY))
        path.closeSubpath()
        return path
    }

    func inset(by amount: CGFloat) -> CutCorner {
        CutCorner(cut: cut, inset: inset + amount)
    }
}

private struct PanelModifier: ViewModifier {
    @Environment(\.theme) private var theme
    let ring: Color?
    let cut: CGFloat?

    func body(content: Content) -> some View {
        let shape = CutCorner(cut: cut ?? theme.panelCut)
        content
            .background(theme.palette.surface.color, in: shape)
            .overlay(shape.strokeBorder(ring ?? .tone(Line.card), lineWidth: 1))
            .contentShape(shape)
    }
}

extension View {
    /// A panel: the surface with its edge, its top right cut. `ring` colours the edge with a
    /// state (the open pane's terminal).
    func panel(ring: Color? = nil, cut: CGFloat? = nil) -> some View {
        modifier(PanelModifier(ring: ring, cut: cut))
    }
}

/// A hairline between rows.
struct Hairline: View {
    var body: some View {
        Rectangle().fill(Color.tone(Line.inside)).frame(height: 1)
    }
}

// MARK: Icons

/// One of Akyba's icons, from the asset catalog (scripts/ios-icons.mjs): Cyberdeck's sharp
/// version, in the text colour unless tinted. Large ones use their thin version, so every icon has
/// the Mac's line weight.
struct AkybaIcon: View {
    let name: String
    var size: CGFloat = IconSize.inline

    var body: some View {
        Image(size >= 40 ? name + ".large" : name)
            .renderingMode(.template)
            .resizable()
            .scaledToFit()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

/// Akyba's mark, the two slanted strokes.
struct AkybaMark: View {
    var size: CGFloat = 22

    var body: some View {
        Canvas { context, canvas in
            let scale = canvas.width / 500
            func shape(_ points: [CGPoint]) -> Path {
                var path = Path()
                path.addLines(points.map { CGPoint(x: $0.x * scale, y: $0.y * scale) })
                path.closeSubpath()
                return path
            }
            context.fill(shape([CGPoint(x: 0, y: 496), CGPoint(x: 190, y: 0), CGPoint(x: 310, y: 0), CGPoint(x: 120, y: 496)]), with: .foreground)
            var half = context
            half.opacity = 0.5
            half.fill(shape([CGPoint(x: 265, y: 196), CGPoint(x: 385, y: 196), CGPoint(x: 500, y: 496), CGPoint(x: 380, y: 496)]), with: .foreground)
        }
        .frame(width: size, height: size * 496 / 500)
        .accessibilityLabel(Text("Akyba"))
    }
}

// MARK: Marks

/// An agent's state: a square in its colour, each state with its own fill, so colour is never the
/// only sign. Needs you filled, working half filled, your turn outlined, error outlined with a dot,
/// idle a faint outline. A square means an agent's state and nothing else.
struct StateMark: View, @MainActor Equatable {
    @Environment(\.theme) private var theme
    let state: AgentState

    var body: some View {
        let color = state.color(theme.palette)
        let side = Size.stateMark
        ZStack {
            switch state {
            case .needsYou:
                Rectangle().fill(color)
            case .working:
                Rectangle().strokeBorder(color, lineWidth: 1.5)
                VStack(spacing: 0) {
                    Spacer(minLength: 0)
                    Rectangle().fill(color).frame(height: side / 2)
                }
            case .yourTurn:
                Rectangle().strokeBorder(color, lineWidth: 1.5)
            case .error:
                Rectangle().strokeBorder(color, lineWidth: 1.5)
                Rectangle().fill(color).frame(width: 3, height: 3)
            case .shell, .idle:
                Rectangle().strokeBorder(theme.palette.inkFaint.color, lineWidth: 1.5).padding(1)
            }
        }
        .frame(width: side, height: side)
        .accessibilityLabel(Text(state.words))
    }

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.state == rhs.state
    }
}

// MARK: Buttons

/// Akyba's button: an outline with its top right cut. The primary one blue, a destructive one red,
/// a compact one shorter for inside a row.
struct AkybaButtonStyle: ButtonStyle {
    enum Kind {
        case normal
        case primary
        case danger
        case compact
    }

    @Environment(\.theme) private var theme
    @Environment(\.isEnabled) private var isEnabled
    var kind: Kind = .normal
    /// Words on the left (a list of answers), not centred.
    var leading = false

    func makeBody(configuration: Configuration) -> some View {
        let palette = theme.palette
        let (edge, fill, ink): (Color, Color, Color) = switch kind {
        case .primary: (palette.blue.color, palette.blue.color.opacity(0.12), palette.blue.color)
        case .danger: (palette.red.color, .clear, palette.red.color)
        case .normal, .compact: (.tone(Line.control), .clear, palette.ink.color)
        }
        let shape = CutCorner(cut: kind == .compact ? theme.compactCut : theme.controlCut)
        return configuration.label
            .textStyle(kind == .compact ? .secondary : .body, strong: true)
            .foregroundStyle(ink)
            .frame(maxWidth: kind == .compact || !leading ? nil : .infinity, alignment: leading ? .leading : .center)
            .padding(.horizontal, kind == .compact ? Spacing.iconGap : Spacing.edge)
            .frame(minHeight: kind == .compact ? Size.compactButton : Size.button)
            .frame(maxWidth: kind == .compact ? nil : .infinity, alignment: leading ? .leading : .center)
            .background(fill, in: shape)
            .background(theme.palette.surface.color, in: shape)
            .overlay(shape.strokeBorder(edge, lineWidth: 1))
            .overlay(shape.fill(Color.tone(configuration.isPressed ? Tone.pressed : 0)))
            .opacity(isEnabled ? 1 : 0.4)
            .contentShape(shape)
            .sensoryFeedback(.selection, trigger: configuration.isPressed) { _, pressed in pressed }
    }
}

extension ButtonStyle where Self == AkybaButtonStyle {
    static var akyba: AkybaButtonStyle { AkybaButtonStyle() }
    static var akybaPrimary: AkybaButtonStyle { AkybaButtonStyle(kind: .primary) }
    static var akybaDanger: AkybaButtonStyle { AkybaButtonStyle(kind: .danger) }
    static var akybaCompact: AkybaButtonStyle { AkybaButtonStyle(kind: .compact) }
}

/// A bare icon button: the header's back and ⋯, a row's +. 44 points to touch, the icon alone to see.
struct IconButton: View {
    @Environment(\.theme) private var theme
    let icon: String
    let label: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            AkybaIcon(name: icon, size: IconSize.control)
                .foregroundStyle(theme.palette.ink.color)
                .frame(width: Size.target, height: Size.target)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(label))
        .accessibilityShowsLargeContentViewer()
    }
}

// MARK: Text

/// A group's label, in capitals, at the card's edge.
struct SectionLabel: View {
    @Environment(\.theme) private var theme
    let text: String

    var body: some View {
        Text(text)
            .textStyle(.label)
            .foregroundStyle(theme.palette.inkFaint.color)
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A screen with one thing to say: a picture, a headline, a line, and what to do.
struct Message<Actions: View>: View {
    @Environment(\.theme) private var theme
    var icon: String?
    var tint: Color?
    var mark = false
    let title: String
    let words: String
    @ViewBuilder var actions: Actions

    var body: some View {
        VStack(spacing: Spacing.iconGap) {
            Spacer()
            Group {
                if mark {
                    AkybaMark(size: IconSize.picture)
                } else if let icon {
                    AkybaIcon(name: icon, size: IconSize.picture)
                }
            }
            .foregroundStyle(tint ?? theme.palette.ink.color)
            .padding(.bottom, Spacing.iconGap)

            Text(title)
                .textStyle(.headline)
                .foregroundStyle(theme.palette.ink.color)

            Text(words)
                .textStyle(.body)
                .foregroundStyle(theme.palette.inkMuted.color)

            actions
                .frame(minWidth: 220)
                .fixedSize()
                .padding(.top, Spacing.edge)
            Spacer()
        }
        .multilineTextAlignment(.center)
        .padding(.horizontal, Spacing.message)
        .frame(maxWidth: .infinity)
    }
}

// MARK: Settings controls

/// How wide a setting's control is, switch or selector, so every setting's words wrap at the same
/// place (the Mac's control column).
enum ControlColumn {
    static let width: CGFloat = 140
}

/// Akyba's switch, drawn as the Mac draws it: the word, then a cut box whose cut block sits right
/// and lit when on, left and dim when off.
struct AkybaSwitch: View {
    @Environment(\.theme) private var theme
    let label: String
    @Binding var isOn: Bool

    var body: some View {
        Button { isOn.toggle() } label: {
            HStack(spacing: Spacing.iconGap) {
                Text(isOn ? String(localized: "On") : String(localized: "Off"))
                    .textStyle(.secondary)
                    .foregroundStyle(isOn ? theme.palette.ink.color : theme.palette.inkMuted.color)
                // The Mac's proportions: a 52 by 22 box sunk to the ground, a 22 wide block in it.
                ZStack(alignment: isOn ? .trailing : .leading) {
                    CutCorner(cut: 6).fill(theme.palette.ground.color)
                    CutCorner(cut: 6).strokeBorder(Color.tone(Line.control), lineWidth: 1)
                    CutCorner(cut: 5)
                        .fill(isOn ? theme.palette.ink.color : Color.tone(Tone.strong))
                        .frame(width: 22)
                        .padding(3)
                }
                .frame(width: 52, height: 22)
            }
            .frame(width: ControlColumn.width, alignment: .trailing)
            .frame(minHeight: Size.target)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .sensoryFeedback(.selection, trigger: isOn)
        .accessibilityLabel(Text(label))
        .accessibilityValue(Text(isOn ? "On" : "Off"))
        .accessibilityAddTraits(.isToggle)
    }
}

/// Akyba's choice of a few values, drawn as the Mac draws it: outlined arrows either side of the
/// value, a dash under it for each value with the chosen one lit. Tapping the value steps on.
struct AkybaSelector<Value: Hashable>: View {
    @Environment(\.theme) private var theme
    let label: String
    let values: [Value]
    let name: (Value) -> String
    @Binding var selection: Value

    var body: some View {
        let index = values.firstIndex(of: selection) ?? 0
        HStack(spacing: 0) {
            step(left: true, to: index > 0 ? index - 1 : nil)
            Button { selection = values[(index + 1) % values.count] } label: {
                Text(name(selection))
                    .textStyle(.secondary, strong: true)
                    .foregroundStyle(theme.palette.ink.color)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .overlay(alignment: .bottom) {
                        HStack(spacing: 3) {
                            ForEach(values.indices, id: \.self) { position in
                                Rectangle()
                                    .fill(position == index ? theme.palette.ink.color : Color.tone(Tone.strong))
                                    .frame(width: 10, height: 2)
                            }
                        }
                        .padding(.bottom, 3)
                    }
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            step(left: false, to: index < values.count - 1 ? index + 1 : nil)
        }
        .frame(width: ControlColumn.width, height: Size.compactButton)
        .background(CutCorner(cut: theme.controlCut).fill(Color.tone(Tone.wash)))
        .overlay(CutCorner(cut: theme.controlCut).strokeBorder(Color.tone(Line.control), lineWidth: 1))
        .sensoryFeedback(.selection, trigger: selection)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(label))
        .accessibilityValue(Text(name(selection)))
        .accessibilityAdjustableAction { direction in
            switch direction {
            case .increment: if index < values.count - 1 { selection = values[index + 1] }
            case .decrement: if index > 0 { selection = values[index - 1] }
            @unknown default: break
            }
        }
    }

    private func step(left: Bool, to: Int?) -> some View {
        Button { if let to { selection = values[to] } } label: {
            Arrow(left: left)
                .stroke(to == nil ? Color.tone(Tone.strong) : theme.palette.ink.color, lineWidth: 1.2)
                .frame(width: 9, height: 11)
                .frame(width: 32, height: Size.compactButton)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(to == nil)
    }
}

/// The selector's arrow: an outlined triangle pointing left or right.
private struct Arrow: Shape {
    let left: Bool

    func path(in rect: CGRect) -> Path {
        var path = Path()
        let (tip, back) = left ? (rect.minX, rect.maxX) : (rect.maxX, rect.minX)
        path.move(to: CGPoint(x: back, y: rect.minY))
        path.addLine(to: CGPoint(x: tip, y: rect.midY))
        path.addLine(to: CGPoint(x: back, y: rect.maxY))
        path.closeSubpath()
        return path
    }
}
