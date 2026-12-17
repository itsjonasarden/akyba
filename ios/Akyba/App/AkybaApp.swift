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
                    AppDelegate.opener = { [macs] in macs.wanted = $0 }
                    #if DEBUG
                    if let link = Scripted.link.flatMap(PaneRequest.init) {
                        Task {
                            try? await Task.sleep(for: .seconds(3))
                            AppDelegate.open(link)
                        }
                    }
                    #endif
                    Answering.handler = { [macs] mac, pane, allow in await macs.answer(mac: mac, pane: pane, allow: allow) }
                }
        }
    }
}
