import SwiftUI
import UIKit

/// Akyba's look. One theme today, Cyberdeck, as on the Mac; it stays a type so a new theme is one
/// more case and its values, the way design/tokens.json lists themes. Components ask the theme how
/// to draw; screens never ask which theme is on.
enum Theme: String, CaseIterable, Identifiable, Sendable {
    case cyberdeck

    var id: String { rawValue }

    var name: String {
        switch self {
        case .cyberdeck: String(localized: "Cyberdeck")
        }
    }

    var palette: Palette {
        switch self {
        case .cyberdeck: .cyberdeck
        }
    }

    /// Oxanium, the Mac's face, at a weight of the type scale, as the playground sets it: 300 for
    /// headlines, 350 text, 400 controls, 450 names and key words, never above it. Medium, SemiBold
    /// and Bold are only for Bold Text, which sets everything a step heavier.
    func fontName(weight: Int) -> String {
        switch weight {
        case ..<325: "Oxanium-Light"
        // Instances of Oxanium's variable font, as on the Mac: running text, and names.
        case ..<375: "Oxanium-Text350"
        case ..<425: "Oxanium-Regular"
        case ..<475: "Oxanium-Button450"
        case ..<550: "Oxanium-Medium"
        case ..<650: "Oxanium-SemiBold"
        default: "Oxanium-Bold"
        }
    }

    /// Running text.
    var fontName: String { fontName(weight: 350) }
    /// Key words, and bold in running text: a step over it that isn't heavy.
    var strongFontName: String { fontName(weight: 450) }

    /// Oxanium's letter spacing at `weight` and `size`, in ems, from design/tokens.json
    /// (`type.tracking`): measured to keep its letters as far apart, for their counters, at every
    /// weight; from 22 points up a headline's are 0.025em closer, as on the Mac.
    static func tracking(weight: Int, size: CGFloat) -> CGFloat {
        let spacing: CGFloat = switch weight {
        case ..<325: 0.01
        case ..<375: 0.005
        case ..<425: 0
        case ..<475: -0.005
        case ..<550: -0.01
        case ..<650: -0.02
        default: -0.03
        }
        return size >= 22 ? spacing - 0.025 : spacing
    }
    var monoFontName: String { "JetBrainsMonoRoman-Regular" }

    /// Every button's words, the primary one's too: its blue sets it apart, not its weight.
    static let buttonWeight = 400
}

extension Palette {
    /// The name of a row in a list (a pane, a group, an issue, a pull request), as the Mac's
    /// `chrome::row_name`: it leads its row in ink, chosen or not; the row's fill says which is chosen.
    func rowName() -> Color { ink.color }
    /// What steps back in a list on a card, as the Mac's `chrome::row_quiet`: an issue's id, in the
    /// faint grey.
    var rowQuiet: Color { inkFaint.color }
}

extension TokenColor {
    /// The colour in the current appearance.
    nonisolated var color: Color {
        Color(uiColor: uiColor)
    }

    /// Resolved on whatever thread SwiftUI draws on, so it belongs to no actor (see `Color.tone`).
    nonisolated var uiColor: UIColor {
        let dark = dark, light = light
        return UIColor { @Sendable traits in
            let rgba = traits.userInterfaceStyle == .dark ? dark : light
            return UIColor(red: rgba.red, green: rgba.green, blue: rgba.blue, alpha: rgba.alpha)
        }
    }

    /// The dark colour whatever the appearance: for what iOS always draws dark (the Live Activity's
    /// card, the Dynamic Island).
    var darkColor: Color {
        Color(red: dark.red, green: dark.green, blue: dark.blue, opacity: dark.alpha)
    }
}

extension Color {
    /// A relative fill or stroke, as the Mac's tones: white in dark mode, black in light, at `alpha`.
    /// Resolved wherever SwiftUI draws, a text field's background thread included, so the provider
    /// belongs to no actor: under the app's main-actor default it would trap off the main thread.
    nonisolated static func tone(_ alpha: Double) -> Color {
        Color(uiColor: UIColor { @Sendable traits in
            traits.userInterfaceStyle == .dark ? UIColor(white: 1, alpha: alpha) : UIColor(white: 0, alpha: alpha)
        })
    }

    /// A relative fill whose strength differs between the appearances, as the tokens' tones that
    /// give a dark and a light value.
    nonisolated static func tone(dark: Double, light: Double) -> Color {
        Color(uiColor: UIColor { @Sendable traits in
            traits.userInterfaceStyle == .dark ? UIColor(white: 1, alpha: dark) : UIColor(white: 0, alpha: light)
        })
    }
}

/// The tones' strengths, as design/tokens.json names them.
/// Which grey a line is, by what it belongs to: lighter the further it sits from the ground.
/// Inside a card, the hairline between its rows; a card's own edge, where it meets the ground; and
/// the edge of what you press or what floats above the rest (buttons, fields, switches, menus).
/// A state's colour (blue, orange, green) replaces a card's edge; nothing else picks its own grey.
enum Line {
    static let inside = Tone.separator
    static let card = Tone.edge
    static let control = Tone.outline
}

/// The fills of what's touched and what's picked, as the playground's: a row or control under a finger
/// takes `pressed` (the Mac's pointer down), the row that's picked or shown takes `selected`, the
/// stronger of the two. Light mode is lighter than dark's tones would make it (hover 4%, pressed 8%,
/// picked 9% black), so a picked row reads clearly without turning heavy on a pale card; dark picks
/// with Grey 4, the strong line's solid grey.
enum Fill {
    /// A setting's slab and what else stands as its own card on a screen: a step lighter than the
    /// ground in dark, white in light.
    static var slab: Color {
        let grey = Palette.cyberdeck.control.dark
        return Color(uiColor: UIColor { @Sendable traits in
            traits.userInterfaceStyle == .dark
                ? UIColor(red: grey.red, green: grey.green, blue: grey.blue, alpha: 1)
                : UIColor(white: 1, alpha: 1)
        })
    }

    static var pressed: Color { .tone(dark: Tone.pressed, light: 0.08) }
    static var selected: Color {
        let grey = Palette.cyberdeck.lineStrong.dark
        return Color(uiColor: UIColor { @Sendable traits in
            traits.userInterfaceStyle == .dark
                ? UIColor(red: grey.red, green: grey.green, blue: grey.blue, alpha: 1)
                : UIColor(white: 0, alpha: 0.09)
        })
    }
}

enum Tone {
    static let wash = 0.03
    static let faint = 0.05
    static let track = 0.07
    static let control = 0.08
    static let separator = 0.1
    static let pressed = 0.12
    static let rule = 0.14
    static let edge = 0.16
    static let strong = 0.24
    static let outline = 0.3
    /// The ring of the pane in focus: ink at this strength, light and dark alike (the token "focus").
    static let focus = 0.55
}

private struct ThemeKey: EnvironmentKey {
    static let defaultValue = Theme.cyberdeck
}

extension EnvironmentValues {
    var theme: Theme {
        get { self[ThemeKey.self] }
        set { self[ThemeKey.self] = newValue }
    }
}

/// Akyba's type scale on the phone, as `phone.type` in design/tokens.json gives it, in Oxanium, the
/// Mac's face. Each size follows Dynamic Type from the text style it sits on.
enum TextStyle {
    /// A screen's name: 19, at the text's weight, as the playground's title.
    case title
    /// A pane's or Mac's name in a row: 16, at 450.
    case name
    /// Running text: 15.
    case body
    /// Second lines, details: 13.
    case secondary
    /// A group's label, in capitals: 12, at 450.
    case label
    /// A screen's one message: the Mac's headline, 26 in Light.
    case headline

    var size: CGFloat {
        switch self {
        case .headline: 26
        case .title: 19
        case .name: 16
        case .body: 15
        case .secondary: 13
        case .label: 12
        }
    }

    /// From one baseline to the next, on the 4-point grid: the gap between lines kept in proportion
    /// to Oxanium's x-height, wider for running text than for names and titles.
    var lineHeight: CGFloat {
        switch self {
        case .headline: 32
        case .title: 24
        case .name: 20
        case .body: 24
        case .secondary: 20
        case .label: 16
        }
    }

    var weight: Int {
        switch self {
        case .headline: 300
        case .name, .label: 450
        case .title, .body, .secondary: 350
        }
    }

    /// Space after each letter, in ems: Oxanium's at the style's weight, as on the Mac, and more for
    /// capitals.
    var tracking: CGFloat {
        self == .label ? 0.05 : Theme.tracking(weight: weight, size: size)
    }

    var relativeTo: Font.TextStyle {
        switch self {
        case .headline: .title2
        case .title: .title3
        case .name: .headline
        case .body: .callout
        case .secondary: .subheadline
        case .label: .footnote
        }
    }
}

private struct TextStyleModifier: ViewModifier {
    @Environment(\.theme) private var theme
    @Environment(\.legibilityWeight) private var legibility
    let style: TextStyle
    let strong: Bool?
    var weight: Int?

    func body(content: Content) -> some View {
        let weight = self.weight ?? strong.map { $0 ? max(style.weight, 450) : 350 } ?? style.weight
        // Bold Text makes the face one weight heavier; custom fonts don't follow it by themselves.
        let name = theme.fontName(weight: legibility == .bold ? weight + 100 : weight)
        let font = UIFont(name: name, size: style.size)
        // The line's height is the style's; SwiftUI adds the difference between lines only.
        let natural = font?.lineHeight ?? style.size
        // SwiftUI centres a line on the font's ascent and descent; Oxanium's capitals then sit
        // above the middle of a row or a button. Moving the words down by the difference, and
        // their baseline with them, centres them on their capitals, as on the Mac.
        let lower = font.map { ($0.capHeight - $0.ascender - $0.descender) / 2 } ?? 0
        let text = content
            .font(.custom(name, size: style.size, relativeTo: style.relativeTo))
            .tracking(style.tracking * style.size)
            .lineSpacing(max(0, style.lineHeight - natural))
            .padding(.top, lower)
            .padding(.bottom, -lower)
        if style == .label {
            return AnyView(text.textCase(.uppercase))
        }
        return AnyView(text)
    }
}

extension View {
    /// Text in Akyba's type scale and the theme's typeface; `strong` overrides the style's weight.
    func textStyle(_ style: TextStyle, strong: Bool? = nil) -> some View {
        modifier(TextStyleModifier(style: style, strong: strong))
    }

    /// A button's words: the style's size in the buttons' weight, 450, a touch firmer than text.
    func buttonTextStyle(_ style: TextStyle) -> some View {
        modifier(TextStyleModifier(style: style, strong: nil, weight: Theme.buttonWeight))
    }
}

extension AgentState {
    /// The colour that says it, as on the Mac: blue working, orange needs you, green your turn,
    /// red errors; the rest neutral.
    func color(_ palette: Palette) -> Color {
        switch self {
        case .working: palette.statusWorking.color
        case .needsYou: palette.statusNeedsYou.color
        case .yourTurn: palette.statusYourTurn.color
        case .error: palette.statusError.color
        case .shell, .idle: palette.statusIdle.color
        }
    }

    var words: String {
        switch self {
        case .shell: String(localized: "Shell")
        case .idle: String(localized: "Idle")
        case .working: String(localized: "Working")
        case .needsYou: String(localized: "Needs you")
        case .yourTurn: String(localized: "Your turn")
        case .error: String(localized: "Error")
        }
    }
}
