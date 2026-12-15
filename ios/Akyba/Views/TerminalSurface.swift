import SwiftTerm
import SwiftUI
import UIKit

/// A pane's terminal, live. Sized to the space it has: it opens the pane at that size, so the
/// program on the Mac draws for this phone, and asks again whenever the size changes.
struct TerminalSurface: UIViewRepresentable {
    let pane: String
    let session: MacSession
    let palette: Palette
    /// What's typed on the keyboard, to send to the Mac.
    let typed: (ArraySlice<UInt8>) -> Void

    private enum Constants {
        /// The terminal's text size: about 55 columns across an iPhone held upright.
        static let fontSize: CGFloat = 12
    }

    func makeCoordinator() -> TerminalCoordinator {
        TerminalCoordinator(pane: pane, session: session, typed: typed)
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
        // SwiftTerm would turn a drag into the program's wheel itself, a line per step with no
        // momentum. The coordinator scrolls instead: through the history the Mac sends, as any
        // iOS list, or, for a program drawing its own full screen, with the wheel and a glide.
        view.allowMouseReporting = false
        context.coordinator.view = view
        context.coordinator.addWheel(to: view)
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
    let typed: (ArraySlice<UInt8>) -> Void
    weak var view: TerminalView?
    private var attached = false
    private var size = (cols: 80, rows: 24)

    init(pane: String, session: MacSession, typed: @escaping (ArraySlice<UInt8>) -> Void) {
        self.pane = pane
        self.session = session
        self.typed = typed
    }

    // MARK: Scrolling a full-screen program

    private enum Wheel {
        /// How far the finger moves for one wheel step: about two rows, so the program's page
        /// moves with it rather than racing ahead.
        static let stepRows: CGFloat = 2
        /// How quickly a flick slows, per second: UIKit's own normal rate.
        static let decelerationPerSecond: CGFloat = 0.13
        /// Below this speed, in points a second, the glide stops.
        static let minimumSpeed: CGFloat = 40
    }

    private var wheelDistance: CGFloat = 0
    private var glideSpeed: CGFloat = 0
    private var glide: CADisplayLink?
    private var lastFrame: CFTimeInterval = 0

    func addWheel(to view: TerminalView) {
        let pan = UIPanGestureRecognizer(target: self, action: #selector(panned(_:)))
        pan.maximumNumberOfTouches = 1
        pan.delegate = self
        view.addGestureRecognizer(pan)
    }

    /// A program drawing its own screen (Claude Code's full screen) that asked for the mouse
    /// scrolls with the wheel; everything else scrolls here, through the history.
    private var programScrolls: Bool {
        modes.mouse && modes.alternate
    }

    /// The modes the program set, read from what the Mac sends (SwiftTerm keeps its own private).
    private var modes = TerminalModes()

    @objc private func panned(_ pan: UIPanGestureRecognizer) {
        switch pan.state {
        case .began:
            stopGlide()
            wheelDistance = 0
        case .changed:
            guard programScrolls else { return }
            let moved = pan.translation(in: pan.view).y
            pan.setTranslation(.zero, in: pan.view)
            turnWheel(by: moved)
        case .ended:
            guard programScrolls else { return }
            startGlide(speed: pan.velocity(in: pan.view).y)
        default:
            break
        }
    }

    /// Finger distance into wheel steps: down shows what came before (wheel up), up what's newer.
    private func turnWheel(by distance: CGFloat) {
        guard let view else { return }
        let step = max(view.font.lineHeight, 8) * Wheel.stepRows
        wheelDistance += distance
        while abs(wheelDistance) >= step {
            let up = wheelDistance > 0
            session.type(ArraySlice(modes.wheel(up: up, col: size.cols / 2, row: size.rows / 2)), into: pane)
            wheelDistance -= up ? step : -step
        }
    }

    private func startGlide(speed: CGFloat) {
        guard abs(speed) > Wheel.minimumSpeed else { return }
        glideSpeed = speed
        lastFrame = CACurrentMediaTime()
        let link = CADisplayLink(target: self, selector: #selector(glided(_:)))
        link.add(to: .main, forMode: .common)
        glide = link
    }

    @objc private func glided(_ link: CADisplayLink) {
        let now = link.timestamp
        let elapsed = CGFloat(max(0, now - lastFrame))
        lastFrame = now
        turnWheel(by: glideSpeed * elapsed)
        glideSpeed *= pow(Wheel.decelerationPerSecond, elapsed)
        if abs(glideSpeed) < Wheel.minimumSpeed { stopGlide() }
    }

    private func stopGlide() {
        glide?.invalidate()
        glide = nil
        glideSpeed = 0
    }

    func close() {
        stopGlide()
        if attached {
            session.detach(pane)
            attached = false
        }
    }

    func sizeChanged(source: TerminalView, newCols: Int, newRows: Int) {
        guard newCols > 1, newRows > 1 else { return }
        size = (newCols, newRows)
        if attached {
            session.resize(pane, cols: newCols, rows: newRows)
            return
        }
        attached = true
        session.attach(pane, cols: newCols, rows: newRows) { [weak self] bytes in
            self?.modes.read(bytes)
            self?.view?.feed(byteArray: ArraySlice(bytes))
        }
    }

    func send(source: TerminalView, data: ArraySlice<UInt8>) {
        // With no keyboard up, it's the terminal itself answering what a program asked it.
        if source.isFirstResponder { typed(data) } else { session.type(data, into: pane) }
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

extension TerminalCoordinator: UIGestureRecognizerDelegate {
    /// The wheel's drag runs beside the terminal's own scrolling and selection, never instead.
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
        true
    }
}

/// The few terminal modes the phone's scrolling needs: whether the program draws a screen of its
/// own (the alternate screen), asked for the mouse, and how it wants mouse reports written.
nonisolated struct TerminalModes: Equatable {
    private(set) var alternate = false
    private(set) var mouse = false
    private(set) var sgr = false
    /// The end of the last chunk, when it stopped inside a sequence.
    private var pending: [UInt8] = []

    mutating func read(_ bytes: Data) {
        let all = pending + bytes
        pending = []
        var index = 0
        while index < all.count {
            if all[index] == 0x1B {
                guard index + 1 < all.count else { pending = Array(all[index...]); return }
                if all[index + 1] == UInt8(ascii: "c") {
                    self = TerminalModes()
                    index += 2
                    continue
                }
                if all[index + 1] == UInt8(ascii: "["), index + 2 < all.count, all[index + 2] == UInt8(ascii: "?") {
                    var end = index + 3
                    while end < all.count, all[end] == UInt8(ascii: ";") || (0x30...0x39).contains(all[end]) { end += 1 }
                    guard end < all.count else {
                        // Cut short at the chunk's end: keep it for the next one, unless it's runaway.
                        if all.count - index < 64 { pending = Array(all[index...]) }
                        return
                    }
                    let final = all[end]
                    if final == UInt8(ascii: "h") || final == UInt8(ascii: "l") {
                        let on = final == UInt8(ascii: "h")
                        let numbers = String(decoding: all[(index + 3)..<end], as: UTF8.self).split(separator: ";").compactMap { Int($0) }
                        for number in numbers { set(number, on) }
                    }
                    index = end + 1
                    continue
                }
                if index + 2 >= all.count, all[index + 1] == UInt8(ascii: "[") {
                    pending = Array(all[index...])
                    return
                }
            }
            index += 1
        }
    }

    private mutating func set(_ mode: Int, _ on: Bool) {
        switch mode {
        case 47, 1047, 1049: alternate = on
        case 1000, 1002, 1003: mouse = on
        case 1006: sgr = on
        default: break
        }
    }

    /// One wheel step at a cell, as the program asked for reports: SGR, else the classic form.
    func wheel(up: Bool, col: Int, row: Int) -> [UInt8] {
        let button = up ? 64 : 65
        if sgr { return Array("\u{1B}[<\(button);\(col + 1);\(row + 1)M".utf8) }
        return [0x1B, UInt8(ascii: "["), UInt8(ascii: "M"), UInt8(32 + button), UInt8(min(223, 33 + col)), UInt8(min(223, 33 + row))]
    }
}
