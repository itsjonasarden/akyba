import SwiftUI

// Akyba's components on the phone, named after the Mac's (crates/akyba/src/chrome.rs). Screens use
// these and never draw a surface, a button or a mark of their own; each asks the theme how to look.

// MARK: Surfaces

private struct PanelModifier: ViewModifier {
    @Environment(\.theme) private var theme
    let ring: Color?
    var raised = false

    func body(content: Content) -> some View {
        let shape = Rectangle()
        content
            .background(raised ? theme.palette.surfaceRaised.color : theme.palette.surface.color, in: shape)
            .overlay(shape.strokeBorder(ring ?? .tone(Line.card), lineWidth: 1))
            .contentShape(shape)
    }
}

extension View {
    /// A panel: the surface with its edge, square. `ring` colours the edge with a state (the open
    /// pane's terminal).
    func panel(ring: Color? = nil) -> some View {
        modifier(PanelModifier(ring: ring))
    }

    /// What floats above the rest (menus, sheets, questions): the raised surface with a control's
    /// stronger edge, as the Mac's `chrome::floating` draws it.
    func floating() -> some View {
        modifier(PanelModifier(ring: .tone(Line.control), raised: true))
    }
}

/// A hairline between rows. It stops where its card's edge begins: both are see-through, and one over
/// the other left a darker dot at each end.
struct Hairline: View {
    /// The card's edge at its sides; none across an iPhone's whole width.
    var inset: CGFloat = 1

    var body: some View {
        Rectangle().fill(Color.tone(Line.inside)).frame(height: 1).padding(.horizontal, inset)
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

/// What went wrong, as the Mac says it: plain words beside a red mark. Every error the app shows is
/// one of these, under a pane, on a Mac's page, in a list or a sheet.
struct Problem: View {
    @Environment(\.theme) private var theme
    let words: String

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: Spacing.iconGap) {
            AkybaIcon(name: "circle-alert", size: IconSize.inline)
                .foregroundStyle(theme.palette.red.color)
                // Centred on the first line's capitals, however many lines the words take.
                .alignmentGuide(.firstTextBaseline) { $0.height / 2 + 5 }
            // A sentence a line, so two short sentences read as two lines, not one that wraps.
            Text(words.replacingOccurrences(of: ". ", with: ".\n"))
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.ink.color)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityElement(children: .combine)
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

/// A mark, the one small square the app draws, as the playground's `mark`. An agent's state is a
/// square told apart by its fill, so colour is never the only sign: needs you filled, working half
/// filled, your turn outlined, error outlined round a dot, idle a grey outline. A file's mark is a
/// smaller plain square (changed yellow, unsaved ink), and a ticket's status a plain square in the
/// nearest of Akyba's colours to its tracker's. A square means one of these and nothing else.
struct Mark: View, @MainActor Equatable {
    enum Kind: Equatable {
        case state(AgentState)
        case file(FileMark)
        /// A ticket's status, by the colour its tracker gave it (`#rrggbb`) and its stage.
        case status(hex: String?, doing: Bool)
        /// What kind a notice is, in one of Akyba's colours.
        case hue(Hue)
    }

    /// What a file's mark says.
    enum FileMark: Equatable {
        case changed
        case unsaved
    }

    @Environment(\.theme) private var theme
    let kind: Kind

    init(state: AgentState) { kind = .state(state) }
    init(file: FileMark) { kind = .file(file) }
    init(status hex: String?, doing: Bool) { kind = .status(hex: hex, doing: doing) }
    init(hue: Hue) { kind = .hue(hue) }

    var body: some View {
        let side = Size.stateMark
        Group {
            switch kind {
            case .state(let state):
                stateSquare(state)
            case .file(let mark):
                Rectangle()
                    .fill(mark == .changed ? theme.palette.amberText.color : theme.palette.ink.color)
                    .frame(width: Size.fileMark, height: Size.fileMark)
                    .accessibilityLabel(Text(mark == .changed ? "Changed" : "Unsaved"))
            case .status(let hex, let doing):
                Rectangle()
                    .fill(Self.statusHue(hex, doing: doing).color(theme.palette))
                    .accessibilityHidden(true)
            case .hue(let hue):
                Rectangle().fill(hue.color(theme.palette)).accessibilityHidden(true)
            }
        }
        .frame(width: side, height: side)
    }

    @ViewBuilder private func stateSquare(_ state: AgentState) -> some View {
        let color = state.color(theme.palette)
        let side = Size.stateMark
        ZStack {
            switch state {
            case .needsYou:
                Rectangle().fill(color)
            case .working:
                Rectangle().strokeBorder(color, lineWidth: Size.markStroke)
                VStack(spacing: 0) {
                    Spacer(minLength: 0)
                    Rectangle().fill(color).frame(height: side / 2)
                }
            case .yourTurn:
                Rectangle().strokeBorder(color, lineWidth: Size.markStroke)
            case .error:
                Rectangle().strokeBorder(color, lineWidth: Size.markStroke)
                Rectangle().fill(color).frame(width: 3, height: 3)
            case .shell, .idle:
                Rectangle().strokeBorder(theme.palette.inkMuted.color, lineWidth: Size.markStroke)
            }
        }
        .accessibilityLabel(Text(state.words))
    }

    /// The nearest of Akyba's colours to a tracker's own, by hue, as the Mac's `status_hue` finds
    /// it: a status reads in the app's colours whatever its tracker picked.
    enum Hue: Equatable {
        case blue, orange, green, red, grey

        func color(_ palette: Palette) -> Color {
            switch self {
            case .blue: palette.blue.color
            case .orange: palette.orange.color
            case .green: palette.green.color
            case .red: palette.red.color
            case .grey: palette.inkFaint.color
            }
        }
    }

    static func statusHue(_ hex: String?, doing: Bool) -> Hue {
        // A tracker that gives a stage, not a colour: blue while it's worked on, grey otherwise (green
        // means your turn, so a done ticket doesn't borrow it).
        let fallback: Hue = doing ? .blue : .grey
        guard let hex, hex.hasPrefix("#"), hex.count == 7, let value = UInt32(hex.dropFirst(), radix: 16) else { return fallback }
        let red = Double((value >> 16) & 0xff) / 255, green = Double((value >> 8) & 0xff) / 255, blue = Double(value & 0xff) / 255
        let most = max(red, green, blue), chroma = most - min(red, green, blue)
        // Greys, near-whites and near-blacks read as no colour at all.
        guard chroma >= 0.2, most >= 0.2 else { return .grey }
        let hue: Double = switch most {
        case red: 60 * ((green - blue) / chroma + 6).truncatingRemainder(dividingBy: 6)
        case green: 60 * ((blue - red) / chroma + 2)
        default: 60 * ((red - green) / chroma + 4)
        }
        switch hue {
        case ..<15, 345...: return .red
        case ..<70: return .orange
        case ..<170: return .green
        case ..<290: return .blue
        default: return .red
        }
    }

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.kind == rhs.kind
    }
}

// MARK: Buttons

/// Akyba's button: a square outline. The primary one blue, a destructive one red,
/// a compact one shorter for inside a row.
struct ChromeButtonStyle: ButtonStyle {
    enum Kind {
        case normal
        case primary
        case danger
        case compact
        /// Words alone, muted: the way past something (a tour's Skip).
        case quiet
    }

    private var small: Bool { kind == .compact || kind == .quiet }

    @Environment(\.theme) private var theme
    @Environment(\.isEnabled) private var isEnabled
    /// In a `ButtonGroup`: as wide as it's given, so the group's buttons share one width.
    @Environment(\.fillsWidth) private var fillsWidth
    var kind: Kind = .normal
    /// Words on the left (a list of answers), not centred.
    var leading = false
    /// A compact button in the primary action's blue (a tour's Next).
    var accent = false

    func makeBody(configuration: Configuration) -> some View {
        let palette = theme.palette
        // Disabled, as the playground's: faint words in a quiet outline, no fill, whatever the kind, so
        // a primary button that can't go yet doesn't read as a washed-out blue one.
        let (edge, fill, ink): (Color, Color, Color) = switch kind {
        case _ where !isEnabled: (kind == .quiet ? .clear : .tone(Line.card), .clear, palette.inkFaint.color)
        case _ where accent, .primary: (palette.blue.color, palette.blue.color.opacity(0.12), palette.blue.color)
        case .danger: (palette.red.color, .clear, palette.red.color)
        case .normal, .compact: (.tone(Line.control), .clear, palette.ink.color)
        case .quiet: (.clear, .clear, palette.inkMuted.color)
        }
        let shape = Rectangle()
        return configuration.label
            .buttonTextStyle(small ? .secondary : .body)
            .foregroundStyle(ink)
            .frame(maxWidth: small || !leading ? nil : .infinity, alignment: leading ? .leading : .center)
            .padding(.horizontal, small ? Spacing.row : Spacing.edge)
            .frame(minHeight: small ? Size.compactButton : Size.button)
            .frame(maxWidth: small && !fillsWidth ? nil : .infinity, alignment: leading ? .leading : .center)
            .background(fill, in: shape)
            .background(kind == .quiet ? .clear : theme.palette.surface.color, in: shape)
            .overlay(shape.strokeBorder(edge, lineWidth: 1))
            .overlay(shape.fill(configuration.isPressed ? Fill.pressed : .clear))
            .contentShape(shape)
            .sensoryFeedback(.selection, trigger: configuration.isPressed) { _, pressed in pressed }
    }
}

extension View {
    /// For what frames a screen (its header, strips, the tour, a card of readings): its words stop growing
    /// at the first accessibility size, as iOS's own bars do, so what's read keeps the room.
    func framesScreen() -> some View {
        dynamicTypeSize(...DynamicTypeSize.accessibility1)
    }
}

extension EnvironmentValues {
    /// Whether a button fills the width it's given (in a `ButtonGroup`) rather than its words'.
    @Entry var fillsWidth = false
}

/// Buttons that belong together (Back and Next, Cancel and Remove), side by side, each as wide as
/// the widest of them, as the Mac's `chrome::button_group` lays them out.
struct ButtonGroup<Content: View>: View {
    var spacing: CGFloat = Spacing.between
    @ViewBuilder let content: Content

    var body: some View {
        EqualWidths(spacing: spacing) { content }
            .environment(\.fillsWidth, true)
    }
}

/// The foot of a step in a run of them, as the Mac's `chrome::step_footer`: back at the left edge, the
/// way past it all in quiet words and then the way on at the right, back and on one width.
struct StepFooter<Back: View, Skip: View, Forward: View>: View {
    @ViewBuilder let back: Back
    @ViewBuilder let skip: Skip
    @ViewBuilder let forward: Forward
    /// Back's and on's width at the size the words are set at.
    @ScaledMetric(relativeTo: .subheadline) private var width: CGFloat = 80

    var body: some View {
        HStack(spacing: Spacing.between) {
            back.environment(\.fillsWidth, true).frame(width: width)
            Spacer(minLength: 0)
            skip.lineLimit(1).fixedSize()
            forward.environment(\.fillsWidth, true).frame(width: width)
        }
    }
}

/// Its views side by side, each given the widest one's own width.
private struct EqualWidths: Layout {
    let spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
        let widest = sizes.map(\.width).max() ?? 0
        let count = CGFloat(subviews.count)
        return CGSize(width: widest * count + spacing * max(count - 1, 0), height: sizes.map(\.height).max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let widest = subviews.map { $0.sizeThatFits(.unspecified).width }.max() ?? 0
        for (index, subview) in subviews.enumerated() {
            let x = bounds.minX + CGFloat(index) * (widest + spacing)
            subview.place(at: CGPoint(x: x, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(width: widest, height: bounds.height))
        }
    }
}

extension ButtonStyle where Self == ChromeButtonStyle {
    static var akyba: ChromeButtonStyle { ChromeButtonStyle() }
    static var akybaPrimary: ChromeButtonStyle { ChromeButtonStyle(kind: .primary) }
    static var akybaDanger: ChromeButtonStyle { ChromeButtonStyle(kind: .danger) }
    static var akybaCompact: ChromeButtonStyle { ChromeButtonStyle(kind: .compact) }
    static var akybaQuiet: ChromeButtonStyle { ChromeButtonStyle(kind: .quiet) }
}

/// A row you tap: its own look, with the pressed fill over it while a finger is on it (the Mac's
/// pointer down), across the whole row.
struct RowStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .overlay { if configuration.isPressed { Rectangle().fill(Fill.pressed) } }
            .contentShape(Rectangle())
    }
}

/// The chevron at the end of a row that opens something. Its arrow sits in the middle of its box, so
/// the box runs past the row's inset by the room it leaves: the arrow ends where counts and + do.
struct RowChevron: View {
    @Environment(\.theme) private var theme
    var size: CGFloat = IconSize.control

    var body: some View {
        AkybaIcon(name: "chevron-right", size: size)
            .foregroundStyle(theme.palette.inkFaint.color)
            // 8 of the icon's 24 units are empty at its right.
            .padding(.trailing, -size / 3)
    }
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

// MARK: Tracks

/// Controls that belong together, side by side on a sunk strip, as the playground's simulator
/// track: the control fill round them, 4 points of it on every side.
struct Track<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        SharedRoom { content }
            .padding(Spacing.chip)
            .background(Color.tone(Tone.control), in: Rectangle())
    }
}

/// Its views side by side, each as wide as it needs plus an equal share of the room left, so the
/// gaps between their faces are even however long their words.
private struct SharedRoom: Layout {
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
        let needed = sizes.map(\.width).reduce(0, +)
        return CGSize(width: max(proposal.width ?? needed, needed), height: sizes.map(\.height).max() ?? 0)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let widths = subviews.map { $0.sizeThatFits(.unspecified).width }
        let share = max(bounds.width - widths.reduce(0, +), 0) / CGFloat(max(subviews.count, 1))
        var x = bounds.minX
        for (subview, width) in zip(subviews, widths) {
            subview.place(at: CGPoint(x: x, y: bounds.minY), proposal: ProposedViewSize(width: width + share, height: bounds.height))
            x += width + share
        }
    }
}

/// An item in a `Track`, as the playground's: its icon and words in ink, the pressed fill while a
/// finger is on it or while it's on (`selected`), with no outline, as a tab or a button group's
/// chosen item.
struct TrackItemStyle: ButtonStyle {
    @Environment(\.theme) private var theme
    @Environment(\.isEnabled) private var isEnabled
    var selected = false

    func makeBody(configuration: Configuration) -> some View {
        let shape = Rectangle()
        return configuration.label
            .buttonTextStyle(.secondary)
            .foregroundStyle(theme.palette.ink.color)
            .lineLimit(1)
            .frame(maxWidth: .infinity, minHeight: Size.target)
            .background(selected || configuration.isPressed ? Fill.pressed : .clear, in: shape)
            .opacity(isEnabled ? 1 : 0.4)
            .contentShape(shape)
            .sensoryFeedback(.selection, trigger: configuration.isPressed) { _, pressed in pressed }
    }
}

/// A track item's face: its icon, and its words when `words` (when the track has the room).
struct TrackLabel: View {
    let icon: String
    let title: String
    var words = true

    var body: some View {
        HStack(spacing: Spacing.between) {
            AkybaIcon(name: icon, size: IconSize.control)
            if words { Text(title).fixedSize() }
        }
        .padding(.horizontal, Spacing.between)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(title))
    }
}

// MARK: Text

/// The one small heading over a part of a list, as the playground's `heading` and the Mac's
/// `chrome::heading`: capitals in the second grey at 450, at the card's edge, and how many it holds
/// after it in the faint grey when `count` is given.
struct SectionLabel: View {
    @Environment(\.theme) private var theme
    let text: String
    var count: Int?

    var body: some View {
        HStack(spacing: Spacing.between) {
            Text(text)
                .foregroundStyle(theme.palette.inkMuted.color)
            if let count {
                Text(verbatim: String(count))
                    .foregroundStyle(theme.palette.inkFaint.color)
            }
        }
        .textStyle(.label)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

/// A screen with one thing to say, as the playground's empty screen: a picture, the
/// headline, a line in the second grey, and what to do, everything 16 apart.
struct Message<Actions: View>: View {
    @Environment(\.theme) private var theme
    var icon: String?
    var tint: Color?
    var mark = false
    let title: String
    let words: String
    @ViewBuilder var actions: Actions

    var body: some View {
        // In the middle of the screen, and scrolling when large text makes it taller than that.
        GeometryReader { room in
            ScrollView {
                message.frame(maxWidth: .infinity, minHeight: room.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
    }

    private var message: some View {
        VStack(spacing: Spacing.edge) {
            Group {
                if mark {
                    AkybaMark(size: IconSize.picture)
                } else if let icon {
                    AkybaIcon(name: icon, size: IconSize.picture)
                }
            }
            .foregroundStyle(tint ?? theme.palette.ink.color)

            Text(title)
                .textStyle(.headline)
                .foregroundStyle(theme.palette.ink.color)

            Text(words)
                .textStyle(.body)
                .foregroundStyle(theme.palette.inkMuted.color)
                .frame(maxWidth: Size.messageWidth)

            // One stack, so its buttons sit a control's gap apart rather than each taking the
            // space above meant for the whole group.
            VStack(spacing: Spacing.between) { actions }
                .frame(minWidth: 220)
                .fixedSize()
        }
        .multilineTextAlignment(.center)
        .padding(.horizontal, Spacing.message)
    }
}

// MARK: Settings controls

/// How wide a setting's control is, switch or selector, so every setting's words wrap at the same
/// place (the Mac's control column).
enum ControlColumn {
    static let width: CGFloat = 140
}

/// Akyba's switch, drawn as the Mac draws it: the word, then a box two knobs wide whose square knob
/// sits right and lit when on, left and dim when off.
struct Switch: View {
    @Environment(\.theme) private var theme
    let label: String
    @Binding var isOn: Bool
    /// As wide as it is, beside another control or long words, instead of the settings' column.
    var fitted = false

    var body: some View {
        Button { isOn.toggle() } label: {
            HStack(spacing: Spacing.iconGap) {
                Text(isOn ? String(localized: "On") : String(localized: "Off"))
                    .textStyle(.secondary)
                    .foregroundStyle(isOn ? theme.palette.ink.color : theme.palette.inkMuted.color)
                // The Mac's: a 12 point square knob, 2 in from the edge of a box 32 by 16 on the
                // surface.
                ZStack(alignment: isOn ? .trailing : .leading) {
                    Rectangle().fill(theme.palette.surface.color)
                    Rectangle().strokeBorder(Color.tone(Line.control), lineWidth: 1)
                    Rectangle()
                        .fill(isOn ? theme.palette.ink.color : Color.tone(Tone.strong))
                        .frame(width: 12, height: 12)
                        .padding(2)
                }
                .frame(width: 32, height: 16)
            }
            .frame(width: fitted ? nil : ControlColumn.width, alignment: .trailing)
            .frame(minHeight: Size.target)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .framesScreen()
        .sensoryFeedback(.selection, trigger: isOn)
        .accessibilityLabel(Text(label))
        .accessibilityValue(Text(isOn ? "On" : "Off"))
        .accessibilityAddTraits(.isToggle)
    }
}

/// A choice of one value, as the Mac's dropdowns: the value with a ⌄ in a square field; tapping it
/// opens Akyba's menu under it, the chosen value ticked.
struct Dropdown<Value: Hashable>: View {
    @Environment(\.theme) private var theme
    let label: String
    let values: [Value]
    let name: (Value) -> String
    @Binding var selection: Value

    var body: some View {
        MenuButton(accessibilityLabel: label) {
            values.map { value in
                .item(.init(title: name(value), checked: value == selection) { selection = value })
            }
        } label: {
            HStack(spacing: Spacing.iconGap) {
                Text(name(selection))
                    .buttonTextStyle(.secondary)
                    .foregroundStyle(theme.palette.ink.color)
                    .lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
                AkybaIcon(name: "chevron-down", size: IconSize.inline)
                    .foregroundStyle(theme.palette.inkMuted.color)
            }
            .padding(.horizontal, Spacing.row)
            .frame(width: ControlColumn.width)
            .frame(minHeight: Size.compactButton)
            // The field's quiet fill under a control's edge, as the playground's dropdown.
            .background(Rectangle().fill(Fill.field))
            .overlay(Rectangle().strokeBorder(Color.tone(Line.control), lineWidth: 1))
            .contentShape(Rectangle())
        }
        .framesScreen()
        .sensoryFeedback(.selection, trigger: selection)
        .accessibilityValue(Text(name(selection)))
    }
}

/// A one-line field, as the playground's: the field fill (the tokens' `field` tone, white at 8% in
/// dark, a 5% black wash in light), no outline, focused or not (the caret says it), its words at
/// the controls' size and its prompt in the second grey. A search has the bracketed magnifier before
/// its words, grey until something is typed.
struct Field: View {
    @Environment(\.theme) private var theme
    @Binding var text: String
    let prompt: String
    /// The icon before the words: `Field.search` for a search.
    var icon: String?

    static let search = "scan-search"

    var body: some View {
        HStack(spacing: Spacing.between) {
            if let icon {
                AkybaIcon(name: icon, size: IconSize.inline)
                    .foregroundStyle(text.isEmpty ? theme.palette.inkMuted.color : theme.palette.ink.color)
            }
            TextField(text: $text, prompt: Text(prompt).foregroundStyle(theme.palette.inkMuted.color)) { Text(prompt) }
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.ink.color)
        }
        .padding(.horizontal, Spacing.row)
        .frame(minHeight: Size.button)
        .background(Fill.field, in: Rectangle())
    }
}
