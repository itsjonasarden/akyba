import Foundation
import Observation

extension ReviewScreen {
    /// What the review screen shows and what's being written on it: the scope, the file open, the
    /// line a comment is on, the finding being dismissed, and whether To send is open.
    @MainActor @Observable
    final class Model {
        let paneID: String
        var scope: ChangeScope = .branch
        /// The screens opened over the files: a file's diff, a commit's files, a file's diff in it.
        var route: [Route] = []
        /// The groups of tests and generated files opened or closed; the rest keep the list's default.
        var opened: [Review.FileGroup: Bool] = [:]
        var showsToSend = false
        /// Where a comment is being written, and its words.
        var commenting: Place?
        var draft = ""
        /// The finding being dismissed, and why, in the person's words.
        var dismissing: String?
        var reason = ""

        init(paneID: String) {
            self.paneID = paneID
        }

        /// Opens a file's diff, in one commit of the branch with `commit`.
        func open(_ path: String, commit: String? = nil) {
            route.append(.file(path, commit: commit))
        }

        func read(_ session: MacSession) {
            session.askReview(paneID, scope: scope)
        }

        func choose(_ scope: ChangeScope, session: MacSession) {
            self.scope = scope
            session.askReview(paneID, scope: scope)
        }

        func toggle(_ file: Review.File, session: MacSession) {
            session.markReviewed(paneID, path: file.path, reviewed: !file.reviewed, scope: scope)
        }

        func startComment(at place: Place) {
            if commenting != place { draft = "" }
            commenting = place
            dismissing = nil
        }

        func cancelComment() {
            commenting = nil
            draft = ""
        }

        /// Puts what's written in To send; nothing without words.
        func addComment(_ session: MacSession) {
            let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
            guard let commenting, !text.isEmpty else { return }
            session.commentOnReview(paneID, path: commenting.path, line: commenting.line, removed: commenting.removed, text: text, scope: scope)
            cancelComment()
        }

        func remove(_ comment: Review.Comment, session: MacSession) {
            session.removeReviewComment(paneID, id: comment.id, scope: scope)
        }

        func send(_ finding: Review.Finding, session: MacSession) {
            session.answerFinding(paneID, id: finding.id, action: .send, reason: nil, scope: scope)
        }

        func startDismissing(_ finding: Review.Finding) {
            dismissing = finding.id
            reason = ""
            commenting = nil
        }

        func dismiss(_ finding: Review.Finding, session: MacSession) {
            let reason = reason.trimmingCharacters(in: .whitespacesAndNewlines)
            session.answerFinding(paneID, id: finding.id, action: .dismiss, reason: reason.isEmpty ? nil : reason, scope: scope)
            dismissing = nil
            self.reason = ""
        }

        /// Sends To send to the pane's agent.
        func sendAll(_ session: MacSession) {
            session.sendReview(paneID, scope: scope)
            showsToSend = false
        }
    }
}

extension ReviewScreen.Model {
    /// A screen opened over the review's files.
    enum Route: Hashable {
        /// A file's diff at the review's scope, or in one commit.
        case file(String, commit: String?)
        /// The files one commit of the branch changed.
        case commit(String)
    }

    /// A line of a file, on the old side when `removed`, or the whole file without one.
    struct Place: Equatable, Hashable {
        let path: String
        let line: Int?
        var removed = false
    }
}

extension ChangeScope {
    /// Its words in the review's scope menu, as the Mac's.
    var reviewWords: String {
        switch self {
        case .branch: String(localized: "Whole branch")
        case .lastTurn: String(localized: "Last turn")
        case .sinceLastLooked: String(localized: "Since I last looked")
        case .uncommitted: String(localized: "Uncommitted")
        }
    }
}
