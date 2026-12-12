import ActivityKit
import SwiftUI
import WidgetKit

@main
struct AkybaWidgets: WidgetBundle {
    var body: some Widget {
        AgentsActivityWidget()
    }
}

/// The agents' Live Activity: the counts and the pane that needs you, on the Lock Screen and in
/// the Dynamic Island. Colours as everywhere in Akyba: orange needs you, blue working, green your
/// turn.
struct AgentsActivityWidget: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: AgentsActivity.self) { context in
            LockScreenCard(mac: context.attributes.mac, state: context.state)
                .widgetURL(context.state.url)
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Counts(state: context.state)
                }

                DynamicIslandExpandedRegion(.trailing) {
                    Text(context.attributes.mac)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                DynamicIslandExpandedRegion(.bottom) {
                    if let focus = context.state.focus {
                        FocusLine(focus: focus)
                    }
                }
            } compactLeading: {
                Dot(color: context.state.needsYou > 0 ? ActivityColors.needsYou : ActivityColors.working)
            } compactTrailing: {
                Text("\(context.state.needsYou > 0 ? context.state.needsYou : context.state.working)")
                    .font(.caption.monospacedDigit())
            } minimal: {
                Dot(color: context.state.needsYou > 0 ? ActivityColors.needsYou : ActivityColors.working)
            }
            .widgetURL(context.state.url)
        }
    }
}

/// The status colours, from the tokens' dark values: a Live Activity is drawn on a dark ground.
private enum ActivityColors {
    static let needsYou = Color(red: 1.0, green: 0.482, blue: 0.122)
    static let working = Color(red: 0.239, green: 0.608, blue: 1.0)
    static let yourTurn = Color(red: 0.2, green: 1.0, blue: 0.541)
}

private struct LockScreenCard: View {
    let mac: String
    let state: AgentsActivity.ContentState

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Counts(state: state)

                Spacer()

                Text(mac)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            if let focus = state.focus {
                FocusLine(focus: focus)
            }
        }
        .padding(16)
        .activityBackgroundTint(Color(white: 0.06))
        .activitySystemActionForegroundColor(.white)
    }
}

private struct Counts: View {
    let state: AgentsActivity.ContentState

    var body: some View {
        HStack(spacing: 12) {
            Count(number: state.needsYou, color: ActivityColors.needsYou, label: String(localized: "need you"))

            Count(number: state.working, color: ActivityColors.working, label: String(localized: "working"))

            Count(number: state.yourTurn, color: ActivityColors.yourTurn, label: String(localized: "your turn"))
        }
    }
}

private struct Count: View {
    let number: Int
    let color: Color
    let label: String

    var body: some View {
        if number > 0 {
            HStack(spacing: 4) {
                Dot(color: color)

                Text("\(number) \(label)")
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(color)
            }
        }
    }
}

private struct FocusLine: View {
    let focus: AgentsActivity.Focus

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(focus.name)
                .font(.headline)
                .foregroundStyle(.white)
                .lineLimit(1)

            if !focus.text.isEmpty {
                Text(focus.text)
                    .font(.subheadline)
                    .foregroundStyle(focus.needsYou ? ActivityColors.needsYou : .secondary)
                    .lineLimit(2)
            }
        }
    }
}

private struct Dot: View {
    let color: Color

    var body: some View {
        Circle()
            .fill(color)
            .frame(width: 8, height: 8)
    }
}
