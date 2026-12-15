import SwiftUI

/// Akyba's one way to choose: a panel that opens under what was tapped, the same for the +, the ⋯,
/// a pane's name and a chip. The app draws it (not UIMenu) so it looks like the Mac's menus; it
/// closes on a tap outside, scrolls when tall, and VoiceOver treats it as a modal with an escape.
@MainActor @Observable
final class Menus {
    enum Role {
        case normal
        case destructive
    }

    struct Item: Identifiable {
        let id = UUID()
        var icon: String?
        /// The icon's own colour when it says something (a pull request's state); else the line's.
        var iconTint: Color?
        var state: AgentState?
        /// A filled square in this colour (a ticket's status).
        var square: Color?
        var title: String
        var detail: String?
        var detailTint: Color?
        var role: Role = .normal
        var checked = false
        /// What a long press offers instead (another agent).
        var more: [Tile] = []
        var action: () -> Void
    }

    enum Entry: Identifiable {
        case item(Item)
        case separator(UUID = UUID())
        /// A hairline straight between two rows of a list, with no room around it.
        case rule(UUID = UUID())
        case header(String)
        /// What the menu is about, not tappable: a title and a line under it.
        case info(title: String, words: String?)
        /// A pane, drawn as in a Mac's list (its square, name, what it waits for, its pull
        /// request), lit when it's the one showing.
        case pane(Pane, current: Bool, action: () -> Void)

        var id: String {
            switch self {
            case .item(let item): item.id.uuidString
            case .separator(let id), .rule(let id): id.uuidString
            case .header(let words): "header-" + words
            case .info(let title, _): "info-" + title
            case .pane(let pane, _, _): "pane-" + pane.id
            }
        }
    }

    /// Something a long press offers: an icon, its words, what it does.
    struct Tile: Identifiable {
        let icon: String
        let label: String
        let action: () -> Void
        var id: String { label }
    }

    enum Edge {
        case leading
        case trailing
    }

    struct Open {
        var entries: [Entry]
        var anchor: CGRect
        var edge: Edge
        /// As wide as the cards, edge to edge, for lists of panes.
        var wide = false
        /// Over what opened it, for a button at the bottom of the screen (the message box's paperclip):
        /// its left edge on the button's, its icons centred on the button's column at the button's
        /// own icon size, its words where the box's start.
        var above = false
    }

    /// A question before something goes ahead: what it means, Cancel, and the action.
    struct Confirmation {
        var title: String
        var words: String
        var action: String
        /// Whether it can't be undone: the action is red, not the primary blue.
        var destructive = true
        var cancelled: () -> Void = {}
        var run: () -> Void
    }

    private(set) var open: Open?
    var confirmation: Confirmation?
    /// A list that rises from the bottom, within a thumb's reach: the panes to switch to.
    var sheet: [Entry]?
    /// For scripted screenshots: the menu button with this name opens itself once it's on screen,
    /// from where it really is.
    var openOnAppear: String?

    func show(_ entries: [Entry], from anchor: CGRect, edge: Edge = .trailing, wide: Bool = false, above: Bool = false) {
        open = Open(entries: entries, anchor: anchor, edge: edge, wide: wide, above: above)
    }

    func close() {
        open = nil
        sheet = nil
    }

    func showSheet(_ entries: [Entry]) {
        open = nil
        sheet = entries
    }

    func confirm(_ title: String, words: String, action: String, destructive: Bool = true, cancelled: @escaping () -> Void = {}, run: @escaping () -> Void) {
        open = nil
        confirmation = Confirmation(title: title, words: words, action: action, destructive: destructive, cancelled: cancelled, run: run)
    }
}

/// Something that opens a menu: tapping it shows `entries` under it.
struct MenuButton<Label: View>: View {
    @Environment(Menus.self) private var menus
    @State private var frame = CGRect.zero
    var edge: Menus.Edge = .trailing
    var wide = false
    var above = false
    /// Where the menu starts, across the screen, when that's the edge of the card its button is in
    /// rather than the button's own.
    var start: CGFloat?
    /// The name scripted screenshots open it by (`Scripted.menu`).
    var testName: String?
    var accessibilityLabel: String
    let entries: () -> [Menus.Entry]
    @ViewBuilder var label: Label

    var body: some View {
        Button { show() } label: { label }
            .buttonStyle(.plain)
            .onGeometryChange(for: CGRect.self, of: { $0.frame(in: .global) }, action: { new in
                frame = new
                if let testName, menus.openOnAppear == testName, new.width > 0 {
                    menus.openOnAppear = nil
                    Task { show() }
                }
            })
            .onChange(of: menus.openOnAppear) { _, name in
                if let testName, name == testName, frame.width > 0 {
                    menus.openOnAppear = nil
                    show()
                }
            }
            .accessibilityLabel(Text(accessibilityLabel))
    }

    private func show() {
        guard let start else {
            menus.show(entries(), from: frame, edge: edge, wide: wide, above: above)
            return
        }
        let from = CGRect(x: start, y: frame.minY, width: frame.maxX - start, height: frame.height)
        menus.show(entries(), from: from, edge: .leading, wide: wide, above: above)
    }
}

private struct MenuHost: ViewModifier {
    @Environment(\.theme) private var theme
    @Environment(Menus.self) private var menus
    /// How tall the open menu's lines are; 0 until they've been laid out once.
    @State private var natural: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .overlay {
                GeometryReader { root in
                    if let open = menus.open {
                        let origin = root.frame(in: .global).origin
                        let trailing = open.edge == .trailing
                        let anchor = open.anchor
                        // An icon button's tap area is wider than its icon: line the menu up with
                        // the icon's own edge, as the Mac lines it up with its button.
                        let iconOnly = anchor.width <= Size.target + 1
                        // An icon is drawn 2.5pt inside its frame: the menu ends where the icon does, on the cards' line.
                        let right = iconOnly ? anchor.midX + IconSize.control / 2 - 2.5 : anchor.maxX
                        let left = iconOnly ? anchor.midX - IconSize.control / 2 : anchor.minX
                        let width = root.size.width
                        // Under what opened it, or over it where there's more room and it needs that
                        // (low on a sideways phone); past the room there is, it scrolls.
                        let under = root.size.height - (anchor.maxY - origin.y) - 4 - Spacing.between
                        let over = anchor.minY - origin.y - 4 - Spacing.between
                        let above = open.above || natural > under && over > under
                        ZStack(alignment: .topLeading) {
                            Color.black.opacity(0.001)
                                .ignoresSafeArea()
                                .onTapGesture { menus.close() }
                                .accessibilityLabel(Text("Close menu"))
                                .accessibilityAddTraits(.isButton)
                            MenuPanel(entries: open.entries, column: open.above ? anchor.width : nil, natural: $natural, most: max(above ? over : under, Size.row)) { menus.close() }
                                .framesScreen()
                                // As wide as its longest line, like the Mac's menus, within the screen.
                                .frame(minWidth: open.wide ? root.size.width - Spacing.edge * 2 : 200, maxWidth: root.size.width - Spacing.edge * 2)
                                .fixedSize(horizontal: !open.wide, vertical: true)
                                .alignmentGuide(.leading) { panel in
                                    let x = open.wide ? Spacing.edge : open.above ? anchor.minX - origin.x : trailing ? right - origin.x - panel.width : left - origin.x
                                    return -min(max(x, 16), width - panel.width - 16)
                                }
                                .alignmentGuide(.top) { panel in
                                    above ? -(anchor.minY - origin.y - 4 - panel.height) : -(anchor.maxY - origin.y + 4)
                                }
                        }
                        .accessibilityAddTraits(.isModal)
                        .accessibilityAction(.escape) { menus.close() }
                    }
                }
            }
            // These rise and leave as `akybaSheet` does, without moving what's behind them.
            .overlay {
                ZStack {
                    if let sheet = menus.sheet {
                        BottomSheet(entries: sheet) { menus.sheet = nil }
                    }
                }
                .animation(.snappy(duration: 0.25), value: menus.sheet == nil)
            }
            .overlay(alignment: .bottom) {
                ZStack {
                    if let confirmation = menus.confirmation {
                        ConfirmSheet(confirmation: confirmation) { menus.confirmation = nil }
                    }
                }
                .animation(.snappy(duration: 0.25), value: menus.confirmation == nil)
            }
    }
}

/// A menu's lines on their own floating surface, scrolling when they're too many.
private struct MenuPanel: View {
    let entries: [Menus.Entry]
    /// The icon column's width when the menu lines up with the button that opened it.
    var column: CGFloat?
    @Binding var natural: CGFloat
    /// The tallest there's room for.
    let most: CGFloat
    let close: () -> Void

    var body: some View {
        ScrollView {
            MenuRows(entries: entries, column: column, close: close)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { natural = $0 }
        }
            .scrollBounceBehavior(.basedOnSize)
            .frame(height: natural > 0 ? min(natural, most) : nil)
            .floating()
    }
}

private struct MenuRows: View {
    @Environment(\.theme) private var theme
    let entries: [Menus.Entry]
    var column: CGFloat?
    /// How wide the edge of what it's in is, for its hairlines to stop at.
    var edge: CGFloat = 1
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(entries) { entry in
                switch entry {
                case .item(let item):
                    Button {
                        close()
                        item.action()
                    } label: {
                        MenuRow(item: item, column: column)
                    }
                    .buttonStyle(.plain)
                    .contextMenu {
                        ForEach(item.more) { tile in
                            Button {
                                close()
                                tile.action()
                            } label: { Label { Text(tile.label) } icon: { Image(tile.icon) } }
                        }
                    }
                case .separator:
                    Hairline(inset: edge).padding(.vertical, Spacing.chip)
                case .rule:
                    Hairline(inset: edge)
                case .header(let words):
                    SectionLabel(text: words)
                        .padding(.horizontal, Spacing.edge)
                        .padding(.top, Spacing.between)
                        .padding(.bottom, Spacing.chip)
                case .pane(let pane, let current, let action):
                    Button {
                        close()
                        action()
                    } label: {
                        // The one showing sits on the pressed tone, as a chosen row does on the Mac.
                        PaneRow(pane: pane, selected: current)
                            // In a sheet it runs to the screen's edges, past a sideways phone's island.
                            .background(current ? Color.tone(Tone.pressed) : .clear, ignoresSafeAreaEdges: edge == 0 ? .horizontal : [])
                            .accessibilityAddTraits(current ? .isSelected : [])
                    }
                    .buttonStyle(.plain)
                case .info(let title, let words):
                    VStack(alignment: .leading, spacing: Spacing.chip) {
                        Text(title).textStyle(.name).foregroundStyle(theme.palette.ink.color)
                        if let words {
                            Text(words).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                        }
                    }
                    .padding(.horizontal, Spacing.edge)
                    .padding(.vertical, Spacing.iconGap)
                    .accessibilityElement(children: .combine)
                }
            }
        }
        .padding(.vertical, Spacing.chip)
        .sensoryFeedback(.selection, trigger: entries.count)
    }
}

private struct MenuRow: View {
    @Environment(\.theme) private var theme
    let item: Menus.Item
    var column: CGFloat?

    var body: some View {
        let tint = item.role == .destructive ? theme.palette.red.color : theme.palette.ink.color
        HStack(spacing: column == nil ? Spacing.iconGap : 0) {
            if let state = item.state {
                StateMark(state: state).frame(width: IconSize.control)
            } else if let square = item.square {
                Rectangle().fill(square).frame(width: Size.stateMark, height: Size.stateMark).frame(width: IconSize.control)
            } else if let icon = item.icon, let column {
                // On the opening button's column, at its icon's size.
                AkybaIcon(name: icon, size: IconSize.inline)
                    .foregroundStyle(item.iconTint ?? tint)
                    .frame(width: column)
            } else if let icon = item.icon {
                AkybaIcon(name: icon, size: IconSize.control)
                    .foregroundStyle(item.iconTint ?? tint)
            }
            Text(item.title)
                .textStyle(.name, strong: false)
                .frame(maxWidth: .infinity, alignment: .leading)
            if let detail = item.detail {
                Text(detail)
                    .textStyle(.secondary)
                    .lineLimit(1)
                    .fixedSize()
                    .foregroundStyle(item.detailTint ?? theme.palette.inkMuted.color)
            }
            if item.checked {
                AkybaIcon(name: "check", size: IconSize.control).foregroundStyle(theme.palette.blue.color)
            }
        }
        .foregroundStyle(tint)
        .padding(.leading, column == nil ? Spacing.edge : 0)
        .padding(.trailing, Spacing.edge)
        .frame(minHeight: Size.row)
        .contentShape(Rectangle())
        .accessibilityAddTraits(item.checked ? .isSelected : [])
    }
}

/// The question before something goes ahead, at the bottom as iOS asks them, in Akyba's look: what it
/// means, then Cancel and the action, in red when it can't be undone.
private struct ConfirmSheet: View {
    @Environment(\.theme) private var theme
    @Environment(\.dynamicTypeSize) private var typeSize
    let confirmation: Menus.Confirmation
    let dismiss: () -> Void

    var body: some View {
        ZStack(alignment: .bottom) {
            Color.black.opacity(0.55).ignoresSafeArea().onTapGesture(perform: cancel)
            // Scrolling only when large text makes it taller than the screen.
            ViewThatFits(in: .vertical) {
                question
                ScrollView { question }
            }
            .modifier(SheetSurface())
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.escape, cancel)
        }
        .transition(.move(edge: .bottom).combined(with: .opacity))
    }

    private var question: some View {
        // Side by side, or one under the other at the sizes where their words wouldn't fit.
        let buttons = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: Spacing.between)) : AnyLayout(HStackLayout(spacing: Spacing.between))
        return VStack(alignment: .leading, spacing: Spacing.chip) {
            Text(confirmation.title).textStyle(.name).foregroundStyle(theme.palette.ink.color)
            Text(confirmation.words).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
            buttons {
                Button(String(localized: "Cancel"), action: cancel).buttonStyle(.akyba)
                Button(confirmation.action) {
                    dismiss()
                    confirmation.run()
                }
                .buttonStyle(confirmation.destructive ? .akybaDanger : .akybaPrimary)
            }
            .padding(.top, Spacing.overButtons - Spacing.chip)
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(Spacing.edge)
    }

    private func cancel() {
        dismiss()
        confirmation.cancelled()
    }
}

/// A list risen from the bottom, in the same sheet as any other: as tall as its rows, scrolling past
/// 85% of the screen, centred on an iPad.
private struct BottomSheet: View {
    @Environment(\.horizontalSizeClass) private var sizeClass
    let entries: [Menus.Entry]
    let dismiss: () -> Void

    var body: some View {
        SheetFrame(tall: false, close: dismiss) {
            MenuRows(entries: entries, edge: sizeClass == .regular ? 1 : 0, close: dismiss)
                .padding(.bottom, Spacing.between)
        }
    }
}

extension View {
    /// Where the app's menus and confirmations draw: once, at the root.
    func menuHost() -> some View {
        modifier(MenuHost())
    }
}
