import SwiftUI

@main
struct AkybaApp: App {
    @UIApplicationDelegateAdaptor private var delegate: AppDelegate
    @State private var macs = MacList()
    @State private var menus = Menus()
    @AppStorage("appearance") private var appearance = Appearance.system.rawValue

    var body: some Scene {
        WindowGroup {
            MacsScreen()
                .menuHost()
                .environment(macs)
                .environment(menus)
                .environment(\.theme, .cyberdeck)
                .preferredColorScheme((Appearance(rawValue: appearance) ?? .system).scheme)
                .onAppear {
                    AppDelegate.registrar = macs.pushes
                    macs.pushes.start()
                    Answering.handler = { [macs] mac, pane, allow in await macs.answer(mac: mac, pane: pane, allow: allow) }
                }
        }
    }
}
