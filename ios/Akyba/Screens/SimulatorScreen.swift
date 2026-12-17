import SwiftUI

/// A simulator running on the Mac, live, to use with a finger: taps and swipes go back to it, with
/// its buttons in a track below, as on the Mac: Home, Lock, a screenshot to share, and typing. Frames
/// come only while this screen is open.
struct SimulatorScreen: View {
    @Environment(\.theme) private var theme
    @Environment(\.scenePhase) private var scenePhase
    @Environment(\.displayScale) private var displayScale
    @Environment(\.horizontalSizeClass) private var sizeClass
    @State private var frame: UIImage?
    /// How wide the simulator's screen is drawn.
    @State private var screenWidth: CGFloat = 0
    /// Whether the field for typing into the app is open, and what's in it.
    @State private var typing = Scripted.typesIntoSimulator
    @State private var text = ""
    @FocusState private var writing: Bool
    let session: MacSession
    let simulator: Simulator

    var body: some View {
        VStack(spacing: 0) {
            Header(closes: true, title: simulator.name, subtitle: simulator.runtime)
            GeometryReader { box in
                let size = fitted(in: box.size)
                ZStack {
                    if let frame {
                        Image(uiImage: frame).resizable().interpolation(.medium)
                        AgentTouches(touches: session.touches.filter { $0.touch.udid == simulator.udid }, scale: size.width / max(simulator.width, 1))
                    } else {
                        Color.tone(Tone.track)
                        Text("Waiting for the simulator…")
                            .textStyle(.secondary)
                            .foregroundStyle(theme.palette.inkFaint.color)
                    }
                }
                .frame(width: size.width, height: size.height)
                .onChange(of: size.width, initial: true) { _, width in screenWidth = width }
                // Its own edge, or a light app in light mode has none.
                .overlay { Rectangle().strokeBorder(Color.tone(Line.card), lineWidth: 1).allowsHitTesting(false) }
                .contentShape(Rectangle())
                .gesture(touch(in: size), isEnabled: session.simulatorsControl)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .accessibilityLabel(Text("\(simulator.name)'s screen"))
            }
            .padding(.horizontal, Spacing.edge)
            if !session.simulatorsControl {
                VStack(alignment: .leading, spacing: 4) {
                    // Akyba on the Mac touches simulators itself; one that can't is older.
                    Text("To use it from here, update Akyba on your Mac.")
                        .textStyle(.secondary)
                        .foregroundStyle(theme.palette.inkMuted.color)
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
            VStack(spacing: Spacing.between) {
                if typing {
                    Field(text: $text, prompt: String(localized: "Type into the app"))
                        .focused($writing)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .submitLabel(.send)
                        .onSubmit(send)
                }
                controls
            }
            // On an iPad as wide as the screen above, so the two line up; on an iPhone, the screen's.
            .frame(width: sizeClass == .regular && screenWidth > 0 ? screenWidth : nil)
            .padding(Spacing.edge)
        }
        .background(theme.palette.ground.color)
        .onAppear {
            watch()
            if typing { writing = true }
        }
        .onDisappear { session.unwatch(simulator) }
        .onChange(of: scenePhase) { _, phase in
            if phase == .active { watch() } else if phase == .background { session.unwatch(simulator) }
        }
    }

    /// Home, Lock, a screenshot and typing, in one track, as the Mac's simulator card has them; with
    /// their words where they fit, else their icons alone. They wait for the screen; Home, Lock and
    /// typing also for a Mac that can touch simulators.
    private var controls: some View {
        ViewThatFits(in: .horizontal) {
            track(words: true)
            track(words: false)
        }
    }

    private func track(words: Bool) -> some View {
        let touches = frame != nil && session.simulatorsControl
        return Track {
            Button { press("home") } label: { TrackLabel(icon: "house", title: String(localized: "Home"), words: words) }
                .buttonStyle(TrackItemStyle())
                .disabled(!touches)
            Button { press("lock") } label: { TrackLabel(icon: "lock", title: String(localized: "Lock"), words: words) }
                .buttonStyle(TrackItemStyle())
                .disabled(!touches)
            screenshot(words: words)
            Button {
                typing.toggle()
                writing = typing
            } label: { TrackLabel(icon: "keyboard", title: String(localized: "Type"), words: words) }
                .buttonStyle(TrackItemStyle(selected: typing))
                .disabled(!touches)
        }
    }

    /// The screen as it is now, to save or send from the share sheet.
    @ViewBuilder private func screenshot(words: Bool) -> some View {
        let label = TrackLabel(icon: "camera", title: String(localized: "Screenshot"), words: words)
        if let frame {
            let picture = Image(uiImage: frame)
            ShareLink(item: picture, preview: SharePreview(simulator.name, image: picture)) { label }
                .buttonStyle(TrackItemStyle())
        } else {
            Button {} label: { label }
                .buttonStyle(TrackItemStyle())
                .disabled(true)
        }
    }

    private func send() {
        guard !text.isEmpty else { return }
        session.input(SimInput(udid: simulator.udid, action: .type, text: text))
        text = ""
        writing = true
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

/// Where the agent touched, for a moment: a blue ring that fades over a second, and a short blue
/// line for a swipe, ending in its ring.
private struct AgentTouches: View {
    @Environment(\.theme) private var theme
    let touches: [TimedTouch]
    let scale: CGFloat

    var body: some View {
        TimelineView(.animation) { context in
            Canvas { canvas, _ in
                for timed in touches {
                    let age = context.date.timeIntervalSince(timed.at)
                    guard age < 1 else { continue }
                    let fade = 1 - age
                    let start = CGPoint(x: timed.touch.x * scale, y: timed.touch.y * scale)
                    let end = CGPoint(x: (timed.touch.x2 ?? timed.touch.x) * scale, y: (timed.touch.y2 ?? timed.touch.y) * scale)
                    let blue = theme.palette.blue.color.opacity(fade)
                    if timed.touch.kind == .swipe {
                        var line = Path()
                        line.move(to: start)
                        line.addLine(to: end)
                        canvas.stroke(line, with: .color(blue), lineWidth: 3)
                    }
                    let radius = 14 + 10 * age
                    canvas.stroke(Path(ellipseIn: CGRect(x: end.x - radius, y: end.y - radius, width: radius * 2, height: radius * 2)), with: .color(blue), lineWidth: 2)
                }
            }
        }
        .allowsHitTesting(false)
    }
}
