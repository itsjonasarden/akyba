import Foundation
import Testing
@testable import Akyba

/// Review's card beside a pane's ⋯ shows once, and only where there's something to review.
struct ReviewTipTests {
    private func changes(_ files: String) throws -> Changes {
        let json = #"{"type":"changes","pane":"1-2","scope":"uncommitted","files":\#(files),"truncated":false}"#
        return try JSONDecoder().decode(Changes.self, from: Data(json.utf8))
    }

    @Test func showsOnceTheFirstTimeAPaneHasSomethingToReview() throws {
        let changed = try changes(#"[{"path":"src/upload.ts","state":"modified","added":4,"removed":1}]"#)
        #expect(ReviewTip.shows(seen: false, changes: changed))
        #expect(!ReviewTip.shows(seen: true, changes: changed))
        // Nothing changed, or not heard yet (a pane outside a repository never is): not yet.
        #expect(!ReviewTip.shows(seen: false, changes: try changes("[]")))
        #expect(!ReviewTip.shows(seen: false, changes: nil))
    }
}
