import SwiftUI
import UIKit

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
        modifier(SheetHost(opening: isPresented.wrappedValue ? 0 : nil, tall: tall, close: { isPresented.wrappedValue = false }, sheet: content))
    }

    /// The same, for as long as `item` has a value, made from it.
    func akybaSheet<Item, Sheet: View>(item: Binding<Item?>, tall: Bool = false, @ViewBuilder content: @escaping (Item) -> Sheet) -> some View {
        modifier(SheetHost(opening: item.wrappedValue == nil ? nil : 0, tall: tall, close: { item.wrappedValue = nil }) {
            if let value = item.wrappedValue { content(value) }
        })
    }
}

/// How what rises from the bottom moves, as iOS's own sheets do, a little quicker and without a bounce.
/// The short, soft move of what folds open and of the tour's steps, like a sheet's; a fade with
/// Reduce Motion.
enum SoftMotion {
    static func animation(reduced: Bool) -> Animation {
        reduced ? .easeOut(duration: 0.18) : .spring(duration: 0.28, bounce: 0)
    }
}

private enum SheetMotion {
    static let rise = Animation.spring(duration: 0.32, bounce: 0)
    /// Back to its place after a pull that wasn't enough, or to another height.
    static let settle = Animation.spring(duration: 0.3, bounce: 0)
    /// With Reduce Motion it fades where it stands instead.
    static let fade = Animation.easeOut(duration: 0.18)

    /// Down, from the speed the finger let it go at, as a share of the way left a second.
    static func fall(speed: CGFloat) -> Animation {
        .interpolatingSpring(duration: 0.26, bounce: 0, initialVelocity: speed)
    }
}

/// Whether a sheet let go there, at that speed, goes on down or back to its place.
enum SheetRelease {
    static func closes(pulled: CGFloat, velocity: CGFloat, panel: CGFloat) -> Bool {
        guard pulled > 0 else { return false }
        // Fast enough, or far enough and not on its way back up.
        return velocity > 600 || pulled > max(80, panel / 3) && velocity > -150
    }
}

/// Draws a sheet over a view: the one that's open, and any still on its way out, so that closing one
/// never waits for it and opening the next doesn't either.
struct SheetHost<Sheet: View>: ViewModifier {
    /// Which opening this is, nil while closed: another one sends the panel there is away and
    /// raises a new one.
    let opening: Int?
    var tall = false
    var grabber = true
    let close: () -> Void
    @ViewBuilder let sheet: () -> Sheet
    @State private var panels: [SheetPanel<Sheet>] = []

    func body(content: Content) -> some View {
        content
            .overlay {
                ZStack {
                    ForEach(panels) { panel in
                        let open = !panel.leaving && panel.opening == opening
                        let held = panel.held(open ? (sheet(), tall) : nil)
                        SheetFrame(open: open, tall: held.tall, grabber: grabber, close: close, gone: { panels.removeAll { $0.id == panel.id } }) {
                            held.sheet
                        }
                    }
                }
            }
            .onChange(of: opening, initial: true) { _, opening in
                for panel in panels { panel.leaving = true }
                if let opening { panels.append(SheetPanel(opening: opening, sheet: sheet(), tall: tall)) }
            }
    }
}

/// One sheet from its opening until it's off the screen. It keeps what it last showed: by the time it
/// leaves, what it was made from is often gone.
@MainActor
private final class SheetPanel<Sheet: View>: Identifiable {
    let opening: Int
    var leaving = false
    private var last: (sheet: Sheet, tall: Bool)

    init(opening: Int, sheet: Sheet, tall: Bool) {
        self.opening = opening
        last = (sheet, tall)
    }

    func held(_ now: (sheet: Sheet, tall: Bool)?) -> (sheet: Sheet, tall: Bool) {
        if let now { last = now }
        return last
    }
}

/// The sheet itself: the screen dimmed above it, then the grabber and what it holds on the raised
/// surface, its fill running on under the home indicator.
private struct SheetFrame<Content: View>: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    /// An iPad at full or most of its width shows a sheet as a card in the middle, as iPad apps do;
    /// a phone, Slide Over and a narrow split keep it at the bottom.
    @Environment(\.horizontalSizeClass) private var sizeClass
    let open: Bool
    let tall: Bool
    let grabber: Bool
    let close: () -> Void
    let gone: () -> Void
    @ViewBuilder let content: Content
    /// How far it's away, from 0 in its place to 1 wholly below the screen.
    @State private var away: CGFloat = 1
    /// How far a finger holds it from its place, down or (a little) up.
    @State private var pulled: CGFloat = 0
    /// How fast the finger that sent it away was going.
    @State private var speed: CGFloat = 0
    /// How tall what it holds is, once laid out.
    @State private var height: CGFloat?
    @State private var panel: CGFloat = 0
    /// The room it had when it was closed, above the keyboard if that was up, and what was below it.
    @State private var left: (full: CGFloat, below: CGFloat)?
    /// Whether it has risen: from then on another height is moved to, not jumped to.
    @State private var placed = false
    /// Whether the keyboard was up before it, for what's behind it: then it stays.
    @State private var overKeyboard = false

    /// The share of the screen a sheet goes up to.
    private static var most: CGFloat { 0.85 }

    var body: some View {
        GeometryReader { root in
            // On its way out it stays where it stood: its keyboard leaves at the same time, and would
            // carry it off before the dimming is gone.
            let full = left?.full ?? root.size.height
            let below = left?.below ?? root.safeAreaInsets.bottom
            let card = sizeClass == .regular
            // A card goes up to most of the screen too, but no taller than a long list reads well.
            let room = (card ? min(full * Self.most, 760) : full * Self.most) - (card ? Size.target : grabber ? Grabber.height : 0)
            // A pane beside an iPad's list starts where the list ends: its sheet dims the list too,
            // and stands in the middle of the screen, as one the list opens does.
            // A sideways phone starts in from its edge too, for the Dynamic Island: that isn't a list.
            let aside = root.frame(in: .global).minX - root.safeAreaInsets.leading
            ZStack(alignment: .top) {
                Color.black.opacity(0.55)
                    .opacity((1 - away) * (1 - max(pulled, 0) / max(panel + below, 1)))
                    .padding(.leading, -aside)
                    .ignoresSafeArea()
                    .onTapGesture(perform: close)
                    .accessibilityLabel(Text("Close"))
                    .accessibilityAddTraits(.isButton)
                VStack(spacing: 0) {
                    if card {
                        // A card has no grabber: its ✕, a tap beside it or a swipe down closes it.
                        CloseBar(close: close)
                    } else if grabber {
                        Grabber()
                    }
                    holding(room: room, card: card)
                }
                .modifier(SheetSurface(card: card))
                .frame(maxWidth: card ? min(Size.sheetCardWidth, root.size.width - Spacing.edge * 2) : nil)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { panel = $0 }
                .contentShape(Rectangle())
                .gesture(SheetPull(moved: moved) { letGo(at: $0, travel: panel + below) })
                .offset(x: -aside / 2)
                // Drawn lower, not laid out lower: the fill under the home indicator and the keyboard's
                // room stay as they are in its place.
                .modifier(Lowered(away: reduceMotion || card ? 0 : away, pulled: card ? 0 : pulled, below: below).ignoredByLayout())
                // A card comes up a little as it shows, and follows a finger down.
                .offset(y: card ? (reduceMotion ? 0 : away * 40) + max(pulled, 0) : 0)
                .opacity(reduceMotion || card ? 1 - away : 1)
                .frame(maxWidth: .infinity)
                .frame(height: full, alignment: card ? .center : .bottom)
                .environment(\.closeSheet, close)
                .accessibilityAddTraits(.isModal)
                .accessibilityAction(.escape, close)
            }
            .allowsHitTesting(open)
            .accessibilityHidden(!open)
            .onAppear {
                overKeyboard = below > 100
                if open { rise() } else { gone() }
            }
            .onChange(of: open) { _, open in
                guard !open else { return }
                left = (full, below)
                fall()
            }
        }
    }

    /// What it holds: at its own height from the first frame, up to the room there is; another height
    /// later is moved to.
    private func holding(room: CGFloat, card: Bool) -> some View {
        // A tall one fills its room at the bottom of a phone; as a card it's as tall as its list, up
        // to the room, and the list scrolls past that.
        let shown = tall ? (card ? nil : room) : height.map { min($0, room) }
        return UpTo(most: room, fixed: shown != nil) {
            if tall {
                content
            } else {
                ScrollView {
                    content.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height = $0 }
                }
                .scrollBounceBehavior(.basedOnSize)
            }
        }
        .animation(placed && !reduceMotion ? SheetMotion.settle : nil) { $0.modifier(Tallness(height: shown)) }
        .clipped()
    }

    private func rise() {
        withAnimation(reduceMotion ? SheetMotion.fade : SheetMotion.rise) { away = 0 } completion: { placed = true }
    }

    private func fall() {
        // A keyboard that came for this sheet goes with it.
        if !overKeyboard { UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil) }
        withAnimation(reduceMotion ? SheetMotion.fade : SheetMotion.fall(speed: speed), completionCriteria: .removed) {
            away = 1
            // Both at once go straight from where the finger left it to the bottom.
            if !reduceMotion { pulled = 0 }
        } completion: {
            gone()
        }
    }

    /// Follows the finger down; up, it gives way only a little.
    private func moved(_ distance: CGFloat) {
        let give: CGFloat = 48
        pulled = distance >= 0 ? distance : -give * (1 - 1 / (-distance * 0.5 / give + 1))
    }

    private func letGo(at velocity: CGFloat, travel: CGFloat) {
        if SheetRelease.closes(pulled: pulled, velocity: velocity, panel: panel) {
            speed = max(velocity, 0) / max(travel - pulled, 1)
            close()
        } else {
            withAnimation(SheetMotion.settle) { pulled = 0 }
        }
    }
}

/// As tall as what it holds wants to be, up to `most`; or as tall as it's told, once that's known.
private struct UpTo: Layout {
    let most: CGFloat
    let fixed: Bool

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let held = subviews.first else { return .zero }
        let wanted = held.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil))
        let height = fixed ? proposal.height ?? wanted.height : wanted.height
        return CGSize(width: proposal.width ?? wanted.width, height: fixed ? height : min(height, most))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}

/// A height that's laid out at every step on its way to another, so the surface, its edge and what's on
/// it move as one.
private struct Tallness: ViewModifier, Animatable {
    var height: CGFloat?

    var animatableData: CGFloat {
        get { height ?? 0 }
        set { if height != nil { height = newValue } }
    }

    func body(content: Content) -> some View {
        content.frame(height: height, alignment: .top)
    }
}

/// Moves a sheet down by a share of its whole way off the screen, and by what a finger pulls it.
private struct Lowered: GeometryEffect {
    var away: CGFloat
    var pulled: CGFloat
    /// What's under it: the home indicator's room, or the keyboard's.
    let below: CGFloat

    var animatableData: AnimatablePair<CGFloat, CGFloat> {
        get { AnimatablePair(away, pulled) }
        set { (away, pulled) = (newValue.first, newValue.second) }
    }

    func effectValue(size: CGSize) -> ProjectionTransform {
        ProjectionTransform(CGAffineTransform(translationX: 0, y: away * (size.height + below) + pulled))
    }
}

/// The finger on a sheet, anywhere on it: UIKit's pan, which can wait its turn. A list that scrolls
/// keeps it until it's at its top and pulled down; once the sheet follows the finger, what's under the
/// finger isn't pressed.
private struct SheetPull: UIGestureRecognizerRepresentable {
    let moved: (CGFloat) -> Void
    let ended: (CGFloat) -> Void

    func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator { Coordinator() }

    func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
        let pan = UIPanGestureRecognizer()
        pan.maximumNumberOfTouches = 1
        pan.delegate = context.coordinator
        return pan
    }

    func handleUIGestureRecognizerAction(_ pan: UIPanGestureRecognizer, context: Context) {
        switch pan.state {
        case .began, .changed: moved(pan.translation(in: nil).y)
        case .ended: ended(pan.velocity(in: nil).y)
        case .cancelled, .failed: ended(-.infinity)
        default: break
        }
    }

    @MainActor final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard let pan = recognizer as? UIPanGestureRecognizer, let window = pan.view?.window else { return false }
            let velocity = pan.velocity(in: nil)
            guard abs(velocity.y) > abs(velocity.x) else { return false }
            var view = window.hitTest(pan.location(in: window), with: nil)
            while let under = view {
                // Its text is selected and its cursor moved by dragging.
                if under is UITextInput { return false }
                if let scroll = under as? UIScrollView {
                    let inset = scroll.adjustedContentInset
                    let scrolls = scroll.contentSize.height + inset.top + inset.bottom > scroll.bounds.height + 1
                    let atTop = scroll.contentOffset.y <= 1 - inset.top
                    if scrolls, velocity.y < 0 || !atTop { return false }
                }
                view = under.superview
            }
            return true
        }

        /// A list's own scrolling waits for this to say it isn't a pull on the sheet.
        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
            other is UIPanGestureRecognizer && other.view is UIScrollView
        }
    }
}

/// A sheet's surface at the bottom of the screen: flush with its bottom edge, the raised fill running
/// on under the home indicator while what it holds stays above it, square, with a card's edge where
/// it meets what it dims. As wide as a phone; on an iPad's width no wider than its contents
/// read well at, centred, with that edge down its sides too.
private struct SheetSurface: ViewModifier {
    @Environment(\.theme) private var theme
    @Environment(\.horizontalSizeClass) private var sizeClass
    /// A card in the middle of an iPad: the raised surface with an edge all round, like the app's other
    /// cards.
    var card = false

    func body(content: Content) -> some View {
        if card {
            content
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(theme.palette.surfaceRaised.color)
                .overlay { Rectangle().strokeBorder(Color.tone(Line.card), lineWidth: 1).allowsHitTesting(false) }
        } else {
            bottom(content)
        }
    }

    @ViewBuilder private func bottom(_ content: Content) -> some View {
        let narrow = sizeClass == .regular
        // On a sideways phone the fill runs on past the Dynamic Island, to both edges.
        let flush: Edge.Set = narrow ? .bottom : [.bottom, .horizontal]
        content
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(alignment: .top) { edge.frame(height: 1).ignoresSafeArea(edges: narrow ? [] : .horizontal) }
            // On below the screen too, for when it's pulled up from its edge.
            .background { Rectangle().fill(theme.palette.surfaceRaised.color).padding(.bottom, -60).ignoresSafeArea(edges: flush) }
            .overlay {
                if narrow {
                    HStack {
                        edge.frame(width: 1)
                        Spacer()
                        edge.frame(width: 1)
                    }
                    .padding(.bottom, -60)
                    .ignoresSafeArea(edges: .bottom)
                    .allowsHitTesting(false)
                }
            }
            .frame(maxWidth: narrow ? Size.sheetWidth : .infinity)
    }

    /// A card's edge, dimmer than the controls on it, as the Mac's dialogs.
    private var edge: some View {
        Rectangle().fill(Color.tone(Line.card))
    }
}

/// A card's top: its ✕ at the right, in a strip a finger can also pull it down by.
private struct CloseBar: View {
    @Environment(\.theme) private var theme
    let close: () -> Void

    var body: some View {
        HStack {
            Spacer()
            Button(action: close) {
                AkybaIcon(name: "x", size: IconSize.inline)
                    .foregroundStyle(theme.palette.inkMuted.color)
                    .frame(width: Size.target, height: Size.target)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(Text("Close"))
        }
        .padding(.trailing, Spacing.edge - (Size.target - IconSize.inline) / 2)
        .frame(height: Size.target)
        .contentShape(Rectangle())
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
