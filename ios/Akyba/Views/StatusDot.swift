import SwiftUI

/// A pane's state as a dot: round in Saturn, square in Cyberdeck.
struct StatusDot: View, @MainActor Equatable {
    @Environment(\.theme) private var theme
    let state: AgentState

    var body: some View {
        RoundedRectangle(cornerRadius: theme.rounds ? 4 : 0)
            .fill(state.color(theme.palette))
            .frame(width: 8, height: 8)
            .accessibilityLabel(state.words)
    }

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.state == rhs.state
    }
}

#Preview {
    HStack {
        ForEach([AgentState.working, .needsYou, .yourTurn, .error, .shell], id: \.self) { state in
            StatusDot(state: state)
        }
    }
    .padding()
}
