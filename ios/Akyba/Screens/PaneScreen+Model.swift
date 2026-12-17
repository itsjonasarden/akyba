import Foundation
import SwiftUI

extension PaneScreen {
    @MainActor @Observable
    final class Model {
        struct Banner: Equatable {
            enum Tint {
                case quiet
                case red
            }

            var icon: String
            var words: String
            var tint: Tint = .quiet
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

        /// Says the message went, for a moment.
        func sent() {
            sentAt = .now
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
