import SwiftUI

/// A simulator running on the Mac, live, to use with a finger: taps and swipes go back to it, with
/// Home, Lock and a keyboard below. Frames come only while this screen is open.
struct SimulatorScreen: View {
    @Environment(\.theme) private var theme
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.displayScale) private var displayScale
    @State private var frame: UIImage?
    @State private var typing = ""
    @FocusState private var writing: Bool
    let session: MacSession
    let simulator: Simulator

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: Spacing.chip) {
                IconButton(icon: "x", label: String(localized: "Close")) { dismiss() }
                VStack(alignment: .leading, spacing: 2) {
                    Text(simulator.name).textStyle(.name).foregroundStyle(theme.palette.ink.color)
                    if let runtime = simulator.runtime {
                        Text(runtime).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 6)
            .frame(minHeight: Size.header)
            GeometryReader { box in
                let size = fitted(in: box.size)
                ZStack {
                    if let frame {
                        Image(uiImage: frame).resizable().interpolation(.medium)
                    } else {
                        Color.tone(Tone.track)
                        Text("Waiting for the simulator…")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                    }
                }
                .frame(width: size.width, height: size.height)
                .contentShape(Rectangle())
                .gesture(touch(in: size), isEnabled: session.simulatorsControl)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .accessibilityLabel(Text("\(simulator.name)'s screen"))
            }
            .padding(.horizontal, Spacing.edge)
            if !session.simulatorsControl {
                VStack(alignment: .leading, spacing: 4) {
                    Text("To use it from here, install AXe on your Mac:")
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkMuted.color)
                    Text(verbatim: "brew install cameroncooke/axe/axe")
                        .font(.custom("JetBrainsMonoRoman-Regular", size: 13, relativeTo: .footnote))
                        .foregroundStyle(theme.palette.ink.color)
                        .textSelection(.enabled)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, Spacing.edge)
                .padding(.top, Spacing.between)
            } else if let notice = session.notice {
                Text(notice)
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkMuted.color)
                    .textSelection(.enabled)
                    .padding(.horizontal, Spacing.edge)
                    .padding(.top, Spacing.between)
            }
            if session.simulatorsControl {
            HStack(spacing: Spacing.between) {
                Button(String(localized: "Home")) { press("home") }.buttonStyle(.akyba)
                Button(String(localized: "Lock")) { press("lock") }.buttonStyle(.akyba)
                AkybaField(text: $typing, prompt: String(localized: "Type"))
                    .focused($writing)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .submitLabel(.send)
                    .onSubmit {
                        guard !typing.isEmpty else { return }
                        session.input(SimInput(udid: simulator.udid, action: .type, text: typing))
                        typing = ""
                    }
            }
            .padding(Spacing.edge)
            } else {
                Spacer().frame(height: Spacing.edge)
            }
        }
        .background(theme.palette.ground.color)
        .onAppear(perform: watch)
        .onDisappear { session.unwatch(simulator) }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { watch() } else if phase == .background { session.unwatch(simulator) }
        }
    }

    private func watch() {
        let width = Int(UIScreen.main.bounds.width * displayScale)
        session.watch(simulator, width: width) { data in
            if let image = UIImage(data: data) { frame = image }
        }
    }

    /// The simulator's screen at its own proportions, as large as fits.
    private func fitted(in box: CGSize) -> CGSize {
        let ratio = simulator.width / max(simulator.height, 1)
        let width = min(box.width, box.height * ratio)
        return CGSize(width: width, height: width / ratio)
    }

    /// A short touch is a tap; a drag is a swipe from where it began to where it ended, as long
    /// as it took. Both in the simulator's points.
    private func touch(in size: CGSize) -> some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .local)
            .onEnded { drag in
                let scale = simulator.width / max(size.width, 1)
                let start = CGPoint(x: drag.startLocation.x * scale, y: drag.startLocation.y * scale)
                let end = CGPoint(x: drag.location.x * scale, y: drag.location.y * scale)
                let moved = hypot(drag.translation.width, drag.translation.height)
                if moved < 8 {
                    session.input(SimInput(udid: simulator.udid, action: .tap, x: start.x, y: start.y))
                } else {
                    let seconds = max(0.1, min(1.5, Double(moved) / 1200))
                    session.input(SimInput(udid: simulator.udid, action: .swipe, x: start.x, y: start.y, x2: end.x, y2: end.y, duration: seconds))
                }
            }
    }

    private func press(_ button: String) {
        session.input(SimInput(udid: simulator.udid, action: .button, button: button))
    }
}
