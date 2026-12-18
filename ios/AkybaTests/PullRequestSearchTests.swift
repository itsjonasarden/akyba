import Testing
@testable import Akyba

/// The pull requests' search, which finds what the Mac's finds.
struct PullRequestSearchTests {
    private let item = PullRequestList.Item(
        number: 168, title: "Filter on every list page", author: "riley-acme", branch: "abc-244-list-filters",
        body: "Adds a status filter to the Orders and Invoices pages."
    )

    @Test func findsByNumberTitleOrDescription() {
        // Nothing typed finds everything.
        #expect(item.matches(""))
        #expect(item.matches("   "))
        // Its number, with or without #, and as it's being typed.
        #expect(item.matches("168"))
        #expect(item.matches("#168"))
        #expect(item.matches("#16"))
        #expect(!item.matches("#169"))
        #expect(!item.matches("1680"))
        // Its title and its description, whatever the case.
        #expect(item.matches("list page"))
        #expect(item.matches("FILTER"))
        #expect(item.matches("invoices"))
        // Every word, wherever each is.
        #expect(item.matches("filter invoices"))
        #expect(item.matches("#168 orders"))
        #expect(!item.matches("filter refunds"))
        #expect(!item.matches("#169 orders"))
        // No match; neither the author nor the branch is searched.
        #expect(!item.matches("payments"))
        #expect(!item.matches("riley"))
    }

    @Test func findsANumberInItsWords() {
        var numbered = item
        numbered.body = "Fixes ABC-123 and 404s."
        #expect(numbered.matches("404"))
        #expect(numbered.matches("abc-123"))
    }
}
