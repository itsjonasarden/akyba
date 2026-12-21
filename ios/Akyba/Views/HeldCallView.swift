import SwiftUI

/// Everything a held call would send: a row for each input, its name and then its value, whole however
/// long; under them the tool's exact name, which opens the call as it's sent.
struct HeldCallView: View {
    @Environment(\.theme) private var theme
    @State private var showsExact = Scripted.showsExactCall
    let call: HeldCall

    var body: some View {
        let inputs = call.inputs
        VStack(alignment: .leading, spacing: 0) {
            if !inputs.isEmpty {
                InputRows(inputs: inputs)
                    .padding(.top, Spacing.row)
            }
            Button { showsExact.toggle() } label: {
                HStack(spacing: Spacing.between) {
                    Text(verbatim: HeldCall.visible(call.tool, strict: true))
                        .font(.exactCall)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    if !inputs.isEmpty {
                        Text("As sent").textStyle(.secondary)
                        AkybaIcon(name: showsExact ? "chevron-down" : "chevron-right", size: IconSize.inline)
                    }
                }
                .foregroundStyle(theme.palette.inkMuted.color)
                .frame(minHeight: Size.target)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(inputs.isEmpty)
            .accessibilityHint(inputs.isEmpty ? Text(verbatim: "") : Text("Shows the call as it's sent"))
            .accessibilityIdentifier("as-sent")
            if showsExact, !inputs.isEmpty {
                Text(verbatim: call.exact)
                    .font(.exactCall)
                    .fixedSize(horizontal: false, vertical: true)
                    .foregroundStyle(theme.palette.inkBody.color)
                    .padding(.bottom, Spacing.row)
            }
        }
    }
}

private extension Font {
    /// What's exactly sent, in the terminal's face.
    static let exactCall = Font.custom("JetBrainsMonoRoman-Regular", size: 13, relativeTo: .footnote)
}

/// Inputs, one under the other; a group's stand in under its name.
private struct InputRows: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    /// The names' column, so the values share an edge; a longer name wraps in it.
    @ScaledMetric(relativeTo: .subheadline) private var names: CGFloat = 80
    let inputs: [HeldCall.Input]

    var body: some View {
        VStack(alignment: .leading, spacing: Spacing.row) {
            ForEach(Array(inputs.enumerated()), id: \.offset) { _, input in
                if let name = input.name {
                    row(name, input.value)
                } else {
                    InputValue(value: input.value)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private func row(_ name: String, _ value: HeldCall.Value) -> some View {
        let label = Text(verbatim: name).closeLines().textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
        switch value {
        case .group, .code:
            VStack(alignment: .leading, spacing: Spacing.between) {
                label
                InputValue(value: value).padding(.leading, Spacing.row)
            }
        default:
            // Under its name at the sizes where a column beside it has no room.
            let line = typeSize.isAccessibilitySize
                ? AnyLayout(VStackLayout(alignment: .leading, spacing: Spacing.chip))
                : AnyLayout(HStackLayout(alignment: .firstTextBaseline, spacing: Spacing.row))
            line {
                label.frame(width: typeSize.isAccessibilitySize ? nil : names, alignment: .leading)
                InputValue(value: value).frame(maxWidth: .infinity, alignment: .leading)
            }
            .accessibilityElement(children: .combine)
        }
    }
}

private struct InputValue: View {
    @Environment(\.theme) private var theme
    let value: HeldCall.Value

    var body: some View {
        // Never cut, however long: it's what gets agreed to.
        content.fixedSize(horizontal: false, vertical: true)
    }

    @ViewBuilder private var content: some View {
        switch value {
        case .text(let words):
            Text(verbatim: words).closeLines().textStyle(.body).foregroundStyle(theme.palette.inkBody.color)
        case .nothing(let words):
            Text(verbatim: words).closeLines().textStyle(.body).foregroundStyle(theme.palette.inkFaint.color)
        case .list(let values):
            VStack(alignment: .leading, spacing: Spacing.between) {
                // Any view: a value's body holds values of its own.
                ForEach(Array(values.enumerated()), id: \.offset) { _, value in AnyView(InputValue(value: value)) }
            }
        case .group(let inputs):
            AnyView(InputRows(inputs: inputs))
        case .code(let code):
            Text(verbatim: code).font(.exactCall).foregroundStyle(theme.palette.inkBody.color)
        }
    }
}
