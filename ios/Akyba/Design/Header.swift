import SwiftUI

/// The top of a screen, in place of iOS's bar: back, the screen's name (with what it's about under
/// it; tapping a pane's name lists the others), then the screen's buttons. Swiping back from the left edge
/// still works (BackSwipe).
struct Header<Trailing: View>: View {
    @Environment(\.theme) private var theme
    @Environment(\.dismiss) private var dismiss
    @Environment(\.inSplit) private var inSplit
    @Environment(\.listToggle) private var listToggle
    @Environment(Menus.self) private var menus
    var back = true
    /// Over the whole screen rather than after another one: an × closes it.
    var closes = false
    let title: String
    var subtitle: String?
    /// Tapping the name raises this list from the bottom (a pane's name lists the other panes).
    var titleMenu: (() -> [Menus.Entry])?
    @ViewBuilder var trailing: Trailing

    var body: some View {
        HStack(spacing: Spacing.chip) {
            if closes {
                IconButton(icon: "x", label: String(localized: "Close")) { dismiss() }
                    .offset(x: -1.7)
            } else if inSplit, let listToggle {
                // Beside the list on an iPad: hides it for the whole width, and brings it back.
                IconButton(icon: "panel-right", label: listToggle.hidden ? String(localized: "Show the list") : String(localized: "Hide the list")) { listToggle.toggle() }
                    .scaleEffect(x: -1)
            } else if back, !inSplit {
                IconButton(icon: "chevron-left", label: String(localized: "Back")) { dismiss() }
                    // Its arrow has more room at its left than the others' icons: it ends on the edge too.
                    .offset(x: -3.8)
            }
            Group {
                if let titleMenu {
                    Button { menus.showSheet(titleMenu()) } label: { titleText() }
                        .buttonStyle(.plain)
                        .accessibilityLabel(Text(title))
                        .accessibilityHint(Text("Switch pane"))
                        .onChange(of: menus.openOnAppear, initial: true) { _, name in
                            if name == "switch" {
                                menus.openOnAppear = nil
                                menus.showSheet(titleMenu())
                            }
                        }
                } else {
                    titleText()
                }
            }
            // On the line the app's name starts on, on the first screen.
            .padding(.leading, closes || (back && !inSplit) || (inSplit && listToggle != nil) ? 0.5 : Spacing.edge - Spacing.header)
            .frame(maxWidth: .infinity, alignment: .leading)
            trailing
        }
        .padding(.horizontal, Spacing.header)
        .frame(minHeight: Size.header)
        .padding(.bottom, Spacing.between)
        .framesScreen()
    }

    private func titleText() -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title)
                .textStyle(.title)
                .foregroundStyle(theme.palette.ink.color)
                .lineLimit(2)
            if let subtitle {
                Text(subtitle)
                    .textStyle(.secondary)
                    .foregroundStyle(theme.palette.inkMuted.color)
                    .lineLimit(1)
            }
        }
        .contentShape(Rectangle())
    }
}

extension Header where Trailing == EmptyView {
    init(back: Bool = true, closes: Bool = false, title: String, subtitle: String? = nil) {
        self.init(back: back, closes: closes, title: title, subtitle: subtitle, titleMenu: nil) { EmptyView() }
    }
}

/// Keeps iOS's swipe-back with our own header: SwiftUI turns it off when the bar is hidden.
struct BackSwipe: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> Controller { Controller() }
    func updateUIViewController(_ controller: Controller, context: Context) {}

    final class Controller: UIViewController {
        override func viewDidAppear(_ animated: Bool) {
            super.viewDidAppear(animated)
            navigationController?.interactivePopGestureRecognizer?.isEnabled = true
            navigationController?.interactivePopGestureRecognizer?.delegate = nil
        }
    }
}

extension View {
    /// A screen of Akyba's: our header instead of iOS's bar, swipe-back kept, the ground behind.
    func akybaScreen(readable: Bool = false) -> some View {
        modifier(ScreenModifier(readable: readable))
    }
}

private struct ScreenModifier: ViewModifier {
    @Environment(\.theme) private var theme
    /// A list of rows, not a pane: on an iPad's width it keeps to a column a row can be read
    /// across, centred, instead of stretching its switches to the far edge.
    var readable = false

    func body(content: Content) -> some View {
        content
            .frame(maxWidth: readable ? Size.readableWidth : .infinity)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
            .background(theme.palette.ground.color.ignoresSafeArea())
            .toolbar(.hidden, for: .navigationBar)
            .background(BackSwipe().frame(width: 0, height: 0))
    }
}

/// Whether a screen sits beside the list it was opened from (an iPad's width) rather than over
/// it: then there's nothing to go back to, and its header shows no back button.
private struct InSplitKey: EnvironmentKey {
    static let defaultValue = false
}

extension EnvironmentValues {
    var inSplit: Bool {
        get { self[InSplitKey.self] }
        set { self[InSplitKey.self] = newValue }
    }
}

/// On an iPad, the pane's header button that hides the list beside it, and whether it's hidden.
struct ListToggle {
    let hidden: Bool
    let toggle: () -> Void
}

private struct ListToggleKey: EnvironmentKey {
    static let defaultValue: ListToggle? = nil
}

extension EnvironmentValues {
    var listToggle: ListToggle? {
        get { self[ListToggleKey.self] }
        set { self[ListToggleKey.self] = newValue }
    }
}
