import SwiftUI

// The question card: what an agent or an assistant asks in a bar, and its answers in rows under it, as
// the Mac's `chrome::ask_bar` and its answer rows draw them. A pane has it over the message box, an
// assistant's conversation in the thread.

/// The question, on a bar with a line under it.
struct QuestionBar: View {
    @Environment(\.theme) private var theme
    let words: String

    var body: some View {
        VStack(spacing: 0) {
            Text(words)
                .textStyle(.body)
                .foregroundStyle(theme.palette.ink.color)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Spacing.edge)
                .padding(.vertical, Spacing.row)
                .frame(minHeight: Size.bar)
            Hairline()
        }
    }
}

/// A row of the choice card, as tall as an answer, its words as far in as the question's.
struct ChoiceRowLayout: ViewModifier {
    func body(content: Content) -> some View {
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Spacing.edge)
            .padding(.vertical, Spacing.between)
            .frame(minHeight: Size.row)
    }
}

/// An answer on the choice card: a plain row, its words ink, a grey fill while pressed.
struct ChoiceRowStyle: ButtonStyle {
    @Environment(\.theme) private var theme

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .textStyle(.body)
            .foregroundStyle(theme.palette.ink.color)
            .modifier(ChoiceRowLayout())
            .background(configuration.isPressed ? Fill.pressed : .clear)
            .contentShape(Rectangle())
    }
}
