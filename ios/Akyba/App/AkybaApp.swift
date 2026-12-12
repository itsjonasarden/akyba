import SwiftUI

@main
struct AkybaApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate
    @State private var macs = MacList()
    @AppStorage("theme") private var theme = Theme.cyberdeck.rawValue

    var body: some Scene {
        WindowGroup {
            let theme = Theme(rawValue: theme) ?? .cyberdeck
            MacsScreen()
                .environment(macs)
                .environment(\.theme, theme)
                .onAppear {
                    Self.styleNavigationBars(theme)
                    AppDelegate.registrar = macs.pushes
                    macs.pushes.start()
                }
                .onChange(of: theme) { _, theme in Self.styleNavigationBars(theme) }
        }
    }

    /// Navigation titles in the theme's typeface; SwiftUI has no way to say so per view.
    private static func styleNavigationBars(_ theme: Theme) {
        let appearance = UINavigationBarAppearance()
        appearance.configureWithTransparentBackground()
        let ink = theme.palette.ink.uiColor
        if let title = UIFont(name: theme.strongFontName, size: 17) {
            appearance.titleTextAttributes = [.font: title, .foregroundColor: ink]
        }
        if let large = UIFont(name: theme.strongFontName, size: 32) {
            appearance.largeTitleTextAttributes = [.font: large, .foregroundColor: ink]
        }
        UINavigationBar.appearance().standardAppearance = appearance
        UINavigationBar.appearance().scrollEdgeAppearance = appearance
    }
}
