import os
import QuartzCore

/// For now, to time it on a real iPhone (a TestFlight build too): signposts, as Instruments or
/// `log stream --signpost` shows them, from coming back to the app to the Mac's connection working
/// again ("Ready") and to the first turn drawn after that ("Drawn"), and from opening a pane to
/// its first turn drawn ("Open"). Nothing is recorded unless something is listening.
@MainActor enum Timing {
    private static let signposter = OSSignposter(subsystem: "dev.akyba.phone", category: "Timing")
    private static var ready: OSSignpostIntervalState?
    private static var drawn: OSSignpostIntervalState?
    private static var opening: OSSignpostIntervalState?

    /// The app came back to the screen.
    static func returned() {
        ready.map { signposter.endInterval("Ready", $0) }
        drawn.map { signposter.endInterval("Drawn", $0) }
        ready = signposter.beginInterval("Ready")
        drawn = signposter.beginInterval("Drawn")
    }

    /// The connection works: it answered, or a new one was welcomed.
    static func connected() {
        guard let state = ready else { return }
        ready = nil
        signposter.endInterval("Ready", state)
    }

    /// The connection answered, so the conversation on screen is still current.
    static func current() {
        connected()
        guard let state = drawn else { return }
        drawn = nil
        signposter.endInterval("Drawn", state)
    }

    /// A pane was tapped.
    static func opened() {
        opening.map { signposter.endInterval("Open", $0) }
        opening = signposter.beginInterval("Open")
    }

    /// A pane's turns were laid out; they show at the next frame.
    static func turnsShown(fresh: Bool) {
        guard opening != nil || (fresh && drawn != nil) else { return }
        Frame.next {
            if let state = opening {
                opening = nil
                signposter.endInterval("Open", state)
            }
            if fresh, let state = drawn {
                drawn = nil
                signposter.endInterval("Drawn", state)
            }
        }
    }

    /// Runs something at the next frame the screen shows.
    private final class Frame: NSObject {
        private let action: @MainActor () -> Void
        private init(_ action: @escaping @MainActor () -> Void) { self.action = action }

        static func next(_ action: @escaping @MainActor () -> Void) {
            let link = CADisplayLink(target: Frame(action), selector: #selector(tick(_:)))
            link.add(to: .main, forMode: .common)
        }

        @objc private func tick(_ link: CADisplayLink) {
            link.invalidate()
            MainActor.assumeIsolated { action() }
        }
    }
}
