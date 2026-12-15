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

    /// A question before something that can't be undone: what it costs, Cancel, and the action.
    struct Confirmation {
        var title: String
        var words: String
        var action: String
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

    func confirm(_ title: String, words: String, action: String, run: @escaping () -> Void) {
        open = nil
        confirmation = Confirmation(title: title, words: words, action: action, run: run)
    }
}

/// Something that opens a menu: tapping it shows `entries` under it.
struct MenuButton<Label: View>: View {
    @Environment(Menus.self) private var menus
    @State private var frame = CGRect.zero
    var edge: Menus.Edge = .trailing
    var wide = false
    var above = false
    /// The name scripted screenshots open it by (`-akybaShowMenu`).
    var testName: String?
    var accessibilityLabel: String
    let entries: () -> [Menus.Entry]
    @ViewBuilder var label: Label

    var body: some View {
        Button { menus.show(entries(), from: frame, edge: edge, wide: wide, above: above) } label: { label }
            .buttonStyle(.plain)
            .onGeometryChange(for: CGRect.self, of: { $0.frame(in: .global) }, action: { new in
                frame = new
                if let testName, menus.openOnAppear == testName, new.width > 0 {
                    menus.openOnAppear = nil
                    Task { menus.show(entries(), from: new, edge: edge, wide: wide, above: above) }
                }
            })
            .onChange(of: menus.openOnAppear) { _, name in
                if let testName, name == testName, frame.width > 0 {
                    menus.openOnAppear = nil
                    menus.show(entries(), from: frame, edge: edge, wide: wide, above: above)
                }
            }
            .accessibilityLabel(Text(accessibilityLabel))
    }
}

private struct MenuHost: ViewModifier {
    @Environment(\.theme) private var theme
    @Environment(Menus.self) private var menus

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
                        let right = iconOnly ? anchor.midX + IconSize.control / 2 : anchor.maxX
                        let left = iconOnly ? anchor.midX - IconSize.control / 2 : anchor.minX
                        let width = root.size.width
                        ZStack(alignment: .topLeading) {
                            Color.black.opacity(0.001)
                                .ignoresSafeArea()
                                .onTapGesture { menus.close() }
                                .accessibilityLabel(Text("Close menu"))
                                .accessibilityAddTraits(.isButton)
                            MenuPanel(entries: open.entries, column: open.above ? anchor.width : nil) { menus.close() }
                                // As wide as its longest line, like the Mac's menus, within the screen.
                                .frame(minWidth: open.wide ? root.size.width - Spacing.edge * 2 : 200, maxWidth: root.size.width - Spacing.edge * 2)
                                .fixedSize(horizontal: !open.wide, vertical: true)
                                // Top-aligned: a taller box would centre the panel in it, away from what opened it.
                                // Above what opened it, it's bottom-aligned instead, so it ends there.
                                .frame(maxHeight: root.size.height * 0.7, alignment: open.above ? .bottom : .top)
                                .alignmentGuide(.leading) { panel in
                                    let x = open.wide ? Spacing.edge : open.above ? anchor.minX - origin.x : trailing ? right - origin.x - panel.width : left - origin.x
                                    return -min(max(x, 16), width - panel.width - 16)
                                }
                                .alignmentGuide(.top) { panel in
                                    open.above ? -(anchor.minY - origin.y - 4 - panel.height) : -(anchor.maxY - origin.y + 4)
                                }
                        }
                        .accessibilityAddTraits(.isModal)
                        .accessibilityAction(.escape) { menus.close() }
                    }
                }
            }
            .overlay(alignment: .bottom) {
                if let sheet = menus.sheet {
                    BottomSheet(entries: sheet) { menus.sheet = nil }
                }
            }
            .overlay(alignment: .bottom) {
                if let confirmation = menus.confirmation {
                    ConfirmSheet(confirmation: confirmation) { menus.confirmation = nil }
                }
            }
    }
}

private struct MenuPanel: View {
    @Environment(\.theme) private var theme
    let entries: [Menus.Entry]
    /// The icon column's width when the menu lines up with the button that opened it.
    var column: CGFloat?
    /// Drawn on its own floating surface; a bottom sheet draws its own instead.
    var floats = true
    let close: () -> Void

    var body: some View {
        ScrollView {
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
                        Hairline().padding(.vertical, Spacing.chip)
                    case .rule:
                        Hairline()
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
                                .background(Rectangle().fill(current ? Color.tone(Tone.pressed) : .clear))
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
        }
        .scrollBounceBehavior(.basedOnSize)
        .modifier(FloatingIf(floats: floats))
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

/// What floats, when it does.
private struct FloatingIf: ViewModifier {
    let floats: Bool

    func body(content: Content) -> some View {
        if floats { content.floating() } else { content }
    }
}

/// A sheet's surface at the bottom of the screen: full width and flush with its bottom edge, the
/// raised fill running on under the home indicator while what it holds stays above it, square,
/// with a control's edge along its top where it meets what it dims.
private struct SheetSurface: ViewModifier {
    @Environment(\.theme) private var theme

    func body(content: Content) -> some View {
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .background {
                Rectangle().fill(theme.palette.surfaceRaised.color).ignoresSafeArea(edges: .bottom)
            }
            .overlay(alignment: .top) {
                Rectangle().fill(Color.tone(Line.control)).frame(height: 1)
            }
    }
}

/// The question before something that can't be undone, at the bottom as iOS asks them, in Akyba's
/// look: what it costs, then Cancel and the action in red.
private struct ConfirmSheet: View {
    @Environment(\.theme) private var theme
    let confirmation: Menus.Confirmation
    let dismiss: () -> Void

    var body: some View {
        ZStack(alignment: .bottom) {
            Color.black.opacity(0.55).ignoresSafeArea().onTapGesture(perform: dismiss)
            VStack(alignment: .leading, spacing: Spacing.chip) {
                Text(confirmation.title).textStyle(.name).foregroundStyle(theme.palette.ink.color)
                Text(confirmation.words).textStyle(.secondary).foregroundStyle(theme.palette.inkMuted.color)
                HStack(spacing: Spacing.between) {
                    Button(String(localized: "Cancel"), action: dismiss).buttonStyle(.akyba)
                    Button(confirmation.action) {
                        dismiss()
                        confirmation.run()
                    }
                    .buttonStyle(.akybaDanger)
                }
                .padding(.top, Spacing.iconGap)
            }
            .padding(Spacing.edge)
            .modifier(SheetSurface())
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.escape, dismiss)
        }
        .transition(.move(edge: .bottom).combined(with: .opacity))
    }
}

/// A list risen from the bottom, a sheet flush with the screen's bottom edge: dims what's behind,
/// closes on a tap outside or a swipe down.
private struct BottomSheet: View {
    let entries: [Menus.Entry]
    let dismiss: () -> Void
    @State private var drag: CGFloat = 0

    var body: some View {
        ZStack(alignment: .bottom) {
            Color.black.opacity(0.55).ignoresSafeArea().onTapGesture(perform: dismiss)
                .accessibilityLabel(Text("Close"))
                .accessibilityAddTraits(.isButton)
            GeometryReader { root in
                VStack {
                    Spacer(minLength: 0)
                    MenuPanel(entries: entries, floats: false, close: dismiss)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxHeight: root.size.height * 0.75, alignment: .bottom)
                        .padding(.bottom, Spacing.between)
                        .modifier(SheetSurface())
                }
            }
            .offset(y: max(drag, 0))
            .gesture(
                DragGesture()
                    .onChanged { drag = $0.translation.height }
                    .onEnded { value in
                        if value.translation.height > 80 { dismiss() }
                        drag = 0
                    }
            )
            .accessibilityAddTraits(.isModal)
            .accessibilityAction(.escape, dismiss)
        }
        .transition(.move(edge: .bottom))
    }
}

extension View {
    /// Where the app's menus and confirmations draw: once, at the root.
    func menuHost() -> some View {
        modifier(MenuHost())
    }
}
