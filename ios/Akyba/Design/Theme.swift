import SwiftUI
import UIKit

/// Akyba's two themes, as on the Mac: Cyberdeck (the default) and Saturn.
enum Theme: String, CaseIterable, Identifiable, Sendable {
    case cyberdeck
    case saturn

    var id: String { rawValue }

    var name: String {
        switch self {
        case .cyberdeck: String(localized: "Cyberdeck")
        case .saturn: String(localized: "Saturn")
        }
    }

    var palette: Palette {
        switch self {
        case .cyberdeck: .cyberdeck
        case .saturn: .saturn
        }
    }

    /// The interface's typeface, as on the Mac.
    var fontName: String {
        switch self {
        case .cyberdeck: "Rajdhani-Medium"
        case .saturn: "Urbanist-Regular"
        }
    }

    /// The interface's typeface for names and controls (weight 500 on the Mac).
    var strongFontName: String {
        switch self {
        case .cyberdeck: "Rajdhani-SemiBold"
        case .saturn: "Urbanist-Medium"
        }
    }

    /// Cyberdeck draws square corners; Saturn rounds them.
    var rounds: Bool { self == .saturn }

    func corner(_ radius: CGFloat) -> CGFloat {
        rounds ? radius : 0
    }
}

extension TokenColor {
    /// The colour in the current appearance.
    var color: Color {
        Color(uiColor: uiColor)
    }

    var uiColor: UIColor {
        UIColor { traits in
            let rgba = traits.userInterfaceStyle == .dark ? dark : light
            return UIColor(red: rgba.red, green: rgba.green, blue: rgba.blue, alpha: rgba.alpha)
        }
    }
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

/// Akyba's type scale on the phone: sizes a touch larger than the Mac's, for a hand-held screen.
enum TextStyle {
    case title
    case name
    case body
    case meta

    var size: CGFloat {
        switch self {
        case .title: 22
        case .name: 17
        case .body: 15
        case .meta: 13
        }
    }

    var strong: Bool {
        switch self {
        case .title, .name: true
        case .body, .meta: false
        }
    }
}

private struct TextStyleModifier: ViewModifier {
    @Environment(\.theme) private var theme
    let style: TextStyle

    func body(content: Content) -> some View {
        content.font(.custom(style.strong ? theme.strongFontName : theme.fontName, size: style.size, relativeTo: .body))
    }
}

extension View {
    /// Text in Akyba's type scale and the theme's typeface.
    func textStyle(_ style: TextStyle) -> some View {
        modifier(TextStyleModifier(style: style))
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
