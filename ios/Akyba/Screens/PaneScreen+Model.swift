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
