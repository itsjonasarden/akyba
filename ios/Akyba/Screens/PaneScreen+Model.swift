import Foundation
import SwiftUI

extension PaneScreen {
    @MainActor @Observable
    final class Model {
        struct Banner: Equatable {
            enum Tint {
                case quiet
                /// The agent works on it.
                case blue
                /// It needs you first.
                case orange
                case red
            }

            var icon: String
            var words: String
            var tint: Tint = .quiet

            /// What came of a message, in a word with its mark while it goes well, in words when it
            /// didn't go. One that didn't is back in the message box, and says so.
            static func of(_ delivery: MacSession.Delivery, mac: String) -> Banner {
                switch delivery.state {
                case .sending: Banner(icon: "send", words: String(localized: "Sending"))
                case .answered(.queued), .answered(.waiting): Banner(icon: "inbox", words: String(localized: "Queued"), tint: .blue)
                case .answered(.delivered): Banner(icon: "check", words: String(localized: "Delivered"))
                case .answered(.typed): Banner(icon: "send", words: String(localized: "Sent"))
                case .answered(.lost):
                    Banner(icon: "circle-alert", words: String(localized: "It didn't reach the agent. Your message is back in the box."), tint: .red)
                case .answered(.elsewhere):
                    Banner(icon: "circle-alert", words: String(localized: "A subagent the Mac shows got it, not the agent. Your message is back in the box."), tint: .red)
                case .answered(.asking):
                    Banner(icon: "circle-alert", words: String(localized: "It's asking you something. Answer it, then send again."), tint: .orange)
                case .unreached:
                    Banner(icon: "circle-alert", words: String(localized: "\(mac) didn't answer. Your message is back in the box."), tint: .red)
                }
            }

            /// Whether it's the end of the message's way, and how long it stays: a good end briefly,
            /// one that didn't go long enough to read.
            static func lasts(_ state: MacSession.Delivery.State) -> Duration? {
                switch state {
                case .answered(.delivered), .answered(.typed): .seconds(2)
                case .answered(.lost), .answered(.elsewhere), .answered(.asking), .unreached: .seconds(8)
                case .sending, .answered(.queued), .answered(.waiting): nil
                }
            }
        }

        /// The pane showing; the name's menu and swipes change it.
        var paneID: String {
            didSet { if paneID != oldValue { draft = "" } }
        }
        var draft = ""
        private(set) var banner: Banner?
        private var sentAt: Date?

        init(paneID: String) {
            self.paneID = paneID
        }

        /// Whether `after` is `before` with one line break typed into it: the keyboard's Send key, in a
        /// field that grows.
        static func isReturn(typedInto before: String, making after: String) -> Bool {
            guard after.count == before.count + 1 else { return false }
            let index = zip(after, before).prefix { $0 == $1 }.count
            return after[after.index(after.startIndex, offsetBy: index)].isNewline
        }

        /// Says the message went, for a moment, when the Mac won't say more (`says`); a Mac that
        /// confirms messages says what came of it instead.
        func sent(says: Bool = true) {
            sentAt = .now
            guard says else { return }
            banner = Banner(icon: "send", words: String(localized: "Sent"))
            Task { [weak self] in
                try? await Task.sleep(for: .seconds(2))
                self?.banner = nil
            }
        }

        /// Stop waits a second after sending: Send turns into Stop in the same place, and a double
        /// tap shouldn't stop what it just started.
        var mayStop: Bool {
            sentAt.map { Date.now.timeIntervalSince($0) > 1 } ?? true
        }
    }
}
