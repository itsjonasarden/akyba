import SwiftTerm
import SwiftUI
import UIKit

/// A pane's terminal, live. Sized to the space it has: it opens the pane at that size, so the
/// program on the Mac draws for this phone, and asks again whenever the size changes.
struct TerminalSurface: UIViewRepresentable {
    let pane: String
    let session: MacSession
    let palette: Palette

    private enum Constants {
        /// The terminal's text size: about 55 columns across an iPhone held upright.
        static let fontSize: CGFloat = 12
    }

    func makeCoordinator() -> TerminalCoordinator {
        TerminalCoordinator(pane: pane, session: session)
    }

    func makeUIView(context: Context) -> TerminalView {
        let font = UIFont(name: "JetBrainsMonoRoman-Regular", size: Constants.fontSize)
            ?? .monospacedSystemFont(ofSize: Constants.fontSize, weight: .regular)
        let view = TerminalView(frame: .zero, font: font)
        view.terminalDelegate = context.coordinator
        view.nativeBackgroundColor = palette.surface.uiColor
        view.nativeForegroundColor = palette.inkBody.uiColor
        view.caretColor = palette.blue.uiColor
        view.installColors(ansiColors(palette))
        context.coordinator.view = view
        return view
    }

    func updateUIView(_ view: TerminalView, context: Context) {}

    static func dismantleUIView(_ view: TerminalView, coordinator: TerminalCoordinator) {
        coordinator.close()
    }

    /// The 16 ANSI colours from the tokens, in the current appearance; the bright ones the same.
    private func ansiColors(_ palette: Palette) -> [SwiftTerm.Color] {
        let base = [
            palette.termBlack, palette.termRed, palette.termGreen, palette.termYellow,
            palette.termBlue, palette.termMagenta, palette.termCyan, palette.termWhite,
        ]
        let colors = base.map { token -> SwiftTerm.Color in
            var red: CGFloat = 0
            var green: CGFloat = 0
            var blue: CGFloat = 0
            var alpha: CGFloat = 0
            token.uiColor.resolvedColor(with: UITraitCollection.current).getRed(&red, green: &green, blue: &blue, alpha: &alpha)
            return SwiftTerm.Color(red: UInt16(red * 65535), green: UInt16(green * 65535), blue: UInt16(blue * 65535))
        }
        return colors + colors
    }
}

/// Between SwiftTerm and the session: what's typed goes to the Mac, what the Mac sends is drawn.
@MainActor
final class TerminalCoordinator: NSObject, @preconcurrency TerminalViewDelegate {
    let pane: String
    let session: MacSession
    weak var view: TerminalView?
    private var attached = false

    init(pane: String, session: MacSession) {
        self.pane = pane
        self.session = session
    }

    func close() {
        if attached {
            session.detach(pane)
            attached = false
        }
    }

    func sizeChanged(source: TerminalView, newCols: Int, newRows: Int) {
        guard newCols > 1, newRows > 1 else { return }
        if attached {
            session.resize(pane, cols: newCols, rows: newRows)
            return
        }
        attached = true
        session.attach(pane, cols: newCols, rows: newRows) { [weak self] bytes in
            self?.view?.feed(byteArray: ArraySlice(bytes))
        }
    }

    func send(source: TerminalView, data: ArraySlice<UInt8>) {
        session.type(data, into: pane)
    }

    func setTerminalTitle(source: TerminalView, title: String) {}

    func hostCurrentDirectoryUpdate(source: TerminalView, directory: String?) {}

    func scrolled(source: TerminalView, position: Double) {}

    func clipboardCopy(source: TerminalView, content: Data) {
        if let text = String(data: content, encoding: .utf8) {
            UIPasteboard.general.string = text
        }
    }

    func rangeChanged(source: TerminalView, startY: Int, endY: Int) {}
}
