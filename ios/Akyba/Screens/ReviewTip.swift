import Foundation

/// The one card that shows where Review is, beside a pane's ⋯, for whoever took the tour before
/// Review was there: once, the first time a pane has something to review, and never again.
enum ReviewTip {
    /// Where it's kept that the card was seen, on this phone.
    static let seenKey = "reviewTipSeen"

    /// The tour's step for it, the same words as the Mac's.
    static var step: TourStep {
        TourStep(id: "review", title: String(localized: "Review changes"), words: String(localized: "Read an agent's work like a pull request. Send comments back to it, or ask another agent to review."))
    }

    /// Whether the card shows now: not once seen, and only beside a pane with changes to review.
    nonisolated static func shows(seen: Bool, changes: Changes?) -> Bool {
        guard !seen, let changes else { return false }
        return !changes.files.isEmpty
    }
}
