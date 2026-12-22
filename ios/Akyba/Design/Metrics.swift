import CoreGraphics

/// Akyba's spacing on the phone: Apple's grid, each step with one job (the mockup's system screen).
enum Spacing {
    /// Inside a chip, between chips.
    static let chip: CGFloat = 4
    /// Between cards; from a group's label to its card; between buttons.
    static let between: CGFloat = 8
    /// From a row's mark or icon to its words: 8 everywhere, as on the Mac.
    static let iconGap: CGFloat = 8
    /// Inside a row or a small card: the tokens' `row`.
    static let row: CGFloat = 12
    /// The screen's edge; inside cards.
    static let edge: CGFloat = 16
    /// Around a header's buttons, so their icons end on the screen's edge, above the cards': an icon is
    /// 20 of the 44 points there are to touch, and about 2.5 of those are empty at its sides.
    static let header: CGFloat = edge - (Size.target - IconSize.control) / 2 - 2.5
    /// How far in a row stands in what it belongs to: a group's panes, the pull requests under their heading.
    static let nested: CGFloat = 10
    /// Between groups.
    static let group: CGFloat = 24
    /// From a card's or sheet's last words to the buttons at its foot: 24 of clear space under the
    /// letters, as on the Mac. A line holds 3 more under its descenders.
    static let overButtons: CGFloat = group - 3
    /// Around a screen's one message.
    static let message: CGFloat = 32
}

/// Heights and sizes, the least each may be: Dynamic Type grows what holds text.
enum Size {
    static let header: CGFloat = 52
    /// A bar over a list: the question over an agent's answers, as the Mac's 36 bar over 28 rows.
    static let bar: CGFloat = 52
    /// A row, a button, a touch target.
    static let row: CGFloat = 44
    static let button: CGFloat = 44
    static let compactButton: CGFloat = 32
    static let target: CGFloat = 44
    /// The widest a list of rows grows on an iPad, centred in the screen.
    static let readableWidth: CGFloat = 720
    /// The widest a sheet grows on an iPad, centred and flush with the bottom of the screen.
    static let sheetWidth: CGFloat = 560
    /// A sheet as a card in the middle of an iPad.
    static let sheetCardWidth: CGFloat = 600
    /// The widest a screen's one message runs on an iPad before it wraps.
    static let messageWidth: CGFloat = 440
    /// The tour's card on an iPad: as wide as the cards in its list, which it's mostly about.
    static let tourCard: CGFloat = 348
    /// Yin, who guides the tour: as tall as an assistant in its list's detail.
    static let guide: CGFloat = 64
    /// A chip's look; its touch area is `target`.
    static let chip: CGFloat = 30
    /// A mark's square: an agent's state, a ticket's status (the playground's 8, a touch larger).
    static let stateMark: CGFloat = 10
    /// A file's mark, smaller and plain (the playground's 6).
    static let fileMark: CGFloat = 8
    /// The outline of a state's square.
    static let markStroke: CGFloat = 1.5
}

/// Icon sizes.
enum IconSize {
    static let inline: CGFloat = 16
    static let control: CGFloat = 20
    /// A screen's one picture; drawn with the thin "<name>.large" version of the icon.
    static let picture: CGFloat = 56
}
