import SwiftUI

extension View {
    /// Lines as close as a name's, 20 from one to the next in body text: for words that name something
    /// or stand in a row, where running text's 24 would set them apart. Before `textStyle`, whose own it
    /// takes the place of.
    func closeLines() -> some View { lineSpacing(5) }
}

/// A setting, as the playground's setting row: its own slab, a step lighter than the screen (white in
/// light mode, where things go lighter as they rise), rows 4 apart with no line between them.
struct SettingRow<Control: View>: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    let title: String
    var detail: String?
    @ViewBuilder var control: Control

    var body: some View {
        // Its control under the words at the sizes where they'd break mid-word beside it.
        let row = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .trailing, spacing: Spacing.between)) : AnyLayout(HStackLayout(spacing: Spacing.row))
        row {
            // Ten to the detail: more than between either's own lines, so a name on two lines stays one.
            VStack(alignment: .leading, spacing: detail == nil ? 0 : 10) {
                Text(title).closeLines().textStyle(.body).foregroundStyle(theme.palette.ink.color)
                    // Never cut: squeezed for height, SwiftUI drops a line before it grows the row.
                    .fixedSize(horizontal: false, vertical: true)
                if let detail {
                    Text(detail).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            // 8 over and under its words, so two lines or large text keep the room the Mac's row has.
            .padding(.vertical, Spacing.between)
            .frame(maxWidth: .infinity, alignment: .leading)
            control
        }
        // The Mac's setting row: at least 44, padded 8 and 12, its control on the middle line. A
        // switch's touch area is 44 itself, so it takes no padding of its own.
        .padding(.horizontal, Spacing.row)
        .frame(minHeight: Size.row)
        .background(Fill.slab, in: Rectangle())
    }
}
