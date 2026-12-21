import SwiftUI

/// The message box, as the playground's: a card's edge round the surface, the paperclip and stop in
/// the second grey, the words at the controls' size, and send inside it (faint until there's
/// something to send, then blue), or stop while the agent works.
struct Composer: View {
    @Environment(\.theme) private var theme
    @Binding var text: String
    let placeholder: String
    let working: Bool
    /// Attachments are ready: sending works without words.
    var attachments = false
    /// Attachments are still on their way: the message waits for them.
    var uploading = false
    var writing: FocusState<Bool>.Binding
    let send: () -> Void
    let stop: () -> Void
    /// What the paperclip offers: photos, the camera, files.
    var attach: (() -> [Menus.Entry])?

    var body: some View {
        let hasText = !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || attachments
        HStack(alignment: .bottom, spacing: 0) {
            if let attach {
                MenuButton(edge: .leading, above: true, testName: "attach", accessibilityLabel: String(localized: "Attach")) { attach() } label: {
                    AkybaIcon(name: "paperclip", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .frame(width: Size.target, height: Size.target)
                }
            }
            TextField(text: $text, prompt: Text(placeholder).foregroundStyle(theme.palette.inkFaint.color), axis: .vertical) { Text(placeholder) }
                .textStyle(.secondary)
                .foregroundStyle(theme.palette.ink.color)
                .lineLimit(1...6)
                .focused(writing)
                .accessibilityIdentifier("composer")
                .submitLabel(.send)
                .onSubmit(send)
                // A field that grows takes the keyboard's Send as a new line: it sends, as it says. Lines
                // that came with a paste stay.
                .onChange(of: text) { before, after in
                    guard PaneScreen.Model.isReturn(typedInto: before, making: after) else { return }
                    text = before
                    send()
                }
                // Next to the picture button the button's own touch area is the gap.
                .padding(.leading, attach == nil ? Spacing.edge : 0)
                .padding(.vertical, 12)
            if working && !hasText {
                Button(action: stop) {
                    AkybaIcon(name: "stop", size: IconSize.inline)
                        .foregroundStyle(theme.palette.inkMuted.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("Stop"))
            } else {
                Button(action: send) {
                    AkybaIcon(name: "return", size: IconSize.control)
                        .foregroundStyle(hasText && !uploading ? theme.palette.blue.color : theme.palette.inkFaint.color)
                        .frame(width: Size.target, height: Size.target)
                }
                .buttonStyle(.plain)
                .disabled(!hasText || uploading)
                .accessibilityLabel(Text("Send"))
                .accessibilityIdentifier("send")
            }
        }
        .frame(minHeight: Size.button)
        .panel()
    }
}
