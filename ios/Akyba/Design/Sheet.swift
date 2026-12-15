import SwiftUI

extension EnvironmentValues {
    /// Closes the Akyba sheet a view is in (`akybaSheet`); nothing outside one.
    @Entry var closeSheet: () -> Void = {}
}

extension View {
    /// Akyba's own sheet over this view while `isPresented`: risen from the bottom, flush with it
    /// and with a phone's edges (an iPad's is narrower, centred), square, with a grabber to swipe it
    /// down by. It's as tall as what it holds, which scrolls past 85% of the screen; a `tall` one,
    /// which scrolls by itself (a list with its own search), takes that height at once.
    func akybaSheet(isPresented: Binding<Bool>, tall: Bool = false, @ViewBuilder content: @escaping () -> some View) -> some View {
        modifier(SheetHost(shown: isPresented.wrappedValue, tall: tall, close: { isPresented.wrappedValue = false }, sheet: content))
    }

    /// The same, for as long as `item` has a value, made from it.
    func akybaSheet<Item, Sheet: View>(item: Binding<Item?>, tall: Bool = false, @ViewBuilder content: @escaping (Item) -> Sheet) -> some View {
        modifier(SheetHost(shown: item.wrappedValue != nil, tall: tall, close: { item.wrappedValue = nil }) {
            if let value = item.wrappedValue { content(value) }
        })
    }
}

private struct SheetHost<Sheet: View>: ViewModifier {
    let shown: Bool
    let tall: Bool
    let close: () -> Void
    @ViewBuilder let sheet: () -> Sheet

    func body(content: Content) -> some View {
        content
            .overlay {
                if shown {
                    SheetFrame(tall: tall, close: close, content: sheet)
                }
            }
            .animation(.snappy(duration: 0.25), value: shown)
    }
}

/// The sheet itself: the screen dimmed above it, then the grabber and what it holds on the raised
/// surface, its fill running on under the home indicator.
struct SheetFrame<Content: View>: View {
    @Environment(\.theme) private var theme
    let tall: Bool
    let close: () -> Void
    @ViewBuilder let content: () -> Content
    @State private var drag: CGFloat = 0
    @State private var height: CGFloat = 0

    /// The share of the screen a sheet goes up to.
    private static var most: CGFloat { 0.85 }

    var body: some View {
        GeometryReader { root in
            let room = root.size.height * Self.most - Grabber.height
            // A pane beside an iPad's list starts where the list ends: its sheet dims the list too,
            // and stands in the middle of the screen, as one the list opens does.
            // A sideways phone starts in from its edge too, for the Dynamic Island: that isn't a list.
            let aside = root.frame(in: .global).minX - root.safeAreaInsets.leading
            ZStack(alignment: .bottom) {
                Color.black.opacity(0.55)
                    .padding(.leading, -aside)
                    .ignoresSafeArea()
                    .onTapGesture(perform: close)
                    .accessibilityLabel(Text("Close"))
                    .accessibilityAddTraits(.isButton)
                    .transition(.opacity)
                VStack(spacing: 0) {
                    Grabber()
                        .gesture(
                            DragGesture()
                                .onChanged { drag = $0.translation.height }
                                .onEnded { value in
                                    if value.translation.height > 80 { close() }
                                    drag = 0
                                }
                        )
                    if tall {
                        content().frame(height: room)
                    } else {
                        ScrollView {
                            content().onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
                        }
                        .scrollBounceBehavior(.basedOnSize)
                        .frame(height: min(height, room))
                    }
                }
                .modifier(SheetSurface())
                .offset(x: -aside / 2, y: max(drag, 0))
                .environment(\.closeSheet, close)
                .accessibilityAddTraits(.isModal)
                .accessibilityAction(.escape, close)
                .transition(.move(edge: .bottom))
            }
        }
    }
}

/// A sheet's surface at the bottom of the screen: flush with its bottom edge, the raised fill running
/// on under the home indicator while what it holds stays above it, square, with a control's edge
/// where it meets what it dims. As wide as a phone; on an iPad's width no wider than its contents
/// read well at, centred, with that edge down its sides too.
struct SheetSurface: ViewModifier {
    @Environment(\.theme) private var theme
    @Environment(\.horizontalSizeClass) private var sizeClass

    func body(content: Content) -> some View {
        let narrow = sizeClass == .regular
        // On a sideways phone the fill runs on past the Dynamic Island, to both edges.
        let flush: Edge.Set = narrow ? .bottom : [.bottom, .horizontal]
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(alignment: .top) { edge.frame(height: 1).ignoresSafeArea(edges: narrow ? [] : .horizontal) }
            .background { Rectangle().fill(theme.palette.surfaceRaised.color).ignoresSafeArea(edges: flush) }
            .overlay {
                if narrow {
                    HStack {
                        edge.frame(width: 1)
                        Spacer()
                        edge.frame(width: 1)
                    }
                    .ignoresSafeArea(edges: .bottom)
                    .allowsHitTesting(false)
                }
            }
            .frame(maxWidth: narrow ? Size.sheetWidth : .infinity)
    }

    private var edge: some View {
        Rectangle().fill(Color.tone(Line.control))
    }
}

/// The bar a sheet is swiped down by, in a strip as wide as the sheet so a thumb finds it.
private struct Grabber: View {
    static let height: CGFloat = 20

    var body: some View {
        Rectangle()
            .fill(Color.tone(Tone.strong))
            .frame(width: 36, height: 4)
            .frame(maxWidth: .infinity, minHeight: Self.height)
            .contentShape(Rectangle())
            .accessibilityHidden(true)
    }
}
