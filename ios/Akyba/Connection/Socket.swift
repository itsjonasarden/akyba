import Foundation

/// The WebSocket to one Mac: messages out, events in. It doesn't reconnect; its owner does.
actor Socket {
    private enum Constants {
        /// How often the socket checks on the Mac.
        static let heartbeat = Duration.seconds(10)
        /// How long a Mac that answers pings has to answer one before the connection counts as gone.
        static let pong = Duration.seconds(5)
    }

    enum Event: Sendable {
        case opened
        case message(MacMessage)
        case bytes(pane: String, Data)
        case closed(reason: String)
    }

    private let task: URLSessionWebSocketTask
    private let continuation: AsyncStream<Event>.Continuation
    let events: AsyncStream<Event>
    /// Whether the Mac said it answers pings. An older one drops them, so then only a ping that
    /// fails says the connection is gone; waiting for its answer would close a good one.
    private var answered = false

    init(url: URL, session: URLSession = .shared) {
        task = session.webSocketTask(with: url)
        // Large enough for a pane's whole screen and scrollback in one frame.
        task.maximumMessageSize = 64 * 1024 * 1024
        (events, continuation) = AsyncStream.makeStream(of: Event.self)
    }

    func open() {
        task.resume()
        continuation.yield(.opened)
        Task { await receive() }
        Task { await heartbeat() }
    }

    /// The Mac said it answers pings (`welcome`'s `pong`).
    func answersPings() {
        answered = true
    }

    /// A connection whose network went away doesn't fail; it just goes quiet. So every few
    /// seconds the socket pings the Mac, and a ping left unanswered by a Mac that answers them, or
    /// one that fails, closes it, to be opened again.
    private func heartbeat() async {
        while !Task.isCancelled, task.state == .running {
            try? await Task.sleep(for: Constants.heartbeat)
            guard task.state == .running else { return }
            switch await Ping.send(on: task, within: Constants.pong) {
            case .answered: continue
            // An older Mac drops pings, so only a failed one says it's gone.
            case .unanswered where !answered: continue
            case .unanswered, .failed:
                wentQuiet()
                return
            }
        }
    }

    private func wentQuiet() {
        guard task.state == .running else { return }
        task.cancel(with: .goingAway, reason: nil)
        continuation.yield(.closed(reason: String(localized: "The connection went quiet.")))
        continuation.finish()
    }

    func pingFails() async -> Bool {
        guard task.state == .running else { return true }
        return await Ping.send(on: task, within: Constants.pong) == .failed
    }

    func send(_ message: PhoneMessage) async {
        guard let data = try? JSONEncoder().encode(message), let text = String(data: data, encoding: .utf8) else { return }
        try? await task.send(.string(text))
    }

    func send(bytes: Data) async {
        try? await task.send(.data(bytes))
    }

    func close() {
        task.cancel(with: .normalClosure, reason: nil)
        continuation.yield(.closed(reason: String(localized: "Disconnected.")))
        continuation.finish()
    }

    private func receive() async {
        while !Task.isCancelled {
            do {
                switch try await task.receive() {
                case .string(let text):
                    if let message = try? JSONDecoder().decode(MacMessage.self, from: Data(text.utf8)) {
                        continuation.yield(.message(message))
                    }
                case .data(let data):
                    if let (pane, bytes) = Frame.read(data) {
                        continuation.yield(.bytes(pane: pane, bytes))
                    }
                @unknown default:
                    break
                }
            } catch {
                continuation.yield(.closed(reason: error.localizedDescription))
                continuation.finish()
                return
            }
        }
    }
}
