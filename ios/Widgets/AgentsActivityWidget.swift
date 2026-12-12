import ActivityKit
import AppIntents
import SwiftUI
import WidgetKit

@main
struct AkybaWidgets: WidgetBundle {
    var body: some Widget {
        AgentsActivityWidget()
    }
}

/// The agents on one Mac, on the Lock Screen and in the Dynamic Island, in Akyba's look. Apple draws
/// both on dark, so they use the dark colours whatever the phone's appearance.
struct AgentsActivityWidget: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: AgentsActivity.self) { context in
            LockScreenCard(mac: context.attributes.mac, state: context.state)
                .activityBackgroundTint(Color(red: 0.07, green: 0.07, blue: 0.08).opacity(0.85))
                .activitySystemActionForegroundColor(Ink.primary)
                .widgetURL(context.state.url)
        } dynamicIsland: { context in
            let state = context.state
            return DynamicIsland {
                // The camera sits in the top middle: the mark and the Mac beside it, the rest below.
                DynamicIslandExpandedRegion(.bottom) {
                    Row(mac: context.attributes.mac, state: state).padding(.horizontal, 6)
                }
            } compactLeading: {
                Mark(size: 14)
            } compactTrailing: {
                Count(state: state)
            } minimal: {
                StateSquare(state: state.needsYou > 0 ? .needsYou : .working)
            }
            .widgetURL(state.url)
        }
    }
}

/// One row, everywhere: the mark, one sentence, and No and Yes when an agent needs you.
private struct LockScreenCard: View {
    let mac: String
    let state: AgentsActivity.ContentState

    var body: some View {
        Row(mac: mac, state: state).padding(.horizontal, 16).padding(.vertical, 14)
    }
}

private struct Row: View {
    let mac: String
    let state: AgentsActivity.ContentState

    var body: some View {
        let needing = state.focus.flatMap { $0.needsYou ? $0 : nil }
        HStack(spacing: 10) {
            Mark(size: 16)
            StateSquare(state: needing != nil ? .needsYou : state.working > 0 ? .working : .yourTurn)
            Text(state.sentence)
                .font(Font.akyba(16, strong: true))
                .foregroundStyle(needing != nil ? Ink.orange : Ink.primary)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let needing {
                Button(intent: AnswerIntent(mac: mac, pane: needing.paneID, allow: false)) { Text("No") }
                    .buttonStyle(Outline(primary: false))
                Button(intent: AnswerIntent(mac: mac, pane: needing.paneID, allow: true)) { Text("Yes") }
                    .buttonStyle(Outline(primary: true))
            }
        }
    }
}

private struct Count: View {
    let state: AgentsActivity.ContentState

    var body: some View {
        let needs = state.needsYou > 0
        HStack(spacing: 5) {
            StateSquare(state: needs ? .needsYou : .working)
            Text("\(needs ? state.needsYou : state.working)")
                .font(Font.akyba(15, strong: true))
                .foregroundStyle(needs ? Ink.orange : Ink.blue)
        }
    }
}

/// The agent states' squares, as in the app: needs you filled, working half, your turn outlined.
private enum Square {
    case needsYou
    case working
    case yourTurn

    var color: Color {
        switch self {
        case .needsYou: Ink.orange
        case .working: Ink.blue
        case .yourTurn: Ink.green
        }
    }
}

private struct StateSquare: View {
    let state: Square

    var body: some View {
        ZStack {
            switch state {
            case .needsYou:
                Rectangle().fill(state.color)
            case .working:
                Rectangle().strokeBorder(state.color, lineWidth: 1.5)
                VStack(spacing: 0) { Spacer(minLength: 0); Rectangle().fill(state.color).frame(height: 5) }
            case .yourTurn:
                Rectangle().strokeBorder(state.color, lineWidth: 1.5)
            }
        }
        .frame(width: 10, height: 10)
    }
}

/// Akyba's mark, the two slanted strokes.
private struct Mark: View {
    let size: CGFloat

    var body: some View {
        Canvas { context, canvas in
            let scale = canvas.width / 500
            func shape(_ points: [CGPoint]) -> Path {
                var path = Path()
                path.addLines(points.map { CGPoint(x: $0.x * scale, y: $0.y * scale) })
                path.closeSubpath()
                return path
            }
            context.fill(shape([CGPoint(x: 0, y: 496), CGPoint(x: 190, y: 0), CGPoint(x: 310, y: 0), CGPoint(x: 120, y: 496)]), with: .color(Ink.primary))
            context.fill(shape([CGPoint(x: 265, y: 196), CGPoint(x: 385, y: 196), CGPoint(x: 500, y: 496), CGPoint(x: 380, y: 496)]), with: .color(Ink.primary.opacity(0.5)))
        }
        .frame(width: size, height: size)
    }
}

/// Cyberdeck's outlined button, its top right corner cut.
private struct Outline: ButtonStyle {
    let primary: Bool

    func makeBody(configuration: Configuration) -> some View {
        let edge = primary ? Ink.blue : Color.white.opacity(0.3)
        configuration.label
            .font(Font.akyba(15, strong: true))
            .foregroundStyle(primary ? Ink.blue : Ink.primary)
            .frame(width: 52, height: 32)
            .background(primary ? Ink.blue.opacity(0.12) : .clear, in: Cut())
            .overlay(Cut().stroke(edge, lineWidth: 1))
            .opacity(configuration.isPressed ? 0.6 : 1)
    }
}

private struct Cut: Shape {
    func path(in rect: CGRect) -> Path {
        var path = Path()
        path.move(to: CGPoint(x: rect.minX, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX - 8, y: rect.minY))
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.minY + 8))
        path.addLine(to: CGPoint(x: rect.maxX, y: rect.maxY))
        path.addLine(to: CGPoint(x: rect.minX, y: rect.maxY))
        path.closeSubpath()
        return path
    }
}

/// The dark colours from Akyba's tokens: these surfaces are always dark.
private enum Ink {
    static let primary = Palette.cyberdeck.ink.darkColor
    static let body = Palette.cyberdeck.inkBody.darkColor
    static let muted = Palette.cyberdeck.inkMuted.darkColor
    static let orange = Palette.cyberdeck.statusNeedsYou.darkColor
    static let blue = Palette.cyberdeck.statusWorking.darkColor
    static let green = Palette.cyberdeck.statusYourTurn.darkColor
}

extension Font {
    /// Rajdhani, as in the app.
    static func akyba(_ size: CGFloat, strong: Bool = false) -> Font {
        .custom(strong ? "Rajdhani-SemiBold" : "Rajdhani-Medium", size: size)
    }
}

extension TokenColor {
    var darkColor: Color {
        Color(red: dark.red, green: dark.green, blue: dark.blue, opacity: dark.alpha)
    }
}
